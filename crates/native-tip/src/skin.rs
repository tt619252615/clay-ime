//! Pure candidate-strip renderer: content-measured layout, cached layers and the
//! mascot animation. No Win32 in this file: the window (candidate_ui.rs) supplies
//! a GDI `TextRaster`, and the same paint path can be rendered off-Windows for
//! visual review. Pixels are premultiplied BGRA.
#[path = "character_art.rs"]
mod character_art;
#[path = "character_colors.rs"]
mod character_colors;
#[path = "looks.rs"]
mod looks;
use image::{imageops::FilterType, RgbaImage};
pub use looks::{Look, LOOKS};
use std::{
    sync::{atomic::Ordering, OnceLock},
    time::Instant,
};

/// Colours of one theme. Light: warm cream paper, terracotta accent. Dark:
/// warm charcoal with the same accent hue, following Windows "app mode".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub ink: [u8; 3],
    pub ink_soft: [u8; 3],
    pub ink_faint: [u8; 3],
    pub accent: [u8; 3],
    pub notice: [u8; 3],
    pub paper: [u8; 3],
    pub edge: [u8; 3],
    pub pill: [u8; 3],
    pub hover: [u8; 3],
    pub shadow: [u8; 3],
    pub shadow_alpha: f32,
    pub chip_zh: [u8; 3],
    pub chip_tr: [u8; 3],
}
pub const LIGHT: Palette = Palette {
    ink: [74, 49, 36],
    ink_soft: [128, 96, 76],
    ink_faint: [164, 132, 110],
    accent: [178, 80, 36],
    notice: [176, 64, 30],
    paper: [255, 249, 240],
    edge: [226, 200, 178],
    pill: [255, 219, 194],
    hover: [246, 232, 216],
    shadow: [99, 58, 36],
    shadow_alpha: 0.0019,
    chip_zh: [240, 229, 212],
    chip_tr: [252, 216, 190],
};
pub const DARK: Palette = Palette {
    ink: [246, 236, 227],
    ink_soft: [204, 186, 172],
    ink_faint: [154, 136, 124],
    accent: [255, 156, 110],
    notice: [255, 142, 104],
    paper: [40, 34, 31],
    edge: [78, 66, 60],
    pill: [96, 58, 40],
    hover: [58, 49, 45],
    shadow: [0, 0, 0],
    shadow_alpha: 0.0055,
    chip_zh: [62, 54, 50],
    chip_tr: [98, 56, 36],
};

// Warm, nearly neutral paper and graphite. The accent also carries small
// type, so the brighter terracotta is reserved for the dark background.
const PAPER: Palette = Palette {
    ink: [44, 42, 38],
    ink_soft: [85, 81, 74],
    ink_faint: [108, 103, 94],
    accent: [161, 66, 36],
    notice: [161, 48, 37],
    paper: [250, 249, 245],
    edge: [217, 213, 203],
    pill: [249, 227, 214],
    hover: [238, 235, 227],
    shadow: [59, 50, 39],
    shadow_alpha: 0.0023,
    chip_zh: [236, 233, 224],
    chip_tr: [249, 227, 214],
};
const INK: Palette = Palette {
    ink: [247, 245, 237],
    ink_soft: [222, 218, 207],
    ink_faint: [188, 183, 171],
    accent: [255, 173, 134],
    notice: [255, 155, 137],
    paper: [38, 38, 36],
    edge: [78, 77, 71],
    pill: [86, 57, 45],
    hover: [57, 56, 52],
    shadow: [0, 0, 0],
    shadow_alpha: 0.0055,
    chip_zh: [63, 62, 57],
    chip_tr: [86, 57, 45],
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme {
    Light,
    Dark,
    Paper,
    Ink,
    Character { dark: bool },
}

impl Theme {
    pub fn palette(self, look: Look) -> &'static Palette {
        match self {
            Self::Light => &LIGHT,
            Self::Dark => &DARK,
            Self::Paper => &PAPER,
            Self::Ink => &INK,
            Self::Character { dark } => character_colors::palette(look, dark),
        }
    }

    fn stationery(self) -> bool {
        matches!(self, Self::Paper | Self::Ink | Self::Character { .. })
    }
}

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
/// Hints and status lines; desktop Taotao's status text too.
pub const HINT_PX: f32 = 12.0;
/// The 中/英 chip; desktop Taotao's badge too.
pub const CHIP_PX: f32 = 11.0;
const TITLE_PX: f32 = 16.0;
const CELL_PAD: f32 = 9.0;
const CELL_GAP: f32 = 2.0;
const LABEL_GAP: f32 = 4.0;
const MAX_CAND_TEXT: f32 = 300.0;
const ARROWS_W: f32 = 34.0;
const SPRITE_W: f32 = 72.0;
const SPRITE_W_COMPACT: f32 = 66.0;
const SPRITE_ASPECT: f32 = 0.9; // tallest frame h/w, used to reserve space
const SPRITE_REST: f32 = 0.17; // part of the sprite height resting on the card
/// Transparent room above her head for hops and sparkles (animations only).
const HOP_ROOM: f32 = 12.0;
const MIN_CARD_W: f32 = 236.0;
const MIN_COMPACT_W: f32 = 210.0;
const MAX_CARD_W: f32 = 760.0;
const SELECTION_MAX_W: f32 = 520.0;
const RESULT_PX: f32 = 16.0;
const RESULT_LINE_H: f32 = 24.0;
const SELECTION_LINES: usize = 4;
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
#[allow(dead_code)] // Some poses are only requested by desktop Taotao.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Mood {
    Peek,
    Blink,
    Thinking,
    Success,
    SuccessWave,
    Typing,
    Heart,
    Nap,
    // The three beats of a look's signature routine.
    Intro,
    Action,
    Finale,
}
#[derive(Clone, Copy)]
pub struct Preferences {
    pub animations: bool,
    pub mascot: bool,
    /// Key-hint row under the candidates. Off: a two-row strip like the
    /// system IME; status/error messages still show.
    pub hints: bool,
}
/// What the pointer is over, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Candidate(usize),
    PrevPage,
    NextPage,
    /// Somewhere else on the card (selection-translation result, badge, ...).
    Panel,
    Outside,
}
/// Languages named on the card's badge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    ChineseToEnglish,
    EnglishToChinese,
    ChineseToJapanese,
    EnglishToJapanese,
}
impl Direction {
    fn to_japanese(self) -> bool {
        matches!(self, Self::ChineseToJapanese | Self::EnglishToJapanese)
    }
}
/// "Translate selected text" card: the source, then the pending/finished result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionView {
    pub source: String,
    pub direction: Direction,
    pub result: Option<String>,
    pub error: Option<String>,
    /// Ctrl+Enter on just-typed Chinese (replaced automatically) rather than
    /// a Ctrl+Alt+T selection (replaced on Enter).
    pub run: bool,
}
impl SelectionView {
    pub fn pending(&self) -> bool {
        self.result.is_none() && self.error.is_none()
    }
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

// ----------------------------------------------------------------- motion
/// Something the user just did, as Taotao reacts to it. Never carries text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reaction {
    /// A short tap, or the next beat in a typing run.
    Key,
    /// An isolated Backspace gets one brief blink.
    Erase,
    /// A candidate entered the draft. Light the spacebar without changing pose.
    Pick,
    /// The strip has closed. Finish the keystroke on the desktop.
    #[allow(dead_code)]
    Commit,
    /// The original mascot's third pat still gets a big hop and stars.
    #[allow(dead_code)]
    Celebrate,
    /// 中/英 switched: she glances toward the mode badge.
    Glance,
}
/// How long one reaction can still move her, in seconds.
const MOTION_SECONDS: f32 = 1.2;
/// The common clock only handles the hand-off from typing. The desktop
/// renderer chooses the character's pose and the length of her reply.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Confirmation {
    HoldKeys,
    Pause,
    Reply(f32),
}
const SPARKLE_SECONDS: f32 = 0.75;
/// One sparkle, in DIPs relative to the anchor the caller chooses (her head).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sparkle {
    pub dx: f32,
    pub dy: f32,
    pub radius: f32,
    pub alpha: f32,
}
/// Repeated keys share one pose. Take the largest active tap, never the
/// sum, so typing faster cannot amplify the displacement.
#[derive(Clone, Debug, Default)]
pub struct Motion {
    kicks: Vec<(Instant, Reaction, f32)>,
    side: f32,
    keyboard: bool,
}
/// One smooth bump of length `seconds`.
fn pulse(t: f32, seconds: f32) -> f32 {
    if (0.0..seconds).contains(&t) {
        (t / seconds * std::f32::consts::PI).sin().powi(2)
    } else {
        0.0
    }
}

