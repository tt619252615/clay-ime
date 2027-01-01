//! Only a skin renderer. This does not register or validate a TSF input method.
#[path = "../src/candidate_ui.rs"]
#[allow(dead_code)]
mod candidate_ui;
// candidate_ui.rs reports to desktop Taotao through crate::mascot_protocol.
#[path = "../src/mascot_protocol.rs"]
#[allow(dead_code)]
mod mascot_protocol;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|s| s == "--gif") {
        let path = args
            .get(2)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("english-mode-animation.gif"));
        candidate_ui::export_skin_animation(&path).unwrap();
        println!("SKIN ANIMATION ONLY: {}", path.display());
        return;
    }
    if args.get(1).is_some_and(|s| s == "--export") {
        let folder = args
            .get(2)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("skin-preview"));
        std::fs::create_dir_all(&folder).unwrap();
        for mode in [
            "candidate",
            "long",
            "translate",
            "draft",
            "english",
            "hint",
            "error",
            "thinking",
            "thinking-ink",
            "success",
            "dark",
            "paper",
            "ink",
            "minimal",
            "chinese-draft",
            "selection",
            "selection-dark",
            "selection-paper",
            "selection-ink",
            "selection-pending",
            "run-pending",
            "selection-error",
        ] {
            for scale in [1.0, 1.5, 2.0] {
                let path = folder.join(format!(
                    "english-mode-{mode}-{}pct.png",
                    (scale * 100.0) as u32
                ));
                candidate_ui::export_skin_preview(&path, mode, scale).unwrap();
                println!("SKIN ONLY: {}", path.display());
            }
        }
        return;
    }
    println!("SKIN PREVIEW ONLY: not a TSF / translation verification. Showing a non-activating strip for 30 seconds.");
    let mut ui = candidate_ui::CandidateUi::new();
    ui.set_anchor(500, 380, 400);
    let started = std::time::Instant::now();
    let mut phase = u32::MAX;
    while started.elapsed().as_secs() < 30 {
        let next = (started.elapsed().as_secs() / 5) as u32;
        if phase != next {
            phase = next;
            ui.set_input_mode(match phase {
                0 => candidate_ui::InputMode::Chinese,
                1 => candidate_ui::InputMode::English,
                _ => candidate_ui::InputMode::Translate,
            });
            match phase {
                0 | 2 => ui.show("ni", &["你".into(), "呢".into(), "妮".into()], ""),
                1 => ui.flash_input_mode_hint(candidate_ui::InputMode::English),
                3 => ui.show("我稍后发给你", &[], "正在本机翻译 · Esc 取消"),
                4 => ui.show_selection(candidate_ui::SelectionView {
                    source: "Ship it after lunch.".into(),
                    direction: candidate_ui::Direction::EnglishToChinese,
                    result: Some("午饭后发布。".into()),
                    error: None,
                    run: false,
                }),
                _ => ui.flash_success("英文已上屏"),
            }
        }
        if phase == 0 || phase == 2 {
            ui.set_highlighted((started.elapsed().as_secs() % 3) as usize);
        }
        unsafe {
            let mut msg = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    ui.hide();
}
