//! Shared by the TIP, its preview, and the desktop mascot. Read the desktop
//! choice on the existing theme check, without writing to settings.json.
use super::{
    settings,
    skin::{Look, Theme, LOOKS},
    wide,
};
use windows_sys::Win32::System::Registry::*;

pub const STATE_KEY: &str = "Software\\ClayIME\\DesktopMascot";
pub const THEME_VALUE: &str = "Theme";
pub const LOOK_VALUE: &str = "MascotLook";
pub const CANDIDATE_CLASS: &str = "TaotaoNativeCandidateV3";
/// A menu change carries no settings or text. Each window re-reads its preferences.
pub const WM_CLAY_APPEARANCE: u32 = 0x8000 + 0x32;

fn resolve_look(id: Option<u32>, setting: Option<&str>) -> Look {
    LOOKS
        .iter()
        .find(|(look, _, _)| Some(*look as u32) == id)
        .or_else(|| LOOKS.iter().find(|(_, name, _)| Some(*name) == setting))
        .map_or(Look::Classic, |entry| entry.0)
}

pub fn current_look() -> Look {
    resolve_look(
        read_value(LOOK_VALUE),
        settings().and_then(|s| s["mascot_look"].as_str()),
    )
}
// Persisted ids. Zero returns control to the process's settings.json.
pub const CHOICES: [(u32, &str, Option<&str>); 5] = [
    (0, "使用配置文件（默认）", None),
    (4, "跟随形象（明暗随系统）", Some("auto")),
    (1, "素纸", Some("paper")),
    (2, "墨夜", Some("ink")),
    (3, "素纸 / 墨夜（跟随系统）", Some("clay")),
];

fn dword(key: &str, name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    (unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut value as *mut u32 as *mut _,
            &mut size,
        )
    } == 0)
        .then_some(value)
}

pub fn read_value(name: &str) -> Option<u32> {
    dword(STATE_KEY, name)
}

pub fn choice(id: Option<u32>) -> (u32, &'static str, Option<&'static str>) {
    CHOICES
        .into_iter()
        .find(|c| Some(c.0) == id)
        .unwrap_or(CHOICES[0])
}

fn resolve(name: Option<&str>, dark: impl FnOnce() -> bool) -> Theme {
    match name {
        Some("light") => Theme::Light,
        Some("dark") => Theme::Dark,
        Some("paper") => Theme::Paper,
        Some("ink") => Theme::Ink,
        Some("clay") => {
            if dark() {
                Theme::Ink
            } else {
                Theme::Paper
            }
        }
        _ => Theme::Character { dark: dark() },
    }
}

pub fn current() -> Theme {
    let (_, _, preset) = choice(read_value(THEME_VALUE));
    let name = preset.or_else(|| settings()?.get("theme")?.as_str());
    resolve(name, || {
        dword(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
            "AppsUseLightTheme",
        ) == Some(0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_ids_are_stable_and_contiguous_for_the_menu_and_caches() {
        let keys = [
            "classic", "cat", "star", "peach", "dj", "cake", "panda", "gpt", "grok", "gemini",
            "deepseek", "qwen", "claude", "mint", "nova", "lyra", "tide", "kite", "maple", "minto",
            "matsuri", "helios", "flurry", "rosin", "lumen", "noir", "celadon", "amber", "aria",
        ];
        assert_eq!(LOOKS.map(|(_, key, _)| key), keys);
        for (index, (look, _, _)) in LOOKS.iter().enumerate() {
            assert_eq!(*look as usize, index + 1);
            assert_eq!(look.portrait(), matches!(index + 1, 14..=19 | 21..=29));
        }
    }
    #[test]
    fn menu_look_can_be_reset_independently_from_theme() {
        for (look, key, _) in LOOKS {
            assert_eq!(resolve_look(Some(look as u32), Some("panda")), look);
            assert_eq!(resolve_look(Some(0), Some(key)), look);
            assert_eq!(resolve_look(None, Some(key)), look);
        }
        assert_eq!(resolve_look(Some(99), Some("cat")), Look::Cat);
        assert_eq!(resolve_look(None, Some("unknown")), Look::Classic);
    }
    #[test]
    fn missing_reset_and_unknown_choices_leave_settings_in_control() {
        for id in [None, Some(0), Some(99)] {
            assert_eq!(choice(id), CHOICES[0]);
            assert_eq!(choice(id).2, None);
        }
        for (id, value) in [(1, "paper"), (2, "ink"), (3, "clay"), (4, "auto")] {
            assert_eq!(choice(Some(id)).2, Some(value));
        }
    }
    #[test]
    fn fixed_themes_skip_windows_and_auto_follows_the_look() {
        for (name, expected) in [
            ("paper", Theme::Paper),
            ("ink", Theme::Ink),
            ("light", Theme::Light),
            ("dark", Theme::Dark),
        ] {
            assert_eq!(resolve(Some(name), || panic!()), expected);
        }
        for name in [None, Some("auto"), Some("unknown")] {
            for dark in [false, true] {
                let theme = resolve(name, || dark);
                let classic = if dark { Theme::Dark } else { Theme::Light };
                let auto = theme.palette(Look::Classic);
                let fixed = classic.palette(Look::Classic);
                assert_eq!(auto.paper, fixed.paper);
                assert_eq!(auto.ink, fixed.ink);
                assert_eq!(auto.accent, fixed.accent);
                assert_ne!(auto.ink_faint, fixed.ink_faint);
                assert_ne!(theme.palette(Look::Tide), theme.palette(Look::Rosin));
            }
        }
        assert_eq!(resolve(Some("clay"), || false), Theme::Paper);
        assert_eq!(resolve(Some("clay"), || true), Theme::Ink);
    }
}
