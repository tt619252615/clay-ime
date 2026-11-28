//! A transparent, non-activating candidate strip. No text input or standalone panel.
//! Layout and painting live in skin.rs; this file owns the Win32 window, its
//! placement next to the composition, and the GDI text rasterizer.
#[path = "skin.rs"]
mod skin;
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
}
impl UiAction {
    fn encode(self) -> (WPARAM, LPARAM) {
        match self {
            Self::Candidate(index) => (1, index as LPARAM),
            Self::PrevPage => (2, 0),
            Self::NextPage => (3, 0),
            Self::Accept => (4, 0),
        }
    }
    pub fn decode(wparam: usize, lparam: isize) -> Option<Self> {
        match wparam {
            1 if (0..9).contains(&lparam) => Some(Self::Candidate(lparam as usize)),
            2 => Some(Self::PrevPage),
            3 => Some(Self::NextPage),
            4 => Some(Self::Accept),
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
}
impl CandidateUi {
    pub fn new() -> Self {
        let prefs = preferences();
        if prefs.mascot {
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
        }
    }
    pub fn set_input_mode(&mut self, mode: InputMode) {
        self.content.skin.input_mode = mode;
    }
    /// Window that receives click actions (`WM_CLAY_UI`).
    pub fn set_owner(&mut self, owner: HWND) {
        self.content.owner = owner;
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
        skin.candidates.clear();
        skin.status.clear();
        skin.selection = Some(view);
        self.reveal();
    }
    /// Short non-activating completion badge; contains no input text.
    pub fn flash_success(&mut self, title: &str) {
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
