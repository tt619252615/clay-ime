//! A transparent, non-activating candidate strip. No text input or standalone panel.
//! Layout and painting live in skin.rs; this file owns the Win32 window, its
//! placement next to the composition, and the status reports to the desktop
//! mascot (clay-mascot.exe), which draws Taotao on the desktop by itself.
#[path = "gdi.rs"]
mod gdi;
#[path = "skin.rs"]
mod skin;
#[path = "theme.rs"]
mod theme;
use crate::mascot_protocol::{self as protocol, Activity, Nudge, Report};
use gdi::{dib, Gdi};
pub use skin::{Direction, InputMode, SelectionView};
use skin::{Hit, Mood, Preferences, Reaction, Skin};
use std::{sync::OnceLock, time::Instant};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::*,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

/// Posted to the owner (the TIP's message window) when the user clicks the
/// card. WPARAM is a `UiAction` code, LPARAM the candidate index.
pub const WM_CLAY_UI: u32 = protocol::WM_CLAY_UI;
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
            Self::ToggleMode => (protocol::UI_TOGGLE_MODE, 0),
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
fn warm_assets(look: skin::Look) {
    if look.state().load(std::sync::atomic::Ordering::Acquire) != 0 {
        return;
    }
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
        look.state().store(3, std::sync::atomic::Ordering::Release);
        return;
    }
    skin::warm_sprites_in_background(look);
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
impl Content {
    fn refresh_appearance(&mut self) {
        let look = theme::current_look();
        self.skin.theme = theme::current();
        self.skin.set_look(look);
        if self.skin.prefs.mascot {
            warm_assets(look);
        }
        self.theme_checked = Some(Instant::now());
    }
}

