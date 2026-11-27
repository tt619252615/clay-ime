//! A transparent, non-activating candidate strip, and the desktop mascot that
//! stays on screen while Clay is the input method of the focused app. Layout
//! and painting live in skin.rs / pet.rs; this file owns the Win32 windows,
//! their placement, and the GDI text rasterizer.
#[path = "pet.rs"]
mod pet;
#[path = "skin.rs"]
mod skin;
use pet::{Activity, Pet, PetHit};
use skin::{Canvas, Hit, Mood, Preferences, Skin, TextRaster};
pub use skin::{InputMode, SelectionView};
use std::{sync::OnceLock, time::Instant};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::*,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

/// Posted to the owner (the TIP's message window) when the user clicks the
/// card. WPARAM is a `UiAction` code, LPARAM the candidate index.
pub const WM_CLAY_UI: u32 = WM_APP + 0x31;
/// winuser.h; windows-sys files it under UI::Controls, which is not enabled here.
const WM_MOUSELEAVE: u32 = 0x02A3;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    Candidate(usize),
    PrevPage,
    NextPage,
    /// Click on the selection-translation result: replace the selection.
    Accept,
    /// Click on the desktop mascot's 中/英 badge.
    ToggleMode,
}
impl UiAction {
    fn encode(self) -> (WPARAM, LPARAM) {
        match self {
            Self::Candidate(index) => (1, index as LPARAM),
            Self::PrevPage => (2, 0),
            Self::NextPage => (3, 0),
            Self::Accept => (4, 0),
            Self::ToggleMode => (5, 0),
        }
    }
    pub fn decode(wparam: usize, lparam: isize) -> Option<Self> {
        match wparam {
            1 if (0..9).contains(&lparam) => Some(Self::Candidate(lparam as usize)),
            2 => Some(Self::PrevPage),
            3 => Some(Self::NextPage),
            4 => Some(Self::Accept),
            5 => Some(Self::ToggleMode),
            _ => None,
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
/// %LOCALAPPDATA%\\ClayIME\\settings.json, read once per process.
pub fn settings() -> Option<&'static serde_json::Value> {
    static SETTINGS: OnceLock<Option<serde_json::Value>> = OnceLock::new();
    SETTINGS
        .get_or_init(|| {
            std::env::var_os("LOCALAPPDATA")
                .map(std::path::PathBuf::from)
                .map(|p| p.join("ClayIME/settings.json"))
                .and_then(|p| std::fs::read(p).ok())
                .filter(|b| b.len() < 65536)
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        })
        .as_ref()
}
/// `"theme": "light" | "dark" | "auto"` (default: follow Windows app mode).
fn dark_theme() -> bool {
    match settings().and_then(|s| s["theme"].as_str()) {
        Some("light") => false,
        Some("dark") => true,
        _ => unsafe {
            use windows_sys::Win32::System::Registry::*;
            let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
            let name = wide("AppsUseLightTheme");
            let mut value: u32 = 1;
            let mut size = std::mem::size_of::<u32>() as u32;
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                &mut value as *mut u32 as *mut _,
                &mut size,
            ) == 0
                && value == 0
        },
    }
}
fn preferences() -> Preferences {
    static PREFS: OnceLock<Preferences> = OnceLock::new();
    *PREFS.get_or_init(|| {
        let mut system: i32 = 1;
        unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                &mut system as *mut _ as *mut _,
                0,
            );
        }
        let settings = settings();
        Preferences {
            animations: system != 0
                && settings
                    .and_then(|s| s["animations"].as_bool())
                    .unwrap_or(true),
            mascot: settings.and_then(|s| s["mascot"].as_bool()).unwrap_or(true),
            hints: settings.and_then(|s| s["hints"].as_bool()).unwrap_or(true),
        }
    })
}
fn warm_assets() {
    // The decoder thread runs DLL code after its caller returns: pin the module.
    let mut module = std::ptr::null_mut();
    if unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            warm_assets as *const () as *const u16,
            &mut module,
        )
    } == 0
    {
        skin::WARM_STATE.store(3, std::sync::atomic::Ordering::Release);
        return;
    }
    skin::warm_sprites_in_background();
}

