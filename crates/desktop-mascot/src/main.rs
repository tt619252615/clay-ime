//! clay-mascot.exe: desktop Taotao, one per user session.
//!
//! Always on the desktop (started at sign-in and by the install scripts), not
//! tied to any app. The input method in the foreground app reports its mode
//! and what it is doing (mascot_protocol.rs); clicking the 中/英 badge asks
//! that input method to switch. When nothing is being typed she does little
//! things on her own (pet.rs). She stays on top of every window, maximized
//! ones included; only a real full-screen app (video, game, slide show) on
//! her monitor hides her, unless 全屏时也显示 is on. Right-click: collapse,
//! quiet mode, full screen, exit.
#![windows_subsystem = "windows"]

#[path = "../../native-tip/src/gdi.rs"]
mod gdi;
mod pet;
#[path = "../../native-tip/src/mascot_protocol.rs"]
#[allow(dead_code)] // shared with the input method, which encodes
mod protocol;
#[path = "../../native-tip/src/skin.rs"]
#[allow(dead_code)]
mod skin;
#[path = "../../native-tip/src/theme.rs"]
mod theme;

use gdi::{dib, Gdi};
use pet::{Antic, Pet, PetHit};
use protocol::{Nudge, Report};
use std::{cell::Cell, sync::OnceLock, time::Instant};
use theme::{read_value, STATE_KEY};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        Registry::*,
        Threading::{CreateMutexW, WaitForSingleObject},
    },
    UI::{
        Accessibility::{SetWinEventHook, HWINEVENTHOOK},
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN},
        WindowsAndMessaging::*,
    },
};

const MUTEX: &str = "Local\\ClayIME.DesktopMascot";
const MENU_THEME: usize = 20;
const MENU_PLAY: usize = 30;
const MENU_LOOK: usize = 60;
const MENU_COLLAPSE: usize = 1;
const MENU_QUIET: usize = 2;
const MENU_EXIT: usize = 3;
const MENU_FULLSCREEN: usize = 4;
/// 大小: her size on top of the monitor's scaling, in percent. The first is
/// the original size; the default is one step larger.
const SIZES: [(usize, u32, &str); 3] = [(5, 100, "小"), (6, 125, "中"), (7, 150, "大")];
const DEFAULT_SIZE: u32 = 125;
const WM_MOUSELEAVE: u32 = 0x02A3;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

/// Occasional events (hidden for / back from full screen, 中/英 changes),
/// appended to the file the input method writes. Window class names and the
/// mode only, never titles or text.
fn log(code: &str, detail: &str) {
    use std::io::Write;
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let folder = std::path::PathBuf::from(base).join("ClayIME");
    let _ = std::fs::create_dir_all(&folder);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join("diagnostics.log"))
    {
        let _ = writeln!(
            file,
            "{now} pid={} mascot_{code} {detail}",
            std::process::id()
        );
    }
}

/// %LOCALAPPDATA%\ClayIME\settings.json, shared with the input method.
fn settings() -> Option<&'static serde_json::Value> {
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
fn system_animations() -> bool {
    let mut enabled: i32 = 1;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            &mut enabled as *mut i32 as *mut _,
            0,
        );
    }
    enabled != 0
        && settings()
            .and_then(|s| s["animations"].as_bool())
            .unwrap_or(true)
}

