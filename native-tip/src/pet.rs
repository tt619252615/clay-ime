//! Desktop Taotao: a small mascot that stays on screen while Clay is the input
//! method of the focused app. She sits on a status plate (中/英 badge + what
//! the input method is doing) and moves with it: a hop per keystroke, holding
//! the Enter key while translating, waving when English lands, dozing when
//! idle, waving back when patted. Pure model, layout and painting like
//! skin.rs; candidate_ui.rs owns the window. Pixels are premultiplied BGRA.
use super::skin::{
    sprite_ready, wave_mix, Canvas, InputMode, Mood, Palette, TextRaster, DARK, LIGHT,
};
use image::{imageops::FilterType, RgbaImage};
use std::time::Instant;

// Geometry in DIPs (scaled by monitor DPI).
const MARGIN: f32 = 8.0; // transparent space for the soft shadow
const SPRITE_W: f32 = 80.0;
const SPRITE_ASPECT: f32 = 0.7; // reserved height / width of the frames
const SPRITE_REST: f32 = 0.22; // part of the sprite resting on the plate
const BUBBLE_H: f32 = 16.0; // room above the head for "…" and "z"
const PLATE_W: f32 = 176.0;
const PLATE_H: f32 = 30.0;
const BADGE: f32 = 22.0;
const CLOSE: f32 = 16.0;
const AVATAR: f32 = 44.0;
const TEXT_PX: f32 = 12.0;
const BADGE_PX: f32 = 12.0;

const HOP_SECONDS: f32 = 0.3;
const GREET_SECONDS: f32 = 1.0;
const DONE_SECONDS: f32 = 1.6;
const FAILED_SECONDS: f32 = 3.0;
const DOZE_AFTER: f32 = 90.0;
const BLINK_PERIOD: f32 = 4.2;

/// What the input method is doing, as far as the mascot shows it. Never any
/// typed text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Activity {
    Idle,
    Typing,
    Translating,
    Done,
    Failed,
}

/// What the pointer is over, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PetHit {
    /// Taotao herself: pat (wave back), or expand when collapsed.
    Sprite,
    /// 中/英 badge: switch input mode.
    Badge,
    /// "–" on the plate: collapse to a small avatar.
    Collapse,
    /// Rest of the plate: drag handle.
    Plate,
    Outside,
}

pub struct Pet {
    pub scale: f32,
    pub dark: bool,
    pub animations: bool,
    /// Chinese or English badge (a running translation keeps the last one).
    pub mode: InputMode,
    pub collapsed: bool,
    pub hovered: Option<PetHit>,
    activity: Activity,
    since: Instant,
    /// Last keystroke or commit: hop, and the clock for dozing off.
    poked: Instant,
    greeted: Option<Instant>,
    sprites: Vec<(Mood, u32, RgbaImage)>,
}

