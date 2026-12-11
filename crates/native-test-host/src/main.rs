//! A dedicated, non-injecting test application. This is NOT the input method.
mod composition;
mod process_activation;
mod save_result;
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
};
use windows::{
    core::Interface,
    Win32::{
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::TextServices::{CLSID_TF_ThreadMgr, ITfKeystrokeMgr, ITfMessagePump, ITfThreadMgr},
    },
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{GetStockObject, COLOR_WINDOW, DEFAULT_GUI_FONT},
    System::{
        LibraryLoader::{GetModuleHandleW, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
        Ole::{OleInitialize, OleUninitialize},
    },
    UI::{
        Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL},
        WindowsAndMessaging::*,
    },
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
// Richedit.h constants, SDK 10.0.19041.0. SES_USECTF enables the text store.
const EM_SETEDITSTYLE: u32 = WM_USER + 204;
const EM_GETEDITSTYLE: u32 = WM_USER + 205;
const SES_USECTF: usize = 0x0001_0000;
const SES_NOIME: usize = 0x0000_0080;
const SES_CTFNOLOCK: usize = 0x1000_0000;
const EM_SETSEL: u32 = 0x00B1;
const EM_GETSEL: u32 = 0x00B0;
const INITIAL: &str = "Before:  | After";
const ACTIVATE_BUTTON_ID: usize = 1001;
const WM_ACTIVATE_CLAY_AFTER_FOCUS: u32 = WM_APP + 41;
const SAVE_BUTTON_ID: usize = 1002;
const WM_SAVE_TEST_RESULT: u32 = WM_APP + 42;
struct State {
    edit: HWND,
    output: Option<PathBuf>,
    ctf_style: usize,
    manager: ITfThreadMgr,
    client_id: u32,
    activation: serde_json::Value,
    status_label: HWND,
    saved_sequence: Cell<u64>,
}
thread_local! { static STATE: RefCell<Option<State>> = const { RefCell::new(None) }; }
#[derive(Default)]
struct PipelineStats {
    test_down: u64,
    down: u64,
    test_up: u64,
    up: u64,
    eaten: u64,
    errors: u64,
    profile_before_last_key_test: serde_json::Value,
    input_language_changes: Vec<serde_json::Value>,
}
thread_local! { static PIPELINE_STATS: RefCell<PipelineStats> = RefCell::new(PipelineStats::default()); }

/// Standard application-side TSF plumbing. Activates this UI thread's TSF
/// manager, not a named profile; the user's selected TIP remains the system choice.
struct TsfPipeline {
    manager: ITfThreadMgr,
    keys: ITfKeystrokeMgr,
    pump: ITfMessagePump,
    client_id: u32,
}
impl TsfPipeline {
    fn new() -> Result<Self> {
        unsafe {
            let manager: ITfThreadMgr =
                CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("Create application TSF manager: {e}"))?;
            let keys: ITfKeystrokeMgr = manager
                .cast()
                .map_err(|e| format!("Query ITfKeystrokeMgr: {e}"))?;
            let pump: ITfMessagePump = manager
                .cast()
                .map_err(|e| format!("Query ITfMessagePump: {e}"))?;
            let client_id = manager
                .Activate()
                .map_err(|e| format!("Activate application TSF thread manager: {e}"))?;
            Ok(Self {
                manager,
                keys,
                pump,
                client_id,
            })
        }
    }
    fn get_message(&self, msg: &mut MSG) -> Result<bool> {
        let mut incoming = windows::Win32::UI::WindowsAndMessaging::MSG::default();
        let mut result = windows::core::BOOL(0);
        unsafe {
            self.pump
                .GetMessageW(
                    &mut incoming,
                    windows::Win32::Foundation::HWND::default(),
                    0,
                    0,
                    &mut result,
                )
                .map_err(|e| format!("ITfMessagePump::GetMessageW: {e}"))?;
        }
        if result.0 < 0 {
            return Err("ITfMessagePump returned GetMessage error".into());
        }
        if !result.as_bool() {
            return Ok(false);
        }
        // Explicit field conversion, not an unchecked cast across crate MSG types.
        *msg = MSG {
            hwnd: incoming.hwnd.0,
            message: incoming.message,
            wParam: incoming.wParam.0,
            lParam: incoming.lParam.0,
            time: incoming.time,
            pt: POINT {
                x: incoming.pt.x,
                y: incoming.pt.y,
            },
        };
        Ok(true)
    }
    fn preprocess(&self, msg: &MSG) -> bool {
        let down = match msg.message {
            WM_KEYDOWN | WM_SYSKEYDOWN => true,
            WM_KEYUP | WM_SYSKEYUP => false,
            _ => return false,
        };
        let wp = windows::Win32::Foundation::WPARAM(msg.wParam);
        let lp = windows::Win32::Foundation::LPARAM(msg.lParam);
        // Identity-only diagnostic: never persist the raw key or key text.
        let profile = profile_guids();
        PIPELINE_STATS.with(|s| {
            let mut s = s.borrow_mut();
            s.profile_before_last_key_test = profile;
            if down {
                s.test_down += 1;
            } else {
                s.test_up += 1;
            }
        });
        let test = unsafe {
            if down {
                self.keys.TestKeyDown(wp, lp)
            } else {
                self.keys.TestKeyUp(wp, lp)
            }
        };
        match test {
            Ok(wants) if wants.as_bool() => (),
            Ok(_) => return false,
            Err(e) => {
                self.record_error("TestKey", &e);
                return false;
            }
        }
        PIPELINE_STATS.with(|s| {
            let mut s = s.borrow_mut();
            if down {
                s.down += 1;
            } else {
                s.up += 1;
            }
        });
        let dispatch = unsafe {
            if down {
                self.keys.KeyDown(wp, lp)
            } else {
                self.keys.KeyUp(wp, lp)
            }
        };
        match dispatch {
            Ok(eaten) if eaten.as_bool() => {
                PIPELINE_STATS.with(|s| s.borrow_mut().eaten += 1);
                true
            }
            Ok(_) => false,
            Err(e) => {
                self.record_error("Key", &e);
                false
            }
        }
    }
    fn record_error(&self, stage: &str, error: &windows::core::Error) {
        PIPELINE_STATS.with(|s| s.borrow_mut().errors += 1);
        eprintln!("TSF {stage} preprocessing failed: {error}");
    }
}