impl Motion {
    pub fn kick(&mut self, reaction: Reaction) {
        self.kick_at(reaction, Instant::now());
    }
    pub(crate) fn kick_at(&mut self, reaction: Reaction, at: Instant) {
        self.kicks
            .retain(|(t, _, _)| at.saturating_duration_since(*t).as_secs_f32() < MOTION_SECONDS);
        if self.kicks.len() >= 16 {
            self.kicks.remove(0);
        }
        let held = self.typing_at(at);
        let finishing = self.confirmation_at(at);
        self.keyboard = match reaction {
            Reaction::Key | Reaction::Erase => {
                held || finishing == Some(Confirmation::HoldKeys)
                    || self.kicks.last().is_some_and(|(last, r, _)| {
                        matches!(r, Reaction::Key | Reaction::Erase)
                            && at.saturating_duration_since(*last).as_millis() <= 450
                    })
            }
            Reaction::Pick | Reaction::Commit => held,
            _ => false,
        };
        // The last tap must not lift her as she accepts a word. A new
        // keystroke can take over the held keyboard without a resting frame.
        if finishing.is_some()
            || matches!(
                reaction,
                Reaction::Pick | Reaction::Commit | Reaction::Celebrate
            )
        {
            self.kicks.clear();
        }
        if reaction == Reaction::Key {
            self.side = if self.side > 0.0 { -1.0 } else { 1.0 };
        }
        self.kicks.push((at, reaction, self.side));
    }
    fn live(&self) -> impl Iterator<Item = (f32, Reaction, f32)> + '_ {
        self.kicks
            .iter()
            .map(|(at, reaction, side)| (at.elapsed().as_secs_f32(), *reaction, *side))
            .filter(|(t, _, _)| *t < MOTION_SECONDS)
    }
    /// Still moving: render at full frame rate. (The strip renders every
    /// frame while animations are on; desktop Taotao asks.)
    #[allow(dead_code)]
    pub fn moving(&self) -> bool {
        self.live().next().is_some()
    }
    fn typing_at(&self, now: Instant) -> bool {
        self.keyboard
            && self.kicks.last().is_some_and(|(at, r, _)| {
                *r != Reaction::Commit && now.saturating_duration_since(*at).as_millis() < 800
            })
    }
    pub fn typing(&self) -> bool {
        self.typing_at(Instant::now())
    }
    // Commit only finishes a pose that was already on screen. A slow
    // confirmation from rest never brings the keyboard back.
    fn confirmation_at(&self, now: Instant) -> Option<Confirmation> {
        let &(at, Reaction::Commit, _) = self.kicks.last()? else {
            return None;
        };
        let t = now.saturating_duration_since(at).as_secs_f32();
        let settle = if self.keyboard { 0.32 } else { 0.12 };
        if t >= MOTION_SECONDS {
            None
        } else if t >= settle {
            Some(Confirmation::Reply(t - settle))
        } else if self.keyboard {
            Some(Confirmation::HoldKeys)
        } else {
            Some(Confirmation::Pause)
        }
    }
    #[allow(dead_code)]
    pub fn confirmation(&self) -> Option<Confirmation> {
        self.confirmation_at(Instant::now())
    }
    // Two keys under her hands and a short glow on the spacebar.
    pub fn keys(&self) -> [f32; 3] {
        let mut lights = [0.0f32; 3];
        for (t, action, side) in self.live() {
            if matches!(action, Reaction::Key | Reaction::Erase) {
                let i = usize::from(side > 0.);
                lights[i] = lights[i].max(pulse(t, 0.24));
            } else if matches!(action, Reaction::Pick | Reaction::Commit) {
                lights[2] = pulse(t, 0.29);
            }
        }
        lights
    }
    pub fn lift(&self) -> f32 {
        let mut dip = 0.0f32;
        let mut rise = 0.0f32;
        for (t, reaction, _) in self.live() {
            match reaction {
                Reaction::Key => dip = dip.max(1.1 * pulse(t, 0.26)),
                Reaction::Erase => rise = rise.max(0.9 * pulse(t, 0.3)),
                Reaction::Celebrate => rise = rise.max(4.0 * pulse(t, 0.46)),
                Reaction::Pick | Reaction::Commit | Reaction::Glance => {}
            }
        }
        rise - dip
    }
    pub fn lean(&self) -> f32 {
        self.glance().map_or(0., |t| -0.033 * pulse(t, 1.))
    }
    pub fn wincing(&self) -> bool {
        !self.typing()
            && self.kicks.last().is_some_and(|(at, reaction, _)| {
                *reaction == Reaction::Erase && at.elapsed().as_millis() < 115
            })
    }
    /// Progress (0..1) of the latest glance, for desktop Taotao's badge ring.
    #[allow(dead_code)]
    pub fn glance(&self) -> Option<f32> {
        self.live()
            .filter(|(t, reaction, _)| *reaction == Reaction::Glance && *t < 0.6)
            .map(|(t, _, _)| t / 0.6)
            .reduce(f32::min)
    }
    /// Sparkles popping out near her head: rise, twinkle, fade.
    pub fn sparkles(&self) -> Vec<Sparkle> {
        const SPOTS: [(f32, f32, f32); 3] =
            [(-11.0, -3.0, 6.5), (9.0, -17.0, 5.0), (-23.0, 11.0, 4.2)];
        let mut out = Vec::new();
        // One burst per selection, even if several picks arrive together.
        if let Some((t, reaction, _)) = self
            .live()
            .filter(|(_, r, _)| matches!(r, Reaction::Pick | Reaction::Celebrate))
            .last()
        {
            if reaction == Reaction::Pick {
                // A small glint just outside the silhouette, clear of her eyes.
                if t < 0.44 {
                    let k = t / 0.44;
                    out.push(Sparkle {
                        dx: -18.0 - 3.0 * k,
                        dy: 13.0 - 8.0 * k,
                        radius: 4.8 * (1.0 - (1.0 - k).powi(6)),
                        alpha: 1.0 - k * k,
                    });
                }
                return out;
            }
            for (index, (dx, dy, radius)) in SPOTS.iter().enumerate() {
                let t = t - index as f32 * 0.07;
                if !(0.0..SPARKLE_SECONDS).contains(&t) {
                    continue;
                }
                let k = t / SPARKLE_SECONDS;
                let pop = (t / 0.12).min(1.0);
                out.push(Sparkle {
                    dx: *dx,
                    dy: dy - 7.0 * k,
                    radius: radius * pop * (1.0 - 0.35 * k),
                    alpha: (1.0 - k * k).max(0.0),
                });
            }
        }
        out
    }
}

/// What one update of the draft (`before` → `after`) was, judged only by the
/// kind of characters: pinyin letters turning into Chinese is a pick, fewer
/// characters is a Backspace, anything else a keystroke. Rime's syllable
/// delimiters (space, apostrophe) do not count, since it re-spaces pinyin.
pub fn reaction_for(before: &str, after: &str) -> Option<Reaction> {
    if before == after {
        return None;
    }
    // The schema shows lv/nv as lü/nü (preedit_format): ü is a pinyin letter.
    fn pinyin(c: &char) -> bool {
        c.is_ascii_alphabetic() || matches!(c, 'ü' | 'Ü')
    }
    let count = |text: &str, keep: fn(&char) -> bool| text.chars().filter(keep).count();
    let letters = |text: &str| count(text, pinyin);
    let chinese = |text: &str| count(text, |c| !c.is_ascii() && !pinyin(c));
    let meaningful = |text: &str| count(text, |c| *c != ' ' && *c != '\'');
    Some(
        if chinese(after) > chinese(before) && letters(after) < letters(before) {
            Reaction::Pick
        } else if meaningful(after) < meaningful(before) {
            Reaction::Erase
        } else {
            Reaction::Key
        },
    )
}