impl Pet {
    pub fn new(animations: bool) -> Self {
        let now = Instant::now();
        Self {
            scale: 1.0,
            dark: false,
            animations,
            mode: InputMode::Chinese,
            collapsed: false,
            hovered: None,
            activity: Activity::Idle,
            since: now,
            poked: now,
            greeted: None,
            sprites: vec![],
        }
    }
    fn palette(&self) -> &'static Palette {
        if self.dark {
            &DARK
        } else {
            &LIGHT
        }
    }
    fn p(&self, value: f32) -> f32 {
        value * self.scale
    }

    // ------------------------------------------------------------ state
    pub fn set_mode(&mut self, mode: InputMode) {
        if mode != InputMode::Translate && mode != self.mode {
            self.mode = mode;
            self.poke();
        }
    }
    pub fn set_activity(&mut self, activity: Activity) {
        if activity != self.activity {
            self.activity = activity;
            self.since = Instant::now();
        }
    }
    /// A keystroke reached the draft (or it was committed): small hop.
    pub fn poke(&mut self) {
        self.poked = Instant::now();
    }
    /// Patted: wave back.
    pub fn greet(&mut self) {
        self.greeted = Some(Instant::now());
        self.poke();
    }
    /// Done/Failed are shown briefly, then she is idle again.
    pub fn activity(&self) -> Activity {
        let elapsed = self.since.elapsed().as_secs_f32();
        match self.activity {
            Activity::Done if elapsed > DONE_SECONDS => Activity::Idle,
            Activity::Failed if elapsed > FAILED_SECONDS => Activity::Idle,
            other => other,
        }
    }
    fn dozing(&self) -> bool {
        self.activity() == Activity::Idle
            && self.hovered.is_none()
            && self.poked.elapsed().as_secs_f32() > DOZE_AFTER
    }
    fn greeting(&self) -> Option<f32> {
        self.greeted
            .map(|at| at.elapsed().as_secs_f32())
            .filter(|t| *t < GREET_SECONDS)
    }
    fn hop(&self) -> f32 {
        let t = self.poked.elapsed().as_secs_f32();
        if !self.animations || t >= HOP_SECONDS {
            0.0
        } else {
            (t / HOP_SECONDS * std::f32::consts::PI).sin()
        }
    }
    /// Short motion in progress: render at full frame rate.
    fn moving(&self) -> bool {
        self.animations
            && (self.poked.elapsed().as_secs_f32() < HOP_SECONDS
                || self.greeting().is_some()
                || (self.activity() == Activity::Done && self.since.elapsed().as_secs_f32() < 0.8))
    }
    /// Timer interval the window should use now.
    pub fn tick_ms(&self) -> u32 {
        if self.moving() {
            33
        } else if self.animations && self.activity() == Activity::Translating {
            120
        } else if self.animations && self.dozing() {
            160
        } else if self.animations {
            // Sleep until the next blink starts or ends.
            let phase = self.poked.elapsed().as_secs_f32() % BLINK_PERIOD;
            let start = BLINK_PERIOD - 0.14;
            let wait = if phase < start {
                start - phase
            } else {
                BLINK_PERIOD - phase
            };
            ((wait * 1000.0).ceil() as u32 + 5).clamp(16, 400)
        } else {
            400
        }
    }
    /// Changes whenever the next frame would look different; the window only
    /// repaints then.
    pub fn frame_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let elapsed = self.since.elapsed().as_secs_f32();
        (
            self.activity(),
            self.frame_mood(),
            self.status(),
            self.hovered,
            self.mode == InputMode::English,
            self.collapsed,
            self.dark,
            self.scale.to_bits(),
            self.sprites_ready(),
        )
            .hash(&mut h);
        if self.moving() {
            ((self.poked.elapsed().as_secs_f32() * 30.0) as u32).hash(&mut h);
            (self.greeting().unwrap_or(0.0) * 30.0)
                .to_bits()
                .hash(&mut h);
            ((elapsed * 30.0) as u32).hash(&mut h);
        } else if self.animations && self.activity() == Activity::Translating {
            ((elapsed * 8.0) as u32).hash(&mut h);
        } else if self.animations && self.dozing() {
            ((self.poked.elapsed().as_secs_f32() * 6.0) as u32).hash(&mut h);
        }
        h.finish()
    }
    fn sprites_ready(&self) -> bool {
        sprite_ready(Mood::Peek).is_some()
    }
    fn frame_mood(&self) -> Mood {
        if self.greeting().is_some() {
            return Mood::Success;
        }
        match self.activity() {
            Activity::Translating => Mood::Thinking,
            Activity::Done => Mood::Success,
            _ if self.dozing() => Mood::Blink,
            _ if self.animations
                && (self.poked.elapsed().as_secs_f32() % BLINK_PERIOD) > BLINK_PERIOD - 0.14 =>
            {
                Mood::Blink
            }
            _ => Mood::Peek,
        }
    }
    /// One short line on the plate. Never contains typed text.
    pub fn status(&self) -> String {
        match self.hovered {
            Some(PetHit::Badge) => return "切换中/英".into(),
            Some(PetHit::Collapse) => return "收起".into(),
            Some(PetHit::Sprite) => return "拍拍陶陶".into(),
            Some(PetHit::Plate) => return "拖动移动".into(),
            _ => (),
        }
        match self.activity() {
            Activity::Typing => "草稿中".into(),
            Activity::Translating => {
                let seconds = self.since.elapsed().as_secs();
                if seconds >= 1 {
                    format!("翻译中 {seconds}s")
                } else {
                    "翻译中".into()
                }
            }
            Activity::Done => "已上屏".into(),
            Activity::Failed => "翻译失败".into(),
            Activity::Idle if self.dozing() => "打盹中".into(),
            Activity::Idle if self.mode == InputMode::English => "英文输入".into(),
            Activity::Idle => "中文输入".into(),
        }
    }

    // ----------------------------------------------------------- layout
    /// Window size in pixels.
    pub fn size(&self) -> (i32, i32) {
        if self.collapsed {
            let side = self.p(AVATAR + 2.0 * MARGIN).ceil() as i32;
            return (side, side);
        }
        let width = self.p(PLATE_W + 2.0 * MARGIN).ceil() as i32;
        let height = self.plate()[3] + self.p(MARGIN);
        (width, height.ceil() as i32)
    }
    fn sprite_w(&self) -> u32 {
        self.p(SPRITE_W).round().max(1.0) as u32
    }
    fn plate(&self) -> [f32; 4] {
        let top = self.p(MARGIN + BUBBLE_H + SPRITE_W * SPRITE_ASPECT * (1.0 - SPRITE_REST));
        [
            self.p(MARGIN),
            top.round(),
            self.p(MARGIN + PLATE_W),
            (top + self.p(PLATE_H)).round(),
        ]
    }
    fn badge(&self) -> (f32, f32, f32) {
        let [l, t, _, b] = self.plate();
        let radius = self.p(BADGE) * 0.5;
        (l + self.p(4.0) + radius, (t + b) * 0.5, radius)
    }
    /// Floating "–" on the plate's top-left corner (while hovered).
    fn close(&self) -> (f32, f32, f32) {
        let [l, t, _, _] = self.plate();
        let radius = self.p(CLOSE) * 0.5;
        (l + self.p(2.0), t - self.p(3.0), radius)
    }
    /// Sprite box: (left, top, width, height) at rest. She peeks over the
    /// right end of the plate, clear of the status text.
    fn sprite_box(&self) -> [f32; 4] {
        let [_, t, r, _] = self.plate();
        let width = self.sprite_w() as f32;
        let height = width * SPRITE_ASPECT;
        let left = (r - width - self.p(4.0)).round();
        [left, t + height * SPRITE_REST - height, width, height]
    }
    /// Right end of the status text: just left of her hands.
    fn text_right(&self) -> f32 {
        let [sl, _, sw, _] = self.sprite_box();
        sl + sw * 0.12 - self.p(4.0)
    }
    fn avatar(&self) -> (f32, f32, f32) {
        let radius = self.p(AVATAR) * 0.5;
        let centre = self.p(MARGIN) + radius;
        (centre, centre, radius)
    }
    pub fn hit_test(&self, x: i32, y: i32) -> PetHit {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let inside = |(cx, cy, r): (f32, f32, f32)| (x - cx).powi(2) + (y - cy).powi(2) <= r * r;
        if self.collapsed {
            return if inside(self.avatar()) {
                PetHit::Sprite
            } else {
                PetHit::Outside
            };
        }
        if inside(self.badge()) {
            return PetHit::Badge;
        }
        let (cx, cy, r) = self.close();
        if self.hovered.is_some() && inside((cx, cy, r + self.p(3.0))) {
            return PetHit::Collapse;
        }
        let [l, t, r, b] = self.plate();
        if x >= l && x < r && y >= t && y < b {
            return PetHit::Plate;
        }
        let [sl, st, sw, sh] = self.sprite_box();
        // Only the body: the transparent corners of the frame click through.
        if x >= sl + sw * 0.12 && x < sl + sw * 0.88 && y >= st + sh * 0.05 && y < t {
            return PetHit::Sprite;
        }
        PetHit::Outside
    }
    /// Update hover; returns whether a repaint is needed.
    pub fn set_hover(&mut self, hit: PetHit) -> bool {
        let hovered = (hit != PetHit::Outside).then_some(hit);
        let changed = hovered != self.hovered;
        self.hovered = hovered;
        changed
    }

    // ------------------------------------------------------------ paint
    fn scaled(&mut self, mood: Mood, width: u32) -> Option<usize> {
        if let Some(index) = self
            .sprites
            .iter()
            .position(|(m, w, _)| *m == mood && *w == width)
        {
            return Some(index);
        }
        // Never wait for the background decoder on the UI thread.
        let original = sprite_ready(mood)?;
        let height = (original.height() as f32 * width as f32 / original.width() as f32)
            .round()
            .max(1.0) as u32;
        self.sprites.push((
            mood,
            width,
            image::imageops::resize(original, width, height, FilterType::Lanczos3),
        ));
        Some(self.sprites.len() - 1)
    }

    pub fn paint(&mut self, raster: &mut dyn TextRaster) -> Canvas {
        // Bounded cache; cleared only here so indices stay valid while painting.
        if self.sprites.len() > 24 {
            self.sprites.clear();
        }
        let (width, height) = self.size();
        let mut canvas = Canvas::new(width, height);
        if self.collapsed {
            self.paint_avatar(raster, &mut canvas);
        } else {
            self.paint_plate(raster, &mut canvas);
            self.paint_sprite(&mut canvas);
            self.paint_bubble(raster, &mut canvas);
        }
        canvas
    }

    fn paint_shadowed(&self, canvas: &mut Canvas, rect: [f32; 4], radius: f32) {
        let c = self.palette();
        let [l, t, r, b] = rect;
        for spread in (1..=8).rev() {
            let alpha = (9 - spread) as f32 * c.shadow_alpha * 1.6;
            let e = self.p(spread as f32 * 0.6);
            canvas.round(
                [l - e, t + self.p(2.0) - e, r + e, b + self.p(2.0) + e],
                radius + e,
                c.shadow,
                alpha,
            );
        }
        let one = self.p(1.0);
        canvas.round(
            [l - one, t - one, r + one, b + one],
            radius + one,
            c.edge,
            1.0,
        );
        canvas.round(rect, radius, c.paper, 1.0);
    }

    fn paint_badge(
        &self,
        raster: &mut dyn TextRaster,
        canvas: &mut Canvas,
        (cx, cy, radius): (f32, f32, f32),
        px: f32,
    ) {
        let c = self.palette();
        let english = self.mode == InputMode::English;
        let hovered = self.hovered == Some(PetHit::Badge);
        let fill = if english { c.chip_zh } else { c.accent };
        canvas.round(
            [cx - radius, cy - radius, cx + radius, cy + radius],
            radius,
            if hovered && english { c.pill } else { fill },
            1.0,
        );
        raster.draw(
            canvas,
            if english { "英" } else { "中" },
            [
                (cx - radius) as i32,
                (cy - radius) as i32,
                (cx + radius).ceil() as i32,
                (cy + radius).ceil() as i32,
            ],
            self.p(px).round() as i32,
            if english { c.ink_soft } else { c.paper },
            true,
            true,
        );
    }

    fn paint_plate(&self, raster: &mut dyn TextRaster, canvas: &mut Canvas) {
        let c = self.palette();
        let plate = self.plate();
        let [l, t, r, b] = plate;
        self.paint_shadowed(canvas, plate, (b - t) * 0.5);
        if self.hovered == Some(PetHit::Plate) {
            canvas.round(
                [
                    l + self.p(2.0),
                    t + self.p(2.0),
                    r - self.p(2.0),
                    b - self.p(2.0),
                ],
                (b - t) * 0.5 - self.p(2.0),
                c.hover,
                1.0,
            );
        }
        let badge = self.badge();
        self.paint_badge(raster, canvas, badge, BADGE_PX);
        let failed = self.activity() == Activity::Failed;
        let text_left = badge.0 + badge.2 + self.p(7.0);
        raster.draw(
            canvas,
            &self.status(),
            [
                text_left as i32,
                t as i32,
                self.text_right() as i32,
                b as i32,
            ],
            self.p(TEXT_PX).round() as i32,
            if failed { c.notice } else { c.ink_soft },
            false,
            false,
        );
        if self.hovered.is_some() {
            let hot = self.hovered == Some(PetHit::Collapse);
            let (cx, cy, radius) = self.close();
            let one = self.p(1.0);
            canvas.round(
                [
                    cx - radius - one,
                    cy - radius - one,
                    cx + radius + one,
                    cy + radius + one,
                ],
                radius + one,
                c.edge,
                1.0,
            );
            canvas.round(
                [cx - radius, cy - radius, cx + radius, cy + radius],
                radius,
                if hot { c.hover } else { c.paper },
                1.0,
            );
            let half = radius * 0.5;
            canvas.round(
                [cx - half, cy - self.p(0.75), cx + half, cy + self.p(0.75)],
                self.p(0.75),
                if hot { c.ink } else { c.ink_faint },
                1.0,
            );
        }
    }

    fn paint_sprite(&mut self, canvas: &mut Canvas) {
        let mood = self.frame_mood();
        let width = self.sprite_w();
        let Some(index) = self.scaled(mood, width) else {
            return;
        };
        let wave_t = match (self.greeting(), self.activity()) {
            (Some(t), _) => Some(t),
            (None, Activity::Done) if self.animations => Some(self.since.elapsed().as_secs_f32()),
            _ => None,
        };
        let wave = wave_t.and_then(|t| {
            self.scaled(Mood::SuccessWave, width)
                .map(|i| (i, wave_mix(t)))
        });
        let [left, _, _, _] = self.sprite_box();
        let [_, plate_top, _, _] = self.plate();
        let image = &self.sprites[index].2;
        let rest_bottom = plate_top + image.height() as f32 * SPRITE_REST;
        let lift = self.hop() * self.p(4.0);
        let top = (rest_bottom - image.height() as f32 - lift).round() as i32;
        let left = left as i32;
        match wave {
            Some((wave_index, mix)) if mix > 0.0 => {
                let other = &self.sprites[wave_index].2;
                for y in 0..image.height().min(other.height()) {
                    for x in 0..image.width().min(other.width()) {
                        let (a, b) = (image.get_pixel(x, y), other.get_pixel(x, y));
                        let t = mix.clamp(0.0, 1.0);
                        let aa = a[3] as f32 / 255.0 * (1.0 - t);
                        let ba = b[3] as f32 / 255.0 * t;
                        let alpha = aa + ba;
                        if alpha <= 0.0 {
                            continue;
                        }
                        let colour = [0, 1, 2]
                            .map(|i| ((a[i] as f32 * aa + b[i] as f32 * ba) / alpha).round() as u8);
                        canvas.over(left + x as i32, top + y as i32, colour, alpha);
                    }
                }
            }
            _ => {
                for (x, y, p) in image.enumerate_pixels() {
                    if p[3] > 0 {
                        canvas.over(
                            left + x as i32,
                            top + y as i32,
                            [p[0], p[1], p[2]],
                            p[3] as f32 / 255.0,
                        );
                    }
                }
            }
        }
    }

    /// "…" while translating, drifting "z" while dozing.
    fn paint_bubble(&self, raster: &mut dyn TextRaster, canvas: &mut Canvas) {
        let c = self.palette();
        let [sl, st, sw, _] = self.sprite_box();
        let anchor_x = sl + sw * 0.14;
        let anchor_y = (st + self.p(10.0)).max(self.p(MARGIN + 6.0));
        if self.activity() == Activity::Translating {
            let (w, h) = (self.p(30.0), self.p(15.0));
            let rect = [
                anchor_x - w * 0.85,
                anchor_y - h,
                anchor_x + w * 0.15,
                anchor_y,
            ];
            canvas.round(rect, h * 0.5, c.edge, 1.0);
            let one = self.p(1.0);
            canvas.round(
                [rect[0] + one, rect[1] + one, rect[2] - one, rect[3] - one],
                h * 0.5 - one,
                c.paper,
                1.0,
            );
            let phase = if self.animations {
                (self.since.elapsed().as_secs_f32() * 2.5) % 3.0
            } else {
                3.0
            };
            for dot in 0..3 {
                let x = rect[0] + w * (0.28 + 0.22 * dot as f32);
                let y = (rect[1] + rect[3]) * 0.5;
                let r = self.p(1.8);
                let lit = phase >= 3.0 || (phase as i32) == dot;
                canvas.round(
                    [x - r, y - r, x + r, y + r],
                    r,
                    c.accent,
                    if lit { 1.0 } else { 0.35 },
                );
            }
        } else if self.dozing() {
            let t = if self.animations {
                self.poked.elapsed().as_secs_f32()
            } else {
                0.0
            };
            for (i, size) in [(0, 9.0f32), (1, 12.0f32)] {
                let phase = ((t * 0.5 + i as f32 * 0.5) % 1.0).abs();
                let x = anchor_x - self.p(12.0 + 9.0 * i as f32) - self.p(3.0) * phase;
                let y = anchor_y + self.p(6.0) - self.p(14.0) * phase;
                let alpha = (1.0 - phase) * 0.9;
                let s = self.p(size);
                let mut layer = Canvas::new(canvas.width, canvas.height);
                raster.draw(
                    &mut layer,
                    "z",
                    [
                        x as i32,
                        (y - s) as i32,
                        (x + s * 1.2) as i32,
                        (y + s * 0.4) as i32,
                    ],
                    s.round() as i32,
                    c.ink_faint,
                    true,
                    false,
                );
                for (dst, src) in canvas
                    .pixels
                    .chunks_exact_mut(4)
                    .zip(layer.pixels.chunks_exact(4))
                {
                    if src[3] == 0 {
                        continue;
                    }
                    let a = src[3] as f32 / 255.0 * alpha;
                    let inv = 1.0 - a;
                    for k in 0..3 {
                        dst[k] = (src[k] as f32 * alpha + dst[k] as f32 * inv)
                            .round()
                            .min(255.0) as u8;
                    }
                    dst[3] = (a * 255.0 + dst[3] as f32 * inv).round().min(255.0) as u8;
                }
            }
        }
    }

    /// Collapsed: a round avatar of her face with the 中/英 badge.
    fn paint_avatar(&mut self, raster: &mut dyn TextRaster, canvas: &mut Canvas) {
        let (cx, cy, radius) = self.avatar();
        self.paint_shadowed(
            canvas,
            [cx - radius, cy - radius, cx + radius, cy + radius],
            radius,
        );
        let width = (radius * 2.0 * 1.7).round().max(1.0) as u32;
        let mood = if self.activity() == Activity::Translating {
            Mood::Thinking
        } else {
            Mood::Peek
        };
        if let Some(index) = self.scaled(mood, width) {
            let image = &self.sprites[index].2;
            // Face centre of the frames, as a share of the frame size.
            let left = cx - image.width() as f32 * 0.47;
            let top = cy - image.height() as f32 * 0.44 - self.hop() * self.p(2.0);
            let inner = radius - self.p(1.5);
            for (x, y, p) in image.enumerate_pixels() {
                if p[3] == 0 {
                    continue;
                }
                let (px, py) = (left + x as f32, top + y as f32);
                let d = ((px + 0.5 - cx).powi(2) + (py + 0.5 - cy).powi(2)).sqrt();
                let edge = (inner - d + 0.5).clamp(0.0, 1.0);
                if edge > 0.0 {
                    canvas.over(
                        px.round() as i32,
                        py.round() as i32,
                        [p[0], p[1], p[2]],
                        p[3] as f32 / 255.0 * edge,
                    );
                }
            }
        }
        let small = self.p(9.0);
        let badge = (cx + radius * 0.68, cy + radius * 0.68, small);
        let c = self.palette();
        canvas.round(
            [
                badge.0 - small - self.p(1.5),
                badge.1 - small - self.p(1.5),
                badge.0 + small + self.p(1.5),
                badge.1 + small + self.p(1.5),
            ],
            small + self.p(1.5),
            c.paper,
            1.0,
        );
        self.paint_badge(raster, canvas, badge, 10.0);
    }
}

