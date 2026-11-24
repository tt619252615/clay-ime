//! A transparent, non-activating candidate strip. No text input or standalone panel.
//! Pixels are premultiplied BGRA; GDI text is a grayscale mask, never a broken-alpha DIB.
use image::{imageops::FilterType, RgbaImage};
use std::{sync::OnceLock, time::Instant};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn rgb(r: u8, g: u8, b: u8) -> [u8; 3] {
    [r, g, b]
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputMode {
    #[default]
    Chinese,
    English,
    Translate,
}
fn mode_footer(mode: InputMode) -> &'static str {
    match mode {
        InputMode::Chinese => "中文 · Shift 英文 · Ctrl+Alt+E 翻译",
        InputMode::English => "英文直输 · Shift 中文 · Ctrl+Alt+E 翻译",
        InputMode::Translate => "中→EN · Ctrl+Enter 翻译 · Enter 中文",
    }
}
fn visible_footer(mode: InputMode, status: &str) -> &str {
    if status.is_empty()
        || [
            "空格选词",
            "中文 ·",
            "英文 ·",
            "中→EN ·",
            "翻译模式 ·",
            "翻译输入 ·",
        ]
        .iter()
        .any(|prefix| status.starts_with(prefix))
    {
        mode_footer(mode)
    } else {
        status
    }
}
fn wave_mix(seconds: f32) -> f32 {
    if !(0.0..0.75).contains(&seconds) {
        0.0
    } else {
        let envelope = (seconds / 0.75 * std::f32::consts::PI).sin().powi(2);
        envelope * (0.5 - 0.5 * (seconds * std::f32::consts::TAU * 4.0).cos())
    }
}
fn blend_pixel(a: &image::Rgba<u8>, b: &image::Rgba<u8>, mix: f32) -> ([u8; 3], f32) {
    let t = mix.clamp(0.0, 1.0);
    let aa = a[3] as f32 / 255.0 * (1.0 - t);
    let ba = b[3] as f32 / 255.0 * t;
    let alpha = aa + ba;
    let mut color = [0; 3];
    if alpha > 0.0 {
        for i in 0..3 {
            color[i] = ((a[i] as f32 * aa + b[i] as f32 * ba) / alpha)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
    (color, alpha)
}
#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Peek,
    Blink,
    Thinking,
    Success,
    SuccessWave,
}
#[derive(Clone, Copy)]
struct Preferences {
    animations: bool,
    mascot: bool,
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
        let settings = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .map(|p| p.join("ClayIME/settings.json"))
            .and_then(|p| std::fs::read(p).ok())
            .filter(|b| b.len() < 65536)
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        Preferences {
            animations: system != 0
                && settings
                    .as_ref()
                    .and_then(|s| s["animations"].as_bool())
                    .unwrap_or(true),
            mascot: settings
                .as_ref()
                .and_then(|s| s["mascot"].as_bool())
                .unwrap_or(true),
        }
    })
}
static PEEK: OnceLock<Option<RgbaImage>> = OnceLock::new();
static THINK: OnceLock<Option<RgbaImage>> = OnceLock::new();
static BLINK: OnceLock<Option<RgbaImage>> = OnceLock::new();
static SUCCESS: OnceLock<Option<RgbaImage>> = OnceLock::new();
static WAVE: OnceLock<Option<RgbaImage>> = OnceLock::new();
static WARM_STATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
fn sprite_cell(mood: Mood) -> &'static OnceLock<Option<RgbaImage>> {
    match mood {
        Mood::Peek => &PEEK,
        Mood::Blink => &BLINK,
        Mood::Thinking => &THINK,
        Mood::Success => &SUCCESS,
        Mood::SuccessWave => &WAVE,
    }
}
fn sprite_bytes(mood: Mood) -> &'static [u8] {
    match mood {
        Mood::Peek => include_bytes!("../../assets/mascot/taotao-peek-v1.png"),
        Mood::Blink => include_bytes!("../../assets/mascot/taotao-blink-v1.png"),
        Mood::Thinking => include_bytes!("../../assets/mascot/taotao-thinking-v1.png"),
        Mood::Success => include_bytes!("../../assets/mascot/taotao-success-v1.png"),
        Mood::SuccessWave => include_bytes!("../../assets/mascot/taotao-success-wave-v1.png"),
    }
}
fn decode_sprite(mood: Mood) -> Result<RgbaImage, image::ImageError> {
    let image = image::load_from_memory_with_format(sprite_bytes(mood), image::ImageFormat::Png)?
        .into_rgba8();
    let (mut l, mut t, mut r, mut b) = (image.width(), image.height(), 0, 0);
    let alignment_image = match mood {
        Mood::Blink => Some(
            image::load_from_memory_with_format(sprite_bytes(Mood::Peek), image::ImageFormat::Png)?
                .into_rgba8(),
        ),
        Mood::SuccessWave => Some(
            image::load_from_memory_with_format(
                sprite_bytes(Mood::Success),
                image::ImageFormat::Png,
            )?
            .into_rgba8(),
        ),
        _ => None,
    };
    let bounds_image = alignment_image.as_ref().unwrap_or(&image);
    for (x, y, p) in bounds_image.enumerate_pixels() {
        if p[3] > 24 {
            l = l.min(x);
            t = t.min(y);
            r = r.max(x);
            b = b.max(y);
        }
    }
    let cropped = if r > l && b > t && l < image.width() && t < image.height() {
        image::imageops::crop_imm(
            &image,
            l.saturating_sub(10),
            t.saturating_sub(10),
            (r - l + 21).min(image.width() - l.saturating_sub(10)),
            (b - t + 21).min(image.height() - t.saturating_sub(10)),
        )
        .to_image()
    } else {
        image
    };
    let height = (cropped.height() as f32 * 384.0 / cropped.width() as f32)
        .round()
        .max(1.0) as u32;
    Ok(image::imageops::resize(
        &cropped,
        384,
        height,
        FilterType::Lanczos3,
    ))
}
/// Blocking is deliberately confined to tests/exports and the warmup worker.
fn sprite(mood: Mood) -> &'static RgbaImage {
    sprite_cell(mood)
        .get_or_init(|| decode_sprite(mood).ok())
        .as_ref()
        .expect("validated embedded mascot PNG")
}
fn ready_image(cell: &OnceLock<Option<RgbaImage>>) -> Option<&RgbaImage> {
    cell.get().and_then(Option::as_ref)
}
fn sprite_ready(mood: Mood) -> Option<&'static RgbaImage> {
    ready_image(sprite_cell(mood))
}
fn warmup_pending() -> bool {
    WARM_STATE.load(std::sync::atomic::Ordering::Acquire) == 1
}
fn warm_assets() {
    use std::sync::atomic::Ordering;
    if WARM_STATE
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let mut module = std::ptr::null_mut();
    if unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            warm_assets as *const () as *const u16,
            &mut module,
        )
    } == 0
    {
        WARM_STATE.store(3, Ordering::Release);
        return;
    }
    if std::thread::Builder::new()
        .name("taotao-sprite-warmup".into())
        .spawn(|| {
            let result = std::panic::catch_unwind(|| {
                for mood in [
                    Mood::Peek,
                    Mood::Thinking,
                    Mood::Success,
                    Mood::Blink,
                    Mood::SuccessWave,
                ] {
                    sprite_cell(mood).get_or_init(|| decode_sprite(mood).ok());
                }
            });
            WARM_STATE.store(if result.is_ok() { 2 } else { 3 }, Ordering::Release);
        })
        .is_err()
    {
        WARM_STATE.store(3, Ordering::Release);
    }
}
fn cache_scaled(data: &mut Content, mood: Mood, width: u32) {
    if data
        .sprites
        .iter()
        .any(|(m, w, _)| *m == mood && *w == width)
    {
        return;
    }
    // Never wait for an in-progress OnceLock initializer on a TSF/UI thread.
    let Some(original) = sprite_ready(mood) else {
        return;
    };
    let height = (original.height() as f32 * width as f32 / original.width() as f32)
        .round()
        .max(1.0) as u32;
    if data.sprites.len() >= 10 {
        data.sprites.clear();
    }
    data.sprites.push((
        mood,
        width,
        image::imageops::resize(original, width, height, FilterType::Lanczos3),
    ));
}
struct Content {
    text: String,
    candidates: Vec<String>,
    status: String,
    anchor: Option<(i32, i32)>,
    mood: Mood,
    since: Instant,
    shown: Instant,
    prefs: Preferences,
    scale: f32,
    position: POINT,
    size: SIZE,
    sprites: Vec<(Mood, u32, RgbaImage)>,
    visible: bool,
    highlighted: usize,
    highlight_position: f32,
    input_mode: InputMode,
    mode_hint: bool,
    error_hint: bool,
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
        Self {
            hwnd: std::ptr::null_mut(),
            content: Box::new(Content {
                text: String::new(),
                candidates: vec![],
                status: String::new(),
                anchor: None,
                mood: Mood::Peek,
                since: Instant::now(),
                shown: Instant::now(),
                prefs,
                scale: 1.0,
                position: POINT { x: 0, y: 0 },
                size: SIZE { cx: 0, cy: 0 },
                sprites: vec![],
                visible: false,
                highlighted: 0,
                highlight_position: 0.0,
                input_mode: InputMode::Chinese,
                mode_hint: false,
                error_hint: false,
            }),
        }
    }
    pub fn set_input_mode(&mut self, mode: InputMode) {
        self.content.input_mode = mode;
    }
    pub fn flash_input_mode_hint(&mut self, mode: InputMode) {
        self.content.error_hint = false;
        self.content.input_mode = mode;
        self.content.mode_hint = true;
        self.content.mood = Mood::Peek;
        self.content.since = Instant::now();
        self.content.text = match mode {
            InputMode::Chinese => "已返回中文输入",
            InputMode::English => "英文直输已开启",
            InputMode::Translate => "翻译输入已开启",
        }
        .into();
        self.content.candidates.clear();
        self.reveal();
    }
    #[allow(dead_code)]
    pub fn set_translation_mode(&mut self, enabled: bool) {
        self.set_input_mode(if enabled {
            InputMode::Translate
        } else {
            InputMode::Chinese
        });
    }
    /// Short structural error hint, never an input field or document-text popup.
    pub fn flash_error(&mut self, title: &str, action: &str) {
        self.content.mode_hint = true;
        self.content.error_hint = true;
        self.content.mood = Mood::Peek;
        self.content.since = Instant::now();
        self.content.text = title.into();
        self.content.status = action.into();
        self.content.candidates.clear();
        self.reveal();
    }
    #[allow(dead_code)]
    pub fn flash_mode_hint(&mut self, translation: bool) {
        self.flash_input_mode_hint(if translation {
            InputMode::Translate
        } else {
            InputMode::Chinese
        });
    }
    pub fn set_highlighted(&mut self, index: usize) {
        self.content.highlighted = index;
    }
    pub fn set_anchor(&mut self, x: i32, y: i32) {
        self.content.anchor = Some((x, y));
    }
    pub fn show(&mut self, text: &str, candidates: &[String], status: &str) {
        self.content.error_hint = false;
        self.content.mode_hint = false;
        let mood = if self.content.input_mode == InputMode::Translate
            && status.contains("正在")
            && status.contains("翻译")
        {
            Mood::Thinking
        } else {
            Mood::Peek
        };
        if mood != self.content.mood {
            self.content.mood = mood;
            self.content.since = Instant::now();
        }
        if self.content.candidates != candidates {
            self.content.shown = Instant::now();
        }
        self.content.text = text.into();
        self.content.candidates = candidates.to_vec();
        self.content.status = status.into();
        self.reveal();
    }
    /// One-second non-activating completion badge; contains no input text.
    pub fn flash_success(&mut self) {
        self.content.error_hint = false;
        self.content.mode_hint = false;
        self.content.mood = Mood::Success;
        self.content.since = Instant::now();
        self.content.text = "英文已上屏".into();
        self.content.candidates.clear();
        self.content.status = "".into();
        self.reveal();
    }
    fn reveal(&mut self) {
        unsafe {
            if self.hwnd.is_null() {
                static CLASS: OnceLock<u16> = OnceLock::new();
                let class = wide("TaotaoNativeCandidateV2");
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
                    wc.lpszClassName = class.as_ptr();
                    RegisterClassW(&wc)
                });
                self.hwnd = CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST
                        | WS_EX_TRANSPARENT,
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
            if self.content.prefs.animations
                || self.content.mood == Mood::Success
                || self.content.mode_hint
                || (self.content.prefs.mascot && warmup_pending())
            {
                SetTimer(self.hwnd, 1, 33, Some(frame_timer));
            } else {
                KillTimer(self.hwnd, 1);
            }
        }
    }
    pub fn hide(&mut self) {
        self.content.visible = false;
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
    let point = data.anchor.unwrap_or_else(|| {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        p.y += 24;
        (p.x, p.y)
    });
    let monitor = MonitorFromPoint(
        POINT {
            x: point.0,
            y: point.1,
        },
        MONITOR_DEFAULTTONEAREST,
    );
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
    data.scale = (dx as f32 / 96.0).clamp(0.75, 4.0);
    let s = data.scale;
    let compact = data.mood != Mood::Peek || data.mode_hint;
    let dip_width = if compact {
        340.0
    } else {
        (360.0 + data.candidates.len().min(5) as f32 * 14.0).min(450.0)
    };
    let top = if data.prefs.mascot {
        if compact {
            76.0
        } else {
            96.0
        }
    } else {
        8.0
    };
    let h = if compact { 72.0 } else { 126.0 };
    let width = ((dip_width + 20.0) * s) as i32;
    let height = ((top + h + 16.0) * s) as i32;
    data.size = SIZE {
        cx: width.min((work.right - work.left).max(1)),
        cy: height.min((work.bottom - work.top).max(1)),
    };
    let mut x = point.0 - (10.0 * s) as i32;
    let mut y = point.1 - (top * s) as i32;
    if y + data.size.cy > work.bottom {
        y = point.1 - data.size.cy - (14.0 * s) as i32;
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
        if (data.mood == Mood::Success && data.since.elapsed().as_secs_f32() > 1.15)
            || (data.mode_hint && data.since.elapsed().as_secs_f32() > 1.65)
        {
            data.visible = false;
            KillTimer(hwnd, 1);
            ShowWindow(hwnd, SW_HIDE);
            return;
        }
        render(hwnd, data);
        if !data.prefs.animations
            && data.mood != Mood::Success
            && !data.mode_hint
            && !warmup_pending()
        {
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
        WM_NCHITTEST => HTTRANSPARENT as isize,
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
struct Canvas {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}
impl Canvas {
    fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; (width * height * 4) as usize],
        }
    }
    fn over(&mut self, x: i32, y: i32, color: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        if a == 0 {
            return;
        }
        let i = ((y * self.width + x) * 4) as usize;
        let inv = 255 - a;
        for (channel, c) in [color[2], color[1], color[0]].into_iter().enumerate() {
            self.pixels[i + channel] =
                ((c as u32 * a + self.pixels[i + channel] as u32 * inv + 127) / 255) as u8;
        }
        self.pixels[i + 3] = (a + (self.pixels[i + 3] as u32 * inv + 127) / 255).min(255) as u8;
    }
    fn round(&mut self, rect: [f32; 4], radius: f32, color: [u8; 3], alpha: f32) {
        let [l, t, r, b] = rect;
        let cx = (l + r) * 0.5;
        let cy = (t + b) * 0.5;
        let hx = (r - l) * 0.5 - radius;
        let hy = (b - t) * 0.5 - radius;
        for y in (t.floor() as i32 - 1).max(0)..(b.ceil() as i32 + 1).min(self.height) {
            for x in (l.floor() as i32 - 1).max(0)..(r.ceil() as i32 + 1).min(self.width) {
                let qx = ((x as f32 + 0.5 - cx).abs() - hx).max(0.0);
                let qy = ((y as f32 + 0.5 - cy).abs() - hy).max(0.0);
                let d = (qx * qx + qy * qy).sqrt() - radius;
                self.over(x, y, color, alpha * (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }
    fn sprite(&mut self, image: &RgbaImage, left: i32, top: i32, alpha: f32) {
        for (x, y, p) in image.enumerate_pixels() {
            self.over(
                left + x as i32,
                top + y as i32,
                [p[0], p[1], p[2]],
                p[3] as f32 / 255.0 * alpha,
            );
        }
    }
    fn sprite_mix(
        &mut self,
        a: &RgbaImage,
        b: &RgbaImage,
        left: i32,
        top: i32,
        alpha: f32,
        mix: f32,
    ) {
        for y in 0..a.height().min(b.height()) {
            for x in 0..a.width().min(b.width()) {
                let (color, coverage) = blend_pixel(a.get_pixel(x, y), b.get_pixel(x, y), mix);
                self.over(left + x as i32, top + y as i32, color, coverage * alpha);
            }
        }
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
    // Grayscale coverage at 2x avoids jagged small glyphs on a layered window.
    // ClearType's RGB fringes cannot be safely composited onto transparency.
    let raster_scale = 2;
    let rw = w * raster_scale;
    let rh = h * raster_scale;
    let (dc, bitmap, old, bits) = dib(rw, rh);
    if bits.is_null() {
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        return;
    }
    std::ptr::write_bytes(bits, 0, (rw * rh * 4) as usize);
    let font = CreateFontW(
        -height * raster_scale,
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
    );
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
    for y in 0..h {
        for x in 0..w {
            let mut coverage = 0u32;
            for dy in 0..raster_scale {
                for dx in 0..raster_scale {
                    let i = (((y * raster_scale + dy) * rw + x * raster_scale + dx) * 4) as usize;
                    coverage += mask[i].max(mask[i + 1]).max(mask[i + 2]) as u32;
                }
            }
            canvas.over(l + x, t + y, color, coverage as f32 / (255.0 * 4.0));
        }
    }
    SelectObject(dc, old_font);
    DeleteObject(font);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
}
unsafe fn paint(data: &mut Content) -> Canvas {
    let s = data.scale;
    let p = |v: f32| v * s;
    let pi = |v: f32| (v * s).round() as i32;
    let mut canvas = Canvas::new(data.size.cx, data.size.cy);
    let w = canvas.width as f32;
    let compact = data.mood != Mood::Peek || data.mode_hint;
    let card_top = p(if data.prefs.mascot {
        if compact {
            76.0
        } else {
            96.0
        }
    } else {
        8.0
    });
    let card_bottom = card_top + p(if compact { 72.0 } else { 126.0 });
    let elapsed = data.since.elapsed().as_secs_f32();
    let fade = if data.prefs.animations && (data.mood == Mood::Success || data.mode_hint) {
        let end = if data.mode_hint { 1.65 } else { 1.15 };
        ((end - elapsed) / 0.35).clamp(0.0, 1.0)
    } else {
        1.0
    };
    // Layered soft shadow, then a thin warm border and milk-paper body.
    for spread in (1..=10).rev() {
        let a = (11 - spread) as f32 * 0.0018 * fade;
        let e = p(spread as f32 * 0.65);
        canvas.round(
            [
                p(10.0) - e,
                card_top + p(3.0) - e,
                w - p(10.0) + e,
                card_bottom + p(3.0) + e,
            ],
            p(16.0) + e,
            rgb(99, 58, 36),
            a,
        );
    }
    canvas.round(
        [p(9.0), card_top - p(1.0), w - p(9.0), card_bottom + p(1.0)],
        p(17.0),
        rgb(222, 190, 168),
        fade,
    );
    canvas.round(
        [p(10.0), card_top, w - p(10.0), card_bottom],
        p(16.0),
        rgb(255, 248, 237),
        fade,
    );
    if compact {
        let label = if data.mode_hint {
            data.text.clone()
        } else if data.mood == Mood::Thinking {
            let dots = if data.prefs.animations {
                ((elapsed * 2.5) as usize) % 4
            } else {
                3
            };
            format!("本地翻译中 {}", "·".repeat(dots))
        } else {
            "英文已上屏".into()
        };
        text(
            &mut canvas,
            &label,
            [
                pi(27.0),
                (card_top + p(13.0)) as i32,
                (w - p(115.0)) as i32,
                (card_top + p(43.0)) as i32,
            ],
            pi(19.0),
            rgb(89, 56, 40),
            true,
            DT_LEFT,
        );
        text(
            &mut canvas,
            if data.mode_hint && data.error_hint {
                &data.status
            } else if data.mode_hint {
                match data.input_mode {
                    InputMode::Translate => "Ctrl+Enter 翻译 · Enter 中文 · Esc 退出",
                    InputMode::English => "Shift 中文 · Ctrl+Space 切换 · 不调用模型",
                    InputMode::Chinese => "Shift 英文 · Ctrl+Alt+E 翻译输入",
                }
            } else if data.mood == Mood::Thinking {
                "Ollama 本地 · Esc 取消"
            } else {
                "中文输入，英文表达"
            },
            [
                pi(28.0),
                (card_top + p(45.0)) as i32,
                (w - p(24.0)) as i32,
                (card_top + p(63.0)) as i32,
            ],
            pi(11.0),
            rgb(151, 112, 88),
            false,
            DT_LEFT,
        );
    } else {
        canvas.round(
            [p(26.0), card_top + p(10.0), p(72.0), card_top + p(29.0)],
            p(7.0),
            if data.input_mode == InputMode::Translate {
                rgb(250, 218, 193)
            } else {
                rgb(237, 226, 209)
            },
            0.95,
        );
        text(
            &mut canvas,
            match data.input_mode {
                InputMode::Chinese => "中文",
                InputMode::English => "英文",
                InputMode::Translate => "翻译",
            },
            [
                pi(26.0),
                (card_top + p(9.0)) as i32,
                pi(72.0),
                (card_top + p(30.0)) as i32,
            ],
            pi(11.0),
            rgb(140, 83, 49),
            false,
            DT_CENTER,
        );
        text(
            &mut canvas,
            &data.text,
            [
                pi(84.0),
                (card_top + p(6.0)) as i32,
                (w - p(if data.prefs.mascot { 139.0 } else { 27.0 })) as i32,
                (card_top + p(33.0)) as i32,
            ],
            pi(17.0),
            rgb(82, 54, 39),
            false,
            DT_LEFT,
        );
        canvas.round(
            [p(27.0), card_top + p(36.0), w - p(27.0), card_top + p(37.0)],
            p(0.5),
            rgb(232, 211, 193),
            0.9 * fade,
        );
        let count = data.candidates.len().min(5);
        let row_top = card_top + p(44.0);
        let row_bottom = card_top + p(81.0);
        if count > 0 {
            let slot = (w - p(50.0)) / count as f32;
            let breathe = if data.prefs.animations {
                0.94 + 0.06 * (elapsed * 2.0).sin()
            } else {
                1.0
            };
            let transition = if data.prefs.animations {
                (data.shown.elapsed().as_secs_f32() / 0.12).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let highlighted = data.highlighted.min(count - 1);
            data.highlight_position = data.highlight_position.clamp(0.0, (count - 1) as f32);
            data.highlight_position = if data.prefs.animations {
                data.highlight_position + (highlighted as f32 - data.highlight_position) * 0.32
            } else {
                highlighted as f32
            };
            let highlight_left = p(25.0) + slot * data.highlight_position;
            canvas.round(
                [
                    highlight_left,
                    row_top,
                    w.min(highlight_left + slot - p(5.0)),
                    row_bottom,
                ],
                p(12.0),
                rgb(255, 209, 177),
                0.82 * breathe * transition * fade,
            );
            for (index, candidate) in data.candidates.iter().take(5).enumerate() {
                let left = p(28.0) + index as f32 * slot;
                text(
                    &mut canvas,
                    &format!("{} {}", index + 1, candidate),
                    [
                        left as i32,
                        row_top as i32,
                        (left + slot - p(8.0)) as i32,
                        row_bottom as i32,
                    ],
                    pi(20.0),
                    if index == highlighted {
                        rgb(166, 74, 39)
                    } else {
                        rgb(81, 55, 42)
                    },
                    index == highlighted,
                    DT_CENTER,
                );
            }
        } else {
            text(
                &mut canvas,
                "中文草稿已就绪",
                [
                    pi(28.0),
                    row_top as i32,
                    (w - p(28.0)) as i32,
                    row_bottom as i32,
                ],
                pi(18.0),
                rgb(116, 78, 55),
                false,
                DT_LEFT,
            );
        }
        canvas.round(
            [p(27.0), card_top + p(91.0), w - p(27.0), card_top + p(92.0)],
            p(0.5),
            rgb(225, 201, 180),
            0.9 * fade,
        );
        text(
            &mut canvas,
            visible_footer(data.input_mode, &data.status),
            [
                pi(28.0),
                (card_top + p(96.0)) as i32,
                (w - p(26.0)) as i32,
                (card_top + p(120.0)) as i32,
            ],
            pi(12.0),
            rgb(114, 81, 59),
            false,
            DT_LEFT,
        );
    }
    if data.prefs.mascot {
        let sprite_width = pi(if compact { 120.0 } else { 128.0 }).max(1) as u32;
        let frame_mood = if data.mood == Mood::Peek
            && data.prefs.animations
            && (elapsed % 4.2) > 3.80
            && (elapsed % 4.2) < 3.94
        {
            Mood::Blink
        } else {
            data.mood
        };
        cache_scaled(data, frame_mood, sprite_width);
        if data.mood == Mood::Success && data.prefs.animations {
            cache_scaled(data, Mood::SuccessWave, sprite_width);
        }
        if let Some((_, _, image)) = data
            .sprites
            .iter()
            .find(|(m, width, _)| *m == frame_mood && *width == sprite_width)
        {
            let bob = if data.prefs.animations {
                (elapsed * if compact { 3.8 } else { 2.0 }).sin()
                    * p(if compact { 2.0 } else { 1.2 })
            } else {
                0.0
            };
            let left = canvas.width - image.width() as i32 - pi(20.0);
            let bottom = card_top + p(if compact { 35.0 } else { 16.0 });
            let y = (bottom - image.height() as f32 + bob).max(p(4.0)).round() as i32;
            if data.mood == Mood::Success && data.prefs.animations {
                if let Some((_, _, wave)) = data
                    .sprites
                    .iter()
                    .find(|(m, width, _)| *m == Mood::SuccessWave && *width == sprite_width)
                {
                    canvas.sprite_mix(image, wave, left, y, fade, wave_mix(elapsed));
                } else {
                    canvas.sprite(image, left, y, fade);
                }
            } else {
                canvas.sprite(image, left, y, fade);
            }
        }
    }
    if fade < 1.0 {
        for pixel in canvas.pixels.chunks_exact_mut(4) {
            for c in pixel {
                *c = (*c as f32 * fade) as u8;
            }
        }
    }
    canvas
}
unsafe fn render(hwnd: HWND, data: &mut Content) {
    let canvas = paint(data);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn premultiplied_over() {
        let mut c = Canvas::new(1, 1);
        c.over(0, 0, [255, 0, 0], 0.5);
        assert_eq!(c.pixels, [0, 0, 128, 128]);
        c.over(0, 0, [0, 0, 255], 0.5);
        assert_eq!(c.pixels, [128, 0, 64, 192]);
    }
    #[test]
    fn assets_have_real_alpha() {
        let s = sprite(Mood::Peek);
        assert!(s.pixels().any(|p| p[3] == 0));
        assert!(s.pixels().any(|p| p[3] > 240));
    }
}

/// Skin-only raster QA. Uses exactly the live candidate renderer; not a TSF test.
pub fn export_skin_preview(path: &std::path::Path, mode: &str, scale: f32) -> Result<(), String> {
    let mut ui = CandidateUi::new();
    let data = &mut ui.content;
    data.scale = scale.clamp(0.75, 4.0);
    data.prefs = Preferences {
        animations: false,
        mascot: true,
    };
    data.mood = match mode {
        "thinking" => Mood::Thinking,
        "success" => Mood::Success,
        _ => Mood::Peek,
    };
    data.input_mode = match mode {
        "chinese" => InputMode::Chinese,
        "english" => InputMode::English,
        _ => InputMode::Translate,
    };
    data.mode_hint = matches!(mode, "hint" | "english");
    data.text = if data.mode_hint {
        if data.input_mode == InputMode::English {
            "英文直输已开启"
        } else {
            "翻译输入已开启"
        }
    } else {
        "ni"
    }
    .into();
    data.candidates = vec!["你".into(), "呢".into(), "妮".into()];
    data.status = "空格选词".into();
    data.size = SIZE {
        cx: ((if data.mood == Mood::Peek && !data.mode_hint {
            422.0
        } else {
            360.0
        }) * data.scale) as i32,
        cy: ((if data.mood == Mood::Peek && !data.mode_hint {
            238.0
        } else {
            164.0
        }) * data.scale) as i32,
    };
    let _ = sprite(data.mood);
    let canvas = unsafe { paint(data) };
    let mut rgba = Vec::with_capacity(canvas.pixels.len());
    for pixel in canvas.pixels.chunks_exact(4) {
        let a = pixel[3] as u32;
        for c in [pixel[2], pixel[1], pixel[0]] {
            rgba.push(if a == 0 {
                0
            } else {
                ((c as u32 * 255 + a / 2) / a).min(255) as u8
            });
        }
        rgba.push(a as u8);
    }
    image::save_buffer_with_format(
        path,
        &rgba,
        canvas.width as u32,
        canvas.height as u32,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .map_err(|e| e.to_string())
}

/// Six-second animation from the live paint() path, composited on warm paper.
/// Native rendering / PNG keep full alpha; the GIF matte avoids noisy binary-alpha edges.
pub fn export_skin_animation(path: &std::path::Path) -> Result<(), String> {
    use image::{
        codecs::gif::{GifEncoder, Repeat},
        Delay, Frame,
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = GifEncoder::new_with_speed(std::io::BufWriter::new(file), 15);
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|e| e.to_string())?;
    let mut ui = CandidateUi::new();
    let data = &mut ui.content;
    data.scale = 1.0;
    data.prefs = Preferences {
        animations: true,
        mascot: true,
    };
    data.size = SIZE { cx: 460, cy: 246 };

    for mood in [
        Mood::Peek,
        Mood::Blink,
        Mood::Thinking,
        Mood::Success,
        Mood::SuccessWave,
    ] {
        let _ = sprite(mood);
    }
    for frame in 0..140 {
        let seconds = frame as f32 * 0.04;
        let (mood, local) = if seconds < 2.4 {
            (Mood::Peek, seconds + 3.25)
        } else if seconds < 4.4 {
            (Mood::Thinking, seconds - 2.4)
        } else {
            (Mood::Success, seconds - 4.4)
        };
        data.input_mode = if seconds < 0.8 {
            InputMode::Chinese
        } else if seconds < 1.6 {
            InputMode::English
        } else {
            InputMode::Translate
        };
        data.mode_hint = data.input_mode == InputMode::English;
        data.mood = mood;
        data.since = Instant::now()
            - std::time::Duration::from_secs_f32(if data.mode_hint {
                seconds - 0.8
            } else {
                local
            });
        data.shown = Instant::now() - std::time::Duration::from_secs(1);
        data.text = if data.input_mode == InputMode::English {
            "英文直输已开启"
        } else if mood == Mood::Peek {
            "ni"
        } else {
            "我稍后发给你"
        }
        .into();
        data.candidates = if mood == Mood::Peek && data.input_mode != InputMode::English {
            vec!["你".into(), "呢".into(), "妮".into()]
        } else {
            vec![]
        };
        data.highlighted = if seconds > 1.2 { 1 } else { 0 };
        let _ = sprite(data.mood);
        let canvas = unsafe { paint(data) };
        let mut rgba = Vec::with_capacity(canvas.pixels.len());
        for pixel in canvas.pixels.chunks_exact(4) {
            let inverse = 255 - pixel[3] as u32;
            for (c, matte) in [pixel[2], pixel[1], pixel[0]]
                .into_iter()
                .zip([246u32, 239, 229])
            {
                rgba.push((c as u32 + (matte * inverse + 127) / 255).min(255) as u8);
            }
            rgba.push(255);
        }
        let buffer = RgbaImage::from_raw(canvas.width as u32, canvas.height as u32, rgba)
            .ok_or("invalid animation buffer")?;
        encoder
            .encode_frame(Frame::from_parts(
                buffer,
                0,
                0,
                Delay::from_numer_denom_ms(40, 1),
            ))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod animation_tests {
    use super::*;
    #[test]
    fn default_mode_never_advertises_enter_to_translate() {
        assert_eq!(
            mode_footer(InputMode::Chinese),
            "中文 · Shift 英文 · Ctrl+Alt+E 翻译"
        );
        assert_eq!(
            mode_footer(InputMode::Translate),
            "中→EN · Ctrl+Enter 翻译 · Enter 中文"
        );
        assert_eq!(
            visible_footer(InputMode::Chinese, "空格选词"),
            mode_footer(InputMode::Chinese)
        );
        assert_eq!(
            visible_footer(InputMode::Translate, "本机翻译超时，请重试"),
            "本机翻译超时，请重试"
        );
        assert_eq!(
            visible_footer(InputMode::Chinese, "中文引擎不可用"),
            "中文引擎不可用"
        );
    }
    #[test]
    fn transparent_colors_do_not_bleed_when_crossfading() {
        let a = image::Rgba([255, 0, 0, 255]);
        let b = image::Rgba([0, 0, 255, 0]);
        let (color, alpha) = blend_pixel(&a, &b, 0.5);
        assert_eq!(color, [255, 0, 0]);
        assert!((alpha - 0.5).abs() < 0.001);
    }
    #[test]
    fn bounded_animation_envelope() {
        assert_eq!(wave_mix(0.0), 0.0);
        assert_eq!(wave_mix(0.75), 0.0);
        assert_eq!(wave_mix(20.0), 0.0);
        for n in 0..100 {
            assert!((0.0..=1.0).contains(&wave_mix(n as f32 / 100.0)));
        }
    }
    #[test]
    fn drawing_preserves_premultiplication_and_bounds() {
        let mut c = Canvas::new(32, 24);
        c.round([3.0, 3.0, 29.0, 21.0], 5.0, [255, 200, 120], 0.9);
        c.over(-1, 0, [255, 255, 255], 1.0);
        c.over(32, 0, [255, 255, 255], 1.0);
        for p in c.pixels.chunks_exact(4) {
            assert!(p[..3].iter().all(|v| *v <= p[3]));
        }
        assert_eq!(&c.pixels[..4], &[0, 0, 0, 0]);
    }
    #[test]
    fn animation_frames_share_alignment_and_small_runtime_cache() {
        let peek = sprite(Mood::Peek);
        let blink = sprite(Mood::Blink);
        assert_eq!(peek.dimensions(), blink.dimensions());
        let success = sprite(Mood::Success);
        let wave = sprite(Mood::SuccessWave);
        assert_eq!(success.dimensions(), wave.dimensions());
        for mood in [
            Mood::Peek,
            Mood::Blink,
            Mood::Thinking,
            Mood::Success,
            Mood::SuccessWave,
        ] {
            assert_eq!(sprite(mood).width(), 384);
        }
    }
    #[test]
    fn runtime_lookup_does_not_wait_for_a_decoder() {
        let cell = std::sync::Arc::new(OnceLock::new());
        let worker_cell = cell.clone();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            worker_cell.get_or_init(|| {
                started_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                Some(RgbaImage::new(1, 1))
            });
        });
        started_rx.recv().unwrap();
        let before = Instant::now();
        assert!(ready_image(&cell).is_none());
        assert!(before.elapsed() < std::time::Duration::from_millis(25));
        release_tx.send(()).unwrap();
        worker.join().unwrap();
        assert!(ready_image(&cell).is_some());
    }
}