struct Content {
    skin: Skin,
    /// Composition text extent in screen pixels: (left, top, bottom).
    anchor: Option<(i32, i32, i32)>,
    position: POINT,
    size: SIZE,
    visible: bool,
    /// TIP message window that receives `WM_CLAY_UI`.
    owner: HWND,
    /// Hit under the left button when it went down; a click needs both ends.
    pressed: Option<Hit>,
    tracking_leave: bool,
    theme_checked: Option<Instant>,
}
pub struct CandidateUi {
    hwnd: HWND,
    content: Box<Content>,
    pet: DesktopPet,
}
impl CandidateUi {
    pub fn new() -> Self {
        let prefs = preferences();
        if prefs.mascot || desktop_pet_enabled() {
            warm_assets();
        }
        let mut skin = Skin::new(prefs);
        skin.direct_commit = settings()
            .and_then(|s| s["commit_on_select"].as_bool())
            .unwrap_or(false);
        Self {
            hwnd: std::ptr::null_mut(),
            content: Box::new(Content {
                skin,
                anchor: None,
                position: POINT { x: 0, y: 0 },
                size: SIZE { cx: 0, cy: 0 },
                visible: false,
                owner: std::ptr::null_mut(),
                pressed: None,
                tracking_leave: false,
                theme_checked: None,
            }),
            pet: DesktopPet::new(),
        }
    }
    pub fn set_input_mode(&mut self, mode: InputMode) {
        self.content.skin.input_mode = mode;
        self.pet.update(|pet| pet.set_mode(mode));
    }
    /// Window that receives click actions (`WM_CLAY_UI`).
    pub fn set_owner(&mut self, owner: HWND) {
        self.content.owner = owner;
        self.pet.data.owner = owner;
    }
    /// Clay was activated on this thread: the desktop mascot follows the
    /// foreground window from now on.
    pub fn pet_activate(&mut self) {
        self.pet.activate();
    }
    pub fn pet_deactivate(&mut self) {
        self.pet.deactivate();
    }
    /// Without a composition there is no fresh text extent: prefer the system
    /// caret of the focused window over a stale anchor from an earlier edit.
    pub fn anchor_to_caret(&mut self) {
        unsafe {
            let mut info: GUITHREADINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if GetGUIThreadInfo(0, &mut info) != 0 && !info.hwndCaret.is_null() {
                let mut top_left = POINT {
                    x: info.rcCaret.left,
                    y: info.rcCaret.top,
                };
                let mut bottom = POINT {
                    x: info.rcCaret.left,
                    y: info.rcCaret.bottom,
                };
                if ClientToScreen(info.hwndCaret, &mut top_left) != 0
                    && ClientToScreen(info.hwndCaret, &mut bottom) != 0
                {
                    self.content.anchor = Some((top_left.x, top_left.y, bottom.y));
                }
            }
        }
    }
    pub fn flash_input_mode_hint(&mut self, mode: InputMode) {
        self.pet.update(|pet| pet.set_mode(mode));
        self.anchor_to_caret();
        let skin = &mut self.content.skin;
        skin.selection = None;
        skin.error_hint = false;
        skin.input_mode = mode;
        skin.mode_hint = true;
        skin.mood = Mood::Peek;
        skin.since = Instant::now();
        skin.text = match mode {
            InputMode::Chinese => "中文输入",
            InputMode::English => "英文输入",
            InputMode::Translate => "翻译草稿 · 中→英",
        }
        .into();
        skin.candidates.clear();
        self.reveal();
    }
    /// Short structural error hint, never an input field or document-text popup.
    pub fn flash_error(&mut self, title: &str, action: &str) {
        self.pet.update(|pet| pet.set_activity(Activity::Failed));
        self.anchor_to_caret();
        let skin = &mut self.content.skin;
        skin.selection = None;
        skin.mode_hint = true;
        skin.error_hint = true;
        skin.mood = Mood::Peek;
        skin.since = Instant::now();
        skin.text = title.into();
        skin.status = action.into();
        skin.candidates.clear();
        self.reveal();
    }
    pub fn set_highlighted(&mut self, index: usize) {
        self.content.skin.highlighted = index;
    }
    pub fn set_paging(&mut self, has_prev: bool, has_next: bool) {
        self.content.skin.has_prev_page = has_prev;
        self.content.skin.has_next_page = has_next;
    }
    /// Letters that plain Enter would output, shown as a hint.
    pub fn set_raw_preview(&mut self, raw: &str) {
        self.content.skin.raw_preview = raw.into();
    }
    pub fn set_anchor(&mut self, x: i32, top: i32, bottom: i32) {
        self.content.anchor = Some((x, top, bottom.max(top)));
    }
    pub fn show(&mut self, text: &str, candidates: &[String], status: &str) {
        let skin = &mut self.content.skin;
        skin.selection = None;
        skin.error_hint = false;
        skin.mode_hint = false;
        let mood = if skin.input_mode == InputMode::Translate
            && status.contains("正在")
            && status.contains("翻译")
        {
            Mood::Thinking
        } else {
            Mood::Peek
        };
        if mood != skin.mood {
            skin.mood = mood;
            skin.since = Instant::now();
        }
        let typed = skin.text != text;
        // Translation errors end in "重试" (retry); a stop by Esc is not one.
        let failed = !status.starts_with("已停止")
            && ["重试", "失败", "未返回", "中断"]
                .iter()
                .any(|word| status.contains(word));
        self.pet.update(|pet| {
            pet.set_activity(if mood == Mood::Thinking {
                Activity::Translating
            } else if failed {
                Activity::Failed
            } else {
                Activity::Typing
            });
            if typed {
                pet.poke();
            }
        });
        let skin = &mut self.content.skin;
        if skin.candidates != candidates {
            // A new list starts on its highlighted entry instead of sliding to it.
            skin.highlight_position = skin.highlighted as f32;
        }
        skin.text = text.into();
        skin.candidates = candidates.to_vec();
        skin.status = status.into();
        self.reveal();
    }
    /// "Translate selection" card below the selected text: pending (counter),
    /// result (Enter/click replaces) or error.
    pub fn show_selection(&mut self, view: SelectionView) {
        let skin = &mut self.content.skin;
        skin.error_hint = false;
        skin.mode_hint = false;
        let mood = if view.pending() {
            Mood::Thinking
        } else {
            Mood::Peek
        };
        if mood != skin.mood || skin.selection.is_none() {
            skin.mood = mood;
            skin.since = Instant::now();
        }
        let activity = if view.pending() {
            Activity::Translating
        } else if view.error.is_some() {
            Activity::Failed
        } else {
            Activity::Done
        };
        self.pet.update(|pet| pet.set_activity(activity));
        let skin = &mut self.content.skin;
        skin.candidates.clear();
        skin.status.clear();
        skin.selection = Some(view);
        self.reveal();
    }
    /// Short non-activating completion badge; contains no input text.
    pub fn flash_success(&mut self, title: &str) {
        self.pet.update(|pet| pet.set_activity(Activity::Done));
        let skin = &mut self.content.skin;
        skin.selection = None;
        skin.error_hint = false;
        skin.mode_hint = false;
        skin.mood = Mood::Success;
        skin.since = Instant::now();
        skin.text = title.into();
        skin.candidates.clear();
        skin.status.clear();
        self.reveal();
    }
    fn reveal(&mut self) {
        // Follow a Windows light/dark switch without polling: re-read the
        // (cheap) registry value at most every two seconds while in use.
        if self
            .content
            .theme_checked
            .is_none_or(|at| at.elapsed().as_secs() >= 2)
        {
            self.content.theme_checked = Some(Instant::now());
            self.content.skin.dark = dark_theme();
        }
        unsafe {
            if self.hwnd.is_null() {
                static CLASS: OnceLock<u16> = OnceLock::new();
                let class = wide("TaotaoNativeCandidateV3");
                let mut module = std::ptr::null_mut();
                GetModuleHandleExW(
                    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                    window_proc as *const () as *const u16,
                    &mut module,
                );
                CLASS.get_or_init(|| {
                    let mut wc: WNDCLASSW = std::mem::zeroed();
                    wc.lpfnWndProc = Some(window_proc);
                    wc.hInstance = module;
                    wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
                    wc.lpszClassName = class.as_ptr();
                    RegisterClassW(&wc)
                });
                self.hwnd = CreateWindowExW(
                    // Not WS_EX_TRANSPARENT: candidates are clickable. Fully
                    // transparent pixels (mascot surroundings) still pass clicks
                    // through, and WS_EX_NOACTIVATE keeps focus in the document.
                    WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    class.as_ptr(),
                    wide("陶陶输入法 · 候选条").as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    module,
                    &mut *self.content as *mut Content as *const _,
                );
            }
            if self.hwnd.is_null() {
                return;
            }
            self.content.visible = true;
            layout(self.hwnd, &mut self.content);
            render(self.hwnd, &mut self.content);
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            if self.content.skin.needs_frames() {
                SetTimer(self.hwnd, 1, 33, Some(frame_timer));
            } else {
                KillTimer(self.hwnd, 1);
            }
        }
    }
    pub fn hide(&mut self) {
        // The draft was committed or cancelled: back to idle with a little nod.
        self.pet.update(|pet| {
            if matches!(pet.activity(), Activity::Typing | Activity::Translating) {
                pet.set_activity(Activity::Idle);
                pet.poke();
            }
        });
        self.content.visible = false;
        self.content.pressed = None;
        self.content.skin.hovered = None;
        self.content.skin.selection = None;
        if !self.hwnd.is_null() {
            unsafe {
                KillTimer(self.hwnd, 1);
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}
impl Drop for CandidateUi {
    fn drop(&mut self) {
        self.hide();
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}
// ------------------------------------------------------------ desktop mascot
/// `"desktop_mascot": false` in settings.json turns the desktop mascot off.
fn desktop_pet_enabled() -> bool {
    settings()
        .and_then(|s| s["desktop_mascot"].as_bool())
        .unwrap_or(true)
}
/// Where the mascot was left (bottom-right corner, screen pixels) and whether
/// it was collapsed. Shared by every app: each one shows its own copy there.
const PET_KEY: &str = "Software\\ClayIME\\DesktopMascot";
fn read_pet_value(name: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::*;
    let (key, name) = (wide(PET_KEY), wide(name));
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    (unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut value as *mut u32 as *mut _,
            &mut size,
        )
    } == 0)
        .then_some(value)
}
fn write_pet_value(name: &str, value: u32) {
    use windows_sys::Win32::System::Registry::*;
    let (key, name) = (wide(PET_KEY), wide(name));
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_DWORD,
            &value as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}
struct PetPress {
    hit: PetHit,
    cursor: POINT,
    /// Window bottom-right when the button went down.
    origin: POINT,
    dragging: bool,
}
struct PetData {
    pet: Pet,
    hwnd: HWND,
    enabled: bool,
    /// Clay is active on this thread.
    active: bool,
    visible: bool,
    /// Bottom-right corner in screen pixels; the window grows up and left.
    corner: POINT,
    size: SIZE,
    owner: HWND,
    hook: usize,
    pressed: Option<PetPress>,
    tracking_leave: bool,
    theme_checked: Option<Instant>,
    painted: Option<u64>,
}
/// Each thread running Clay owns one mascot; only the thread of the
/// foreground window shows it.
pub struct DesktopPet {
    data: Box<PetData>,
}
thread_local! {
    static PETS: std::cell::RefCell<Vec<(usize, *mut PetData)>> = const { std::cell::RefCell::new(Vec::new()) };
}
impl DesktopPet {
    fn new() -> Self {
        let mut pet = Pet::new(preferences().animations);
        pet.collapsed = read_pet_value("Collapsed").is_some_and(|v| v != 0);
        Self {
            data: Box::new(PetData {
                pet,
                hwnd: std::ptr::null_mut(),
                enabled: desktop_pet_enabled(),
                active: false,
                visible: false,
                corner: POINT { x: 0, y: 0 },
                size: SIZE { cx: 0, cy: 0 },
                owner: std::ptr::null_mut(),
                hook: 0,
                pressed: None,
                tracking_leave: false,
                theme_checked: None,
                painted: None,
            }),
        }
    }
    /// Change the mascot's state and repaint it if that shows.
    fn update(&mut self, change: impl FnOnce(&mut Pet)) {
        change(&mut self.data.pet);
        if self.data.visible {
            unsafe { pet_paint(&mut self.data, false) };
        }
    }
    fn activate(&mut self) {
        let data = &mut *self.data;
        if !data.enabled || data.active {
            return;
        }
        data.active = true;
        unsafe {
            use windows_sys::Win32::UI::Accessibility::SetWinEventHook;
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                std::ptr::null_mut(),
                Some(pet_foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            data.hook = hook as usize;
            if !hook.is_null() {
                let pointer = &mut *data as *mut PetData;
                PETS.with(|pets| pets.borrow_mut().push((hook as usize, pointer)));
            }
            pet_follow_foreground(data);
        }
    }
    fn deactivate(&mut self) {
        let data = &mut *self.data;
        data.active = false;
        if data.hook != 0 {
            let hook = std::mem::take(&mut data.hook);
            PETS.with(|pets| pets.borrow_mut().retain(|(h, _)| *h != hook));
            unsafe {
                windows_sys::Win32::UI::Accessibility::UnhookWinEvent(hook as _);
            }
        }
        unsafe { pet_hide(data) };
    }
}
impl Drop for DesktopPet {
    fn drop(&mut self) {
        self.deactivate();
        if !self.data.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.data.hwnd);
            }
        }
    }
}
/// The foreground window belongs to this thread, so this Clay is the input
/// method the user is typing with.
unsafe fn pet_foreground_is_ours() -> bool {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    let foreground = GetForegroundWindow();
    !foreground.is_null()
        && GetWindowThreadProcessId(foreground, std::ptr::null_mut()) == GetCurrentThreadId()
}
/// A full-screen game or video is in front: stay out of the way.
unsafe fn pet_foreground_fullscreen() -> bool {
    let foreground = GetForegroundWindow();
    if foreground.is_null() {
        return false;
    }
    let mut class = [0u16; 16];
    let length = GetClassNameW(foreground, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
    let class = String::from_utf16_lossy(&class[..length]);
    if class == "Progman" || class == "WorkerW" {
        return false; // the desktop itself covers the screen
    }
    let mut rect: RECT = std::mem::zeroed();
    let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetWindowRect(foreground, &mut rect) == 0 || GetMonitorInfoW(monitor, &mut info) == 0 {
        return false;
    }
    let screen = info.rcMonitor;
    rect.left <= screen.left
        && rect.top <= screen.top
        && rect.right >= screen.right
        && rect.bottom >= screen.bottom
}
unsafe extern "system" fn pet_foreground_changed(
    hook: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let data = PETS.with(|pets| {
            pets.try_borrow().ok().and_then(|pets| {
                pets.iter()
                    .find(|(h, _)| *h == hook as usize)
                    .map(|(_, data)| *data)
            })
        });
        if let Some(data) = data {
            pet_follow_foreground(&mut *data);
        }
    }));
}
unsafe fn pet_follow_foreground(data: &mut PetData) {
    let ours = data.active && data.enabled && pet_foreground_is_ours();
    if ours && !pet_foreground_fullscreen() {
        pet_show(data);
        return;
    }
    pet_hide(data);
    if ours && !data.hwnd.is_null() {
        // Hidden only for full screen: look again when it ends (no
        // foreground change announces that).
        SetTimer(data.hwnd, 1, 1000, Some(pet_timer));
    }
}
unsafe fn pet_window(data: &mut PetData) -> HWND {
    if data.hwnd.is_null() {
        static CLASS: OnceLock<u16> = OnceLock::new();
        let class = wide("TaotaoDesktopMascotV1");
        let mut module = std::ptr::null_mut();
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            pet_proc as *const () as *const u16,
            &mut module,
        );
        CLASS.get_or_init(|| {
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(pet_proc);
            wc.hInstance = module;
            wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc)
        });
        data.hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.as_ptr(),
            wide("陶陶输入法 · 桌面陶陶").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            data as *mut PetData as *const _,
        );
    }
    data.hwnd
}
/// Size for the monitor the corner is on, and keep the whole mascot inside
/// that monitor's work area.
unsafe fn pet_place(data: &mut PetData) {
    let saved = match (read_pet_value("Right"), read_pet_value("Bottom")) {
        (Some(x), Some(y)) => Some(POINT {
            x: x as i32,
            y: y as i32,
        }),
        _ => None,
    };
    let probe = saved.unwrap_or(POINT { x: 0, y: 0 });
    let monitor = MonitorFromPoint(
        probe,
        if saved.is_some() {
            MONITOR_DEFAULTTONEAREST
        } else {
            MONITOR_DEFAULTTOPRIMARY
        },
    );
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let work = if GetMonitorInfoW(monitor, &mut info) != 0 {
        info.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        }
    };
    let (mut dx, mut dy) = (96, 96);
    if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) < 0 {
        dx = 96;
    }
    data.pet.scale = (dx as f32 / 96.0).clamp(0.75, 4.0);
    let (width, height) = data.pet.size();
    data.size = SIZE {
        cx: width,
        cy: height,
    };
    let gap = (12.0 * data.pet.scale).round() as i32;
    let corner = saved.unwrap_or(POINT {
        x: work.right - gap,
        y: work.bottom - gap,
    });
    data.corner = POINT {
        x: corner
            .x
            .clamp(work.left + width, work.right.max(work.left + width)),
        y: corner
            .y
            .clamp(work.top + height, work.bottom.max(work.top + height)),
    };
}
unsafe fn pet_show(data: &mut PetData) {
    if data.visible {
        return;
    }
    let hwnd = pet_window(data);
    if hwnd.is_null() {
        return;
    }
    // Another app may have moved or collapsed it since this one last showed it.
    data.pet.collapsed = read_pet_value("Collapsed").is_some_and(|v| v != 0);
    pet_place(data);
    data.visible = true;
    pet_paint(data, true);
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    SetTimer(hwnd, 1, data.pet.tick_ms(), Some(pet_timer));
}
unsafe fn pet_hide(data: &mut PetData) {
    data.visible = false;
    data.pressed = None;
    data.pet.hovered = None;
    if !data.hwnd.is_null() {
        KillTimer(data.hwnd, 1);
        ShowWindow(data.hwnd, SW_HIDE);
    }
}
/// Repaint when the frame would differ (or `force`), at the current corner.
unsafe fn pet_paint(data: &mut PetData, force: bool) {
    if data.hwnd.is_null() {
        return;
    }
    if data
        .theme_checked
        .is_none_or(|at| at.elapsed().as_secs() >= 2)
    {
        data.theme_checked = Some(Instant::now());
        data.pet.dark = dark_theme();
    }
    let key = data.pet.frame_key();
    if !force && data.painted == Some(key) {
        return;
    }
    data.painted = Some(key);
    let (width, height) = data.pet.size();
    data.size = SIZE {
        cx: width,
        cy: height,
    };
    let canvas = data.pet.paint(&mut Gdi);
    let position = POINT {
        x: data.corner.x - width,
        y: data.corner.y - height,
    };
    let (dc, bitmap, old, bits) = dib(canvas.width, canvas.height);
    if !bits.is_null() {
        std::ptr::copy_nonoverlapping(canvas.pixels.as_ptr(), bits, canvas.pixels.len());
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            data.hwnd,
            std::ptr::null_mut(),
            &position,
            &data.size,
            dc,
            &source,
            0,
            &blend,
            ULW_ALPHA,
        );
        SetWindowPos(
            data.hwnd,
            HWND_TOPMOST,
            position.x,
            position.y,
            width,
            height,
            SWP_NOACTIVATE,
        );
    }
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
}
unsafe extern "system" fn pet_timer(hwnd: HWND, _msg: u32, _id: usize, _time: u32) {
    let _ = std::panic::catch_unwind(|| {
        let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PetData;
        if pointer.is_null() {
            return;
        }
        let data = &mut *pointer;
        // A missed foreground event (or a video going full screen) is caught here.
        pet_follow_foreground(data);
        if !data.visible {
            return;
        }
        pet_paint(data, false);
        SetTimer(hwnd, 1, data.pet.tick_ms(), Some(pet_timer));
    });
}
fn pet_cursor_point(lp: LPARAM) -> (i32, i32) {
    (
        (lp & 0xffff) as i16 as i32,
        ((lp >> 16) & 0xffff) as i16 as i32,
    )
}
unsafe extern "system" fn pet_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (*(lp as *const CREATESTRUCTW)).lpCreateParams as isize,
        );
        return 1;
    }
    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PetData;
    if pointer.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let data = &mut *pointer;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        WM_MOUSEACTIVATE => Some(MA_NOACTIVATE as isize),
        WM_NCHITTEST => {
            let (x, y) = pet_cursor_point(lp);
            let mut point = POINT { x, y };
            ScreenToClient(hwnd, &mut point);
            Some(
                if !data.visible || data.pet.hit_test(point.x, point.y) == PetHit::Outside {
                    HTTRANSPARENT as isize
                } else {
                    HTCLIENT as isize
                },
            )
        }
        WM_SETCURSOR => {
            let busy = data.pressed.as_ref().is_some_and(|p| p.dragging);
            let cursor = match data.pet.hovered {
                _ if busy => IDC_SIZEALL,
                Some(PetHit::Badge | PetHit::Sprite | PetHit::Collapse) => IDC_HAND,
                _ => IDC_ARROW,
            };
            SetCursor(LoadCursorW(std::ptr::null_mut(), cursor));
            Some(1)
        }
        WM_MOUSEMOVE => {
            if !data.tracking_leave {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                data.tracking_leave = TrackMouseEvent(&mut track) != 0;
            }
            let mut cursor = POINT { x: 0, y: 0 };
            GetCursorPos(&mut cursor);
            let threshold = (4.0 * data.pet.scale) as i32;
            if let Some(press) = data.pressed.as_mut() {
                let (dx, dy) = (cursor.x - press.cursor.x, cursor.y - press.cursor.y);
                if !press.dragging && (dx.abs() > threshold || dy.abs() > threshold) {
                    press.dragging = true;
                }
                if press.dragging {
                    data.corner = POINT {
                        x: press.origin.x + dx,
                        y: press.origin.y + dy,
                    };
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        data.corner.x - data.size.cx,
                        data.corner.y - data.size.cy,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    return Some(0);
                }
            }
            let (x, y) = pet_cursor_point(lp);
            if data.pet.set_hover(data.pet.hit_test(x, y)) {
                pet_paint(data, false);
            }
            Some(0)
        }
        WM_MOUSELEAVE => {
            data.tracking_leave = false;
            if data.pressed.is_none() && data.pet.set_hover(PetHit::Outside) {
                pet_paint(data, false);
            }
            Some(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = pet_cursor_point(lp);
            let mut cursor = POINT { x: 0, y: 0 };
            GetCursorPos(&mut cursor);
            data.pressed = Some(PetPress {
                hit: data.pet.hit_test(x, y),
                cursor,
                origin: data.corner,
                dragging: false,
            });
            SetCapture(hwnd);
            Some(0)
        }
        WM_LBUTTONUP => {
            let press = data.pressed.take();
            ReleaseCapture();
            let Some(press) = press else {
                return Some(0);
            };
            if press.dragging {
                pet_drop(data);
                return Some(0);
            }
            let (x, y) = pet_cursor_point(lp);
            if data.pet.hit_test(x, y) != press.hit {
                return Some(0);
            }
            match press.hit {
                PetHit::Badge => {
                    if !data.owner.is_null() {
                        let (w, l) = UiAction::ToggleMode.encode();
                        PostMessageW(data.owner, WM_CLAY_UI, w, l);
                    }
                    data.pet.poke();
                }
                PetHit::Sprite if data.pet.collapsed => pet_collapse(data, false),
                PetHit::Sprite => data.pet.greet(),
                PetHit::Collapse => pet_collapse(data, true),
                _ => (),
            }
            pet_paint(data, true);
            SetTimer(hwnd, 1, data.pet.tick_ms(), Some(pet_timer));
            Some(0)
        }
        WM_CAPTURECHANGED => {
            // Capture lost mid-drag (Alt+Tab, another app grabbed the mouse).
            if data.pressed.take().is_some_and(|p| p.dragging) {
                pet_drop(data);
            }
            Some(0)
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            if data.visible {
                pet_place(data);
                pet_paint(data, true);
            }
            Some(0)
        }
        WM_ERASEBKGND => Some(1),
        WM_PAINT => {
            let mut ps = std::mem::zeroed();
            BeginPaint(hwnd, &mut ps);
            EndPaint(hwnd, &ps);
            Some(0)
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            data.hwnd = std::ptr::null_mut();
            data.visible = false;
            Some(0)
        }
        _ => None,
    }));
    match result {
        Ok(Some(value)) => value,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
/// Dragged and released: keep it on screen and remember the spot for every app.
unsafe fn pet_drop(data: &mut PetData) {
    write_pet_value("Right", data.corner.x as u32);
    write_pet_value("Bottom", data.corner.y as u32);
    pet_place(data);
    pet_paint(data, true);
}
unsafe fn pet_collapse(data: &mut PetData, collapsed: bool) {
    data.pet.collapsed = collapsed;
    data.pet.hovered = None;
    write_pet_value("Collapsed", collapsed as u32);
    pet_place(data);
}
unsafe fn layout(hwnd: HWND, data: &mut Content) {
    let (ax, atop, abottom) = data.anchor.unwrap_or_else(|| {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        (p.x, p.y, p.y + 20)
    });
    let monitor = MonitorFromPoint(POINT { x: ax, y: abottom }, MONITOR_DEFAULTTONEAREST);
    let mut monitor_info: MONITORINFO = std::mem::zeroed();
    monitor_info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let work = if GetMonitorInfoW(monitor, &mut monitor_info) != 0 {
        monitor_info.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        }
    };
    let (mut dx, mut dy) = (96, 96);
    if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) < 0 {
        dx = GetDpiForWindow(hwnd).max(96);
    }
    data.skin.scale = (dx as f32 / 96.0).clamp(0.75, 4.0);
    let (width, height) = data.skin.layout(&mut Gdi, (work.right - work.left).max(1));
    data.size = SIZE {
        cx: width.min((work.right - work.left).max(1)),
        cy: height.min((work.bottom - work.top).max(1)),
    };
    let gap = (4.0 * data.skin.scale).round() as i32;
    // Align the preedit text with the composition and keep the card BELOW the
    // text line; only the small mascot peeks upward. Near the bottom of the
    // work area, flip the whole strip above the line instead.
    let mut x = ax - data.skin.content_left() + gap;
    let mut y = abottom + gap - data.skin.card_top();
    if y + data.size.cy > work.bottom {
        y = atop - gap - data.skin.card_bottom();
    }
    x = x.clamp(work.left, (work.right - data.size.cx).max(work.left));
    y = y.clamp(work.top, (work.bottom - data.size.cy).max(work.top));
    data.position = POINT { x, y };
}
unsafe extern "system" fn frame_timer(hwnd: HWND, _msg: u32, _id: usize, _time: u32) {
    let _ = std::panic::catch_unwind(|| {
        let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Content;
        if pointer.is_null() {
            return;
        }
        let data = &mut *pointer;
        if !data.visible {
            return;
        }
        if data.skin.expired() {
            data.visible = false;
            KillTimer(hwnd, 1);
            ShowWindow(hwnd, SW_HIDE);
            return;
        }
        render(hwnd, data);
        if !data.skin.needs_frames() {
            KillTimer(hwnd, 1);
        }
    });
}
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (*(lp as *const CREATESTRUCTW)).lpCreateParams as isize,
            );
            1
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_NCHITTEST => {
            // Transient badges and the shadow margin never block the document.
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Content;
            if ptr.is_null() || !(*ptr).visible || (*ptr).skin.compact() {
                return HTTRANSPARENT as isize;
            }
            let mut point = POINT {
                x: (lp & 0xffff) as i16 as i32,
                y: ((lp >> 16) & 0xffff) as i16 as i32,
            };
            ScreenToClient(hwnd, &mut point);
            if (*ptr).skin.hit_test(point.x, point.y) == Hit::Outside {
                HTTRANSPARENT as isize
            } else {
                HTCLIENT as isize
            }
        }
        WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Content;
            if !ptr.is_null() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    mouse(hwnd, &mut *ptr, msg, wp, lp)
                }));
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = std::mem::zeroed();
            BeginPaint(hwnd, &mut ps);
            EndPaint(hwnd, &ps);
            0
        }
        WM_DPICHANGED => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Content;
            if !ptr.is_null() {
                layout(hwnd, &mut *ptr);
                render(hwnd, &mut *ptr);
            }
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
/// Hover, click and wheel on the card. Never takes focus: actions are posted to
/// the TIP, which applies them through a normal TSF edit session.
unsafe fn mouse(hwnd: HWND, data: &mut Content, msg: u32, wp: WPARAM, lp: LPARAM) {
    if !data.visible {
        return;
    }
    let point = (
        (lp & 0xffff) as i16 as i32,
        ((lp >> 16) & 0xffff) as i16 as i32,
    );
    let post = |action: UiAction| {
        if !data.owner.is_null() {
            let (w, l) = action.encode();
            PostMessageW(data.owner, WM_CLAY_UI, w, l);
        }
    };
    match msg {
        WM_MOUSEMOVE => {
            if !data.tracking_leave {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                data.tracking_leave = TrackMouseEvent(&mut track) != 0;
            }
            let hit = data.skin.hit_test(point.0, point.1);
            if data.skin.set_hover(hit) {
                render(hwnd, data);
            }
        }
        WM_MOUSELEAVE => {
            data.tracking_leave = false;
            data.pressed = None;
            if data.skin.set_hover(Hit::Outside) {
                render(hwnd, data);
            }
        }
        WM_LBUTTONDOWN => data.pressed = Some(data.skin.hit_test(point.0, point.1)),
        WM_LBUTTONUP => {
            let hit = data.skin.hit_test(point.0, point.1);
            if data.pressed.take() != Some(hit) {
                return;
            }
            match hit {
                Hit::Candidate(index) => post(UiAction::Candidate(index)),
                Hit::PrevPage => post(UiAction::PrevPage),
                Hit::NextPage => post(UiAction::NextPage),
                Hit::Panel
                    if data
                        .skin
                        .selection
                        .as_ref()
                        .is_some_and(|view| view.result.is_some()) =>
                {
                    post(UiAction::Accept)
                }
                _ => (),
            }
        }
        WM_MOUSEWHEEL => {
            if data.skin.candidates.is_empty() {
                return;
            }
            let delta = ((wp >> 16) & 0xffff) as i16;
            if delta > 0 && data.skin.has_prev_page {
                post(UiAction::PrevPage);
            } else if delta < 0 && data.skin.has_next_page {
                post(UiAction::NextPage);
            }
        }
        _ => (),
    }
}
unsafe fn dib(width: i32, height: i32) -> (HDC, HBITMAP, HGDIOBJ, *mut u8) {
    let dc = CreateCompatibleDC(std::ptr::null_mut());
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = width;
    bmi.bmiHeader.biHeight = -height;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let mut bits = std::ptr::null_mut();
    let bitmap = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    let old = SelectObject(dc, bitmap);
    (dc, bitmap, old, bits as *mut u8)
}
/// Grayscale coverage at 2x avoids jagged small glyphs on a layered window.
/// ClearType's RGB fringes cannot be safely composited onto transparency.
const RASTER_SCALE: i32 = 2;
unsafe fn font(height: i32, bold: bool) -> HFONT {
    CreateFontW(
        -height * RASTER_SCALE,
        0,
        0,
        0,
        if bold { 600 } else { 400 },
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        ANTIALIASED_QUALITY as u32,
        DEFAULT_PITCH as u32,
        wide("Microsoft YaHei UI").as_ptr(),
    )
}
unsafe fn measure(value: &str, height: i32, bold: bool) -> i32 {
    if value.is_empty() {
        return 0;
    }
    let dc = CreateCompatibleDC(std::ptr::null_mut());
    let font = font(height, bold);
    let old_font = SelectObject(dc, font);
    let utf16: Vec<u16> = value.encode_utf16().collect();
    let mut size = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(dc, utf16.as_ptr(), utf16.len() as i32, &mut size);
    SelectObject(dc, old_font);
    DeleteObject(font);
    DeleteDC(dc);
    (size.cx + RASTER_SCALE - 1) / RASTER_SCALE
}
#[allow(clippy::too_many_arguments)]
unsafe fn text(
    canvas: &mut Canvas,
    value: &str,
    rect: [i32; 4],
    height: i32,
    color: [u8; 3],
    bold: bool,
    align: u32,
) {
    let [l, t, r, b] = rect;
    let w = (r - l).max(1);
    let h = (b - t).max(1);
    let rw = w * RASTER_SCALE;
    let rh = h * RASTER_SCALE;
    let (dc, bitmap, old, bits) = dib(rw, rh);
    if bits.is_null() {
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        return;
    }
    std::ptr::write_bytes(bits, 0, (rw * rh * 4) as usize);
    let font = font(height, bold);
    let old_font = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, 0x00ffffff);
    let mut bounds = RECT {
        left: 0,
        top: 0,
        right: rw,
        bottom: rh,
    };
    let mut utf16 = wide(value);
    DrawTextW(
        dc,
        utf16.as_mut_ptr(),
        (utf16.len() - 1) as i32,
        &mut bounds,
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | align,
    );
    GdiFlush();
    let mask = std::slice::from_raw_parts(bits, (rw * rh * 4) as usize);
    let samples = (RASTER_SCALE * RASTER_SCALE) as f32 * 255.0;
    for y in 0..h {
        for x in 0..w {
            let mut coverage = 0u32;
            for dy in 0..RASTER_SCALE {
                for dx in 0..RASTER_SCALE {
                    let i = (((y * RASTER_SCALE + dy) * rw + x * RASTER_SCALE + dx) * 4) as usize;
                    coverage += mask[i].max(mask[i + 1]).max(mask[i + 2]) as u32;
                }
            }
            if coverage > 0 {
                canvas.over(l + x, t + y, color, coverage as f32 / samples);
            }
        }
    }
    SelectObject(dc, old_font);
    DeleteObject(font);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
}
struct Gdi;
impl TextRaster for Gdi {
    fn measure(&mut self, value: &str, px: i32, bold: bool) -> i32 {
        unsafe { measure(value, px, bold) }
    }
    fn draw(
        &mut self,
        canvas: &mut Canvas,
        value: &str,
        rect: [i32; 4],
        px: i32,
        color: [u8; 3],
        bold: bool,
        center: bool,
    ) {
        unsafe {
            text(
                canvas,
                value,
                rect,
                px,
                color,
                bold,
                if center { DT_CENTER } else { DT_LEFT },
            )
        }
    }
}
unsafe fn render(hwnd: HWND, data: &mut Content) {
    let canvas = data.skin.paint(&mut Gdi);
    let (dc, bitmap, old, bits) = dib(canvas.width, canvas.height);
    if !bits.is_null() {
        let len = canvas
            .pixels
            .len()
            .min((data.size.cx.max(0) * data.size.cy.max(0) * 4) as usize);
        std::ptr::copy_nonoverlapping(canvas.pixels.as_ptr(), bits, len);
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            hwnd,
            std::ptr::null_mut(),
            &data.position,
            &data.size,
            dc,
            &source,
            0,
            &blend,
            ULW_ALPHA,
        );
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            data.position.x,
            data.position.y,
            data.size.cx,
            data.size.cy,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
}