/// Fixed scenarios for off-Windows previews of the desktop mascot.
#[allow(dead_code)]
pub fn preview_pet(scenario: &str, scale: f32) -> Pet {
    let mut pet = Pet::new(false);
    pet.scale = scale.clamp(0.75, 4.0);
    let past = |seconds: u64| Instant::now() - std::time::Duration::from_secs(seconds);
    pet.poked = past(10);
    match scenario {
        "idle-en" => pet.mode = InputMode::English,
        "typing" => pet.set_activity(Activity::Typing),
        "translating" => {
            pet.activity = Activity::Translating;
            pet.since = past(3);
        }
        "done" => pet.set_activity(Activity::Done),
        "failed" => pet.set_activity(Activity::Failed),
        "hover-badge" => pet.hovered = Some(PetHit::Badge),
        "hover-plate" => pet.hovered = Some(PetHit::Plate),
        "dozing" => pet.poked = past(120),
        "collapsed" => pet.collapsed = true,
        "collapsed-en" => {
            pet.collapsed = true;
            pet.mode = InputMode::English;
        }
        "dark" => pet.dark = true,
        "dark-en" => {
            pet.dark = true;
            pet.mode = InputMode::English;
            pet.hovered = Some(PetHit::Badge);
        }
        _ => (),
    }
    pet
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plate_badge_and_body_are_clickable_and_the_rest_clicks_through() {
        let mut pet = Pet::new(false);
        let (w, h) = pet.size();
        assert!(w > 0 && h > 0);
        let (bx, by, _) = pet.badge();
        assert_eq!(pet.hit_test(bx as i32, by as i32), PetHit::Badge);
        let [l, t, r, b] = pet.plate();
        assert_eq!(
            pet.hit_test(((l + r) * 0.6) as i32, ((t + b) * 0.5) as i32),
            PetHit::Plate
        );
        let [sl, st, sw, sh] = pet.sprite_box();
        assert_eq!(
            pet.hit_test((sl + sw * 0.5) as i32, (st + sh * 0.5) as i32),
            PetHit::Sprite
        );
        assert_eq!(pet.hit_test(1, 1), PetHit::Outside);
        // The collapse button only exists while the pointer is on the mascot.
        let (cx, cy, _) = pet.close();
        assert_eq!(pet.hit_test(cx as i32, cy as i32), PetHit::Outside);
        pet.set_hover(PetHit::Plate);
        assert_eq!(pet.hit_test(cx as i32, cy as i32), PetHit::Collapse);
        pet.collapsed = true;
        let (side, _) = pet.size();
        assert_eq!(pet.hit_test(side / 2, side / 2), PetHit::Sprite);
        assert_eq!(pet.hit_test(0, 0), PetHit::Outside);
    }
    #[test]
    fn status_never_shows_typed_text_and_transients_expire() {
        let mut pet = Pet::new(false);
        assert_eq!(pet.status(), "中文输入");
        pet.set_mode(InputMode::English);
        assert_eq!(pet.status(), "英文输入");
        pet.set_mode(InputMode::Translate);
        assert_eq!(pet.mode, InputMode::English, "translation keeps the badge");
        pet.set_activity(Activity::Typing);
        assert_eq!(pet.status(), "草稿中");
        pet.set_activity(Activity::Done);
        pet.since = Instant::now() - std::time::Duration::from_secs_f32(DONE_SECONDS + 0.1);
        assert_eq!(pet.activity(), Activity::Idle);
        pet.set_hover(PetHit::Badge);
        assert_eq!(pet.status(), "切换中/英");
    }
    #[test]
    fn idle_without_animations_repaints_only_on_change() {
        let pet = Pet::new(false);
        assert_eq!(pet.tick_ms(), 400);
        assert_eq!(pet.frame_key(), pet.frame_key());
        let mut moving = Pet::new(true);
        moving.poke();
        assert_eq!(moving.tick_ms(), 33);
    }
}