fn profile_guids() -> serde_json::Value {
    let p = process_activation::active_profile();
    serde_json::json!({"confirmed":p.get("confirmed"),"clsid":p.get("clsid"),"profile_guid":p.get("profile_guid")})
}

fn activate_after_edit_focus() -> Result<()> {
    let edit = STATE
        .with(|cell| cell.borrow().as_ref().map(|s| s.edit))
        .ok_or("No test edit control")?;
    unsafe {
        SetFocus(edit);
    }
    // No STATE borrow is held while COM can reenter the window procedure.
    let mut report = process_activation::activate()?;
    report["activation_timing"] = serde_json::json!("after-edit-focus-explicit-action");
    report["observed_after_focus"] = process_activation::active_profile();
    println!("Focused test-control activation: {report}");
    STATE.with(|cell| {
        if let Some(state) = cell.borrow_mut().as_mut() {
            state.activation = report;
        }
    });
    Ok(())
}
impl Drop for TsfPipeline {
    fn drop(&mut self) {
        unsafe {
            if let Err(e) = self.manager.Deactivate() {
                eprintln!("Deactivate application TSF manager: {e}");
            }
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn output_path(path: &Path) -> Result<PathBuf> {
    // crates/<crate> -> repository -> the folder holding it.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .canonicalize()?;
    if !path.is_absolute()
        || path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("json"))
    {
        return Err("--output must be an absolute workspace .json path".into());
    }
    let resolved = if path.exists() {
        path.canonicalize()?
    } else {
        path.parent()
            .ok_or("No output parent")?
            .canonicalize()?
            .join(path.file_name().ok_or("No output filename")?)
    };
    if !resolved.starts_with(workspace) {
        return Err("Output must stay inside the workspace".into());
    }
    Ok(resolved)
}

fn tsf_context_status() -> serde_json::Value {
    use windows::Win32::{
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::TextServices::{CLSID_TF_ThreadMgr, ITfThreadMgr, TS_SS_TRANSITORY},
    };
    let status = (|| -> windows::core::Result<_> {
        unsafe {
            let manager: ITfThreadMgr =
                CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)?;
            let doc = manager.GetFocus()?;
            let context = doc.GetTop()?;
            context.GetStatus()
        }
    })();
    match status {
        Ok(s) => serde_json::json!({"available":true,"dynamic_flags":s.dwDynamicFlags,
            "static_flags":s.dwStaticFlags,"transitory":s.dwStaticFlags & TS_SS_TRANSITORY != 0}),
        Err(e) => serde_json::json!({"available":false,"error":e.to_string()}),
    }
}

fn save() -> Result<()> {
    let result = save_inner();
    if let Err(error) = &result {
        STATE.with(|cell| {
            if let Some(state) = cell.borrow().as_ref() {
                unsafe {
                    SetWindowTextW(
                        state.status_label,
                        wide(&format!("保存失败：{error}")).as_ptr(),
                    );
                }
            }
        });
    }
    result
}

fn save_inner() -> Result<()> {
    STATE.with(|cell| -> Result<()> {
        let state = cell.borrow(); let state = state.as_ref().ok_or("No test control")?;
        let Some(output) = &state.output else {
            unsafe{SetWindowTextW(state.status_label,wide("未指定 --output；本次未保存文件。").as_ptr());}
            return Ok(());
        };
        let saved_sequence=state.saved_sequence.get().checked_add(1).ok_or("Save sequence overflow")?;
        let saved_at_unix_ms=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64;
        let saved_at=save_result::shanghai_timestamp(saved_at_unix_ms);
        let len = unsafe { GetWindowTextLengthW(state.edit) };
        if !(0..=1_000_000).contains(&len) { return Err("Unexpected test text length".into()); }
        let mut text = vec![0u16; len as usize + 1];
        let n = unsafe { GetWindowTextW(state.edit, text.as_mut_ptr(), text.len() as i32) };
        let mut start: u32 = 0; let mut end: u32 = 0;
        unsafe { SendMessageW(state.edit, EM_GETSEL, &mut start as *mut _ as usize, &mut end as *mut _ as isize); }
        let value = serde_json::json!({"purpose":"clay-native-test-host","pid":std::process::id(),
            "saved_at":saved_at,"saved_at_unix_ms":saved_at_unix_ms,"saved_sequence":saved_sequence,
            "output_path":output.to_string_lossy(),
            "control":"RICHEDIT50W","initial_text":INITIAL,"initial_caret":8,
            "text":String::from_utf16_lossy(&text[..n.max(0) as usize]),"selection_start":start,"selection_end":end,
            "ses_usectf":state.ctf_style & SES_USECTF != 0,"edit_style":state.ctf_style,
            "process_activation":state.activation,"active_profile":process_activation::active_profile(),
            "compositions":composition::status(&state.manager,state.client_id),
            "tsf_pretranslation":PIPELINE_STATS.with(|s|{let s=s.borrow();serde_json::json!({
                "enabled":true,"message_pump":"ITfMessagePump::GetMessageW","test_key_down":s.test_down,
                "key_down":s.down,"test_key_up":s.test_up,"key_up":s.up,"eaten":s.eaten,"errors":s.errors,
                "profile_before_last_key_test":s.profile_before_last_key_test,
                "input_language_changes":s.input_language_changes})}),
            "tsf_context":tsf_context_status()});
        save_result::atomic_write(output,&serde_json::to_vec_pretty(&value)?,saved_sequence)?;
        state.saved_sequence.set(saved_sequence);
        unsafe{SetWindowTextW(state.status_label,wide(&format!("已保存 #{saved_sequence} · {saved_at}\r\n{}",output.display())).as_ptr());}
        println!("Saved only this test control: {}", output.display());
        Ok(())
    })
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND if wp & 0xffff == SAVE_BUTTON_ID && (wp >> 16) & 0xffff == 0 => {
            let edit = STATE.with(|cell| cell.borrow().as_ref().map(|s| s.edit));
            if let Some(edit) = edit {
                SetFocus(edit);
                PostMessageW(hwnd, WM_SAVE_TEST_RESULT, 0, 0);
            }
            0
        }
        WM_SAVE_TEST_RESULT => {
            if let Err(e) = save() {
                MessageBoxW(
                    hwnd,
                    wide(&e.to_string()).as_ptr(),
                    wide("Cannot save test result").as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
            }
            0
        }
        WM_ACTIVATE_CLAY_AFTER_FOCUS => {
            if let Err(e) = activate_after_edit_focus() {
                eprintln!("Focused Clay activation failed: {e}");
                STATE.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        state.activation =
                            serde_json::json!({"requested":true,"error":e.to_string()});
                    }
                });
            }
            0
        }
        WM_COMMAND if wp & 0xffff == ACTIVATE_BUTTON_ID && (wp >> 16) & 0xffff == 0 => {
            // The button is an explicit user action, not a per-key auto-reactivation.
            PostMessageW(hwnd, WM_ACTIVATE_CLAY_AFTER_FOCUS, 0, 0);
            0
        }
        WM_INPUTLANGCHANGE => {
            let before = profile_guids();
            let result = DefWindowProcW(hwnd, msg, wp, lp);
            let event = serde_json::json!({"message":"WM_INPUTLANGCHANGE","charset":wp,
                "hkl":format!("0x{:X}",lp as usize),"profile_before":before,"profile_after":profile_guids()});
            println!("Test-host input language change: {event}");
            PIPELINE_STATS.with(|s| {
                let mut s = s.borrow_mut();
                if s.input_language_changes.len() >= 64 {
                    s.input_language_changes.remove(0);
                }
                s.input_language_changes.push(event);
            });
            result
        }
        WM_SIZE => {
            STATE.with(|cell| {
                if let Some(s) = cell.borrow().as_ref() {
                    let mut rect: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut rect);
                    MoveWindow(
                        s.edit,
                        20,
                        180,
                        (rect.right - 40).max(100),
                        (rect.bottom - 200).max(80),
                        1,
                    );
                }
            });
            0
        }
        WM_SETFOCUS => {
            STATE.with(|cell| {
                if let Some(s) = cell.borrow().as_ref() {
                    SetFocus(s.edit);
                }
            });
            0
        }
        WM_CLOSE => {
            if let Err(e) = save() {
                MessageBoxW(
                    hwnd,
                    wide(&e.to_string()).as_ptr(),
                    wide("Cannot save test result").as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
                return 0;
            }
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut output = None;
    let mut activate_clay = false;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--output" && output.is_none() && i + 1 < args.len() {
            output = Some(output_path(Path::new(&args[i + 1]))?);
            i += 2;
        } else if args[i] == "--activate-clay" && !activate_clay {
            activate_clay = true;
            i += 1;
        } else {
            return Err("Usage: clay-native-test-host [--output <absolute-workspace.json>] [--activate-clay]".into());
        }
    }
    unsafe {
        let hr = OleInitialize(std::ptr::null());
        if hr < 0 {
            return Err(format!("OleInitialize failed: 0x{:08X}", hr as u32).into());
        }
        struct Ole;
        impl Drop for Ole {
            fn drop(&mut self) {
                unsafe {
                    OleUninitialize();
                }
            }
        }
        let _ole = Ole;
        let tsf = TsfPipeline::new()?;
        let activation =
            serde_json::json!({"requested":activate_clay,"scheduled_after_focus":activate_clay});
        let rich = LoadLibraryExW(
            wide("msftedit.dll").as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if rich.is_null() {
            return Err(format!(
                "Load system msftedit.dll: {}",
                std::io::Error::last_os_error()
            )
            .into());
        }
        // Keep the RichEdit module mapped through all window destruction.
        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide("ClayDedicatedTsfTestHost");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        wc.hbrBackground = (COLOR_WINDOW + 1) as _;
        if RegisterClassW(&wc) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("陶陶输入法 · TEST HOST").as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            900,
            440,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let label = CreateWindowExW(0,wide("STATIC").as_ptr(),wide("专用 TSF 测试宿主 · 不是输入法面板\r\n请手动选择陶陶后输入；Ctrl+S 保存本控件测试文本。").as_ptr(),
            WS_CHILD|WS_VISIBLE,20,15,840,55,hwnd,std::ptr::null_mut(),instance,std::ptr::null());
        let button = CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide("仅本窗口启用陶陶").as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
            20,
            73,
            260,
            32,
            hwnd,
            ACTIVATE_BUTTON_ID as _,
            instance,
            std::ptr::null(),
        );
        let save_button = CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide("保存验收结果").as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
            300,
            73,
            200,
            32,
            hwnd,
            SAVE_BUTTON_ID as _,
            instance,
            std::ptr::null(),
        );
        let initial_status = format!(
            "尚未保存 · 输出：{}",
            output
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "未指定 --output".into())
        );
        let status_label = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide(&initial_status).as_ptr(),
            WS_CHILD | WS_VISIBLE,
            20,
            118,
            840,
            55,
            hwnd,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        let edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            wide("RICHEDIT50W").as_ptr(),
            std::ptr::null(),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | WS_VSCROLL
                | ES_MULTILINE as u32
                | ES_AUTOVSCROLL as u32,
            20,
            180,
            840,
            300,
            hwnd,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if edit.is_null() {
            DestroyWindow(hwnd);
            return Err("Cannot create RICHEDIT50W".into());
        }
        let mask = SES_USECTF | SES_NOIME | SES_CTFNOLOCK;
        SendMessageW(edit, EM_SETEDITSTYLE, SES_USECTF, mask as isize);
        let ctf_style = SendMessageW(edit, EM_GETEDITSTYLE, 0, 0) as usize;
        if ctf_style & SES_USECTF == 0 || ctf_style & (SES_NOIME | SES_CTFNOLOCK) != 0 {
            DestroyWindow(hwnd);
            return Err(format!("RichEdit refused TSF style: 0x{ctf_style:X}").into());
        }
        let font = GetStockObject(DEFAULT_GUI_FONT);
        SendMessageW(label, WM_SETFONT, font as usize, 1);
        SendMessageW(button, WM_SETFONT, font as usize, 1);
        SendMessageW(save_button, WM_SETFONT, font as usize, 1);
        SendMessageW(status_label, WM_SETFONT, font as usize, 1);
        SendMessageW(edit, WM_SETFONT, font as usize, 1);
        SetWindowTextW(edit, wide(INITIAL).as_ptr());
        SendMessageW(edit, EM_SETSEL, 8, 8);
        STATE.with(|cell| {
            *cell.borrow_mut() = Some(State {
                edit,
                output,
                ctf_style,
                manager: tsf.manager.clone(),
                client_id: tsf.client_id,
                activation,
                status_label,
                saved_sequence: Cell::new(0),
            })
        });
        ShowWindow(hwnd, SW_SHOW);
        SetFocus(edit);
        if activate_clay {
            PostMessageW(hwnd, WM_ACTIVATE_CLAY_AFTER_FOCUS, 0, 0);
        }
        println!("Dedicated test host running, PID={}, SES_USECTF and TSF message pump enabled, application client ID={}. No input is injected.",std::process::id(),tsf.client_id);
        let mut msg: MSG = std::mem::zeroed();
        loop {
            if !tsf.get_message(&mut msg)? {
                break;
            }
            // Give the system-selected text service first refusal. Eaten messages
            // must never reach TranslateMessage (and must not become WM_CHAR).
            if tsf.preprocess(&msg) {
                continue;
            }
            if msg.message == WM_KEYDOWN
                && msg.wParam == b'S' as usize
                && GetKeyState(VK_CONTROL as i32) < 0
            {
                if let Err(e) = save() {
                    MessageBoxW(
                        hwnd,
                        wide(&e.to_string()).as_ptr(),
                        wide("Cannot save test result").as_ptr(),
                        MB_OK | MB_ICONERROR,
                    );
                }
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        STATE.with(|cell| cell.borrow_mut().take());
        // Process exit releases msftedit after all controls and OLE teardown.
        Ok(())
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Clay test host: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn initial_caret_is_between_preserved_sentinels() {
        assert_eq!(&INITIAL[..8], "Before: ");
        assert_eq!(&INITIAL[8..], " | After");
    }
    #[test]
    fn refuses_relative_or_nonjson_output() {
        assert!(output_path(Path::new("test.json")).is_err());
        assert!(output_path(Path::new(r"C:\test.txt")).is_err());
    }
}