// ---------------------------------------------------------------- sprites
static PEEK: OnceLock<Option<RgbaImage>> = OnceLock::new();
static THINK: OnceLock<Option<RgbaImage>> = OnceLock::new();
static BLINK: OnceLock<Option<RgbaImage>> = OnceLock::new();
static SUCCESS: OnceLock<Option<RgbaImage>> = OnceLock::new();
static WAVE: OnceLock<Option<RgbaImage>> = OnceLock::new();
fn sprite_cell(mood: Mood) -> &'static OnceLock<Option<RgbaImage>> {
    match mood {
        Mood::Peek => &PEEK,
        Mood::Blink => &BLINK,
        Mood::Thinking => &THINK,
        Mood::Success => &SUCCESS,
        Mood::SuccessWave => &WAVE,
        Mood::Heart | Mood::Nap => &BLINK,
        Mood::Typing | Mood::Intro | Mood::Action | Mood::Finale => &PEEK,
    }
}
fn sprite_bytes(mood: Mood) -> &'static [u8] {
    match mood {
        Mood::Peek => include_bytes!("../../../assets/mascot/taotao-peek-v1.png"),
        Mood::Blink => include_bytes!("../../../assets/mascot/taotao-blink-v1.png"),
        Mood::Thinking => include_bytes!("../../../assets/mascot/taotao-thinking-v1.png"),
        Mood::Success => include_bytes!("../../../assets/mascot/taotao-success-v1.png"),
        Mood::SuccessWave => include_bytes!("../../../assets/mascot/taotao-success-wave-v1.png"),
        Mood::Heart | Mood::Nap => sprite_bytes(Mood::Blink),
        Mood::Typing | Mood::Intro | Mood::Action | Mood::Finale => sprite_bytes(Mood::Peek),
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
pub fn sprite_ready(mood: Mood) -> Option<&'static RgbaImage> {
    ready_image(sprite_cell(mood))
}
/// Decode only the selected look. The caller pins its module first.
/// Per look: 0 = idle, 1 = decoding, 2 = ready, 3 = failed.
pub fn warm_sprites_in_background(look: Look) {
    let state = look.state();
    if state
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    if std::thread::Builder::new()
        .name("taotao-sprite-warmup".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(|| {
                if look != Look::Classic {
                    let ok = look.load_sheet();
                    look.load_keyboard();
                    return ok;
                }
                for mood in [
                    Mood::Peek,
                    Mood::Thinking,
                    Mood::Success,
                    Mood::Blink,
                    Mood::SuccessWave,
                ] {
                    if sprite_cell(mood)
                        .get_or_init(|| decode_sprite(mood).ok())
                        .is_none()
                    {
                        return false;
                    }
                }
                look.load_keyboard();
                true
            });
            state.store(
                if matches!(result, Ok(true)) { 2 } else { 3 },
                Ordering::Release,
            );
        })
        .is_err()
    {
        state.store(3, Ordering::Release);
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
    pub fn round(&mut self, rect: [f32; 4], radius: f32, color: [u8; 3], alpha: f32) {
        self.round_fill(rect, radius, |_, _| color, alpha);
    }
    fn round_fill(
        &mut self,
        rect: [f32; 4],
        radius: f32,
        color: impl Fn(f32, f32) -> [u8; 3],
        alpha: f32,
    ) {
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
                self.over(
                    x,
                    y,
                    color(x as f32, y as f32),
                    alpha * (0.5 - d).clamp(0.0, 1.0),
                );
            }
        }
    }
    /// A character frame standing on `bottom`: optionally cross-faded into
    /// `other` (waving), stretched vertically by `scale_y`, leaning by `shear`
    /// (her top moves `shear` × height to the right; her base stays put, so
    /// she rocks rather than slides) and mirrored.
    #[allow(clippy::too_many_arguments)]
    pub fn figure(
        &mut self,
        image: &RgbaImage,
        other: Option<(&RgbaImage, f32)>,
        left: f32,
        bottom: f32,
        scale_y: f32,
        shear: f32,
        mirror: bool,
        alpha: f32,
    ) {
        let (width, height) = (image.width() as i32, image.height() as i32);
        let scale_y = scale_y.max(0.05);
        let dest_h = (height as f32 * scale_y).round().max(1.0) as i32;
        let bottom = bottom.round() as i32;
        // Premultiplied sample of the (cross-faded) frame.
        let sample = |sx: i32, sy: u32| -> [f32; 4] {
            if sx < 0 || sx >= width {
                return [0.0; 4];
            }
            let sx = if mirror { width - 1 - sx } else { sx } as u32;
            let a = image.get_pixel(sx, sy);
            let (color, coverage) = match other {
                Some((b, mix)) if sx < b.width() && sy < b.height() => {
                    blend_pixel(a, b.get_pixel(sx, sy), mix)
                }
                _ => ([a[0], a[1], a[2]], a[3] as f32 / 255.0),
            };
            [
                color[0] as f32 * coverage,
                color[1] as f32 * coverage,
                color[2] as f32 * coverage,
                coverage,
            ]
        };
        for dy in 0..dest_h {
            let sy = (((dy as f32 + 0.5) / scale_y) as u32).min(height as u32 - 1);
            let y = bottom - dest_h + dy;
            if y < 0 || y >= self.height {
                continue;
            }
            // Rows higher up move further; sub-pixel offsets are interpolated
            // so leaning edges stay smooth.
            let offset = shear * (dest_h - 1 - dy) as f32;
            let whole = offset.floor();
            let frac = offset - whole;
            let shift = whole as i32;
            let start = left.round() as i32 + shift;
            for x in -1..width {
                let a = sample(x, sy);
                let b = sample(x + 1, sy);
                // Destination pixel start+x+1 takes `frac` of source x and the rest of x+1.
                let p: [f32; 4] = std::array::from_fn(|k| a[k] * frac + b[k] * (1.0 - frac));
                if p[3] <= 0.0 {
                    continue;
                }
                let color = [0, 1, 2].map(|k| (p[k] / p[3]).round().clamp(0.0, 255.0) as u8);
                self.over(start + x + 1, y, color, p[3] * alpha);
            }
        }
    }
    /// Highlights on the keycaps, below the hands.
    pub fn key_lights(
        &mut self,
        left: f32,
        bottom: f32,
        width: f32,
        lights: [f32; 3],
        color: [u8; 3],
    ) {
        for ((fraction, span), intensity) in
            [(0.38, 1.), (0.62, 1.), (0.5, 2.1)].into_iter().zip(lights)
        {
            if intensity <= 0. {
                continue;
            }
            let x = left + fraction * width;
            let y = bottom - width * 0.072;
            let r = width * 0.034;
            self.round(
                [x - r * span, y - r * 0.70, x + r * span, y + r * 0.70],
                0.4 * r,
                color,
                0.83 * intensity,
            );
        }
    }
    /// A circle outline of stroke `width` (desktop Taotao's badge).
    #[allow(dead_code)]
    pub fn ring(&mut self, cx: f32, cy: f32, radius: f32, width: f32, color: [u8; 3], alpha: f32) {
        let outer = radius + width;
        for y in (cy - outer).floor() as i32..=(cy + outer).ceil() as i32 {
            for x in (cx - outer).floor() as i32..=(cx + outer).ceil() as i32 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let coverage = (width * 0.5 - (d - radius).abs() + 0.5).clamp(0.0, 1.0);
                self.over(x, y, color, alpha * coverage);
            }
        }
    }
    /// A four-pointed sparkle centred on `cx`, `cy`, with a thin `halo` so
    /// it stays visible over her hair.
    #[allow(clippy::too_many_arguments)]
    pub fn sparkle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        color: [u8; 3],
        halo: [u8; 3],
        alpha: f32,
    ) {
        if radius <= 0.3 || alpha <= 0.0 {
            return;
        }
        self.star(cx, cy, radius + 1.3, halo, alpha * 0.85);
        self.star(cx, cy, radius, color, alpha);
    }
    /// Filled four-pointed star: |x|^p + |y|^p <= r^p, p < 1 pinches the sides.
    fn star(&mut self, cx: f32, cy: f32, radius: f32, color: [u8; 3], alpha: f32) {
        const P: f32 = 0.62;
        let limit = radius.powf(P);
        let inside = |x: f32, y: f32| (x - cx).abs().powf(P) + (y - cy).abs().powf(P) <= limit;
        for y in (cy - radius).floor() as i32..=(cy + radius).ceil() as i32 {
            for x in (cx - radius).floor() as i32..=(cx + radius).ceil() as i32 {
                // 4×4 supersampling: the points are thinner than a pixel.
                let mut hits = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        if inside(
                            x as f32 + (sx as f32 + 0.5) / 4.0,
                            y as f32 + (sy as f32 + 0.5) / 4.0,
                        ) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    self.over(x, y, color, alpha * hits as f32 / 16.0);
                }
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
    /// Wrapped selection-translation result (or error) lines.
    lines: Vec<String>,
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

/// ASCII words keep their trailing spaces; every other character (CJK) is a
/// break opportunity of its own.
fn wrap_tokens(paragraph: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    for ch in paragraph.chars() {
        if ch == ' ' {
            word.push(ch);
            tokens.push(std::mem::take(&mut word));
        } else if ch.is_ascii() {
            if word.ends_with(' ') {
                tokens.push(std::mem::take(&mut word));
            }
            word.push(ch);
        } else {
            if !word.is_empty() {
                tokens.push(std::mem::take(&mut word));
            }
            tokens.push(ch.to_string());
        }
    }
    if !word.is_empty() {
        tokens.push(word);
    }
    tokens
}
/// A single token wider than the line (long URL): break it by characters.
fn hard_break(
    raster: &mut dyn TextRaster,
    line: String,
    px: i32,
    max_w: f32,
    lines: &mut Vec<String>,
) -> String {
    if raster.measure(line.trim_end(), px, false) as f32 <= max_w {
        return line;
    }
    let mut piece = String::new();
    for ch in line.chars() {
        let next = format!("{piece}{ch}");
        if !piece.is_empty() && raster.measure(next.trim_end(), px, false) as f32 > max_w {
            lines.push(std::mem::replace(&mut piece, ch.to_string()));
        } else {
            piece = next;
        }
    }
    piece
}
/// Greedy word wrap into at most `max_lines`; the last kept line ends in "…"
/// when text was cut.
fn wrap(
    raster: &mut dyn TextRaster,
    text: &str,
    px: i32,
    max_w: f32,
    max_lines: usize,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for token in wrap_tokens(paragraph.trim_end()) {
            if lines.len() > max_lines {
                break;
            }
            let joined = format!("{line}{token}");
            if line.is_empty() || raster.measure(joined.trim_end(), px, false) as f32 <= max_w {
                line = hard_break(raster, joined, px, max_w, &mut lines);
            } else {
                lines.push(line.trim_end().to_string());
                line = hard_break(
                    raster,
                    token.trim_start().to_string(),
                    px,
                    max_w,
                    &mut lines,
                );
            }
        }
        lines.push(line.trim_end().to_string());
    }
    lines.retain(|line| !line.is_empty());
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        let mut last: Vec<char> = lines.pop().unwrap_or_default().chars().collect();
        while !last.is_empty()
            && raster.measure(&format!("{}…", last.iter().collect::<String>()), px, false) as f32
                > max_w
        {
            last.pop();
        }
        lines.push(format!("{}…", last.iter().collect::<String>().trim_end()));
    }
    lines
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
    pub theme: Theme,
    look: Look,
    /// settings.json "commit_on_select": Space outputs Chinese at once instead
    /// of adding it to the draft.
    pub direct_commit: bool,
    /// Pointer hover; only interactive targets are kept.
    pub hovered: Option<Hit>,
    pub selection: Option<SelectionView>,
    /// Her reactions to typing (see `react`).
    pub motion: Motion,
    /// Width in DIPs for the current composition only, so selecting a
    /// candidate doesn't pull the mascot left when the row folds away.
    draft_width: f32,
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
            theme: Theme::Light,
            look: Look::Classic,
            direct_commit: false,
            hovered: None,
            selection: None,
            motion: Motion::default(),
            draft_width: 0.,
            revision: 0,
            geom: Geometry::default(),
            sprites: vec![],
            layer_a: None,
            layer_b: None,
        }
    }
    pub fn set_look(&mut self, look: Look) {
        if self.look != look {
            self.look = look;
            self.sprites.clear();
            self.revision = self.revision.wrapping_add(1);
        }
    }
    /// React to what the user just did (no-op with animations off).
    pub fn react(&mut self, reaction: Reaction) {
        if self.prefs.animations && self.prefs.mascot {
            self.motion.kick(reaction);
        }
    }
    pub fn end_draft(&mut self) {
        self.draft_width = 0.;
        self.motion = Motion::default();
    }
    pub fn compact(&self) -> bool {
        self.selection.is_none() && (self.mood != Mood::Peek || self.mode_hint)
    }
    fn palette(&self) -> &'static Palette {
        self.theme.palette(self.look)
    }
    fn selection_pending(&self) -> bool {
        self.selection.as_ref().is_some_and(SelectionView::pending)
    }
    /// Map a window-pixel position to what is under it.
    pub fn hit_test(&self, x: i32, y: i32) -> Hit {
        let (x, y) = (x as f32, y as f32);
        let g = &self.geom;
        let [l, t, r, b] = g.card;
        if !(x >= l && x < r && y >= t && y < b) {
            return Hit::Outside;
        }
        if g.compact || self.selection.is_some() || !(y >= g.row2.0 && y < g.row2.1) {
            return Hit::Panel;
        }
        for (index, cell) in g.cells.iter().enumerate() {
            if x >= cell.left && x < cell.left + cell.width {
                return Hit::Candidate(index);
            }
        }
        if let Some(arrows) = g.arrows_left {
            let half = ARROWS_W * self.scale * 0.5;
            if x >= arrows && x < arrows + half && self.has_prev_page {
                return Hit::PrevPage;
            }
            if x >= arrows + half && x < arrows + 2.0 * half && self.has_next_page {
                return Hit::NextPage;
            }
        }
        Hit::Panel
    }
    /// Update hover; returns whether a repaint is needed.
    pub fn set_hover(&mut self, hit: Hit) -> bool {
        let hovered = match hit {
            Hit::Candidate(_) | Hit::PrevPage | Hit::NextPage => Some(hit),
            Hit::Panel | Hit::Outside => None,
        };
        let changed = hovered != self.hovered;
        // A single glance as the pointer enters the choices. Sliding along
        // a row must not stack a reaction for every cell crossed.
        if self.hovered.is_none()
            && hovered.is_some()
            && self.mood == Mood::Peek
            && !self.motion.typing()
            && self.motion.glance().is_none()
        {
            self.react(Reaction::Glance);
        }
        self.hovered = hovered;
        changed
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
            || (self.prefs.mascot && self.look.state().load(Ordering::Acquire) == 1)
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
            _ if self.text.is_empty() => "英文已上屏".into(),
            _ => self.text.clone(),
        }
    }
    fn subtitle(&self) -> String {
        if self.mode_hint && self.error_hint {
            self.status.clone()
        } else if self.mode_hint {
            match self.input_mode {
                InputMode::Translate => "空格选词留在草稿 · Ctrl+Enter 翻译",
                InputMode::English => "Shift 切回中文 · 选中文字 Ctrl+Alt+T 翻译，加 Shift 译日",
                InputMode::Chinese if self.direct_commit => {
                    "空格选词上屏 · 打完拼音 Ctrl+Enter 不选词直接译英"
                }
                InputMode::Chinese => {
                    "选词进草稿 · Enter 上屏 · Ctrl+Enter 译英 · Ctrl+Shift+Enter 译日"
                }
            }
            .into()
        } else if self.mood == Mood::Thinking {
            "Ollama 本地模型 · Esc 停止并保留中文".into()
        } else {
            String::new()
        }
    }
    /// The key-hint row is shown when enabled, and always for a status/error.
    fn hint_row(&self) -> bool {
        self.prefs.hints || !self.status.is_empty()
    }
    fn selection_hint(&self) -> String {
        match &self.selection {
            Some(view) if view.pending() && view.run => "Esc 停止，中文保留".into(),
            Some(view) if view.pending() => "Esc 停止".into(),
            Some(view) if view.error.is_some() && view.run => {
                if view.direction.to_japanese() {
                    "Ctrl+Shift+Enter 重试 · Esc 关闭".into()
                } else {
                    "Ctrl+Enter 重试 · Esc 关闭".into()
                }
            }
            Some(view) if view.error.is_some() => {
                if view.direction.to_japanese() {
                    "Ctrl+Alt+Shift+T 重试 · Esc 关闭".into()
                } else {
                    "Ctrl+Alt+T 重试 · Esc 关闭".into()
                }
            }
            Some(view) if view.run => "Esc 停止，中文保留".into(),
            _ => "Enter 替换选中文字 · Ctrl+C 复制 · Esc 关闭".into(),
        }
    }
    fn hint(&self) -> String {
        if !self.status.is_empty() {
            return self.status.clone();
        }
        match self.input_mode {
            InputMode::Translate if self.candidates.is_empty() => {
                "Ctrl+Enter 译成英文 · Ctrl+Shift+Enter 译成日文 · Enter 中文上屏 · Esc 取消".into()
            }
            InputMode::Translate => "空格选词加入草稿 · Ctrl+Enter 译成英文".into(),
            // English written inside the draft after a Shift tap.
            InputMode::English => "Shift 回中文 · Enter 上屏 · Ctrl+Enter 英文上屏".into(),
            _ if self.candidates.is_empty() => {
                "Enter 中文上屏 · Ctrl+Enter 英文上屏 · Shift 写英文".into()
            }
            _ if self.raw_preview.is_empty() => {
                "空格选词 · Enter 中文上屏 · Ctrl+Enter 英文上屏".into()
            }
            _ => format!(
                "{} · Enter 输出 {} · Ctrl+Enter 直接译英",
                if self.direct_commit {
                    "空格上屏"
                } else {
                    "空格选词"
                },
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
        let steady = mascot
            && self.prefs.animations
            && !compact
            && self.selection.is_none()
            && !self.text.is_empty();
        if !steady {
            self.draft_width = 0.;
        }
        let sprite_w = p(if compact { SPRITE_W_COMPACT } else { SPRITE_W }).round();
        let top_space = if mascot {
            let room = if self.prefs.animations { HOP_ROOM } else { 0.0 };
            let rest = if self.look.portrait() {
                0.0
            } else {
                SPRITE_REST
            };
            (sprite_w * SPRITE_ASPECT * (1.0 - rest) + p(4.0 + room)).ceil()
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
        if self.selection.is_some() {
            (card_w, card_h) =
                self.layout_selection(raster, &mut g, max_card, mascot_reserve, top_space);
        } else if compact {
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
                InputMode::Translate => "翻译草稿",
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
            let hint = if self.hint_row() {
                self.hint()
            } else {
                String::new()
            };
            let hint_w = raster.measure(&hint, px(HINT_PX), false) as f32;
            card_w = (row1_w.max(row2_w).max(hint_w) + 2.0 * p(PAD_X))
                .clamp(p(MIN_CARD_W.max(self.draft_width)).min(max_card), max_card);
            if steady {
                self.draft_width = card_w / s;
            }
            // Without candidates (finished draft, error) the candidate row collapses.
            let row2_h = if cells.is_empty() {
                0.0
            } else {
                ROW_GAP + ROW2_H
            };
            let row3_h = if self.hint_row() {
                ROW_GAP + ROW3_H
            } else {
                0.0
            };
            card_h = p(PAD_Y * 2.0 + ROW1_H + row2_h + row3_h);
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
            g.row3 = if self.hint_row() {
                (g.row2.1 + p(ROW_GAP), g.row2.1 + p(ROW_GAP) + p(ROW3_H))
            } else {
                (g.row2.1, g.row2.1)
            };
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

    /// Selection-translation card: chip + source, wrapped result, key hint.
    fn layout_selection(
        &self,
        raster: &mut dyn TextRaster,
        g: &mut Geometry,
        max_card: f32,
        mascot_reserve: f32,
        top_space: f32,
    ) -> (f32, f32) {
        let s = self.scale;
        let p = |v: f32| v * s;
        let px = |v: f32| (v * s).round() as i32;
        let Some(view) = self.selection.as_ref() else {
            return (p(MIN_CARD_W), p(PAD_Y * 2.0 + ROW1_H));
        };
        g.chip_text = match view.direction {
            Direction::ChineseToEnglish => "中→英",
            Direction::EnglishToChinese => "英→中",
            Direction::ChineseToJapanese => "中→日",
            Direction::EnglishToJapanese => "英→日",
        };
        let chip_w = raster.measure(g.chip_text, px(CHIP_PX), false) as f32 + p(12.0);
        let cap = max_card.min(p(SELECTION_MAX_W));
        let inner_cap = cap - 2.0 * p(PAD_X);
        let body = view
            .result
            .as_deref()
            .or(view.error.as_deref())
            .unwrap_or("");
        g.lines = if view.pending() {
            vec![]
        } else {
            wrap(raster, body, px(RESULT_PX), inner_cap, SELECTION_LINES)
        };
        let body_w = if view.pending() {
            raster.measure("本地翻译中 · 88s", px(RESULT_PX), false) as f32
        } else {
            g.lines
                .iter()
                .map(|line| raster.measure(line, px(RESULT_PX), false) as f32)
                .fold(0.0, f32::max)
        };
        let source_w = raster.measure(&view.source, px(PREEDIT_PX), false) as f32;
        let row1_w = chip_w + p(8.0) + source_w + mascot_reserve;
        let hint = self.selection_hint();
        let hint_w = raster.measure(&hint, px(HINT_PX), false) as f32;
        let card_w =
            (row1_w.max(body_w).max(hint_w) + 2.0 * p(PAD_X)).clamp(p(MIN_CARD_W).min(cap), cap);
        let inner = card_w - 2.0 * p(PAD_X);
        g.preedit = fit(
            raster,
            &view.source.replace(['\r', '\n'], " "),
            px(PREEDIT_PX),
            false,
            inner - chip_w - p(8.0) - mascot_reserve,
            false,
        );
        g.hint = fit(raster, &hint, px(HINT_PX), false, inner, false);
        let body_h = p(RESULT_LINE_H) * g.lines.len().max(1) as f32;
        let row1_top = top_space + p(PAD_Y);
        g.row1 = (row1_top, row1_top + p(ROW1_H));
        g.row2 = (g.row1.1 + p(ROW_GAP), g.row1.1 + p(ROW_GAP) + body_h);
        // A little more air above the hint than in the candidate bar: the body
        // is running text, not a row of chips.
        g.row3 = (
            g.row2.1 + p(ROW_GAP + 4.0),
            g.row2.1 + p(ROW_GAP + 4.0) + p(ROW3_H),
        );
        let chip_left = p(MARGIN) + p(PAD_X);
        let chip_mid = (g.row1.0 + g.row1.1) * 0.5;
        g.chip = [
            chip_left,
            chip_mid - p(9.0),
            chip_left + chip_w,
            chip_mid + p(9.0),
        ];
        let card_h = g.row3.1 + p(PAD_Y) - top_space;
        (card_w, card_h)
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
        let c = self.palette();
        let s = self.scale;
        let p = |v: f32| v * s;
        let [l, t, r, b] = self.geom.card;
        for spread in (1..=10).rev() {
            let a = (11 - spread) as f32 * c.shadow_alpha;
            let e = p(spread as f32 * 0.65);
            canvas.round(
                [l - e, t + p(3.0) - e, r + e, b + p(3.0) + e],
                p(14.0) + e,
                c.shadow,
                a,
            );
        }
        canvas.round(
            [l - p(1.0), t - p(1.0), r + p(1.0), b + p(1.0)],
            p(15.0),
            c.edge,
            1.0,
        );
        canvas.paper([l, t, r, b], p(14.0), self.theme, self.look, s);
        if self.prefs.mascot && !self.geom.compact && matches!(self.theme, Theme::Character { .. })
        {
            // Entirely inside the first row's existing sprite reserve.
            character_art::emblem(canvas, self.look, c, r - p(45.), t + p(21.), s);
        }
    }

    fn paint_base(&self, raster: &mut dyn TextRaster, title: &str) -> Canvas {
        let c = self.palette();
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
                c.ink,
                true,
                false,
            );
            let sub_top = title_top + p(TITLE_H + 2.0);
            raster.draw(
                &mut canvas,
                &g.subtitle,
                [left, sub_top as i32, right, (sub_top + p(SUB_H)) as i32],
                px(HINT_PX),
                if self.error_hint {
                    c.notice
                } else {
                    c.ink_soft
                },
                false,
                false,
            );
            return canvas;
        }
        if self.selection.is_some() {
            self.paint_selection(raster, &mut canvas, title);
            return canvas;
        }
        let translate = self.input_mode == InputMode::Translate;
        let character = matches!(self.theme, Theme::Character { .. });
        let solid = self.theme.stationery() && self.input_mode == InputMode::Chinese;
        canvas.round(
            g.chip,
            p(if character { 9. } else { 6. }),
            if solid {
                c.accent
            } else if translate {
                c.chip_tr
            } else {
                c.chip_zh
            },
            1.0,
        );
        let [cl, ct, cr, cb] = g.chip;
        raster.draw(
            &mut canvas,
            g.chip_text,
            [cl as i32, ct as i32, cr as i32, cb as i32],
            px(CHIP_PX),
            if solid {
                c.paper
            } else if translate {
                c.accent
            } else {
                c.ink_soft
            },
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
            c.ink_soft,
            false,
            false,
        );
        if !self.hint_row() {
            return canvas;
        }
        canvas.round(
            [
                l + p(PAD_X),
                g.row3.0 - p(1.5),
                r - p(PAD_X),
                g.row3.0 - p(0.5),
            ],
            p(0.5),
            c.edge,
            0.7,
        );
        raster.draw(
            &mut canvas,
            &g.hint,
            [left, g.row3.0 as i32, right, g.row3.1 as i32],
            px(HINT_PX),
            if self.status.is_empty() {
                c.ink_faint
            } else {
                c.notice
            },
            false,
            false,
        );
        canvas
    }

    fn paint_selection(&self, raster: &mut dyn TextRaster, canvas: &mut Canvas, title: &str) {
        let c = self.palette();
        let s = self.scale;
        let p = |v: f32| v * s;
        let px = |v: f32| (v * s).round() as i32;
        let g = &self.geom;
        let Some(view) = self.selection.as_ref() else {
            return;
        };
        let [l, _, r, _] = g.card;
        let left = (l + p(PAD_X)) as i32;
        let right = (r - p(PAD_X)) as i32;
        let radius = if matches!(self.theme, Theme::Character { .. }) {
            9.
        } else {
            6.
        };
        canvas.round(g.chip, p(radius), c.chip_tr, 1.0);
        let [cl, ct, cr, cb] = g.chip;
        raster.draw(
            canvas,
            g.chip_text,
            [cl as i32, ct as i32, cr as i32, cb as i32],
            px(CHIP_PX),
            c.accent,
            false,
            true,
        );
        raster.draw(
            canvas,
            &g.preedit,
            [
                (cr + p(8.0)) as i32,
                g.row1.0 as i32,
                right,
                g.row1.1 as i32,
            ],
            px(PREEDIT_PX),
            c.ink_faint,
            false,
            false,
        );
        if view.pending() {
            raster.draw(
                canvas,
                title,
                [left, g.row2.0 as i32, right, g.row2.1 as i32],
                px(RESULT_PX),
                c.ink_soft,
                false,
                false,
            );
        } else {
            let color = if view.error.is_some() {
                c.notice
            } else {
                c.ink
            };
            for (index, line) in g.lines.iter().enumerate() {
                let top = g.row2.0 + p(RESULT_LINE_H) * index as f32;
                raster.draw(
                    canvas,
                    line,
                    [left, top as i32, right, (top + p(RESULT_LINE_H)) as i32],
                    px(RESULT_PX),
                    color,
                    false,
                    false,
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
            c.edge,
            0.7,
        );
        raster.draw(
            canvas,
            &g.hint,
            [left, g.row3.0 as i32, right, g.row3.1 as i32],
            px(HINT_PX),
            c.ink_faint,
            false,
            false,
        );
    }

    fn paint_candidates(&self, raster: &mut dyn TextRaster) -> Canvas {
        let c = self.palette();
        let s = self.scale;
        let p = |v: f32| v * s;
        let px = |v: f32| (v * s).round() as i32;
        let g = &self.geom;
        let mut canvas = Canvas::new(g.width, g.height);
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
                    if enabled { c.ink_soft } else { c.edge },
                    false,
                    true,
                );
            }
        }
        let highlighted = self.highlighted.min(g.cells.len().saturating_sub(1));
        for (index, cell) in g.cells.iter().enumerate() {
            let selected = index == highlighted;
            let label_left = cell.left + p(CELL_PAD);
            let number_left = if self.theme.stationery() {
                (label_left - p(1.5)).round()
            } else {
                label_left
            };
            // Keep the key number anchored to its text as the wider wash
            // slides underneath. No change to measurement or hit boxes.
            let keycap = self.theme.stationery() && selected;
            if keycap {
                let mid = (g.row2.0 + g.row2.1) * 0.5;
                canvas.round(
                    [
                        number_left - p(3.5),
                        mid - p(9.0),
                        number_left + cell.label_w + p(3.0),
                        mid + p(9.0),
                    ],
                    p(4.5),
                    c.accent,
                    1.0,
                );
            }
            raster.draw(
                &mut canvas,
                &(index + 1).to_string(),
                [
                    number_left as i32,
                    g.row2.0 as i32,
                    (number_left + cell.label_w + p(1.0)) as i32,
                    g.row2.1 as i32,
                ],
                px(LABEL_PX),
                if keycap {
                    c.paper
                } else if selected {
                    c.accent
                } else {
                    c.ink_faint
                },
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
                if selected && !keycap { c.accent } else { c.ink },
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
        let Some(original) = self.look.ready(mood) else {
            return false;
        };
        let height = (original.height() as f32 * width as f32 / original.width() as f32)
            .round()
            .max(1.0) as u32;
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
        let c = self.palette();
        let s = self.scale;
        let p = |v: f32| v * s;
        let fade = self.fade();
        let elapsed = self.since.elapsed().as_secs_f32();
        let compact = self.geom.compact;
        // The compact badge title and a pending selection both show a live
        // "本地翻译中 · Ns" counter; the base layer is repainted when it changes.
        let title = if compact || self.selection_pending() {
            self.title()
        } else {
            String::new()
        };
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
            // Pointer hover: a quiet pill under a non-selected candidate or arrow.
            let hover_rect = match self.hovered {
                Some(Hit::Candidate(index)) if index < cells.len() && index as f32 != target => {
                    Some((cells[index].left, cells[index].width))
                }
                Some(hit @ (Hit::PrevPage | Hit::NextPage)) => self.geom.arrows_left.map(|a| {
                    let half = p(ARROWS_W) * 0.5;
                    (if hit == Hit::PrevPage { a } else { a + half }, half)
                }),
                _ => None,
            };
            if let Some((left, width)) = hover_rect {
                canvas.round(
                    [
                        left,
                        self.geom.row2.0 + p(2.0),
                        left + width,
                        self.geom.row2.1 - p(2.0),
                    ],
                    p(9.0),
                    c.hover,
                    1.0,
                );
            }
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
            let top = self.geom.row2.0 + p(2.);
            let bottom = self.geom.row2.1 - p(2.);
            let rect = [left, top, left + width, bottom];
            if matches!(self.theme, Theme::Character { .. }) {
                // A hairline rim stays with the moving highlight. Text and
                // hit boxes remain fixed even in the middle of a slide.
                let d = p(1.);
                canvas.round(rect, p(9.), c.accent, 0.37 * breathe);
                canvas.round(
                    [left + d, top + d, left + width - d, bottom - d],
                    p(8.),
                    c.pill,
                    1.,
                );
            } else {
                canvas.round(rect, p(9.), c.pill, breathe);
            }
            if let Some((_, layer)) = &self.layer_b {
                canvas.composite(layer);
            }
        }
        if self.prefs.mascot {
            // Keep both frames alive until the wave has been composited.
            if self.sprites.len() >= 10 {
                self.sprites.clear();
            }
            let keys = self.prefs.animations
                && self.mood == Mood::Peek
                && !self.mode_hint
                && self.selection.is_none()
                && self.motion.typing()
                && self.look.ready(Mood::Typing).is_some();
            // Keep the original's keyboard centred at the same width as
            // her idle frame. The square sheet already includes padding.
            let width = if self.look == Look::Classic {
                self.geom.sprite_w
            } else {
                (self.geom.sprite_w as f32 * SPRITE_ASPECT).round() as u32
            };
            let frame_mood = if keys {
                Mood::Typing
            } else if self.mood == Mood::Peek
                && self.prefs.animations
                && (((elapsed % 4.2) > 3.80 && (elapsed % 4.2) < 3.94) || self.motion.wincing())
            {
                Mood::Blink
            } else {
                self.mood
            };
            let has_frame = self.scaled_sprite(frame_mood, width);
            let has_wave = self.look == Look::Classic
                && self.mood == Mood::Success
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
                let left = (card_right - image.width() as f32 - p(10.0)).round();
                let rest = card_top + image.height() as f32 * SPRITE_REST;
                // Never above the window: her head would be cut off.
                let bottom = if self.look.portrait() {
                    card_top
                } else if keys {
                    // Keep her hands at their normal height when the keyboard appears.
                    rest.max(image.height() as f32)
                } else {
                    (rest + bob - p(self.motion.lift())).max(image.height() as f32)
                };
                let wave = has_wave.then(|| {
                    &self
                        .sprites
                        .iter()
                        .find(|(m, w, _)| *m == Mood::SuccessWave && *w == width)
                        .unwrap()
                        .2
                });
                canvas.figure(
                    image,
                    wave.map(|wave| (wave, wave_mix(elapsed))),
                    left,
                    bottom,
                    1.,
                    self.motion.lean(),
                    false,
                    1.0,
                );
                if keys {
                    canvas.key_lights(left, bottom, width as f32, self.motion.keys(), c.accent);
                }
                // Sparkles by her head, on the side facing the candidates.
                let head_x = left + image.width() as f32 * 0.22;
                let head_y = bottom - image.height() as f32 * 0.78;
                if self.mood == Mood::Thinking && self.theme.stationery() {
                    // A quiet travelling ellipsis in the empty space above
                    // the card, clear of both the title and the mascot.
                    for i in 0..3 {
                        let phase = elapsed * 5.0 - i as f32 * 0.85;
                        let rise = if self.prefs.animations {
                            phase.sin().max(0.0)
                        } else {
                            0.0
                        };
                        let x = left - p(7.0 + (2 - i) as f32 * 7.0);
                        let y = card_top - p(10.0 + 3.0 * rise);
                        let r = p(2.0);
                        canvas.round([x - r, y - r, x + r, y + r], r, c.accent, 0.7 + 0.3 * rise);
                    }
                }
                for sparkle in self.motion.sparkles() {
                    canvas.sparkle(
                        head_x + p(sparkle.dx),
                        head_y + p(sparkle.dy),
                        p(sparkle.radius),
                        c.accent,
                        c.paper,
                        sparkle.alpha,
                    );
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
        hints: true,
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
                "翻译草稿 · 中→英"
            }
            .into();
        }
        "error" => {
            skin.mode_hint = true;
            skin.error_hint = true;
            skin.text = "拼音服务未就绪".into();
            skin.status = "稍后重试，或 Shift 切到英文".into();
        }
        "thinking" | "thinking-ink" => {
            if scenario == "thinking-ink" {
                skin.theme = Theme::Ink;
            }
            skin.mood = Mood::Thinking;
            skin.input_mode = InputMode::Translate;
            skin.since = Instant::now() - std::time::Duration::from_secs(3);
        }
        "success" => skin.mood = Mood::Success,
        "selection" | "selection-dark" | "selection-paper" | "selection-ink" => {
            skin.theme = match scenario {
                "selection-dark" => Theme::Dark,
                "selection-paper" => Theme::Paper,
                "selection-ink" => Theme::Ink,
                _ => Theme::Light,
            };
            skin.selection = Some(SelectionView {
                source: "请把会议纪要整理好，明天上午发给全组同事确认。".into(),
                direction: Direction::ChineseToEnglish,
                result: Some(
                    "Please tidy up the meeting minutes and send them to everyone on the team for confirmation tomorrow morning."
                        .into(),
                ),
                error: None,
                run: false,
            });
        }
        "run-pending" => {
            skin.mood = Mood::Thinking;
            skin.since = Instant::now() - std::time::Duration::from_secs(1);
            skin.selection = Some(SelectionView {
                source: "我稍后把会议纪要发给你，有问题随时找我。".into(),
                run: true,
                ..Default::default()
            });
        }
        "selection-pending" => {
            skin.mood = Mood::Thinking;
            skin.since = Instant::now() - std::time::Duration::from_secs(2);
            skin.selection = Some(SelectionView {
                source: "The build is green; ship it after lunch.".into(),
                direction: Direction::EnglishToChinese,
                ..Default::default()
            });
        }
        "selection-error" => {
            skin.selection = Some(SelectionView {
                source: "明天见".into(),
                error: Some("本机 Ollama 未启动：请运行 ollama serve 后重试".into()),
                ..Default::default()
            });
        }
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
        "english-draft" => {
            // Shift tapped inside a draft: English joins the same draft.
            skin.input_mode = InputMode::English;
            skin.text = "我明天用 Python".into();
        }
        "draft" => {
            skin.input_mode = InputMode::Translate;
            skin.text = "我稍后把文件发给你".into();
        }
        "chinese-draft" => {
            // Default Chinese: selections stay in the draft until Enter/Ctrl+Enter.
            skin.text = "我明天三点kai hui".into();
            skin.candidates = vec![
                "开会".into(),
                "开回".into(),
                "凯辉".into(),
                "开".into(),
                "凯".into(),
            ];
            skin.has_next_page = true;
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
            skin.theme = match scenario {
                "dark" => Theme::Dark,
                "paper" => Theme::Paper,
                "ink" => Theme::Ink,
                _ => Theme::Light,
            };
            skin.hovered = (scenario == "dark").then_some(Hit::Candidate(2));
            skin.prefs.hints = scenario != "minimal";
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
    #[test]
    fn costumes_have_nine_distinct_frames_and_switch_without_stale_pixels() {
        let mut views = ["candidate", "selection-pending", "selection-ink"]
            .map(|name| (name, preview_skin(name, 1.0), Vec::new()));
        for (look, key, _) in LOOKS.into_iter().skip(1) {
            assert!(look.load_sheet(), "{key}");
            let mut seen = std::collections::HashSet::new();
            for mood in [
                Mood::Peek,
                Mood::Blink,
                Mood::Thinking,
                Mood::Success,
                Mood::Heart,
                Mood::Nap,
                Mood::Intro,
                Mood::Action,
                Mood::Finale,
            ] {
                let tile = look.ready(mood).unwrap();
                assert_eq!(tile.dimensions(), (240, 240));
                assert!(tile.pixels().any(|p| p[3] == 0), "{key} {mood:?}");
                // Downsampling translucent inks may leave no exact 255s.
                let solid = tile.pixels().filter(|p| p[3] >= 240).count();
                assert!(solid > tile.as_raw().len() / 16, "{key} {mood:?} ({solid})");
                assert!(seen.insert(tile.as_raw()), "{key} {mood:?}");
            }
            for (scenario, strip, previous) in &mut views {
                strip.set_look(look);
                assert!(strip.sprites.is_empty());
                strip.layout(&mut Mono, 1920);
                let pixels = strip.paint(&mut Mono).pixels;
                assert!(!strip.sprites.is_empty(), "{scenario} {key}");
                assert!(pixels != *previous, "{scenario} {key}");
                *previous = pixels;
            }
        }
    }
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
    fn wrap_breaks_english_at_spaces_and_chinese_anywhere() {
        // Mono: ASCII = px/2, so 10 px text gives 5 px per letter.
        let lines = wrap(&mut Mono, "send the notes today", 10, 50.0, 4);
        assert_eq!(lines, ["send the", "notes", "today"]);
        let lines = wrap(&mut Mono, "会议纪要整理好", 10, 30.0, 4);
        assert_eq!(lines, ["会议纪", "要整理", "好"]);
        let lines = wrap(&mut Mono, "https://example.com/very/long", 10, 50.0, 8);
        assert!(lines.iter().all(|l| Mono.measure(l, 10, false) <= 50));
        assert_eq!(lines.concat(), "https://example.com/very/long");
    }
    #[test]
    fn wrap_cuts_to_the_line_limit_with_an_ellipsis() {
        let lines = wrap(&mut Mono, &"word ".repeat(40), 10, 50.0, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with('…'));
        assert!(lines.iter().all(|l| Mono.measure(l, 10, false) <= 50));
    }
    #[test]
    fn pointer_hits_candidates_and_only_enabled_arrows() {
        let mut skin = preview_skin("candidate", 1.0);
        skin.prefs.mascot = false;
        skin.layout(&mut Mono, 1920);
        let g = skin.geom.clone();
        let y = ((g.row2.0 + g.row2.1) * 0.5) as i32;
        for (index, cell) in g.cells.iter().enumerate() {
            let x = (cell.left + cell.width * 0.5) as i32;
            assert_eq!(skin.hit_test(x, y), Hit::Candidate(index));
        }
        let arrows = g.arrows_left.unwrap();
        let half = ARROWS_W * 0.5;
        assert_eq!(
            skin.hit_test((arrows + half * 1.5) as i32, y),
            Hit::NextPage
        );
        // No previous page: the "‹" area is inert.
        assert_eq!(skin.hit_test((arrows + half * 0.5) as i32, y), Hit::Panel);
        assert_eq!(skin.hit_test(0, 0), Hit::Outside);
        assert!(skin.set_hover(Hit::Candidate(1)));
        assert!(!skin.set_hover(Hit::Candidate(1)));
        assert!(skin.set_hover(Hit::Panel));
        assert_eq!(skin.hovered, None);
    }
    #[test]
    fn hovering_choices_glances_once_per_entry_and_respects_preferences() {
        for (animations, mascot) in [(true, true), (false, true), (true, false)] {
            let mut strip = preview_skin("ink", 1.0);
            strip.prefs.animations = animations;
            strip.prefs.mascot = mascot;
            strip.set_hover(Hit::Candidate(1));
            strip.set_hover(Hit::Panel); // narrow gap between cells
            strip.set_hover(Hit::Candidate(2));
            strip.set_hover(Hit::NextPage);
            assert_eq!(strip.motion.kicks.len(), usize::from(animations && mascot));
            assert_eq!(strip.highlighted, 0);
        }
    }
    #[test]
    fn themes_change_pixels_without_moving_candidate_or_arrow_targets() {
        for scale in [1.0, 1.5, 2.0] {
            let mut strip = preview_skin("candidate", scale);
            strip.prefs.mascot = false;
            let size = strip.layout(&mut Mono, 1920);
            let y = ((strip.geom.row2.0 + strip.geom.row2.1) * 0.5) as i32;
            let hits = |s: &Skin| (0..size.0).map(|x| s.hit_test(x, y)).collect::<Vec<_>>();
            let expected = hits(&strip);
            let mut pixels = strip.paint(&mut Mono).pixels;
            strip.set_look(Look::Aria);
            for theme in [
                Theme::Paper,
                Theme::Ink,
                Theme::Character { dark: false },
                Theme::Character { dark: true },
            ] {
                strip.theme = theme;
                assert_eq!(strip.layout(&mut Mono, 1920), size);
                assert_eq!(hits(&strip), expected);
                let next = strip.paint(&mut Mono).pixels;
                assert!(pixels != next);
                pixels = next;
            }
        }
    }
    #[test]
    fn stationery_and_character_palettes_keep_small_labels_legible() {
        fn luminance(rgb: [u8; 3]) -> f32 {
            let [r, g, b] = rgb.map(|v| {
                let x = f32::from(v) / 255.0;
                if x <= 0.04045 {
                    x / 12.92
                } else {
                    ((x + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        }
        let characters = LOOKS.into_iter().flat_map(|(look, _, _)| {
            [false, true].map(move |dark| *Theme::Character { dark }.palette(look))
        });
        for c in [PAPER, INK].into_iter().chain(characters) {
            for (a, b) in [
                (c.paper, c.accent),
                (c.ink_faint, c.paper),
                (c.ink_faint, c.hover),
                (c.ink_faint, c.pill),
                (c.accent, c.chip_tr),
                (c.ink, c.pill),
                (c.ink_soft, c.pill),
                (c.ink_soft, c.chip_zh),
                (c.notice, c.paper),
            ] {
                let (x, y) = (luminance(a), luminance(b));
                assert!(
                    (x.max(y) + 0.05) / (x.min(y) + 0.05) >= 4.5,
                    "{a:?} on {b:?}"
                );
            }
        }
    }
    #[test]
    fn each_emblem_fits_in_the_reserved_space_and_disappears_with_the_mascot() {
        for scale in [0.75, 1., 1.5, 2.25, 4.] {
            let mut marks = std::collections::HashSet::new();
            for (look, key, _) in LOOKS {
                let mut canvas = Canvas::new((80. * scale) as i32, (30. * scale) as i32);
                // Same primary colour for every look so colour alone
                // can't hide a missing pictogram.
                character_art::emblem(&mut canvas, look, &LIGHT, 40. * scale, 15. * scale, scale);
                let mut mask = Vec::new();
                for (i, pixel) in canvas.pixels.chunks_exact(4).enumerate() {
                    if pixel[3] != 0 {
                        let x = (i % canvas.width as usize) as f32 / scale;
                        let y = (i / canvas.width as usize) as f32 / scale;
                        assert!((6.0..74.).contains(&x) && (5.0..25.).contains(&y), "{key}");
                        if (30.0..50.0).contains(&x) {
                            mask.push((i, pixel[3]));
                        }
                    }
                }
                assert!(!mask.is_empty() && marks.insert(mask), "{key}");
            }
        }
        for scenario in ["candidate", "selection"] {
            let mut strip = preview_skin(scenario, 1.);
            strip.set_look(Look::Celadon);
            strip.theme = Theme::Character { dark: false };
            for visible in [true, false] {
                strip.prefs.mascot = visible;
                strip.layout(&mut Mono, 1280);
                let g = &strip.geom;
                let mut actual = Canvas::new(g.width, g.height);
                strip.paint_card(&mut actual);
                let mut plain = actual.clone();
                plain.paper(g.card, 14., strip.theme, strip.look, 1.);
                let mut changed = false;
                for y in g.card[1] as i32 + 2..g.card[1] as i32 + 34 {
                    for x in g.card[2] as i32 - 80..g.card[2] as i32 - 15 {
                        let i = 4 * (y * g.width + x) as usize;
                        changed |= actual.pixels[i..i + 4] != plain.pixels[i..i + 4];
                    }
                }
                assert_eq!(visible, changed);
            }
        }
    }
    #[test]
    fn character_colors_update_with_hidden_sprites_and_fixed_themes_stay_fixed() {
        for scenario in ["candidate", "translate", "selection", "thinking"] {
            let mut strip = preview_skin(scenario, 1.0);
            strip.prefs.mascot = false;
            for dark in [false, true] {
                strip.theme = Theme::Character { dark };
                strip.layout(&mut Mono, 1920);
                let mut accents = std::collections::HashSet::new();
                let mut previous = Vec::new();
                for (look, key, _) in LOOKS {
                    strip.set_look(look);
                    assert!(accents.insert(strip.palette().accent), "{key}");
                    let pixels = strip.paint(&mut Mono).pixels;
                    assert!(pixels != previous, "{scenario} {key}");
                    assert!(strip.sprites.is_empty());
                    previous = pixels;
                }
            }
            for fixed in [Theme::Light, Theme::Dark, Theme::Paper, Theme::Ink] {
                strip.theme = fixed;
                strip.layout(&mut Mono, 1920);
                let initial = strip.paint(&mut Mono).pixels;
                strip.set_look(Look::Flurry);
                assert!(strip.paint(&mut Mono).pixels == initial);
                strip.set_look(Look::Matsuri);
                assert!(strip.paint(&mut Mono).pixels == initial);
            }
        }
    }
    #[test]
    fn selection_card_grows_with_the_result_and_offers_replace() {
        let mut pending = preview_skin("selection-pending", 1.0);
        assert!(!pending.compact());
        let (_, pending_h) = pending.layout(&mut Mono, 1920);
        assert_eq!(pending.selection_hint(), "Esc 停止");
        let mut done = preview_skin("selection", 1.0);
        let (done_w, done_h) = done.layout(&mut Mono, 1920);
        assert!(done.geom.lines.len() > 1, "long English wraps");
        assert!(done_h > pending_h);
        assert!(done_w as f32 <= SELECTION_MAX_W + 2.0 * MARGIN + 1.0);
        assert!(done.selection_hint().contains("Enter 替换"));
        assert_eq!(done.hit_test(done_w / 2, done.card_top() + 4), Hit::Panel);
    }
    #[test]
    fn hints_off_gives_a_two_row_strip_but_errors_still_show() {
        let mut with = preview_skin("candidate", 1.0);
        let (_, with_h) = with.layout(&mut Mono, 1920);
        let mut without = preview_skin("candidate", 1.0);
        without.prefs.hints = false;
        let (_, without_h) = without.layout(&mut Mono, 1920);
        assert!(without_h < with_h);
        without.status = "拼音服务中断 · Enter 按字母上屏 · Esc 取消".into();
        assert_eq!(without.layout(&mut Mono, 1920).1, with_h);
    }
    #[test]
    fn dark_mode_swaps_the_whole_palette() {
        let light = preview_skin("candidate", 1.0);
        let dark = preview_skin("dark", 1.0);
        assert_eq!(*light.palette(), LIGHT);
        assert_eq!(*dark.palette(), DARK);
        assert!(DARK.paper.iter().sum::<u8>() < LIGHT.paper.iter().map(|v| v / 3).sum::<u8>());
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
        assert!(skin.hint().contains("Ctrl+Enter 直接译英"));
        let mut draft = preview_skin("chinese-draft", 1.0);
        assert!(draft.hint().contains("Enter 中文上屏"));
        assert!(draft.hint().contains("Ctrl+Enter 英文上屏"));
        draft.candidates.clear();
        assert!(draft.hint().contains("Shift 写英文"));
        let english = preview_skin("english-draft", 1.0);
        assert!(english.hint().starts_with("Shift 回中文"));
        assert!(english.hint().contains("Ctrl+Enter 英文上屏"));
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
        assert!(without.hint().contains("Ctrl+Shift+Enter 译成日文"));
    }
    #[test]
    fn a_japanese_run_names_its_direction_and_its_own_retry_key() {
        let mut skin = preview_skin("run-pending", 1.0);
        skin.layout(&mut Mono, 1920);
        assert_eq!(skin.geom.chip_text, "中→英");
        let view = skin.selection.as_mut().unwrap();
        view.direction = Direction::ChineseToJapanese;
        view.error = Some("无法连接本机 Ollama".into());
        skin.layout(&mut Mono, 1920);
        assert_eq!(skin.geom.chip_text, "中→日");
        assert!(skin.selection_hint().starts_with("Ctrl+Shift+Enter 重试"));
    }
    #[test]
    fn a_japanese_selection_names_its_direction_and_its_own_retry_key() {
        let mut skin = preview_skin("selection-error", 1.0);
        assert!(skin.selection_hint().starts_with("Ctrl+Alt+T 重试"));
        for (direction, chip) in [
            (Direction::ChineseToJapanese, "中→日"),
            (Direction::EnglishToJapanese, "英→日"),
        ] {
            skin.selection.as_mut().unwrap().direction = direction;
            skin.layout(&mut Mono, 1920);
            assert_eq!(skin.geom.chip_text, chip);
            assert!(skin.selection_hint().starts_with("Ctrl+Alt+Shift+T 重试"));
        }
    }
    #[test]
    fn mascot_peeks_less_than_the_old_96_dip_header() {
        let mut skin = preview_skin("candidate", 1.0);
        skin.layout(&mut Mono, 1920);
        assert!(skin.card_top() <= 58, "{}", skin.card_top());
        // Transparent room to hop into, only when she can hop.
        skin.prefs.animations = true;
        skin.layout(&mut Mono, 1920);
        assert!(
            skin.card_top() <= 58 + HOP_ROOM as i32,
            "{}",
            skin.card_top()
        );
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

    #[test]
    fn a_key_typed_mid_tap_keeps_the_face_stable() {
        let now = Instant::now();
        let mut motion = Motion::default();
        motion.kick_at(Reaction::Key, now - std::time::Duration::from_millis(40));
        let before = (motion.lift(), motion.lean());
        motion.kick_at(Reaction::Key, Instant::now());
        let after = (motion.lift(), motion.lean());
        assert!((before.0 - after.0).abs() < 0.2, "{before:?} {after:?}");
        assert!((before.1 - after.1).abs() < 0.01, "{before:?} {after:?}");
        // Keyboard lights alternate without shearing the face.
        assert_eq!(motion.kicks[0].2, -motion.kicks[1].2);
    }
    #[test]
    fn rapid_input_holds_one_pose_and_never_stacks_displacements() {
        use std::time::Duration;
        let mut motion = Motion::default();
        let now = Instant::now();
        for i in (1..=40).rev() {
            let event = if i % 5 == 0 {
                Reaction::Erase
            } else {
                Reaction::Key
            };
            motion.kick_at(event, now - Duration::from_millis(i * 10));
        }
        assert!(motion.typing_at(now));
        assert!(!motion.typing_at(now + Duration::from_millis(801)));
        assert!(!motion.wincing());
        assert_eq!(motion.lean(), 0.);
        assert!((-1.1..=0.9).contains(&motion.lift()));
        assert!(motion.keys().iter().all(|v| (0.0..=1.).contains(v)));
        for _ in 0..6 {
            motion.kick(Reaction::Pick);
        }
        assert!(motion.sparkles().len() <= 1);
        motion.kick(Reaction::Commit);
        assert!(!motion.typing());
    }
    #[test]
    fn keyboard_is_unique_per_look_and_does_not_move_the_candidates() {
        let mut frames = std::collections::HashSet::new();
        let mut strip = preview_skin("candidate", 1.5);
        strip.prefs.animations = true;
        for (look, key, _) in LOOKS {
            assert!(look.load_keyboard(), "{key}");
            let keyboard = look.ready(Mood::Typing).unwrap();
            assert_eq!(keyboard.dimensions(), (240, 240));
            assert!(frames.insert(keyboard.as_raw()), "{key}");
            let opaque = keyboard.pixels().filter(|p| p[3] > 128).count();
            assert!((12000..55000).contains(&opaque), "{key}");
            strip.set_look(look);
            strip.motion = Motion::default();
            let size = strip.layout(&mut Mono, 1920);
            strip.react(Reaction::Key);
            strip.react(Reaction::Key);
            assert_eq!(strip.layout(&mut Mono, 1920), size);
            strip.paint(&mut Mono);
            assert!(
                strip.sprites.iter().any(|(m, _, _)| *m == Mood::Typing),
                "{key}"
            );
        }
    }
    #[test]
    fn selection_keeps_her_still_and_only_lights_the_spacebar() {
        use std::time::Duration;
        let mut motion = Motion::default();
        let now = Instant::now();
        motion.kick_at(Reaction::Key, now - Duration::from_millis(220));
        motion.kick_at(Reaction::Key, now - Duration::from_millis(195));
        motion.kick_at(Reaction::Pick, now - Duration::from_millis(145));
        assert_eq!((motion.lift(), motion.lean()), (0., 0.));
        assert!(motion.typing_at(now));
        let [a, b, space] = motion.keys();
        assert_eq!((a, b), (0., 0.));
        assert!(space > 0.5);
        assert_eq!(motion.sparkles().len(), 1);
        motion.kick(Reaction::Commit);
        assert!(motion.sparkles().is_empty());
        assert_eq!((motion.lift(), motion.lean()), (0., 0.));
    }
    #[test]
    fn confirmation_continues_the_pose_once_and_yields_to_new_input() {
        use std::time::Duration;
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut motion = Motion::default();
        motion.kick_at(Reaction::Key, start);
        motion.kick_at(Reaction::Key, at(100));
        motion.kick_at(Reaction::Commit, at(140));
        use Confirmation::{HoldKeys, Pause, Reply};
        let phase = |ms| motion.confirmation_at(at(ms));
        assert_eq!(phase(140), Some(HoldKeys));
        assert_eq!(phase(455), Some(HoldKeys));
        assert!(matches!(phase(510), Some(Reply(t)) if (t-0.05).abs()<0.001));
        assert_eq!(phase(1341), None);
        motion.kick_at(Reaction::Key, at(300));
        assert!(motion.typing_at(at(300)));
        assert_eq!(motion.confirmation_at(at(300)), None);
        // After a long pause the keyboard must not reappear.
        motion.kick_at(Reaction::Commit, at(1200));
        assert_eq!(motion.confirmation_at(at(1200)), Some(Pause));
        assert!(matches!(motion.confirmation_at(at(1400)), Some(Reply(t)) if (t-0.08).abs()<0.001));
        assert_eq!(motion.confirmation_at(at(2401)), None);
    }
    #[test]
    fn pointer_selection_holds_the_keyboard_and_draft_width_until_hide() {
        for scale in [1., 1.25, 1.5, 2.] {
            let mut strip = preview_skin("candidate", scale);
            strip.prefs.animations = true;
            strip.candidates = vec!["长一点的候选词".into(); 5];
            strip.react(Reaction::Key);
            strip.react(Reaction::Key);
            let (w, h) = strip.layout(&mut Mono, 1920);
            assert!(strip.set_hover(Hit::Candidate(1)));
            assert!(strip.motion.typing());
            assert!(strip.motion.glance().is_none());
            strip.text = "你好".into();
            strip.candidates.clear();
            strip.has_next_page = false;
            strip.react(Reaction::Pick);
            let (draft_w, draft_h) = strip.layout(&mut Mono, 1920);
            assert!(strip.motion.typing());
            assert_eq!(w, draft_w);
            assert!(draft_h < h && strip.geom.cells.is_empty());
            assert!(strip.layout(&mut Mono, 560).0 <= 560);
            strip.end_draft();
            assert!(!strip.motion.moving());
            assert!(strip.layout(&mut Mono, 1920).0 < w);
        }
    }
    #[test]
    fn an_old_commit_has_no_motion_or_particles() {
        let mut motion = Motion::default();
        motion.kick_at(
            Reaction::Commit,
            Instant::now() - std::time::Duration::from_secs(2),
        );
        assert_eq!(motion.lift(), 0.0);
        assert_eq!(motion.lean(), 0.0);
        assert!(!motion.moving());
        assert!(motion.sparkles().is_empty());
    }
    #[test]
    fn leaning_moves_her_top_but_not_her_base() {
        let image = RgbaImage::from_pixel(4, 10, image::Rgba([200, 100, 50, 255]));
        let mut canvas = Canvas::new(40, 30);
        canvas.figure(&image, None, 10.0, 20.0, 1.0, 0.3, false, 1.0);
        let first_lit = |y: i32| {
            (0..canvas.width)
                .find(|x| canvas.pixels[((y * canvas.width + x) * 4 + 3) as usize] > 200)
        };
        assert_eq!(first_lit(19), Some(10), "base stays");
        assert_eq!(first_lit(10), Some(13), "top leans right by 0.3 per row");
    }
    #[test]
    fn draft_changes_are_classified_without_reading_the_words() {
        use Reaction::*;
        for (before, after, expected) in [
            ("ni", "ni h", Some(Key)),
            ("", "n", Some(Key)),
            ("ni hao", "你好", Some(Pick)),
            ("我明天kai hui", "我明天开会", Some(Pick)),
            ("ni hao shi jie", "你好shi jie", Some(Pick)),
            ("我明天kai", "我明天ka", Some(Erase)),
            ("你好", "你", Some(Erase)),
            // Rime re-spacing syllables is not a deletion.
            ("xi an", "xiang", Some(Key)),
            ("我明天", "我明天，", Some(Key)),
            ("我明天用", "我明天用P", Some(Key)),
            ("ni hao", "ni hao", None),
            // ü is pinyin, not Chinese (lv shows as lü).
            ("l", "lü", Some(Key)),
            ("lü", "绿", Some(Pick)),
            ("nü ren", "女ren", Some(Pick)),
            ("lü", "l", Some(Erase)),
        ] {
            assert_eq!(reaction_for(before, after), expected, "{before} -> {after}");
        }
    }
}