pub struct CandidateUi {
    hwnd: HWND,
    content: Box<Content>,
    pet: MascotLink,
    /// The draft was just output into the document (not cancelled).
    output: bool,
    /// The draft as last shown, to tell what a change was. Not `skin.text`:
    /// that may be a hint ("中文输入") rather than a draft.
    draft: String,
}
impl CandidateUi {
    pub fn new() -> Self {
        let prefs = preferences();
        let mut skin = Skin::new(prefs);
        if prefs.mascot {
            let look = theme::current_look();
            warm_assets(look);
            skin.set_look(look);
        }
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
            pet: MascotLink::new(),
            output: false,
            draft: String::new(),
        }
    }
    /// The draft was output into the document; the next `hide` celebrates.
    pub fn note_output(&mut self) {
        self.output = true;
    }
    pub fn set_input_mode(&mut self, mode: InputMode) {
        self.content.skin.input_mode = mode;
        self.pet.set_mode(mode);
    }
    /// Window that receives click actions (`WM_CLAY_UI`).
    pub fn set_owner(&mut self, owner: HWND) {
        self.content.owner = owner;
        self.pet.data.owner = owner as usize;
    }
    /// Clay was activated on this thread: report to the desktop mascot
    /// whenever this thread's window is in the foreground.
    pub fn pet_activate(&mut self) {
        self.pet.activate();
    }
    pub fn pet_deactivate(&mut self) {
        self.pet.deactivate();
    }
    /// Keyboard focus moved to or within this thread: report if keys now go
    /// here. Keys typed in English mode pass straight through and never
    /// report, so without this the badge would not follow such a switch.
    pub fn pet_follow_focus(&mut self) {
        unsafe { link_follow_foreground(&mut self.pet.data) };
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
        self.pet.set_mode(mode);
        self.anchor_to_caret();
        let skin = &mut self.content.skin;
        skin.selection = None;
        skin.error_hint = false;
        skin.input_mode = mode;
        skin.mode_hint = true;
        skin.mood = Mood::Peek;
        skin.since = Instant::now();
        // 中/英 just switched: she glances at the chip.
        skin.react(Reaction::Glance);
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
        self.pet.set_activity(Activity::Failed, None);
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
        // Only the kind of change goes to the mascots, never the text.
        let reaction = skin::reaction_for(&self.draft, text);
        if reaction.is_some() {
            self.draft = text.to_owned();
        }
        // A draft on screen: nothing has been output since.
        self.output = false;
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
        let nudge = reaction.map(|reaction| match reaction {
            Reaction::Erase => Nudge::Erase,
            Reaction::Pick => Nudge::Pick,
            _ => Nudge::Key,
        });
        // Translation errors end in "重试" (retry); a stop by Esc is not one.
        let failed = !status.starts_with("已停止")
            && ["重试", "失败", "未返回", "中断"]
                .iter()
                .any(|word| status.contains(word));
        self.pet.set_activity(
            if mood == Mood::Thinking {
                Activity::Translating
            } else if failed {
                Activity::Failed
            } else {
                Activity::Typing
            },
            nudge,
        );
        let skin = &mut self.content.skin;
        if let Some(reaction) = reaction {
            skin.react(reaction);
        }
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
        self.pet.set_activity(activity, None);
        let skin = &mut self.content.skin;
        skin.candidates.clear();
        skin.status.clear();
        skin.selection = Some(view);
        self.reveal();
    }
    /// Short non-activating completion badge; contains no input text.
    pub fn flash_success(&mut self, title: &str) {
        self.pet.set_activity(Activity::Done, None);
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
        // Menu changes also notify existing windows. Recheck on a fresh
        // composition in case a notification was blocked by the host.
        if !self.content.visible
            || self
                .content
                .theme_checked
                .is_none_or(|at| at.elapsed().as_secs() >= 2)
        {
            self.content.refresh_appearance();
        }
        unsafe {
            if self.hwnd.is_null() {
                static CLASS: OnceLock<u16> = OnceLock::new();
                let class = wide(theme::CANDIDATE_CLASS);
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
        // Only a real output gets a confirmation. Cancellation goes straight to idle.
        let output = std::mem::take(&mut self.output);
        self.draft.clear();
        if matches!(
            self.pet.data.activity,
            Activity::Typing | Activity::Translating
        ) {
            self.pet
                .set_activity(Activity::Idle, output.then_some(Nudge::Commit));
        }
        self.content.visible = false;
        self.content.skin.end_draft();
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
// --------------------------------------------------- desktop mascot reports
/// `"desktop_mascot": false` in settings.json turns the desktop mascot off.
fn desktop_mascot_enabled() -> bool {
    settings()
        .and_then(|s| s["desktop_mascot"].as_bool())
        .unwrap_or(true)
}
struct LinkData {
    enabled: bool,
    active: bool,
    /// The foreground window belongs to this thread.
    foreground: bool,
    /// TIP message window (receives the badge's 中/英 toggle).
    owner: usize,
    hook: usize,
    english: bool,
    activity: Activity,
}
/// Tells clay-mascot.exe what Clay is doing on this thread, while this
/// thread's window is in the foreground. Fire-and-forget posted messages:
/// a missing or busy mascot never slows typing.
pub struct MascotLink {
    data: Box<LinkData>,
}
thread_local! {
    static LINKS: std::cell::RefCell<Vec<(usize, *mut LinkData)>> = const { std::cell::RefCell::new(Vec::new()) };
}
impl MascotLink {
    fn new() -> Self {
        Self {
            data: Box::new(LinkData {
                enabled: desktop_mascot_enabled(),
                active: false,
                foreground: false,
                owner: 0,
                hook: 0,
                english: false,
                activity: Activity::Idle,
            }),
        }
    }
    fn set_mode(&mut self, mode: InputMode) {
        // A running translation keeps the badge of the normal mode.
        let english = match mode {
            InputMode::Chinese => false,
            InputMode::English => true,
            InputMode::Translate => return,
        };
        if english != self.data.english {
            self.data.english = english;
            // The mascot sees the mode change and glances at her badge.
            unsafe { link_report(&mut self.data, None) };
        }
    }
    fn set_activity(&mut self, activity: Activity, nudge: Option<Nudge>) {
        if activity != self.data.activity || nudge.is_some() {
            self.data.activity = activity;
            unsafe { link_report(&mut self.data, nudge) };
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
                Some(link_foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            data.hook = hook as usize;
            if !hook.is_null() {
                let pointer = &mut *data as *mut LinkData;
                LINKS.with(|links| links.borrow_mut().push((hook as usize, pointer)));
            }
            link_follow_foreground(data);
        }
    }
    fn deactivate(&mut self) {
        let data = &mut *self.data;
        if data.active && data.foreground {
            unsafe { link_send(data, None, false, true) };
        }
        data.active = false;
        data.foreground = false;
        if data.hook != 0 {
            let hook = std::mem::take(&mut data.hook);
            LINKS.with(|links| links.borrow_mut().retain(|(h, _)| *h != hook));
            unsafe {
                windows_sys::Win32::UI::Accessibility::UnhookWinEvent(hook as _);
            }
        }
    }
}
impl Drop for MascotLink {
    fn drop(&mut self) {
        self.deactivate();
    }
}
unsafe fn link_send(data: &LinkData, nudge: Option<Nudge>, focus: bool, gone: bool) {
    if !data.enabled || !data.active || !(data.foreground || gone) {
        return;
    }
    let class = wide(protocol::MASCOT_CLASS);
    let mascot = FindWindowW(class.as_ptr(), std::ptr::null());
    if mascot.is_null() {
        return;
    }
    // The kind goes first, in its own message, so an older mascot that
    // does not know it still gets the report.
    if let Some(kind) = nudge.filter(|kind| *kind != Nudge::Key) {
        PostMessageW(
            mascot,
            protocol::WM_CLAY_MASCOT_NUDGE,
            kind.encode(),
            data.owner as isize,
        );
    }
    let report = Report {
        english: data.english,
        activity: data.activity,
        poke: nudge.is_some(),
        focus,
        gone,
    };
    PostMessageW(
        mascot,
        protocol::WM_CLAY_MASCOT,
        report.encode(),
        data.owner as isize,
    );
}
/// A mode switch or keystroke on this thread: report it. Looks at the
/// keyboard again first, because the foreground event can come before the
/// focus reaches this thread (Store apps, WebView2) and would otherwise
/// leave this thread silent until the next app switch.
unsafe fn link_report(data: &mut LinkData, nudge: Option<Nudge>) {
    link_follow_foreground(data);
    link_send(data, nudge, false, false);
}
/// Keys typed now reach this thread, so this Clay is the input method the
/// user is typing with. Usually this thread owns the foreground window; in
/// Store apps (frame owned by ApplicationFrameHost), WebView2 and other
/// windows hosting another thread's child, the keyboard focus sits in this
/// thread's window inside someone else's foreground window.
unsafe fn link_foreground_is_ours() -> bool {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    let foreground = GetForegroundWindow();
    if foreground.is_null() {
        return false;
    }
    // Keys go to the thread owning the focus window, which can differ from
    // the foreground window's (WebView2, Store apps); the foreground thread
    // only when nothing has the focus. desktop-mascot's keyboard_thread()
    // uses the same rule, so only this thread's reports drive the badge.
    let front = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
    let mut info: GUITHREADINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    let keys = if GetGUIThreadInfo(front, &mut info) != 0 && !info.hwndFocus.is_null() {
        GetWindowThreadProcessId(info.hwndFocus, std::ptr::null_mut())
    } else {
        front
    };
    keys != 0 && keys == GetCurrentThreadId()
}
unsafe fn link_follow_foreground(data: &mut LinkData) {
    let ours = data.active && link_foreground_is_ours();
    if ours && !data.foreground {
        data.foreground = true;
        link_send(data, None, true, false);
    } else if !ours {
        data.foreground = false;
    }
}
unsafe extern "system" fn link_foreground_changed(
    hook: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let data = LINKS.with(|links| {
            links.try_borrow().ok().and_then(|links| {
                links
                    .iter()
                    .find(|(h, _)| *h == hook as usize)
                    .map(|(_, data)| *data)
            })
        });
        if let Some(data) = data {
            link_follow_foreground(&mut *data);
        }
    }));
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
        WM_DPICHANGED | theme::WM_CLAY_APPEARANCE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Content;
            if !ptr.is_null() && (*ptr).visible {
                let data = &mut *ptr;
                if msg == theme::WM_CLAY_APPEARANCE {
                    data.refresh_appearance();
                }
                layout(hwnd, data);
                render(hwnd, data);
                // Even with animations off, finish loading the new sprite.
                if data.skin.needs_frames() {
                    SetTimer(hwnd, 1, 33, Some(frame_timer));
                }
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
