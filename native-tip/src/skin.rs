//! Pure candidate-strip renderer: content-measured layout, cached layers and the
//! mascot animation. No Win32 in this file: the window (candidate_ui.rs) supplies
//! a GDI `TextRaster`, and the same paint path can be rendered off-Windows for
//! visual review. Pixels are premultiplied BGRA.
use image::{imageops::FilterType, RgbaImage};
use std::{
    sync::{
        atomic::{AtomicU8, Ordering},
        OnceLock,
    },
    time::Instant,
};

// Warm cream paper, terracotta accent.
const INK: [u8; 3] = [74, 49, 36];
const INK_SOFT: [u8; 3] = [128, 96, 76];
const INK_FAINT: [u8; 3] = [164, 132, 110];
const ACCENT: [u8; 3] = [178, 80, 36];
const NOTICE: [u8; 3] = [176, 64, 30];
const PAPER: [u8; 3] = [255, 249, 240];
const EDGE: [u8; 3] = [226, 200, 178];
const PILL: [u8; 3] = [255, 219, 194];
const SHADOW: [u8; 3] = [99, 58, 36];
const CHIP_ZH: [u8; 3] = [240, 229, 212];
const CHIP_TR: [u8; 3] = [252, 216, 190];

// Geometry in DIPs (scaled by monitor DPI).
const MARGIN: f32 = 10.0; // transparent space for the soft shadow
const PAD_X: f32 = 14.0;
const PAD_Y: f32 = 9.0;
const ROW1_H: f32 = 22.0;
const ROW2_H: f32 = 34.0;
const ROW3_H: f32 = 18.0;
const ROW_GAP: f32 = 3.0;
const TITLE_H: f32 = 24.0;
const SUB_H: f32 = 18.0;
const PREEDIT_PX: f32 = 15.0;
const CAND_PX: f32 = 19.0;
const LABEL_PX: f32 = 12.0;
const HINT_PX: f32 = 12.0;
const CHIP_PX: f32 = 11.0;
const TITLE_PX: f32 = 16.0;
const CELL_PAD: f32 = 9.0;
const CELL_GAP: f32 = 2.0;
const LABEL_GAP: f32 = 4.0;
const MAX_CAND_TEXT: f32 = 300.0;
const ARROWS_W: f32 = 34.0;
const SPRITE_W: f32 = 64.0;
const SPRITE_W_COMPACT: f32 = 58.0;
const SPRITE_ASPECT: f32 = 0.9; // tallest frame h/w, used to reserve space
const SPRITE_REST: f32 = 0.17; // part of the sprite height resting on the card
const MIN_CARD_W: f32 = 236.0;
const MIN_COMPACT_W: f32 = 210.0;
const MAX_CARD_W: f32 = 760.0;
const HINT_SECONDS: f32 = 1.65;
const ERROR_SECONDS: f32 = 3.2;
const SUCCESS_SECONDS: f32 = 1.15;