fn write_value(name: &str, value: u32) {
    let (key, name) = (wide(STATE_KEY), wide(name));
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

/// Notify only Clay's candidate windows, and only after a menu selection.
/// A suspended app must never block the desktop mascot.
unsafe fn change_appearance(app: &mut App, name: &str, id: usize) {
    write_value(name, id as u32);
    app.theme_checked = None;
    paint(app, true);
    let class = wide(theme::CANDIDATE_CLASS);
    let mut hwnd = std::ptr::null_mut();
    loop {
        hwnd = FindWindowExW(std::ptr::null_mut(), hwnd, class.as_ptr(), std::ptr::null());
        if hwnd.is_null() {
            break;
        }
        if IsWindowVisible(hwnd) != 0 {
            PostMessageW(hwnd, theme::WM_CLAY_APPEARANCE, 0, 0);
        }
    }
}

struct Press {
    since: Instant,
    hit: PetHit,
    cursor: POINT,
    /// Window bottom-right when the button went down.
    origin: POINT,
    dragging: bool,
}
struct App {
    pet: Pet,
    hwnd: HWND,
    visible: bool,
    /// Bottom-right corner in screen pixels; the window grows up and left.
    corner: POINT,
    size: SIZE,
    pressed: Option<Press>,
    tracking_leave: bool,
    theme_checked: Option<Instant>,
    painted: Option<u64>,
    /// Message window of the input method in the app that reported focus
    /// last: where the badge's 中/英 toggle goes.
    tip: HWND,
    /// 全屏时也显示: stay up even over full-screen apps.
    over_fullscreen: bool,
    /// 大小 menu: percent of the monitor-scaled size.
    size_percent: u32,
    /// Kind of the next report's poke (WM_CLAY_MASCOT_NUDGE): kind, sender
    /// window, when.
    nudge: Option<(Nudge, isize, Instant)>,
    /// The full-screen app she is hiding from (class, how it was recognized).
    hidden_for: Option<String>,
}
thread_local! {
    static APP: Cell<*mut App> = const { Cell::new(std::ptr::null_mut()) };
}

fn main() {
    if !settings()
        .and_then(|s| s["desktop_mascot"].as_bool())
        .unwrap_or(true)
    {
        return;
    }
    let replace = std::env::args().any(|arg| arg == "--replace");
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mutex = CreateMutexW(std::ptr::null(), 1, wide(MUTEX).as_ptr());
        if mutex.is_null() {
            return;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !replace {
                return; // she is already on the desktop
            }
            // A newer build takes over: ask the running one to leave.
            let class = wide(protocol::MASCOT_CLASS);
            let old = FindWindowW(class.as_ptr(), std::ptr::null());
            if !old.is_null() {
                PostMessageW(old, WM_CLOSE, 0, 0);
            }
            let waited = WaitForSingleObject(mutex, 5000);
            if waited != WAIT_OBJECT_0 && waited != WAIT_ABANDONED {
                return;
            }
        }
        let look = theme::current_look();
        skin::warm_sprites_in_background(look);
        pet::gestures::warm(look);
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
            ^ ((std::process::id() as u64) << 32);
        let mut pet = Pet::new(system_animations() && read_value("Quiet") != Some(1), seed);
        pet.set_look(look);
        pet.collapsed = read_value("Collapsed").is_some_and(|v| v != 0);
        let app = Box::into_raw(Box::new(App {
            pet,
            hwnd: std::ptr::null_mut(),
            visible: false,
            corner: POINT { x: 0, y: 0 },
            size: SIZE { cx: 0, cy: 0 },
            pressed: None,
            tracking_leave: false,
            theme_checked: None,
            painted: None,
            tip: std::ptr::null_mut(),
            over_fullscreen: read_value("OverFullScreen").is_some_and(|v| v != 0),
            size_percent: read_value("Size")
                .filter(|v| SIZES.iter().any(|(_, percent, _)| percent == v))
                .unwrap_or(DEFAULT_SIZE),
            nudge: None,
            hidden_for: None,
        }));
        APP.with(|cell| cell.set(app));
        if create_window(&mut *app).is_null() {
            return;
        }
        // Her monitor decides which full-screen apps she hides from.
        place(&mut *app);
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            std::ptr::null_mut(),
            Some(foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        follow_foreground(&mut *app);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe fn create_window(app: &mut App) -> HWND {
    let class = wide(protocol::MASCOT_CLASS);
    let module = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.lpfnWndProc = Some(window_proc);
    wc.hInstance = module;
    wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
    wc.lpszClassName = class.as_ptr();
    if RegisterClassW(&wc) == 0 {
        return std::ptr::null_mut();
    }
    app.hwnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        class.as_ptr(),
        wide("桌面陶陶").as_ptr(),
        WS_POPUP,
        0,
        0,
        1,
        1,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        module,
        app as *mut App as *const _,
    );
    if !app.hwnd.is_null() {
        // Input methods inside sandboxed (low integrity) apps report too.
        for message in [protocol::WM_CLAY_MASCOT, protocol::WM_CLAY_MASCOT_NUDGE] {
            ChangeWindowMessageFilterEx(app.hwnd, message, MSGFLT_ALLOW, std::ptr::null_mut());
        }
    }
    app.hwnd
}

/// Why she is hiding, if a full-screen app (video, game, slide show) is in
/// front on her monitor: its window class and how it was recognized.
///
/// Ordinary maximized windows never count: they keep their title bar and
/// fill the whole monitor when the taskbar auto-hides or sits on another
/// monitor; she stays on top of them. Any other window covering her whole
/// monitor does (browsers' F11 and video full screen, players, games), title
/// bar or not, and so does whatever Windows itself treats as full screen:
/// the signal that sends the taskbar behind a video, which also covers
/// exclusive-mode (D3D) players and games.
unsafe fn fullscreen_in_front(app: &App) -> Option<String> {
    let foreground = GetForegroundWindow();
    if app.over_fullscreen || foreground.is_null() || foreground == app.hwnd {
        return None;
    }
    let mut class = [0u16; 64];
    let length = GetClassNameW(foreground, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
    let class = String::from_utf16_lossy(&class[..length]);
    // The desktop itself covers the screen; the taskbar spans it.
    if matches!(
        class.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    ) {
        return None;
    }
    // Full screen on another monitor leaves hers alone.
    let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTONULL);
    let hers = MonitorFromPoint(
        POINT {
            x: app.corner.x - 1,
            y: app.corner.y - 1,
        },
        MONITOR_DEFAULTTONEAREST,
    );
    if monitor.is_null() || monitor != hers {
        return None;
    }
    let style = GetWindowLongW(foreground, GWL_STYLE) as u32;
    let captioned = style & WS_CAPTION == WS_CAPTION;
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let mut window: RECT = std::mem::zeroed();
    let mut client: RECT = std::mem::zeroed();
    let mut origin = POINT { x: 0, y: 0 };
    if GetMonitorInfoW(monitor, &mut info) == 0
        || GetWindowRect(foreground, &mut window) == 0
        || GetClientRect(foreground, &mut client) == 0
        || ClientToScreen(foreground, &mut origin) == 0
    {
        return None;
    }
    let client = RECT {
        left: origin.x,
        top: origin.y,
        right: origin.x + client.right,
        bottom: origin.y + client.bottom,
    };
    let looks = full_screen_look(
        window,
        client,
        info.rcMonitor,
        captioned,
        IsZoomed(foreground) != 0,
    );
    // "Busy" does not say which monitor: trusted only with a single one, so a
    // video full screen on the other monitor never hides her here.
    let single_monitor = GetSystemMetrics(SM_CMONITORS) <= 1;
    let via = match shell_state() {
        _ if looks == FullScreenLook::Covers => "window",
        QUNS_RUNNING_D3D_FULL_SCREEN => "exclusive",
        QUNS_BUSY if looks != FullScreenLook::Ordinary && single_monitor => "shell",
        _ => return None,
    };
    Some(format!("class={class} via={via}"))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FullScreenLook {
    /// Covers the whole monitor like a full-screen app.
    Covers,
    /// An ordinary window that shows its title bar: maximized, or sized to
    /// fill the monitor by hand or by a window manager (FancyZones). Window
    /// rectangles include the invisible resize borders, so such a window's
    /// rectangle covers the monitor too.
    Ordinary,
    /// Neither: smaller than the monitor without a title bar.
    Other,
}
/// How the window in front looks on its monitor (screen coordinates).
/// Players that keep the caption style in full screen move the title bar off
/// the monitor, so their client area covers it; an ordinary window's title
/// bar stays on screen.
fn full_screen_look(
    window: RECT,
    client: RECT,
    monitor: RECT,
    captioned: bool,
    maximized: bool,
) -> FullScreenLook {
    let covers = |r: &RECT| {
        r.left <= monitor.left
            && r.top <= monitor.top
            && r.right >= monitor.right
            && r.bottom >= monitor.bottom
    };
    if captioned && (maximized || !covers(&client)) {
        FullScreenLook::Ordinary
    } else if covers(&window) {
        FullScreenLook::Covers
    } else {
        FullScreenLook::Other
    }
}
/// Windows' own "a full-screen app is in front" state, asked at most once a
/// second (the answer comes from the shell).
fn shell_state() -> i32 {
    thread_local! {
        static LAST: Cell<Option<(Instant, i32)>> = const { Cell::new(None) };
    }
    LAST.with(|last| {
        if let Some((at, state)) = last.get() {
            if at.elapsed().as_millis() < 1000 {
                return state;
            }
        }
        let mut state = 0;
        if unsafe { SHQueryUserNotificationState(&mut state) } < 0 {
            state = 0;
        }
        last.set(Some((Instant::now(), state)));
        state
    })
}
unsafe extern "system" fn foreground_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let app = APP.with(|a| a.get());
    if !app.is_null() {
        follow_foreground(&mut *app);
        // An always-on-top app that just came forward went above her.
        raise(&*app);
    }
}
/// Hide for a full-screen app in front, show otherwise. Runs on every
/// foreground change and animation tick: a window can go full screen (F11)
/// without the foreground changing.
unsafe fn follow_foreground(app: &mut App) {
    if let Some(class) = fullscreen_in_front(app) {
        if app.hidden_for.is_none() {
            log("hidden_fullscreen", &class);
        }
        app.hidden_for = Some(class);
        hide(app);
        if !app.hwnd.is_null() {
            // No event announces the end of full screen: look again.
            SetTimer(app.hwnd, 1, 1000, None);
        }
    } else {
        if let Some(class) = app.hidden_for.take() {
            log("back_from_fullscreen", &class);
        }
        show(app);
    }
}
/// Top of the always-on-top windows, without taking the focus. Only on
/// show and foreground changes, so she never covers menus the app in front
/// opens over her.
unsafe fn raise(app: &App) {
    if app.visible && !app.hwnd.is_null() {
        SetWindowPos(
            app.hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}
/// The thread keys typed now go to: the one owning the keyboard focus in the
/// foreground window, which can be another thread or process than the window
/// itself (Store apps under ApplicationFrameHost, WebView2, other
/// cross-thread child windows); the foreground window's own thread when
/// nothing in it has the focus. Zero when nothing is in front. The input
/// method decides when to report with the same rule (candidate_ui.rs).
unsafe fn keyboard_thread() -> u32 {
    let foreground = GetForegroundWindow();
    if foreground.is_null() {
        return 0;
    }
    let front = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
    let mut info: GUITHREADINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    if GetGUIThreadInfo(front, &mut info) != 0 && !info.hwndFocus.is_null() {
        GetWindowThreadProcessId(info.hwndFocus, std::ptr::null_mut())
    } else {
        front
    }
}
/// The input method that reported last is the one keys go to now.
unsafe fn tip_in_foreground(app: &App) -> bool {
    if app.tip.is_null() || IsWindow(app.tip) == 0 {
        return false;
    }
    let tip = GetWindowThreadProcessId(app.tip, std::ptr::null_mut());
    tip != 0 && tip == keyboard_thread()
}

/// Size for the monitor the corner is on, and keep her inside that monitor's
/// work area.
unsafe fn place(app: &mut App) {
    let saved = match (read_value("Right"), read_value("Bottom")) {
        (Some(x), Some(y)) => Some(POINT {
            x: x as i32,
            y: y as i32,
        }),
        _ => None,
    };
    let monitor = match saved {
        Some(point) => MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST),
        None => MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
    };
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
    app.pet.scale = (dx as f32 / 96.0 * app.size_percent as f32 / 100.0).clamp(0.75, 4.0);
    let (width, height) = app.pet.size();
    app.size = SIZE {
        cx: width,
        cy: height,
    };
    let gap = (12.0 * app.pet.scale).round() as i32;
    let corner = saved.unwrap_or(POINT {
        x: work.right - gap,
        y: work.bottom - gap,
    });
    app.corner = POINT {
        x: corner
            .x
            .clamp(work.left + width, work.right.max(work.left + width)),
        y: corner
            .y
            .clamp(work.top + height, work.bottom.max(work.top + height)),
    };
}
unsafe fn show(app: &mut App) {
    if app.visible || app.hwnd.is_null() {
        return;
    }
    place(app);
    app.visible = true;
    paint(app, true);
    ShowWindow(app.hwnd, SW_SHOWNOACTIVATE);
    raise(app);
    SetTimer(app.hwnd, 1, app.pet.tick_ms(), None);
}
unsafe fn hide(app: &mut App) {
    app.visible = false;
    app.pressed = None;
    app.pet.hovered = None;
    if !app.hwnd.is_null() {
        KillTimer(app.hwnd, 1);
        ShowWindow(app.hwnd, SW_HIDE);
    }
}
/// Repaint when the frame would differ (or `force`), at the current corner.
unsafe fn paint(app: &mut App, force: bool) {
    if app.hwnd.is_null() {
        return;
    }
    if app
        .theme_checked
        .is_none_or(|at| at.elapsed().as_secs() >= 2)
    {
        app.theme_checked = Some(Instant::now());
        app.pet.theme = theme::current();
        let look = theme::current_look();
        if look != app.pet.look() {
            skin::warm_sprites_in_background(look);
            pet::gestures::warm(look);
            app.pet.set_look(look);
            place(app);
        }
    }
    let key = app.pet.frame_key();
    if !force && app.painted == Some(key) {
        return;
    }
    app.painted = Some(key);
    let (width, height) = app.pet.size();
    app.size = SIZE {
        cx: width,
        cy: height,
    };
    let canvas = app.pet.paint(&mut Gdi);
    let position = POINT {
        x: app.corner.x - width,
        y: app.corner.y - height,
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
        // Moves and resizes the window too; the z-order is left to raise().
        UpdateLayeredWindow(
            app.hwnd,
            std::ptr::null_mut(),
            &position,
            &app.size,
            dc,
            &source,
            0,
            &blend,
            ULW_ALPHA,
        );
    }
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
}
/// Dragged and released: keep her on screen and remember the spot.
unsafe fn dropped(app: &mut App) {
    write_value("Right", app.corner.x as u32);
    write_value("Bottom", app.corner.y as u32);
    place(app);
    app.pet.play(Antic::Land);
    paint(app, true);
    SetTimer(app.hwnd, 1, app.pet.tick_ms(), None);
}
unsafe fn collapse(app: &mut App, collapsed: bool) {
    app.pet.set_collapsed(collapsed);
    app.pet.hovered = None;
    write_value("Collapsed", collapsed as u32);
    place(app);
}
/// Right-click menu. The menu needs the foreground; the app behind gets it
/// back when the menu closes.
unsafe fn menu(app: &mut App) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let collapse_text = wide(if app.pet.collapsed {
        "展开"
    } else {
        "收起成小头像"
    });
    let quiet_text = wide("安静模式（不做小动作）");
    let fullscreen_text = wide("全屏时也显示（看视频、玩游戏时不躲开）");
    let exit_text = wide("退出桌面陶陶（下次登录再出现）");
    AppendMenuW(menu, MF_STRING, MENU_COLLAPSE, collapse_text.as_ptr());
    let looks = CreatePopupMenu();
    if !looks.is_null() {
        let chosen = read_value(theme::LOOK_VALUE).unwrap_or(0);
        let check = |id| MF_STRING | if id == chosen { MF_CHECKED } else { 0 };
        AppendMenuW(
            looks,
            check(0),
            MENU_LOOK,
            wide("使用配置文件（默认）").as_ptr(),
        );
        for (title, portrait) in [("二次元角色", true), ("陶陶玩偶", false)] {
            let group = CreatePopupMenu();
            if group.is_null() {
                continue;
            }
            for &(look, _, label) in &skin::LOOKS {
                if look.portrait() != portrait {
                    continue;
                }
                if matches!(
                    look,
                    skin::Look::Gpt | skin::Look::Minto | skin::Look::Matsuri
                ) {
                    AppendMenuW(group, MF_SEPARATOR, 0, std::ptr::null());
                }
                AppendMenuW(
                    group,
                    check(look as u32),
                    MENU_LOOK + look as usize,
                    wide(label).as_ptr(),
                );
            }
            AppendMenuW(looks, MF_POPUP, group as usize, wide(title).as_ptr());
        }
        AppendMenuW(menu, MF_POPUP, looks as usize, wide("陶陶形象").as_ptr());
    }
    let tricks = app.pet.tricks();
    let play = CreatePopupMenu();
    if !play.is_null() {
        for (i, (action, label)) in tricks.iter().enumerate() {
            if *action == Antic::Story {
                AppendMenuW(play, MF_SEPARATOR, 0, std::ptr::null());
            }
            AppendMenuW(play, MF_STRING, MENU_PLAY + i, wide(label).as_ptr());
        }
        AppendMenuW(
            menu,
            MF_POPUP | if app.pet.can_play() { 0 } else { MF_GRAYED },
            play as usize,
            wide("和陶陶互动").as_ptr(),
        );
    }
    AppendMenuW(
        menu,
        MF_STRING
            | if app.pet.animations { 0 } else { MF_CHECKED }
            | if system_animations() { 0 } else { MF_GRAYED },
        MENU_QUIET,
        quiet_text.as_ptr(),
    );
    AppendMenuW(
        menu,
        MF_STRING | if app.over_fullscreen { MF_CHECKED } else { 0 },
        MENU_FULLSCREEN,
        fullscreen_text.as_ptr(),
    );
    let themes = CreatePopupMenu();
    if !themes.is_null() {
        let (selected, _, _) = theme::choice(read_value(theme::THEME_VALUE));
        for (id, label, _) in theme::CHOICES {
            AppendMenuW(
                themes,
                MF_STRING | if id == selected { MF_CHECKED } else { 0 },
                MENU_THEME + id as usize,
                wide(label).as_ptr(),
            );
        }
        AppendMenuW(menu, MF_POPUP, themes as usize, wide("主题").as_ptr());
    }
    let sizes = CreatePopupMenu();
    if !sizes.is_null() {
        for (command, percent, label) in SIZES {
            let text = wide(label);
            AppendMenuW(
                sizes,
                MF_STRING
                    | if percent == app.size_percent {
                        MF_CHECKED
                    } else {
                        0
                    },
                command,
                text.as_ptr(),
            );
        }
        let size_text = wide("大小");
        // The menu owns the submenu from here: DestroyMenu frees both.
        AppendMenuW(menu, MF_POPUP, sizes as usize, size_text.as_ptr());
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    AppendMenuW(menu, MF_STRING, MENU_EXIT, exit_text.as_ptr());
    let mut cursor = POINT { x: 0, y: 0 };
    GetCursorPos(&mut cursor);
    let previous = GetForegroundWindow();
    SetForegroundWindow(app.hwnd);
    let command = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
        cursor.x,
        cursor.y,
        0,
        app.hwnd,
        std::ptr::null(),
    ) as usize;
    PostMessageW(app.hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
    if !previous.is_null() {
        SetForegroundWindow(previous);
    }
    match command {
        MENU_COLLAPSE => {
            collapse(app, !app.pet.collapsed);
            paint(app, true);
        }
        MENU_QUIET => {
            let quiet = app.pet.animations;
            app.pet.set_animations(!quiet && system_animations());
            write_value("Quiet", quiet as u32);
            paint(app, true);
        }
        id if (MENU_LOOK..=MENU_LOOK + skin::LOOKS.len()).contains(&id) => {
            change_appearance(app, theme::LOOK_VALUE, id - MENU_LOOK);
        }
        id if (MENU_PLAY..MENU_PLAY + tricks.len()).contains(&id) => {
            app.pet.play(tricks[id - MENU_PLAY].0);
            paint(app, true);
            SetTimer(app.hwnd, 1, app.pet.tick_ms(), None);
        }
        MENU_FULLSCREEN => {
            app.over_fullscreen = !app.over_fullscreen;
            write_value("OverFullScreen", app.over_fullscreen as u32);
            follow_foreground(app);
        }
        id if theme::CHOICES
            .iter()
            .any(|c| MENU_THEME + c.0 as usize == id) =>
        {
            change_appearance(app, theme::THEME_VALUE, id - MENU_THEME);
        }
        MENU_EXIT => {
            DestroyWindow(app.hwnd);
        }
        command => {
            if let Some((_, percent, _)) = SIZES.iter().find(|(id, _, _)| *id == command) {
                app.size_percent = *percent;
                write_value("Size", *percent);
                // Grows up and left from where she sits.
                place(app);
                paint(app, true);
            }
        }
    }
}
fn cursor_point(lp: LPARAM) -> (i32, i32) {
    (
        (lp & 0xffff) as i16 as i32,
        ((lp >> 16) & 0xffff) as i16 as i32,
    )
}
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (*(lp as *const CREATESTRUCTW)).lpCreateParams as isize,
        );
        return 1;
    }
    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if pointer.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let app = &mut *pointer;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        protocol::WM_CLAY_MASCOT_NUDGE => {
            // Posted right before the report it describes, by the same input method.
            app.nudge = Nudge::decode(wp).map(|kind| (kind, lp, Instant::now()));
            Some(0)
        }
        protocol::WM_CLAY_MASCOT => {
            // The kind of this report's poke, if it came along with it.
            let kind = app
                .nudge
                .take()
                .filter(|(_, sender, at)| *sender == lp && at.elapsed().as_millis() < 500)
                .map(|(kind, _, _)| kind)
                .unwrap_or_default();
            let Some(report) = Report::decode(wp) else {
                return Some(0);
            };
            let tip = lp as HWND;
            if report.gone {
                if tip == app.tip {
                    app.tip = std::ptr::null_mut();
                    app.pet.set_activity(protocol::Activity::Idle);
                }
                return Some(0);
            }
            // Only the input method that keys go to drives the badge, and
            // its window is where the badge's toggle goes (also when the
            // mascot started after that app was focused). Others in the app
            // in front can still report: the frame's thread when keys go to
            // a WebView2 or Store app inside it, or an older input method
            // that reports by foreground window and has not been swapped.
            let sender = GetWindowThreadProcessId(tip, std::ptr::null_mut());
            if sender == 0 || sender != keyboard_thread() {
                return Some(0);
            }
            app.tip = tip;
            if report.english != (app.pet.mode == skin::InputMode::English) {
                log(
                    "mode_report",
                    if report.english { "english" } else { "chinese" },
                );
            }
            app.pet.set_mode(report.english);
            app.pet.set_activity(report.activity);
            if report.poke {
                app.pet.nudge(kind);
            }
            if app.visible {
                paint(app, false);
                SetTimer(hwnd, 1, app.pet.tick_ms(), None);
            }
            Some(0)
        }
        WM_TIMER => {
            follow_foreground(app);
            if app.visible {
                app.pet.tick();
                paint(app, false);
                SetTimer(hwnd, 1, app.pet.tick_ms(), None);
            }
            Some(0)
        }
        WM_MOUSEACTIVATE => Some(MA_NOACTIVATE as isize),
        WM_NCHITTEST => {
            let (x, y) = cursor_point(lp);
            let mut point = POINT { x, y };
            ScreenToClient(hwnd, &mut point);
            Some(
                if !app.visible || app.pet.hit_test(point.x, point.y) == PetHit::Outside {
                    HTTRANSPARENT as isize
                } else {
                    HTCLIENT as isize
                },
            )
        }
        WM_SETCURSOR => {
            let dragging = app.pressed.as_ref().is_some_and(|p| p.dragging);
            let cursor = match app.pet.hovered {
                _ if dragging => IDC_SIZEALL,
                Some(PetHit::Badge | PetHit::Sprite | PetHit::Collapse) => IDC_HAND,
                _ => IDC_ARROW,
            };
            SetCursor(LoadCursorW(std::ptr::null_mut(), cursor));
            Some(1)
        }
        WM_MOUSEMOVE => {
            if !app.tracking_leave {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                app.tracking_leave = TrackMouseEvent(&mut track) != 0;
            }
            let mut cursor = POINT { x: 0, y: 0 };
            GetCursorPos(&mut cursor);
            let threshold = (4.0 * app.pet.scale) as i32;
            if let Some(press) = app.pressed.as_mut() {
                let (dx, dy) = (cursor.x - press.cursor.x, cursor.y - press.cursor.y);
                if !press.dragging && (dx.abs() > threshold || dy.abs() > threshold) {
                    press.dragging = true;
                }
                if press.dragging {
                    app.corner = POINT {
                        x: press.origin.x + dx,
                        y: press.origin.y + dy,
                    };
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        app.corner.x - app.size.cx,
                        app.corner.y - app.size.cy,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    return Some(0);
                }
            }
            let (x, y) = cursor_point(lp);
            if app.pet.set_hover(app.pet.hit_test(x, y)) {
                paint(app, false);
            }
            Some(0)
        }
        WM_MOUSELEAVE => {
            app.tracking_leave = false;
            if app.pressed.is_none() && app.pet.set_hover(PetHit::Outside) {
                paint(app, false);
            }
            Some(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = cursor_point(lp);
            let mut cursor = POINT { x: 0, y: 0 };
            GetCursorPos(&mut cursor);
            app.pressed = Some(Press {
                since: Instant::now(),
                hit: app.pet.hit_test(x, y),
                cursor,
                origin: app.corner,
                dragging: false,
            });
            SetCapture(hwnd);
            Some(0)
        }
        WM_LBUTTONUP => {
            let press = app.pressed.take();
            ReleaseCapture();
            let Some(press) = press else {
                return Some(0);
            };
            if press.dragging {
                dropped(app);
                return Some(0);
            }
            let (x, y) = cursor_point(lp);
            if app.pet.hit_test(x, y) != press.hit {
                return Some(0);
            }
            match press.hit {
                PetHit::Badge if tip_in_foreground(app) => {
                    // The mode report that follows makes her glance at the badge.
                    PostMessageW(app.tip, protocol::WM_CLAY_UI, protocol::UI_TOGGLE_MODE, 0);
                }
                // The app in front does not use this input method.
                PetHit::Badge => app.pet.greet(),
                PetHit::Sprite if app.pet.collapsed => collapse(app, false),
                PetHit::Sprite if press.since.elapsed().as_millis() >= 650 => {
                    app.pet.play(Antic::Story);
                }
                PetHit::Sprite => app.pet.greet(),
                PetHit::Collapse => collapse(app, true),
                _ => (),
            }
            paint(app, true);
            SetTimer(hwnd, 1, app.pet.tick_ms(), None);
            Some(0)
        }
        WM_RBUTTONUP => {
            menu(app);
            Some(0)
        }
        WM_CAPTURECHANGED => {
            // Capture lost mid-drag (Alt+Tab, another app grabbed the mouse).
            if app.pressed.take().is_some_and(|p| p.dragging) {
                dropped(app);
            }
            Some(0)
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            if msg == WM_SETTINGCHANGE {
                app.pet
                    .set_animations(system_animations() && read_value("Quiet") != Some(1));
            }
            if app.visible {
                place(app);
                paint(app, true);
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
            PostQuitMessage(0);
            Some(0)
        }
        _ => None,
    }));
    match result {
        Ok(Some(value)) => value,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }
    #[test]
    fn only_real_full_screen_windows_hide_her() {
        let monitor = r(1920, 0, 3840, 1080);
        // Borderless full screen (browser F11, most players).
        let full = r(1920, 0, 3840, 1080);
        assert_eq!(
            full_screen_look(full, full, monitor, false, false),
            FullScreenLook::Covers
        );
        // A player that keeps the caption style pushes the title bar off
        // the monitor: its client area covers it.
        let window = r(1912, -31, 3848, 1088);
        assert_eq!(
            full_screen_look(window, monitor, monitor, true, false),
            FullScreenLook::Covers
        );
        // Sized to fill a monitor without a taskbar (FancyZones, dragged
        // edges): invisible borders make the window rect cover it, but the
        // title bar is on screen.
        let client = r(1920, 31, 3840, 1080);
        assert_eq!(
            full_screen_look(window, client, monitor, true, false),
            FullScreenLook::Ordinary
        );
        // Maximized with an auto-hiding taskbar.
        assert_eq!(
            full_screen_look(window, client, monitor, true, true),
            FullScreenLook::Ordinary
        );
        // A small borderless window, such as a splash screen.
        let small = r(2000, 100, 2400, 400);
        assert_eq!(
            full_screen_look(small, small, monitor, false, false),
            FullScreenLook::Other
        );
    }
}