/// Skin-only raster QA. Uses exactly the live candidate renderer; not a TSF test.
#[allow(dead_code)]
pub fn export_skin_preview(path: &std::path::Path, mode: &str, scale: f32) -> Result<(), String> {
    let mut skin = skin::preview_skin(mode, scale);
    let _ = skin::sprite(skin.mood);
    skin.layout(&mut Gdi, 4096);
    let canvas = skin.paint(&mut Gdi);
    image::save_buffer_with_format(
        path,
        &canvas.to_rgba(),
        canvas.width as u32,
        canvas.height as u32,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .map_err(|e| e.to_string())
}

/// Animation from the live paint() path, composited on warm paper. Native
/// rendering / PNG keep full alpha; the GIF matte avoids binary-alpha edges.
#[allow(dead_code)]
pub fn export_skin_animation(path: &std::path::Path) -> Result<(), String> {
    use image::{
        codecs::gif::{GifEncoder, Repeat},
        Delay, Frame, RgbaImage,
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = GifEncoder::new_with_speed(std::io::BufWriter::new(file), 15);
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|e| e.to_string())?;
    for mood in [
        Mood::Peek,
        Mood::Blink,
        Mood::Thinking,
        Mood::Success,
        Mood::SuccessWave,
    ] {
        let _ = skin::sprite(mood);
    }
    for (scenario, frames) in [("candidate", 50), ("thinking", 50), ("success", 30)] {
        let mut skin = skin::preview_skin(scenario, 1.0);
        skin.prefs.animations = true;
        let started = Instant::now();
        skin.layout(&mut Gdi, 4096);
        for frame in 0..frames {
            let seconds = frame as f32 * 0.04;
            skin.since = started - std::time::Duration::from_secs_f32(seconds + 0.01);
            if scenario == "candidate" && frame == 25 {
                skin.highlighted = 1;
                skin.layout(&mut Gdi, 4096);
            }
            let canvas = skin.paint(&mut Gdi);
            // Every GIF frame shares one size; scenarios differ, so pad on paper.
            const FRAME: (u32, u32) = (600, 180);
            let mut buffer =
                RgbaImage::from_pixel(FRAME.0, FRAME.1, image::Rgba([246, 239, 229, 255]));
            for y in 0..(canvas.height as u32).min(FRAME.1) {
                for x in 0..(canvas.width as u32).min(FRAME.0) {
                    let i = ((y * canvas.width as u32 + x) * 4) as usize;
                    let pixel = &canvas.pixels[i..i + 4];
                    let inverse = 255 - pixel[3] as u32;
                    let mut out = [0u8; 4];
                    for (k, (c, matte)) in [pixel[2], pixel[1], pixel[0]]
                        .into_iter()
                        .zip([246u32, 239, 229])
                        .enumerate()
                    {
                        out[k] = (c as u32 + (matte * inverse + 127) / 255).min(255) as u8;
                    }
                    out[3] = 255;
                    buffer.put_pixel(x, y, image::Rgba(out));
                }
            }
            encoder
                .encode_frame(Frame::from_parts(
                    buffer,
                    0,
                    0,
                    Delay::from_numer_denom_ms(40, 1),
                ))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