/// Text backend: GDI on Windows; any rasterizer for previews.
pub trait TextRaster {
    /// Advance width in pixels of `value` at a `px` pixel em height.
    fn measure(&mut self, value: &str, px: i32, bold: bool) -> i32;
    /// Draw `value` vertically centred in `rect` (left or centre aligned).
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        canvas: &mut Canvas,
        value: &str,
        rect: [i32; 4],
        px: i32,
        color: [u8; 3],
        bold: bool,
        center: bool,
    );
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputMode {
    #[default]
    Chinese,
    English,
    Translate,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mood {
    Peek,
    Blink,
    Thinking,
    Success,
    SuccessWave,
}
#[derive(Clone, Copy)]
pub struct Preferences {
    pub animations: bool,
    pub mascot: bool,
}

pub fn wave_mix(seconds: f32) -> f32 {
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

// ---------------------------------------------------------------- sprites
static PEEK: OnceLock<Option<RgbaImage>> = OnceLock::new();
static THINK: OnceLock<Option<RgbaImage>> = OnceLock::new();
static BLINK: OnceLock<Option<RgbaImage>> = OnceLock::new();
static SUCCESS: OnceLock<Option<RgbaImage>> = OnceLock::new();
static WAVE: OnceLock<Option<RgbaImage>> = OnceLock::new();
/// 0 = idle, 1 = decoding, 2 = ready, 3 = failed.
pub static WARM_STATE: AtomicU8 = AtomicU8::new(0);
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
/// Blocking decode: only for tests, exports and the warm-up worker.
pub fn sprite(mood: Mood) -> &'static RgbaImage {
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
pub fn warmup_pending() -> bool {
    WARM_STATE.load(Ordering::Acquire) == 1
}
/// Decode all frames on a background thread. The caller pins its module first.
pub fn warm_sprites_in_background() {
    if WARM_STATE
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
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

// ----------------------------------------------------------------- canvas
#[derive(Clone)]
pub struct Canvas {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}
impl Canvas {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; (width.max(0) * height.max(0) * 4) as usize],
        }
    }
    pub fn over(&mut self, x: i32, y: i32, color: [u8; 3], alpha: f32) {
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
    /// Premultiplied source-over of a same-sized layer.
    fn composite(&mut self, layer: &Canvas) {
        if layer.width != self.width || layer.height != self.height {
            return;
        }
        for (dst, src) in self
            .pixels
            .chunks_exact_mut(4)
            .zip(layer.pixels.chunks_exact(4))
        {
            let inv = 255 - src[3] as u32;
            if inv == 255 {
                continue;
            }
            for c in 0..4 {
                dst[c] = (src[c] as u32 + (dst[c] as u32 * inv + 127) / 255).min(255) as u8;
            }
        }
    }
    fn round(&mut self, rect: [f32; 4], radius: f32, color: [u8; 3], alpha: f32) {
        let [l, t, r, b] = rect;
        let radius = radius.min((r - l) * 0.5).min((b - t) * 0.5).max(0.0);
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
    #[allow(clippy::too_many_arguments)]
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
    fn scale_alpha(&mut self, fade: f32) {
        if fade >= 1.0 {
            return;
        }
        for c in self.pixels.iter_mut() {
            *c = (*c as f32 * fade) as u8;
        }
    }
    /// Straight-alpha RGBA, for PNG export.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(self.pixels.len());
        for pixel in self.pixels.chunks_exact(4) {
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
        rgba
    }
}

// --------------------------------------------------------------- geometry
#[derive(Clone, Default)]
struct Cell {
    left: f32,
    width: f32,
    label_w: f32,
    text: String,
}
#[derive(Clone, Default)]
struct Geometry {
    compact: bool,
    width: i32,
    height: i32,
    card: [f32; 4],
    chip: [f32; 4],
    chip_text: &'static str,
    preedit: String,
    row1: (f32, f32),
    row2: (f32, f32),
    row3: (f32, f32),
    cells: Vec<Cell>,
    arrows_left: Option<f32>,
    hint: String,
    subtitle: String,
    sprite_w: u32,
}

fn fit(
    raster: &mut dyn TextRaster,
    value: &str,
    px: i32,
    bold: bool,
    max_w: f32,
    keep_tail: bool,
) -> String {
    if raster.measure(value, px, bold) as f32 <= max_w {
        return value.into();
    }
    let chars: Vec<char> = value.chars().collect();
    let build = |n: usize| -> String {
        if keep_tail {
            format!("…{}", chars[chars.len() - n..].iter().collect::<String>())
        } else {
            format!("{}…", chars[..n].iter().collect::<String>())
        }
    };
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if raster.measure(&build(mid), px, bold) as f32 <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    build(lo)
}
fn shorten(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        value.into()
    } else {
        let mut s: String = value.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

// ------------------------------------------------------------------- skin
pub struct Skin {
    pub text: String,
    pub candidates: Vec<String>,
    pub status: String,
    pub raw_preview: String,
    pub mood: Mood,
    pub since: Instant,
    pub prefs: Preferences,
    pub scale: f32,
    pub highlighted: usize,
    pub highlight_position: f32,
    pub has_prev_page: bool,
    pub has_next_page: bool,
    pub input_mode: InputMode,
    pub mode_hint: bool,
    pub error_hint: bool,
    revision: u64,
    geom: Geometry,
    sprites: Vec<(Mood, u32, RgbaImage)>,
    layer_a: Option<(u64, String, Canvas)>,
    layer_b: Option<(u64, Canvas)>,
}

impl Skin {
    pub fn new(prefs: Preferences) -> Self {
        Self {
            text: String::new(),
            candidates: vec![],
            status: String::new(),
            raw_preview: String::new(),
            mood: Mood::Peek,
            since: Instant::now(),
            prefs,
            scale: 1.0,
            highlighted: 0,
            highlight_position: 0.0,
            has_prev_page: false,
            has_next_page: false,
            input_mode: InputMode::Chinese,
            mode_hint: false,
            error_hint: false,
            revision: 0,
            geom: Geometry::default(),
            sprites: vec![],
            layer_a: None,
            layer_b: None,
        }
    }
    pub fn compact(&self) -> bool {
        self.mood != Mood::Peek || self.mode_hint
    }
    fn hold_seconds(&self) -> Option<f32> {
        if self.mode_hint {
            Some(if self.error_hint {
                ERROR_SECONDS
            } else {
                HINT_SECONDS
            })
        } else if self.mood == Mood::Success {
            Some(SUCCESS_SECONDS)
        } else {
            None
        }
    }
    /// A transient hint/success badge has finished and should be hidden.
    pub fn expired(&self) -> bool {
        self.hold_seconds()
            .is_some_and(|end| self.since.elapsed().as_secs_f32() > end)
    }
    /// Whether the window needs a frame timer at all.
    pub fn needs_frames(&self) -> bool {
        self.prefs.animations
            || self.hold_seconds().is_some()
            || self.mood == Mood::Thinking
            || (self.prefs.mascot && warmup_pending())
    }
    fn fade(&self) -> f32 {
        match self.hold_seconds() {
            Some(end) if self.prefs.animations => {
                ((end - self.since.elapsed().as_secs_f32()) / 0.35).clamp(0.0, 1.0)
            }
            _ => 1.0,
        }
    }
    fn title(&self) -> String {
        if self.mode_hint {
            return self.text.clone();
        }
        match self.mood {
            Mood::Thinking => {
                let seconds = self.since.elapsed().as_secs();
                if seconds >= 1 {
                    format!("本地翻译中 · {seconds}s")
                } else {
                    "本地翻译中".into()
                }
            }
            _ => "英文已上屏".into(),
        }
    }
    fn subtitle(&self) -> String {
        if self.mode_hint && self.error_hint {
            self.status.clone()
        } else if self.mode_hint {
            match self.input_mode {
                InputMode::Translate => "输入中文，Ctrl+Enter 译成英文 · Esc 退出",
                InputMode::English => "字母原样输入 · Shift 切回中文",
                InputMode::Chinese => "Shift 切英文 · 拼音时 Ctrl+Enter 直接译英",
            }
            .into()
        } else if self.mood == Mood::Thinking {
            "Ollama 本地模型 · Esc 停止并保留中文".into()
        } else {
            String::new()
        }
    }
    fn hint(&self) -> String {
        if !self.status.is_empty() {
            return self.status.clone();
        }
        match self.input_mode {
            InputMode::Translate if self.candidates.is_empty() => {
                "Ctrl+Enter 译成英文 · Enter 中文上屏 · Esc 取消".into()
            }
            InputMode::Translate => "空格选词 · Ctrl+Enter 译成英文 · Enter 原样上屏".into(),
            _ if self.candidates.is_empty() => "Enter 上屏 · Esc 取消".into(),
            _ if self.raw_preview.is_empty() => "空格选词 · Ctrl+Enter 译成英文".into(),
            _ => format!(
                "空格选词 · Enter 输出 {} · Ctrl+Enter 译英",
                shorten(&self.raw_preview, 14)
            ),
        }
    }

    /// Measure content and return the window size in pixels. `max_width` is the
    /// usable monitor width. Invalidates cached layers.
    pub fn layout(&mut self, raster: &mut dyn TextRaster, max_width: i32) -> (i32, i32) {
        self.revision = self.revision.wrapping_add(1);
        let s = self.scale;
        let p = |v: f32| v * s;
        let px = |v: f32| (v * s).round() as i32;
        let compact = self.compact();
        let mascot = self.prefs.mascot;
        let sprite_w = p(if compact { SPRITE_W_COMPACT } else { SPRITE_W }).round();
        let top_space = if mascot {
            (sprite_w * SPRITE_ASPECT * (1.0 - SPRITE_REST) + p(4.0)).ceil()
        } else {
            p(6.0).ceil()
        };
        let mascot_reserve = if mascot { sprite_w + p(14.0) } else { 0.0 };
        let max_card = (max_width as f32 - 2.0 * p(MARGIN))
            .min(p(MAX_CARD_W))
            .max(p(160.0));
        let mut g = Geometry {
            compact,
            sprite_w: sprite_w.max(1.0) as u32,
            ..Default::default()
        };
        let (card_w, card_h);
        if compact {
            let title_probe = if self.mood == Mood::Thinking && !self.mode_hint {
                "本地翻译中 · 88s".to_string()
            } else {
                self.title()
            };
            let title_w = raster.measure(&title_probe, px(TITLE_PX), true) as f32;
            let subtitle = self.subtitle();
            let sub_w = raster.measure(&subtitle, px(HINT_PX), false) as f32;
            card_w = ((title_w + mascot_reserve).max(sub_w) + 2.0 * p(PAD_X))
                .clamp(p(MIN_COMPACT_W).min(max_card), max_card);
            card_h = p(PAD_Y * 2.0 + TITLE_H + 2.0 + SUB_H);
            g.subtitle = fit(
                raster,
                &subtitle,
                px(HINT_PX),
                false,
                card_w - 2.0 * p(PAD_X),
                false,
            );
        } else {
            g.chip_text = match self.input_mode {
                InputMode::Chinese => "中",
                InputMode::English => "英",
                InputMode::Translate => "中→英",
            };
            let chip_w = raster.measure(g.chip_text, px(CHIP_PX), false) as f32 + p(12.0);
            let preedit_w = raster.measure(&self.text, px(PREEDIT_PX), false) as f32;
            let row1_w = chip_w + p(8.0) + preedit_w + mascot_reserve;
            let paging = self.has_prev_page || self.has_next_page;
            let mut cells = Vec::new();
            let mut row2_w = 0.0;
            for (index, candidate) in self.candidates.iter().take(9).enumerate() {
                let label = (index + 1).to_string();
                let label_w = raster.measure(&label, px(LABEL_PX), false) as f32;
                let text = fit(
                    raster,
                    candidate,
                    px(CAND_PX),
                    false,
                    p(MAX_CAND_TEXT),
                    false,
                );
                let text_w = raster.measure(&text, px(CAND_PX), false) as f32;
                let width = p(CELL_PAD) * 2.0 + label_w + p(LABEL_GAP) + text_w;
                row2_w += width + if index > 0 { p(CELL_GAP) } else { 0.0 };
                cells.push(Cell {
                    left: 0.0,
                    width,
                    label_w,
                    text,
                });
            }
            if paging {
                row2_w += p(ARROWS_W);
            }
            let hint = self.hint();
            let hint_w = raster.measure(&hint, px(HINT_PX), false) as f32;
            card_w = (row1_w.max(row2_w).max(hint_w) + 2.0 * p(PAD_X))
                .clamp(p(MIN_CARD_W).min(max_card), max_card);
            // Without candidates (finished draft, error) the candidate row collapses.
            let row2_h = if cells.is_empty() {
                0.0
            } else {
                ROW_GAP + ROW2_H
            };
            card_h = p(PAD_Y * 2.0 + ROW1_H + row2_h + ROW_GAP + ROW3_H);
            let inner = card_w - 2.0 * p(PAD_X);
            // Too many long candidates for the monitor: shorten the widest ones.
            let mut guard = 0;
            while row2_w > inner && guard < 64 {
                guard += 1;
                let Some(widest) =
                    (0..cells.len()).max_by(|a, b| cells[*a].width.total_cmp(&cells[*b].width))
                else {
                    break;
                };
                let cell = &mut cells[widest];
                let text_w = cell.width - p(CELL_PAD) * 2.0 - cell.label_w - p(LABEL_GAP);
                let target = (text_w - (row2_w - inner)).max(text_w * 0.7).max(p(24.0));
                let fitted = fit(raster, &cell.text, px(CAND_PX), false, target, false);
                let new_w = raster.measure(&fitted, px(CAND_PX), false) as f32;
                let delta = text_w - new_w;
                if delta <= 0.5 {
                    break;
                }
                cell.text = fitted;
                cell.width -= delta;
                row2_w -= delta;
            }
            let mut x = p(MARGIN) + p(PAD_X) - p(CELL_PAD);
            for cell in cells.iter_mut() {
                cell.left = x;
                x += cell.width + p(CELL_GAP);
            }
            g.cells = cells;
            g.arrows_left = paging.then(|| p(MARGIN) + card_w - p(PAD_X) - p(ARROWS_W));
            g.preedit = fit(
                raster,
                &self.text,
                px(PREEDIT_PX),
                false,
                inner - chip_w - p(8.0) - mascot_reserve,
                true,
            );
            g.hint = fit(raster, &hint, px(HINT_PX), false, inner, false);
            let card_top = top_space;
            let row1_top = card_top + p(PAD_Y);
            g.row1 = (row1_top, row1_top + p(ROW1_H));
            g.row2 = if g.cells.is_empty() {
                (g.row1.1, g.row1.1)
            } else {
                (g.row1.1 + p(ROW_GAP), g.row1.1 + p(ROW_GAP) + p(ROW2_H))
            };
            g.row3 = (g.row2.1 + p(ROW_GAP), g.row2.1 + p(ROW_GAP) + p(ROW3_H));
            let chip_left = p(MARGIN) + p(PAD_X);
            let chip_mid = (g.row1.0 + g.row1.1) * 0.5;
            g.chip = [
                chip_left,
                chip_mid - p(9.0),
                chip_left + chip_w,
                chip_mid + p(9.0),
            ];
        }
        g.card = [p(MARGIN), top_space, p(MARGIN) + card_w, top_space + card_h];
        g.width = (card_w + 2.0 * p(MARGIN)).ceil() as i32;
        g.height = (top_space + card_h + p(MARGIN)).ceil() as i32;
        let size = (g.width, g.height);
        self.geom = g;
        size
    }

    /// Vertical offset of the card's top edge inside the window, in pixels.
    pub fn card_top(&self) -> i32 {
        self.geom.card[1].round() as i32
    }
    pub fn card_bottom(&self) -> i32 {
        self.geom.card[3].round() as i32
    }
    pub fn content_left(&self) -> i32 {
        (self.geom.card[0] + PAD_X * self.scale).round() as i32
    }

    fn paint_card(&self, canvas: &mut Canvas) {
        let s = self.scale;
        let p = |v: f32| v * s;
        let [l, t, r, b] = self.geom.card;
        for spread in (1..=10).rev() {
            let a = (11 - spread) as f32 * 0.0019;
            let e = p(spread as f32 * 0.65);
            canvas.round(
                [l - e, t + p(3.0) - e, r + e, b + p(3.0) + e],
                p(14.0) + e,
                SHADOW,
                a,
            );
        }
        canvas.round(
            [l - p(1.0), t - p(1.0), r + p(1.0), b + p(1.0)],
            p(15.0),
            EDGE,
            1.0,
        );
        canvas.round([l, t, r, b], p(14.0), PAPER, 1.0);
    }

    fn paint_base(&self, raster: &mut dyn TextRaster, title: &str) -> Canvas {
        let s = self.scale;
        let p = |v: f32| v * s;
        let px = |v: f32| (v * s).round() as i32;
        let g = &self.geom;
        let mut canvas = Canvas::new(g.width, g.height);
        self.paint_card(&mut canvas);
        let [l, t, r, _] = g.card;
        let left = (l + p(PAD_X)) as i32;
        let right = (r - p(PAD_X)) as i32;
        if g.compact {
            let title_top = t + p(PAD_Y);
            raster.draw(
                &mut canvas,
                title,
                [
                    left,
                    title_top as i32,
                    right,
                    (title_top + p(TITLE_H)) as i32,
                ],
                px(TITLE_PX),
                INK,
                true,
                false,
            );
            let sub_top = title_top + p(TITLE_H + 2.0);
            raster.draw(
                &mut canvas,
                &g.subtitle,
                [left, sub_top as i32, right, (sub_top + p(SUB_H)) as i32],
                px(HINT_PX),
                if self.error_hint { NOTICE } else { INK_SOFT },
                false,
                false,
            );
            return canvas;
        }
        let translate = self.input_mode == InputMode::Translate;
        canvas.round(
            g.chip,
            p(6.0),
            if translate { CHIP_TR } else { CHIP_ZH },
            1.0,
        );
        let [cl, ct, cr, cb] = g.chip;
        raster.draw(
            &mut canvas,
            g.chip_text,
            [cl as i32, ct as i32, cr as i32, cb as i32],
            px(CHIP_PX),
            if translate { ACCENT } else { INK_SOFT },
            false,
            true,
        );
        raster.draw(
            &mut canvas,
            &g.preedit,
            [
                (cr + p(8.0)) as i32,
                g.row1.0 as i32,
                right,
                g.row1.1 as i32,
            ],
            px(PREEDIT_PX),
            INK_SOFT,
            false,
            false,
        );
        if let Some(arrows) = g.arrows_left {
            let half = p(ARROWS_W) * 0.5;
            for (index, (glyph, enabled)) in [("‹", self.has_prev_page), ("›", self.has_next_page)]
                .into_iter()
                .enumerate()
            {
                let x = arrows + half * index as f32;
                raster.draw(
                    &mut canvas,
                    glyph,
                    [
                        x as i32,
                        g.row2.0 as i32,
                        (x + half) as i32,
                        g.row2.1 as i32,
                    ],
                    px(CAND_PX),
                    if enabled { INK_SOFT } else { EDGE },
                    false,
                    true,
                );
            }
        }
        canvas.round(
            [
                l + p(PAD_X),
                g.row3.0 - p(1.5),
                r - p(PAD_X),
                g.row3.0 - p(0.5),
            ],
            p(0.5),
            EDGE,
            0.7,
        );
        raster.draw(
            &mut canvas,
            &g.hint,
            [left, g.row3.0 as i32, right, g.row3.1 as i32],
            px(HINT_PX),
            if self.status.is_empty() {
                INK_FAINT
            } else {
                NOTICE
            },
            false,
            false,
        );
        canvas
    }

    fn paint_candidates(&self, raster: &mut dyn TextRaster) -> Canvas {
        let s = self.scale;
        let p = |v: f32| v * s;
        let px = |v: f32| (v * s).round() as i32;
        let g = &self.geom;
        let mut canvas = Canvas::new(g.width, g.height);
        let highlighted = self.highlighted.min(g.cells.len().saturating_sub(1));
        for (index, cell) in g.cells.iter().enumerate() {
            let selected = index == highlighted;
            let label_left = cell.left + p(CELL_PAD);
            raster.draw(
                &mut canvas,
                &(index + 1).to_string(),
                [
                    label_left as i32,
                    g.row2.0 as i32,
                    (label_left + cell.label_w + p(1.0)) as i32,
                    g.row2.1 as i32,
                ],
                px(LABEL_PX),
                if selected { ACCENT } else { INK_FAINT },
                false,
                false,
            );
            let text_left = label_left + cell.label_w + p(LABEL_GAP);
            raster.draw(
                &mut canvas,
                &cell.text,
                [
                    text_left as i32,
                    g.row2.0 as i32,
                    (cell.left + cell.width + p(2.0)) as i32,
                    g.row2.1 as i32,
                ],
                px(CAND_PX),
                if selected { ACCENT } else { INK },
                false,
                false,
            );
        }
        canvas
    }

    fn scaled_sprite(&mut self, mood: Mood, width: u32) -> bool {
        if self
            .sprites
            .iter()
            .any(|(m, w, _)| *m == mood && *w == width)
        {
            return true;
        }
        // Never wait for an in-progress decoder on a TSF/UI thread.
        let Some(original) = sprite_ready(mood) else {
            return false;
        };
        let height = (original.height() as f32 * width as f32 / original.width() as f32)
            .round()
            .max(1.0) as u32;
        if self.sprites.len() >= 10 {
            self.sprites.clear();
        }
        self.sprites.push((
            mood,
            width,
            image::imageops::resize(original, width, height, FilterType::Lanczos3),
        ));
        true
    }

    /// One frame. Text layers are rebuilt only when content or title changes;
    /// per frame only the highlight pill and the mascot are composited.
    pub fn paint(&mut self, raster: &mut dyn TextRaster) -> Canvas {
        let s = self.scale;
        let p = |v: f32| v * s;
        let fade = self.fade();
        let elapsed = self.since.elapsed().as_secs_f32();
        let compact = self.geom.compact;
        let title = if compact { self.title() } else { String::new() };
        if self
            .layer_a
            .as_ref()
            .is_none_or(|(revision, cached, _)| *revision != self.revision || *cached != title)
        {
            let base = self.paint_base(raster, &title);
            self.layer_a = Some((self.revision, title, base));
        }
        if !compact
            && self
                .layer_b
                .as_ref()
                .is_none_or(|(revision, _)| *revision != self.revision)
        {
            let layer = self.paint_candidates(raster);
            self.layer_b = Some((self.revision, layer));
        }
        let mut canvas = self.layer_a.as_ref().map(|(_, _, c)| c.clone()).unwrap();
        if !compact && !self.geom.cells.is_empty() {
            let cells = &self.geom.cells;
            let target = self.highlighted.min(cells.len() - 1) as f32;
            let position = self.highlight_position.clamp(0.0, (cells.len() - 1) as f32);
            self.highlight_position = if self.prefs.animations {
                let next = position + (target - position) * 0.35;
                if (next - target).abs() < 0.01 {
                    target
                } else {
                    next
                }
            } else {
                target
            };
            let i = self.highlight_position.floor() as usize;
            let j = (i + 1).min(cells.len() - 1);
            let f = self.highlight_position - i as f32;
            let left = cells[i].left + (cells[j].left - cells[i].left) * f;
            let width = cells[i].width + (cells[j].width - cells[i].width) * f;
            let breathe = if self.prefs.animations {
                0.92 + 0.08 * (elapsed * 2.0).sin()
            } else {
                1.0
            };
            canvas.round(
                [
                    left,
                    self.geom.row2.0 + p(2.0),
                    left + width,
                    self.geom.row2.1 - p(2.0),
                ],
                p(9.0),
                PILL,
                breathe,
            );
            if let Some((_, layer)) = &self.layer_b {
                canvas.composite(layer);
            }
        }
        if self.prefs.mascot {
            let width = self.geom.sprite_w;
            let frame_mood = if self.mood == Mood::Peek
                && self.prefs.animations
                && (elapsed % 4.2) > 3.80
                && (elapsed % 4.2) < 3.94
            {
                Mood::Blink
            } else {
                self.mood
            };
            let has_frame = self.scaled_sprite(frame_mood, width);
            let has_wave = self.mood == Mood::Success
                && self.prefs.animations
                && self.scaled_sprite(Mood::SuccessWave, width);
            if has_frame {
                let image = &self
                    .sprites
                    .iter()
                    .find(|(m, w, _)| *m == frame_mood && *w == width)
                    .unwrap()
                    .2;
                let bob = if self.prefs.animations {
                    (elapsed * if compact { 3.8 } else { 2.0 }).sin()
                        * p(if compact { 1.6 } else { 1.0 })
                } else {
                    0.0
                };
                let [_, card_top, card_right, _] = self.geom.card;
                let left = (card_right - image.width() as f32 - p(10.0)).round() as i32;
                let bottom = card_top + image.height() as f32 * SPRITE_REST;
                let y = (bottom - image.height() as f32 + bob).max(0.0).round() as i32;
                let wave = has_wave.then(|| {
                    &self
                        .sprites
                        .iter()
                        .find(|(m, w, _)| *m == Mood::SuccessWave && *w == width)
                        .unwrap()
                        .2
                });
                match wave {
                    Some(wave) => canvas.sprite_mix(image, wave, left, y, 1.0, wave_mix(elapsed)),
                    None => canvas.sprite(image, left, y, 1.0),
                }
            }
        }
        canvas.scale_alpha(fade);
        canvas
    }
}

/// Fixed scenarios shared by the Windows skin export and off-Windows previews.
pub fn preview_skin(scenario: &str, scale: f32) -> Skin {
    let mut skin = Skin::new(Preferences {
        animations: false,
        mascot: true,
    });
    skin.scale = scale.clamp(0.75, 4.0);
    match scenario {
        "english" | "hint" => {
            skin.mode_hint = true;
            skin.input_mode = if scenario == "english" {
                InputMode::English
            } else {
                InputMode::Translate
            };
            skin.text = if scenario == "english" {
                "英文输入"
            } else {
                "翻译输入 · 中→英"
            }
            .into();
        }
        "error" => {
            skin.mode_hint = true;
            skin.error_hint = true;
            skin.text = "拼音服务未就绪".into();
            skin.status = "稍后重试，或 Shift 切到英文".into();
        }
        "thinking" => {
            skin.mood = Mood::Thinking;
            skin.input_mode = InputMode::Translate;
            skin.since = Instant::now() - std::time::Duration::from_secs(3);
        }
        "success" => skin.mood = Mood::Success,
        "translate" => {
            skin.input_mode = InputMode::Translate;
            skin.text = "我稍后把文件发给你shi jie".into();
            skin.candidates = vec![
                "世界".into(),
                "视界".into(),
                "时节".into(),
                "使节".into(),
                "诗界".into(),
            ];
            skin.raw_preview = "我稍后把文件发给你shijie".into();
            skin.has_next_page = true;
        }
        "draft" => {
            skin.input_mode = InputMode::Translate;
            skin.text = "我稍后把文件发给你".into();
        }
        "long" => {
            skin.text = "wo jin tian xia wu qu kai hui".into();
            skin.candidates = vec![
                "我今天下午去开会".into(),
                "我今天下午".into(),
                "我今天".into(),
                "我进".into(),
                "我".into(),
            ];
            skin.raw_preview = "wojintianxiawuqukaihui".into();
            skin.has_next_page = true;
        }
        _ => {
            skin.text = "ni hao".into();
            skin.candidates = vec![
                "你好".into(),
                "拟好".into(),
                "你".into(),
                "妮".into(),
                "尼".into(),
            ];
            skin.raw_preview = "nihao".into();
            skin.highlighted = 0;
            skin.has_next_page = true;
        }
    }
    skin
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Monospace stand-in so geometry is testable without a font.
    struct Mono;
    impl TextRaster for Mono {
        fn measure(&mut self, value: &str, px: i32, _bold: bool) -> i32 {
            value
                .chars()
                .map(|c| if c.is_ascii() { px / 2 } else { px })
                .sum()
        }
        fn draw(
            &mut self,
            _: &mut Canvas,
            _: &str,
            _: [i32; 4],
            _: i32,
            _: [u8; 3],
            _: bool,
            _: bool,
        ) {
        }
    }
    #[test]
    fn premultiplied_over_and_composite() {
        let mut c = Canvas::new(1, 1);
        c.over(0, 0, [255, 0, 0], 0.5);
        assert_eq!(c.pixels, [0, 0, 128, 128]);
        c.over(0, 0, [0, 0, 255], 0.5);
        assert_eq!(c.pixels, [128, 0, 64, 192]);
        let mut base = Canvas::new(1, 1);
        base.over(0, 0, [255, 255, 255], 1.0);
        base.composite(&c);
        assert!(base.pixels.iter().all(|v| *v > 0));
        assert_eq!(base.pixels[3], 255);
    }
    #[test]
    fn candidates_are_measured_not_squeezed_into_equal_slots() {
        let mut skin = preview_skin("long", 1.0);
        let (width, _) = skin.layout(&mut Mono, 1920);
        let cells = &skin.geom.cells;
        assert_eq!(cells.len(), 5);
        assert_eq!(
            cells[0].text, "我今天下午去开会",
            "no ellipsis on a normal phrase"
        );
        assert!(cells[0].width > cells[4].width);
        assert!(width < 760 + 40);
    }
    #[test]
    fn narrow_monitor_shortens_the_widest_candidate_only() {
        let mut skin = preview_skin("long", 1.0);
        skin.layout(&mut Mono, 330);
        let cells = &skin.geom.cells;
        assert!(cells[0].text.ends_with('…'));
        assert_eq!(cells[4].text, "我");
        let right = cells.last().map(|c| c.left + c.width).unwrap();
        assert!(right <= skin.geom.card[2]);
    }
    #[test]
    fn enter_hint_previews_the_raw_letters() {
        let skin = preview_skin("candidate", 1.0);
        assert!(skin.hint().contains("Enter 输出 nihao"));
        let mut translate = preview_skin("translate", 1.0);
        assert!(translate.hint().contains("Ctrl+Enter 译成英文"));
        translate.status = "无法连接本机 Ollama".into();
        assert_eq!(translate.hint(), "无法连接本机 Ollama");
    }
    #[test]
    fn a_draft_without_candidates_collapses_the_candidate_row() {
        let mut with = preview_skin("translate", 1.0);
        let (_, tall) = with.layout(&mut Mono, 1920);
        let mut without = preview_skin("translate", 1.0);
        without.candidates.clear();
        let (_, short) = without.layout(&mut Mono, 1920);
        assert!(short < tall);
        assert!(without.hint().starts_with("Ctrl+Enter 译成英文"));
    }
    #[test]
    fn mascot_peeks_less_than_the_old_96_dip_header() {
        let mut skin = preview_skin("candidate", 1.0);
        skin.layout(&mut Mono, 1920);
        assert!(skin.card_top() <= 52, "{}", skin.card_top());
        skin.prefs.mascot = false;
        skin.layout(&mut Mono, 1920);
        assert!(skin.card_top() <= 8);
    }
    #[test]
    fn transient_badges_expire_and_errors_stay_longer() {
        let mut skin = preview_skin("error", 1.0);
        skin.since = Instant::now() - std::time::Duration::from_secs_f32(2.0);
        assert!(!skin.expired());
        skin.error_hint = false;
        assert!(skin.expired());
    }
    #[test]
    fn tail_fit_keeps_the_most_recent_text() {
        let fitted = fit(
            &mut Mono,
            "abcdefghijklmnopqrstuvwxyz",
            10,
            false,
            60.0,
            true,
        );
        assert!(fitted.starts_with('…') && fitted.ends_with('z'));
    }
    #[test]
    fn animation_envelope_is_bounded() {
        assert_eq!(wave_mix(0.0), 0.0);
        assert_eq!(wave_mix(0.75), 0.0);
        for n in 0..100 {
            assert!((0.0..=1.0).contains(&wave_mix(n as f32 / 100.0)));
        }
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
    fn frames_share_alignment() {
        assert_eq!(
            sprite(Mood::Peek).dimensions(),
            sprite(Mood::Blink).dimensions()
        );
        assert_eq!(
            sprite(Mood::Success).dimensions(),
            sprite(Mood::SuccessWave).dimensions()
        );
    }
}
