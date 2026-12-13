//! Desktop Taotao: a small mascot that lives on the desktop. She sits on a
//! status plate (中/英 badge + what the input method is doing) and moves with
//! it: a keyboard for continuous typing, a glint on picking a candidate,
//! two personal replies on output. She holds the Enter key while translating,
//! waves when English lands and stretches after a long typing session.
//! While nothing is being typed she has a life of her own:
//! now and then a little action (wave, hop, sway, look around, think, hum,
//! stretch), and after a while a nap.
//!
//! Pure model, layout and painting like the input method's skin.rs;
//! main.rs owns the window. Pixels are premultiplied BGRA.
use super::protocol::{Activity, Nudge};
use super::skin::{
    wave_mix, Canvas, Confirmation, InputMode, Look, Mood, Motion, Palette, Reaction, TextRaster,
    Theme, CHIP_PX, HINT_PX,
};
use image::{imageops::FilterType, RgbaImage};
use std::time::{Duration, Instant};
#[path = "finish.rs"]
mod finish;
#[path = "gestures.rs"]
pub(crate) mod gestures;
use gestures::Gesture;
#[path = "props.rs"]
mod props;
#[path = "routine.rs"]
mod routine;
use routine::routine;

// Geometry in DIPs (scaled by monitor DPI).
const MARGIN: f32 = 8.0; // transparent space for the soft shadow
const SPRITE_W: f32 = 80.0;
const SPRITE_ASPECT: f32 = 0.7; // reserved height / width of the frames
const SPRITE_REST: f32 = 0.22; // part of the sprite resting on the plate
const BUBBLE_H: f32 = 18.0; // room above the head for bubbles, notes, "z"
const PLATE_W: f32 = 176.0;
const PLATE_H: f32 = 30.0;
const BADGE: f32 = 22.0;
const CLOSE: f32 = 16.0;
const AVATAR: f32 = 44.0;
// Same text sizes as the input method's candidate bar, so both read alike.
const TEXT_PX: f32 = HINT_PX;
const BADGE_PX: f32 = CHIP_PX;

const DONE_SECONDS: f32 = 1.6;
const FAILED_SECONDS: f32 = 3.0;
const BLINK_PERIOD: f32 = 4.2;
/// Idle this long and naps become likely.
const NAP_AFTER: f32 = 150.0;
/// Quiet time before her first idle action, after typing, and between two.
const FIRST_ANTIC: u64 = 15;
const AFTER_INPUT: u64 = 20;
/// Keys typed with no pause longer than this count as one typing session.
const SESSION_GAP: f32 = 3.0;
/// After a session this long (keys), she stretches once typing stops.
const LONG_SESSION: u32 = 80;
/// Pats this close together count toward a happy hop.
const PAT_GAP: f32 = 1.5;

/// A little idle action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Antic {
    Wave,
    Hop,
    Sway,
    Look,
    Think,
    Hum,
    Heart,
    Bubbles,
    Dance,
    Read,
    Type,
    Stars,
    Nuzzle,
    Gesture(Gesture),
    Story,
    Intro,
    Action,
    Finale,
    Land,
    Stretch,
    Nap,
}
impl Antic {
    const AWAKE: [Antic; 13] = [
        Antic::Wave,
        Antic::Hop,
        Antic::Sway,
        Antic::Look,
        Antic::Think,
        Antic::Hum,
        Antic::Bubbles,
        Antic::Stretch,
        Antic::Heart,
        Antic::Dance,
        Antic::Read,
        Antic::Type,
        Antic::Stars,
    ];
    const COSTUME: [Antic; 4] = [Antic::Story, Antic::Intro, Antic::Action, Antic::Finale];
    fn seconds(self, look: Look) -> f32 {
        match self {
            Antic::Wave => 1.6,
            Antic::Hop => 0.9,
            Antic::Sway => 2.4,
            Antic::Look => 2.6,
            Antic::Think => 2.6,
            Antic::Hum => 3.4,
            Antic::Heart => 1.5,
            Antic::Bubbles => 2.8,
            Antic::Dance => 3.2,
            Antic::Read => 4.0,
            Antic::Type => 3.2,
            Antic::Stars => 2.6,
            Antic::Nuzzle => 1.4,
            Antic::Story => routine(look).cuts[2],
            Antic::Intro | Antic::Action | Antic::Finale => 2.5,
            Antic::Land => 1.2,
            Antic::Gesture(g) => g.seconds(look),
            Antic::Stretch => 1.4,
            Antic::Nap => 45.0,
        }
    }
    /// What the plate says meanwhile. Small actions keep the mode line, so
    /// the text does not flicker while she plays.
    fn line(self) -> Option<&'static str> {
        match self {
            Antic::Nap => Some("打盹中"),
            _ => None,
        }
    }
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
    pub theme: Theme,
    look: Look,
    idle_bag: Vec<Antic>,
    hover_since: Option<Instant>,
    hover_step: usize,
    pub animations: bool,
    /// Chinese or English badge.
    pub mode: InputMode,
    pub collapsed: bool,
    pub hovered: Option<PetHit>,
    activity: Activity,
    since: Instant,
    /// Last keystroke, commit or mode switch: the idle clock.
    poked: Instant,
    /// Reactions to what the user does (bob, lean, hop, sparkles).
    motion: Motion,
    finishes: finish::Turns,
    /// Keys in the current typing session.
    session: u32,
    /// Patted this many times in a row, and when last.
    pats: (u32, Instant),
    /// A short reply to a pat, distinct from a spontaneous idle action.
    reply: Option<&'static str>,
    antic: Option<(Antic, Instant)>,
    next_antic: Instant,
    last_antic: Option<Antic>,
    rng: u64,
    sprites: Vec<(Pose, u32, RgbaImage)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pose {
    Base(Mood),
    Extra(Gesture),
}

impl Pet {
    pub fn new(animations: bool, seed: u64) -> Self {
        let now = Instant::now();
        Self {
            scale: 1.0,
            theme: Theme::Light,
            look: Look::Classic,
            idle_bag: Vec::new(),
            hover_since: None,
            hover_step: 0,
            animations,
            mode: InputMode::Chinese,
            collapsed: false,
            hovered: None,
            activity: Activity::Idle,
            since: now,
            poked: now,
            motion: Motion::default(),
            finishes: finish::Turns::default(),
            session: 0,
            pats: (0, now),
            reply: None,
            antic: None,
            next_antic: now + Duration::from_secs(FIRST_ANTIC),
            last_antic: None,
            rng: seed | 1,
            sprites: vec![],
        }
    }
    fn palette(&self) -> &'static Palette {
        self.theme.palette(self.look)
    }
    fn p(&self, value: f32) -> f32 {
        value * self.scale
    }
    fn random(&mut self) -> u64 {
        // xorshift64: plenty for picking the next idle action.
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    // ------------------------------------------------------------ state
    pub fn look(&self) -> Look {
        self.look
    }
    pub fn set_look(&mut self, look: Look) {
        if self.look != look {
            self.look = look;
            self.finishes = finish::Turns::default();
            if self.motion.confirmation().is_some() {
                self.motion = Motion::default();
            }
            self.sprites.clear();
            self.idle_bag.clear();
            self.hover_step = 0;
            self.last_antic = None;
            self.touch();
        }
    }
    pub fn tricks(&self) -> Vec<(Antic, &'static str)> {
        let mut actions = vec![
            (Antic::Wave, "挥挥手"),
            (Antic::Heart, "比心"),
            (Antic::Bubbles, "吹泡泡"),
            (Antic::Hum, "哼首歌"),
            (Antic::Hop, "蹦一蹦"),
            (Antic::Dance, "跳一支舞"),
            (Antic::Stars, "追流星"),
            (Antic::Read, "看会儿书"),
            (Antic::Type, "陪你敲键"),
            (Antic::Stretch, "伸懒腰"),
            (Antic::Nap, "打个盹"),
            (Antic::Story, routine(self.look).title),
        ];
        actions.extend(
            Gesture::ALL
                .map(Antic::Gesture)
                .into_iter()
                .zip(gestures::labels(self.look)),
        );
        let labels = match self.look {
            Look::Classic => return actions,
            Look::Cat => ["捂眼睛", "亮爪爪", "抱小猫"],
            Look::Star => ["望远镜寻星", "挥魔杖", "捧星星"],
            Look::Peach => ["掩扇偷看", "品茶", "吹笛子"],
            Look::Dj => ["戴耳机听歌", "拿麦开唱", "双手比耶"],
            Look::Cake => ["搅拌奶油", "端出小蛋糕", "偷吃一口"],
            Look::Panda => ["躲在竹叶后", "举起小熊猫", "抱熊猫入睡"],
            Look::Gpt => ["画机器人", "放飞纸飞机", "抱机器人"],
            Look::Mint => ["画机器人", "展示小助手", "贴贴机器人"],
            Look::Minto => ["玩拼图", "举起小机器人", "贴贴机器人"],
            Look::Matsuri => ["捧起纸灯", "点亮灯笼", "掌心烟花"],
            Look::Helios => ["拿出相机", "按下快门", "看向日葵照片"],
            Look::Flurry => ["收到来信", "抽出心形卡", "抱抱雪兔"],
            Look::Rosin => ["拿起小提琴", "闭眼拉琴", "接过玫瑰"],
            Look::Lumen => ["指尖停萤", "捧起光瓶", "放飞萤火虫"],
            Look::Noir => ["展开纸牌", "挥动魔杖", "变出黑猫"],
            Look::Celadon => ["提笔蘸墨", "团扇画鱼", "锦鲤出画"],
            Look::Amber => ["翻开地图", "校准罗盘", "打开宝箱"],
            Look::Aria => ["举起话筒", "闭眼放歌", "托起水母"],
            Look::Grok | Look::Nova => ["挥发车旗", "发射火箭", "捧起星球"],
            Look::Gemini | Look::Lyra => ["看水晶球", "召唤双星", "抱星星玩偶"],
            Look::DeepSeek => ["听贝壳", "吹海洋泡泡", "抱小蓝鲸"],
            Look::Tide => ["听海螺", "吹海洋泡泡", "抱小蓝鲸"],
            Look::Qwen | Look::Kite => ["折彩纸", "放飞纸鹤", "指尖停蝶"],
            Look::Claude | Look::Maple => ["画速写", "展示向日葵", "喝热可可"],
        };
        actions.extend(
            [Antic::Intro, Antic::Action, Antic::Finale]
                .into_iter()
                .zip(labels),
        );
        actions
    }
    pub fn set_mode(&mut self, english: bool) {
        let mode = if english {
            InputMode::English
        } else {
            InputMode::Chinese
        };
        if mode != self.mode {
            self.mode = mode;
            self.touch();
            self.react(Reaction::Glance);
        }
    }
    pub fn set_activity(&mut self, activity: Activity) {
        if activity != self.activity {
            self.activity = activity;
            self.since = Instant::now();
            if matches!(
                activity,
                Activity::Translating | Activity::Done | Activity::Failed
            ) {
                self.motion = Motion::default();
            }
            if activity != Activity::Idle {
                self.antic = None;
                self.reply = None;
                self.pats.0 = 0;
            }
        }
    }
    fn react(&mut self, reaction: Reaction) {
        if self.animations {
            self.motion.kick(reaction);
        }
    }
    /// Something happened: stop playing, reset the idle clock (she wakes up
    /// from a nap).
    fn touch(&mut self) {
        let now = Instant::now();
        self.hover_since = None;
        self.poked = now;
        self.antic = None;
        self.reply = None;
        self.pats.0 = 0;
        self.next_antic = now + Duration::from_secs(AFTER_INPUT);
    }
    /// The input method reports what the user just did.
    pub fn nudge(&mut self, nudge: Nudge) {
        if self.poked.elapsed().as_secs_f32() > SESSION_GAP {
            self.session = 0;
        }
        self.touch();
        let reaction = match nudge {
            Nudge::Key => Reaction::Key,
            Nudge::Erase => Reaction::Erase,
            Nudge::Pick => Reaction::Pick,
            Nudge::Commit => {
                self.finishes.begin();
                Reaction::Commit
            }
        };
        if matches!(nudge, Nudge::Key | Nudge::Erase | Nudge::Pick) {
            self.session = self.session.saturating_add(1);
        }
        self.react(reaction);
    }
    pub fn set_animations(&mut self, enabled: bool) {
        self.animations = enabled;
        if !enabled {
            self.touch();
            self.motion = Motion::default();
        }
    }

    pub fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed = collapsed;
        self.touch();
    }

    pub fn can_play(&self) -> bool {
        self.animations
            && !self.collapsed
            && matches!(self.activity(), Activity::Idle | Activity::Typing)
    }

    /// Desk interactions never replace a translation, result or error.
    pub fn play(&mut self, antic: Antic) {
        if self.can_play() {
            self.touch();
            if antic == Antic::Story {
                self.reply = Some(routine(self.look).title);
            }
            self.antic = Some((antic, Instant::now()));
        }
    }

    /// Keep the first three pats. A fourth unlocks her personal cheer.
    pub fn greet(&mut self) {
        if !self.can_play() {
            return;
        }
        let now = Instant::now();
        let (count, last) = self.pats;
        let count = if last.elapsed().as_secs_f32() < PAT_GAP {
            count + 1
        } else {
            1
        };
        let script = routine(self.look);
        let (antic, line) = match count {
            1 | 2 => script.pats[count as usize - 1],
            4 => (Antic::Gesture(Gesture::Cheer), "好开心"),
            _ if self.look == Look::Classic => (Antic::Wave, "好耶！"),
            _ => (Antic::Story, script.title),
        };
        self.play(antic);
        self.pats = (count % 4, now);
        self.reply = Some(line);
        if count == 3 && self.look == Look::Classic {
            self.react(Reaction::Celebrate);
        }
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
    /// Current idle action and how far into it she is.
    fn antic(&self) -> Option<(Antic, f32)> {
        self.antic.and_then(|(antic, at)| {
            let t = at.elapsed().as_secs_f32();
            (t < antic.seconds(self.look)).then_some((antic, t))
        })
    }
    fn gesture(&self) -> Option<(Gesture, f32)> {
        let (action, t) = self.antic()?;
        let g = match action {
            Antic::Land => Gesture::Surprise,
            Antic::Gesture(g) => g,
            _ => return None,
        };
        Some((g, t / action.seconds(self.look)))
    }
    fn dozing(&self) -> bool {
        matches!(self.antic(), Some((Antic::Nap, _)))
    }
    /// Advance her idle life; call before painting.
    pub fn tick(&mut self) {
        let now = Instant::now();
        if self
            .hover_since
            .is_some_and(|at| at.elapsed().as_millis() >= 750)
        {
            self.hover_since = None;
            if self.hovered == Some(PetHit::Sprite)
                && self.activity() == Activity::Idle
                && (self.antic.is_none() || self.dozing())
            {
                let replies = [
                    Antic::Nuzzle,
                    Antic::Gesture(Gesture::Bashful),
                    Antic::Gesture(Gesture::Cheer),
                ];
                self.play(replies[self.hover_step]);
                self.hover_step = (self.hover_step + 1) % replies.len();
            }
        }
        if let Some((antic, at)) = self.antic {
            if at.elapsed().as_secs_f32() >= antic.seconds(self.look) {
                self.antic = None;
                self.reply = None;
                self.last_antic = Some(antic);
                let (low, high) = routine(self.look).pause;
                let pause = low + self.random() % (high - low + 1);
                self.next_antic = now + Duration::from_secs(pause);
                if antic == Antic::Nap {
                    // Waking up: a good stretch.
                    self.antic = Some((Antic::Stretch, now));
                }
            }
        }
        // A long typing session just ended: a good stretch.
        let calm = self.animations
            && !self.collapsed
            && self.antic.is_none()
            && self.hovered.is_none()
            && !self.motion.moving()
            && matches!(self.activity(), Activity::Idle | Activity::Typing);
        if calm && self.session >= LONG_SESSION && self.poked.elapsed().as_secs_f32() > SESSION_GAP
        {
            self.session = 0;
            self.antic = Some((Antic::Stretch, now));
            return;
        }
        let free = calm && self.activity() == Activity::Idle && now >= self.next_antic;
        if !free {
            return;
        }
        let idle = self.poked.elapsed().as_secs_f32();
        let antic =
            if idle > NAP_AFTER && self.last_antic != Some(Antic::Nap) && self.random() % 3 == 0 {
                Antic::Nap
            } else {
                // Draw without replacement. Give each trick one turn before
                // starting the next round, including the look-specific poses.
                if self.idle_bag.is_empty() {
                    self.idle_bag.extend(Antic::AWAKE);
                    for i in (1..self.idle_bag.len()).rev() {
                        let j = self.random() as usize % (i + 1);
                        self.idle_bag.swap(i, j);
                    }
                    // Start with her story and space the individual poses
                    // three ordinary actions apart. Pop from the back.
                    if self.look != Look::Classic {
                        let mut beats = [Antic::Intro, Antic::Action, Antic::Finale];
                        for i in (1..beats.len()).rev() {
                            beats.swap(i, self.random() as usize % (i + 1));
                        }
                        for (i, beat) in beats.into_iter().enumerate() {
                            self.idle_bag.insert(3 + 4 * i, beat);
                        }
                    }
                    // Space reactions throughout the round.
                    let mut reactions = Gesture::ALL;
                    let stride = self.idle_bag.len() / reactions.len();
                    for i in (0..reactions.len()).rev() {
                        reactions.swap(i, self.random() as usize % (i + 1));
                        self.idle_bag
                            .insert(i * stride + 1, Antic::Gesture(reactions[i]));
                    }
                    self.idle_bag.push(Antic::Story);
                    if self.last_antic == Some(Antic::Story) {
                        let last = self.idle_bag.len() - 1;
                        self.idle_bag.swap(last, last - 1);
                    }
                }
                self.idle_bag.pop().unwrap()
            };
        self.antic = Some((antic, now));
    }

    // ---------------------------------------------------------- motion
    /// Height above her resting place, in DIPs.
    fn hop(&self) -> f32 {
        if !self.animations {
            return 0.0;
        }
        let antic = match self.antic() {
            Some((Antic::Dance, t)) => (t * std::f32::consts::PI / 0.4).sin().abs() * 4.5,
            Some((Antic::Read, t)) => -1.5 * (t * 3.1).sin().abs(),
            Some((Antic::Hop, t)) => (t / 0.45 * std::f32::consts::PI).sin().abs() * 5.2,
            Some((Antic::Land, t)) => {
                // A soft landing followed by a smaller rebound.
                -3.4 * (t * 22.0).sin() * (-6.0 * t).exp()
            }
            _ => 0.0,
        };
        antic + self.motion.lift()
    }
    /// Lean (shear, see Canvas::figure): she rocks from where she sits.
    fn lean(&self) -> f32 {
        let antic = match self.antic() {
            Some((Antic::Dance, t)) => 0.075 * (t * std::f32::consts::TAU / 0.8).sin(),
            Some((Antic::Stars, t)) => -0.08 * (t * std::f32::consts::PI / 2.6).sin(),
            Some((Antic::Sway, t)) => {
                let envelope = (t / Antic::Sway.seconds(self.look) * std::f32::consts::PI).sin();
                (t * std::f32::consts::TAU / 1.2).sin() * 0.06 * envelope
            }
            Some((Antic::Hum, t)) => (t * std::f32::consts::TAU / 1.7).sin() * 0.03,
            Some((Antic::Heart | Antic::Bubbles, t)) => -0.07 * (t * 3.0).sin().max(0.0),
            _ => 0.0,
        };
        antic + self.motion.lean()
    }
    /// Vertical squash and stretch.
    fn stretch(&self) -> f32 {
        self.antic_stretch()
    }
    fn antic_stretch(&self) -> f32 {
        match self.antic() {
            Some((Antic::Land, t)) => 1.0 - 0.08 * (t * 22.0).sin() * (-6.0 * t).exp(),
            Some((Antic::Stretch, t)) if t < 0.7 => {
                1.0 + 0.07 * (t / 0.7 * std::f32::consts::PI).sin()
            }
            Some((Antic::Stretch, t)) => {
                1.0 - 0.035 * ((t - 0.7) / 0.7 * std::f32::consts::PI).sin()
            }
            _ => 1.0,
        }
    }
    /// Looking the other way.
    fn mirrored(&self) -> bool {
        matches!(self.antic(), Some((Antic::Look, t)) if (0.3..2.2).contains(&t))
    }
    fn wave_amount(&self) -> Option<f32> {
        match (self.antic(), self.activity()) {
            (Some((Antic::Wave, t)), _) => Some(wave_mix(t % 0.8)),
            (_, Activity::Done) if self.animations => {
                Some(wave_mix(self.since.elapsed().as_secs_f32()))
            }
            _ => None,
        }
    }
    /// Short motion in progress: render at full frame rate.
    fn moving(&self) -> bool {
        self.animations
            && (self.motion.moving()
                || matches!(self.antic(), Some((antic, _)) if antic != Antic::Nap)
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
            // Sleep until the next blink starts or ends, or the next action.
            let phase = self.poked.elapsed().as_secs_f32() % BLINK_PERIOD;
            let start = BLINK_PERIOD - 0.14;
            let wait = if phase < start {
                start - phase
            } else {
                BLINK_PERIOD - phase
            };
            // An overdue idle action may be blocked by hover or collapse.
            // Don't spin a 16 ms timer waiting for it to become eligible.
            let until_antic = self
                .next_antic
                .checked_duration_since(Instant::now())
                .map_or(0.4, |d| d.as_secs_f32());
            ((wait.min(until_antic) * 1000.0).ceil() as u32 + 5).clamp(16, 400)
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
            self.theme,
            self.look,
            self.scale.to_bits(),
            self.sprites_ready(),
            self.antic().map(|(antic, _)| antic),
        )
            .hash(&mut h);
        if self.moving() {
            ((self.poked.elapsed().as_secs_f32() * 30.0) as u32).hash(&mut h);
            ((elapsed * 30.0) as u32).hash(&mut h);
            if let Some((_, t)) = self.antic() {
                ((t * 30.0) as u32).hash(&mut h);
            }
        } else if self.animations && self.activity() == Activity::Translating {
            ((elapsed * 8.0) as u32).hash(&mut h);
        } else if let Some((Antic::Nap, t)) = self.antic() {
            ((t * 6.0) as u32).hash(&mut h);
        }
        h.finish()
    }
    fn sprites_ready(&self) -> bool {
        self.look.ready(Mood::Peek).is_some()
    }
    fn frame_mood(&self) -> Mood {
        match self.activity() {
            Activity::Translating => return Mood::Thinking,
            Activity::Done => return Mood::Success,
            _ => (),
        }
        match self.antic() {
            Some((Antic::Story, t)) => routine(self.look).pose(self.look, t),
            Some((Antic::Intro, _)) => Mood::Intro,
            Some((Antic::Action, _)) => Mood::Action,
            Some((Antic::Finale, _)) => Mood::Finale,
            Some((Antic::Read, _)) => Mood::Thinking,
            Some((Antic::Type, _)) => Mood::Typing,
            Some((Antic::Dance, t)) => match (t / 0.4) as u32 % 4 {
                0 | 2 => Mood::Success,
                1 => Mood::Blink,
                _ => Mood::Heart,
            },
            Some((Antic::Nuzzle, t)) => routine(self.look).on_touch(t),
            Some((Antic::Nap, _)) if self.look != Look::Classic => Mood::Nap,
            Some((Antic::Heart, _)) if self.look != Look::Classic => Mood::Heart,
            Some((Antic::Bubbles, _)) if matches!(self.look, Look::DeepSeek | Look::Tide) => {
                Mood::Action
            }
            Some((Antic::Hum, _)) if self.look == Look::Dj => Mood::Action,
            Some((Antic::Hum, _)) if self.look == Look::Peach => Mood::Finale,
            Some((Antic::Wave, _)) => Mood::Success,
            Some((Antic::Think, _)) => Mood::Thinking,
            Some((Antic::Heart, t)) if t < 0.75 => Mood::Blink,
            Some((Antic::Land, t))
                if !Gesture::Surprise.visible(t / Antic::Land.seconds(self.look)) =>
            {
                Mood::Blink
            }
            Some((Antic::Gesture(g), t)) => g.bookend(t / g.seconds(self.look)),
            Some((Antic::Hum | Antic::Stretch | Antic::Nap, _)) => Mood::Blink,
            _ if self.motion.wincing() => Mood::Blink,
            None if self.motion.typing() && self.activity() == Activity::Typing => Mood::Typing,
            None if self.activity() == Activity::Idle
                && self.motion.confirmation() == Some(Confirmation::HoldKeys) =>
            {
                Mood::Typing
            }
            _ => self.resting_mood(),
        }
    }
    fn resting_mood(&self) -> Mood {
        if self.animations
            && (self.poked.elapsed().as_secs_f32() % BLINK_PERIOD) > BLINK_PERIOD - 0.14
        {
            Mood::Blink
        } else {
            Mood::Peek
        }
    }
    /// One short line on the plate. Never contains typed text.
    pub fn status(&self) -> String {
        if matches!(self.hovered, None | Some(PetHit::Sprite)) && self.activity() == Activity::Idle
        {
            if let (Some(reply), Some(_)) = (self.reply, self.antic()) {
                return reply.into();
            }
        }
        match self.hovered {
            Some(PetHit::Badge) => return "切换中/英".into(),
            Some(PetHit::Collapse) => return "收起".into(),
            Some(PetHit::Sprite) if self.can_play() => {
                return if self.look == Look::Classic {
                    "拍拍陶陶"
                } else {
                    "长按互动"
                }
                .into();
            }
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
            Activity::Idle => match self.antic() {
                Some((antic, _)) if antic.line().is_some() => antic.line().unwrap_or("").into(),
                _ if self.mode == InputMode::English => "英文输入".into(),
                _ => "中文输入".into(),
            },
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
    fn aspect(&self) -> f32 {
        if self.look == Look::Classic {
            SPRITE_ASPECT
        } else {
            1.0
        }
    }
    fn rest(&self) -> f32 {
        match self.look {
            // These portraits sit lower in their frames. Leave a little
            // more shoulder visible to match their seated eye line.
            Look::Tide | Look::Mint | Look::Nova => 0.07,
            look if look.portrait() => 0.11,
            _ => SPRITE_REST,
        }
    }
    fn plate(&self) -> [f32; 4] {
        let top = self.p(MARGIN + BUBBLE_H + SPRITE_W * self.aspect() * (1.0 - self.rest()));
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
        let height = width * self.aspect();
        let inset = if self.look.portrait() { 11.0 } else { 4.0 };
        let left = (r - width - self.p(inset)).round();
        [left, t + height * self.rest() - height, width, height]
    }
    fn text_left(&self) -> f32 {
        let (x, _, radius) = self.badge();
        x + radius + self.p(7.)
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
        if changed {
            self.hover_since = (hit == PetHit::Sprite && self.can_play()).then(Instant::now);
        }
        self.hovered = hovered;
        changed
    }

    // ------------------------------------------------------------ paint
    fn scaled(&mut self, pose: Pose, width: u32) -> Option<usize> {
        if let Some(index) = self
            .sprites
            .iter()
            .position(|(m, w, _)| *m == pose && *w == width)
        {
            return Some(index);
        }
        // Never wait for the background decoder on the UI thread.
        let original = match pose {
            Pose::Base(mood) => self.look.ready(mood)?,
            Pose::Extra(g) => gestures::ready(self.look, g)?,
        };
        let height = (original.height() as f32 * width as f32 / original.width() as f32)
            .round()
            .max(1.0) as u32;
        self.sprites.push((
            pose,
            width,
            image::imageops::resize(original, width, height, FilterType::Lanczos3),
        ));
        Some(self.sprites.len() - 1)
    }

    fn output_reply(&self) -> Option<finish::Reply> {
        if !self.animations
            || self.collapsed
            || self.activity() != Activity::Idle
            || self.antic().is_some()
        {
            return None;
        }
        let Confirmation::Reply(elapsed) = self.motion.confirmation()? else {
            return None;
        };
        self.finishes.sample(self.look, elapsed)
    }

    pub fn paint(&mut self, raster: &mut dyn TextRaster) -> Canvas {
        self.paint_frame(raster, self.output_reply())
    }

    /// Sample the actual desktop renderer for the offline pose catalogue.
    #[allow(dead_code)]
    pub fn preview_finish(
        &mut self,
        raster: &mut dyn TextRaster,
        second: bool,
        elapsed: f32,
    ) -> Canvas {
        use finish::Effect;
        let effect = if second { Effect::Cheer } else { Effect::Story };
        let reply = finish::Reply::at(self.look, effect, elapsed).expect("within the pose");
        self.paint_frame(raster, Some(reply))
    }

    fn paint_frame(&mut self, raster: &mut dyn TextRaster, reply: Option<finish::Reply>) -> Canvas {
        // Bounded cache; cleared only here so indices stay valid while painting.
        if self.sprites.len() > 24 {
            self.sprites.clear();
        }
        let (width, height) = self.size();
        let mut canvas = Canvas::new(width, height);
        if self.collapsed {
            self.paint_avatar(raster, &mut canvas);
        } else if self.look.portrait() {
            // The straight cut at the shoulders belongs behind the plate.
            self.paint_sprite(&mut canvas, reply);
            self.paint_plate(raster, &mut canvas);
            self.paint_bubble(raster, &mut canvas);
        } else {
            self.paint_plate(raster, &mut canvas);
            self.paint_sprite(&mut canvas, reply);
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
        canvas.paper(rect, radius, self.theme, self.look, self.scale);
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
            false, // regular weight, like the candidate bar's 中/英 chip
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
        // 中/英 just switched: a ring ripples out of the badge.
        if let Some(k) = self.motion.glance() {
            let (cx, cy, radius) = badge;
            canvas.ring(
                cx,
                cy,
                radius + self.p(1.5 + 6.0 * k),
                self.p(1.6),
                c.accent,
                0.7 * (1.0 - k),
            );
        }
        let failed = self.activity() == Activity::Failed;
        raster.draw(
            canvas,
            &self.status(),
            [
                self.text_left() as i32,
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

    fn paint_sprite(&mut self, canvas: &mut Canvas, reply: Option<finish::Reply>) {
        let mood = self.frame_mood();
        let width = self.sprite_w();
        let wave = self
            .wave_amount()
            .or_else(|| {
                reply
                    .filter(|r| r.pose == Pose::Base(Mood::Success))
                    .map(|r| wave_mix(r.u * 0.75))
            })
            .filter(|mix| *mix > 0.0 && self.look == Look::Classic);
        let wave_index = wave.and_then(|_| self.scaled(Pose::Base(Mood::SuccessWave), width));
        let extra = self.gesture().and_then(|(g, u)| {
            if !g.visible(u) {
                return None;
            }
            // The original resting pose is wider than the square reactions.
            // Match its visible head size, independent of the plate's inset.
            let side = if self.look == Look::Classic {
                (width as f32 * 0.84).round().max(1.) as u32
            } else {
                width
            };
            self.scaled(Pose::Extra(g), side)
        });
        let typing = mood == Mood::Typing && self.look.ready(mood).is_some();
        let base = if mood == Mood::Typing && !typing {
            Mood::Peek
        } else {
            mood
        };
        // Desk art already has a margin around the original's hair.
        // Match the height above the plate for cropped portraits.
        let side = if typing && self.look.portrait() {
            (width as f32 * (1. - self.rest())).round() as u32
        } else {
            width
        };
        // Keep the current resting pose if the background decoder hasn't
        // finished. Never substitute another character or block on I/O.
        let response = reply.and_then(|r| self.scaled(r.pose, width).map(|i| (r, i)));
        let Some(index) = response
            .map(|(_, i)| i)
            .or(extra)
            .or_else(|| self.scaled(Pose::Base(base), side))
        else {
            return;
        };
        let [left, top, _, _] = self.sprite_box();
        let [_, plate_top, _, _] = self.plate();
        let image = &self.sprites[index].2;
        let (dx, dy, lean) = match self.antic() {
            Some((a, t)) if Antic::COSTUME.contains(&a) || a == Antic::Nuzzle => {
                routine::movement(self.look, t / a.seconds(self.look))
            }
            Some((Antic::Gesture(g), t)) => g.movement(self.look, t / g.seconds(self.look)),
            _ => (0., 0., 0.),
        };
        let (dx, dy) = if let Some((reply, _)) = response {
            self.finishes.mark_shown();
            self.paint_confirmation(canvas, left, top, reply);
            reply.offset()
        } else {
            (dx, dy)
        };
        let left = left + (width - image.width()) as f32 * 0.5 + self.p(dx);
        let bottom = if typing && self.look.portrait() {
            plate_top
        } else {
            let lift = if typing { 0. } else { self.hop() + dy };
            plate_top + image.height() as f32 * self.rest() - self.p(lift)
        };
        let other = wave_index.map(|i| (&self.sprites[i].2, wave.unwrap_or(0.0)));
        canvas.figure(
            image,
            other,
            left,
            bottom,
            self.stretch(),
            self.lean() + lean,
            self.mirrored(),
            1.0,
        );
        // Sparkles by her head, on the side facing the plate's text.
        let c = self.palette();
        if typing {
            let lights = if let Some((Antic::Type, t)) = self.antic() {
                let beat = (t * std::f32::consts::TAU * 2.7).sin();
                [beat.max(0.), (-beat).max(0.), 0.]
            } else {
                self.motion.keys()
            };
            canvas.key_lights(left, bottom, image.width() as f32, lights, c.accent);
        }
        let head_x = left + image.width() as f32 * 0.2;
        let head_y = bottom - image.height() as f32 * 0.8;
        for sparkle in self.motion.sparkles() {
            // The highest star can reach the top edge on the third pat.
            let radius = self.p(sparkle.radius);
            canvas.sparkle(
                head_x + self.p(sparkle.dx),
                (head_y + self.p(sparkle.dy)).max(radius + 2.0),
                radius,
                c.accent,
                c.paper,
                sparkle.alpha,
            );
        }
    }

    /// Bubbles over her head: "…" while translating, "?" while thinking,
    /// notes while humming, drifting "z" while napping.
    fn paint_bubble(&self, raster: &mut dyn TextRaster, canvas: &mut Canvas) {
        let c = self.palette();
        let [sl, st, sw, _] = self.sprite_box();
        let anchor_x = sl + sw * 0.14;
        let anchor_y = (st + self.p(10.0)).max(self.p(MARGIN + 6.0));
        let antic = self.antic();
        let translating = self.activity() == Activity::Translating;
        if translating || matches!(antic, Some((Antic::Think, _))) {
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
            if !translating {
                raster.draw(
                    canvas,
                    "?",
                    [
                        rect[0] as i32,
                        rect[1] as i32,
                        rect[2] as i32,
                        rect[3] as i32,
                    ],
                    self.p(11.0).round() as i32,
                    c.accent,
                    true,
                    true,
                );
                return;
            }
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
        } else if let Some((g, u)) = self.gesture() {
            self.paint_gesture(canvas, sl, st, g, u);
        } else if let Some((action @ (Antic::Story | Antic::Nuzzle), t)) = antic {
            self.paint_story(
                canvas,
                sl,
                st,
                t / action.seconds(self.look),
                action == Antic::Nuzzle,
            );
        } else if let Some((Antic::Stars, t)) = antic {
            // A point of light arcs over her head with a fading trail.
            for i in (0..5).rev() {
                let u = (t - i as f32 * 0.075) / 2.3;
                if !(0.0..1.0).contains(&u) {
                    continue;
                }
                let intensity = 1.0 - i as f32 * 0.18;
                let x = anchor_x - self.p(78.0 - u * 69.0);
                let y = anchor_y + self.p(12.0 - (u * std::f32::consts::PI).sin() * 30.0);
                canvas.sparkle(
                    x,
                    y,
                    self.p(7.5 * intensity),
                    c.accent,
                    c.paper,
                    intensity * (u * 8.0).min(1.0) * ((1.0 - u) * 8.0).min(1.0),
                );
            }
        } else if let Some((action @ Antic::Heart, t)) = antic {
            // The heart floats up and left, clear of the collapse control.
            let u = t / action.seconds(self.look);
            let alpha = (u * 7.0).min(1.0) * ((1.0 - u) * 5.0).min(1.0);
            let x = anchor_x - self.p(18.0 + 11.0 * u);
            let y = anchor_y + self.p(10.0 - 25.0 * u);
            let r = self.p(9.0 + 1.4 * (u * 4.0 * std::f32::consts::PI).sin());
            self.heart(canvas, x, y, r, alpha);
            canvas.sparkle(
                x - self.p(14.0),
                y + self.p(5.0),
                self.p(4.5),
                c.accent,
                c.paper,
                alpha,
            );
        } else if let Some((Antic::Bubbles, t)) = antic {
            // Three staggered arcs. Draw the glint and rim independently
            // so the transparent centres still read over a dark desktop.
            for (i, size) in [7.5, 4.5, 6.0].into_iter().enumerate() {
                let u = (t - i as f32 * 0.42) / 1.96;
                if !(0.0..1.0).contains(&u) {
                    continue;
                }
                let alpha = (u * 6.0).min(1.0) * ((1.0 - u) * 4.0).min(1.0);
                let x = anchor_x - self.p(10.0 + (48.0 - 8.0 * i as f32) * u);
                let y = anchor_y + self.p(18.0 - 39.0 * u + 3.0 * (7.0 * u + i as f32).sin());
                let r = self.p(size * (0.55 + 0.45 * alpha));
                canvas.round([x - r, y - r, x + r, y + r], r, c.pill, 0.45 * alpha);
                canvas.ring(x, y, r, self.p(1.2), c.accent, alpha);
                let h = r * 0.36;
                canvas.round(
                    [x - 1.5 * h, y - 1.6 * h, x - 0.3 * h, y - 0.4 * h],
                    h * 0.6,
                    [255; 3],
                    alpha,
                );
            }
        } else if let Some((Antic::Hum | Antic::Dance, t)) = antic {
            for i in 0..2 {
                let phase = ((t * 0.6 + i as f32 * 0.5) % 1.0).abs();
                let x = anchor_x - self.p(10.0 + 10.0 * i as f32) - self.p(4.0) * phase;
                let y = anchor_y + self.p(8.0) - self.p(16.0) * phase;
                let alpha = (1.0 - phase) * (phase * 6.0).min(1.0);
                self.note(canvas, x, y, self.p(9.0 + 2.0 * i as f32), c.accent, alpha);
            }
        } else if let Some((Antic::Nap, t)) = antic {
            let t = if self.animations { t } else { 0.0 };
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

    /// Two round lobes and a tapered base. Sample the edge at pixel scale
    /// so the little heart stays smooth across desktop sizes and DPIs.
    fn heart(&self, canvas: &mut Canvas, x: f32, y: f32, r: f32, alpha: f32) {
        let c = self.palette();
        for py in (y - r).floor() as i32..(y + r).ceil() as i32 {
            for px in (x - r).floor() as i32..(x + r).ceil() as i32 {
                let dx = (px as f32 + 0.5 - x).abs();
                let dy = py as f32 + 0.5 - y;
                let distance = if dy + 0.35 * r < dx - 0.45 * r {
                    (dx - 0.45 * r).hypot(dy + 0.35 * r) - 0.55 * r
                } else {
                    (dx + dy - 0.1 * r) * std::f32::consts::FRAC_1_SQRT_2 - 0.55 * r
                };
                canvas.over(
                    px,
                    py,
                    c.paper,
                    alpha * (self.p(1.0) + 0.5 - distance).clamp(0.0, 1.0),
                );
                canvas.over(px, py, c.accent, alpha * (0.5 - distance).clamp(0.0, 1.0));
            }
        }
    }

    /// An eighth note drawn with shapes (no font needed).
    fn note(&self, canvas: &mut Canvas, x: f32, y: f32, size: f32, color: [u8; 3], alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let r = size * 0.26;
        canvas.round([x - r * 1.25, y - r, x + r * 1.25, y + r], r, color, alpha);
        let stem = size * 0.11;
        let stem_x = x + r * 1.05;
        canvas.round(
            [stem_x - stem, y - size, stem_x, y],
            stem * 0.5,
            color,
            alpha,
        );
        canvas.round(
            [
                stem_x - stem,
                y - size,
                stem_x + size * 0.38,
                y - size + size * 0.2,
            ],
            stem * 0.5,
            color,
            alpha,
        );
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
        let mood = match self.frame_mood() {
            Mood::SuccessWave => Mood::Success,
            // The small round avatar only shows the face.
            Mood::Typing => Mood::Peek,
            mood => mood,
        };
        if let Some(index) = self.scaled(Pose::Base(mood), width) {
            let lift = self.p(self.hop()) * 0.4;
            let image = &self.sprites[index].2;
            // Face centre of the frames, as a share of the frame size.
            let (fx, fy) = if self.look == Look::Classic {
                (0.47, 0.44)
            } else {
                (0.5, 0.55)
            };
            let left = cx - image.width() as f32 * fx;
            let top = cy - image.height() as f32 * fy - lift;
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
    let mut pet = Pet::new(true, 7);
    pet.scale = scale.clamp(0.75, 4.0);
    let past = |seconds: f32| Instant::now() - Duration::from_secs_f32(seconds);
    pet.poked = past(10.0);
    pet.next_antic = Instant::now() + Duration::from_secs(60);
    let antic = |pet: &mut Pet, antic: Antic, t: f32| pet.antic = Some((antic, past(t)));
    match scenario {
        "idle-en" => pet.mode = InputMode::English,
        "typing" => pet.set_activity(Activity::Typing),
        "translating" => {
            pet.activity = Activity::Translating;
            pet.since = past(3.0);
        }
        "done" => {
            pet.activity = Activity::Done;
            pet.since = past(0.4);
        }
        "failed" => pet.set_activity(Activity::Failed),
        "hover-badge" => pet.hovered = Some(PetHit::Badge),
        "hover-plate" => pet.hovered = Some(PetHit::Plate),
        "collapsed" => pet.collapsed = true,
        "collapsed-en" => {
            pet.collapsed = true;
            pet.mode = InputMode::English;
        }
        "paper" => pet.theme = Theme::Paper,
        "ink" => pet.theme = Theme::Ink,
        "dark" => pet.theme = Theme::Dark,
        "dark-en" => {
            pet.theme = Theme::Dark;
            pet.mode = InputMode::English;
            pet.hovered = Some(PetHit::Badge);
        }
        "wave" => antic(&mut pet, Antic::Wave, 0.4),
        "hop" => antic(&mut pet, Antic::Hop, 0.22),
        "sway" => antic(&mut pet, Antic::Sway, 0.3),
        "look" => antic(&mut pet, Antic::Look, 1.0),
        "think" => antic(&mut pet, Antic::Think, 1.0),
        "hum" => antic(&mut pet, Antic::Hum, 0.9),
        "heart" => antic(&mut pet, Antic::Heart, 0.65),
        "bubbles" => antic(&mut pet, Antic::Bubbles, 1.6),
        "land" => antic(&mut pet, Antic::Land, 0.07),
        "stretch" => antic(&mut pet, Antic::Stretch, 0.35),
        "nap" => antic(&mut pet, Antic::Nap, 1.2),
        _ => (),
    }
    pet
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plate_badge_and_body_are_clickable_and_the_rest_clicks_through() {
        let mut pet = Pet::new(false, 1);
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
        let mut pet = Pet::new(false, 1);
        assert_eq!(pet.status(), "中文输入");
        pet.set_mode(true);
        assert_eq!(pet.status(), "英文输入");
        pet.set_activity(Activity::Typing);
        assert_eq!(pet.status(), "草稿中");
        pet.set_activity(Activity::Done);
        pet.since = Instant::now() - Duration::from_secs_f32(DONE_SECONDS + 0.1);
        assert_eq!(pet.activity(), Activity::Idle);
        pet.set_hover(PetHit::Badge);
        assert_eq!(pet.status(), "切换中/英");
    }
    #[test]
    fn free_time_brings_a_different_action_each_time_and_typing_ends_it() {
        let mut pet = Pet::new(true, 42);
        let mut seen = Vec::new();
        for _ in 0..40 {
            pet.next_antic = Instant::now();
            pet.antic = None;
            pet.tick();
            let (antic, _) = pet.antic.expect("an idle action starts when due");
            assert_ne!(
                Some(antic),
                seen.last().copied(),
                "never the same twice in a row"
            );
            assert_ne!(antic, Antic::Nap, "no nap right after typing");
            pet.last_antic = Some(antic);
            seen.push(antic);
        }
        assert!(
            seen.iter().collect::<std::collections::HashSet<_>>().len() >= 5,
            "{seen:?}"
        );
        // Long idle: naps happen, and she wakes up with a stretch.
        pet.poked = Instant::now() - Duration::from_secs_f32(NAP_AFTER + 1.0);
        let napped = (0..60).any(|_| {
            pet.antic = None;
            pet.next_antic = Instant::now();
            pet.tick();
            pet.dozing()
        });
        assert!(napped);
        pet.antic = Some((Antic::Nap, Instant::now() - Duration::from_secs(60)));
        pet.tick();
        assert!(matches!(pet.antic(), Some((Antic::Stretch, _))));
        // Typing interrupts whatever she is doing.
        pet.nudge(Nudge::Key);
        assert!(pet.antic().is_none());
        // Busy or hovered: no idle actions.
        pet.set_activity(Activity::Translating);
        pet.next_antic = Instant::now();
        pet.tick();
        assert!(pet.antic().is_none());
    }
    #[test]
    fn without_animations_she_stays_still_and_repaints_only_on_change() {
        let mut pet = Pet::new(false, 3);
        pet.next_antic = Instant::now();
        pet.tick();
        assert!(pet.antic().is_none());
        assert_eq!(pet.tick_ms(), 400);
        assert_eq!(pet.frame_key(), pet.frame_key());
        let mut moving = Pet::new(true, 3);
        moving.nudge(Nudge::Key);
        assert_eq!(moving.tick_ms(), 33);
        // Without animations, input changes nothing on screen.
        let mut still = Pet::new(false, 3);
        let key = still.frame_key();
        still.nudge(Nudge::Pick);
        assert_eq!(still.hop(), 0.0);
        assert_eq!(still.lean(), 0.0);
        assert_eq!(still.frame_key(), key);
    }
    #[test]
    fn she_reacts_to_each_kind_of_input() {
        let mut pet = Pet::new(true, 5);
        pet.nudge(Nudge::Pick);
        assert!(pet.moving());
        assert!(!pet.motion.sparkles().is_empty(), "a pick sparkles");
        let mut pet = Pet::new(true, 5);
        pet.nudge(Nudge::Erase);
        assert_eq!(pet.frame_mood(), Mood::Blink, "she winces at Backspace");
        let mut pet = Pet::new(true, 5);
        pet.set_mode(true);
        assert!(pet.motion.glance().is_some(), "she glances at the badge");
        assert_eq!(pet.status(), "英文输入");
    }
    #[test]
    fn each_look_has_its_own_timeline_taps_and_touch_response() {
        use std::collections::HashSet;
        let mut titles = HashSet::new();
        let mut taps = HashSet::new();
        let mut responses = HashSet::new();
        let mut timelines = HashSet::new();
        for (look, key, _) in super::super::skin::LOOKS {
            let r = routine(look);
            let [a, b, end] = r.cuts;
            assert!(0. < a && a < b && b < end && r.pause.0 <= r.pause.1);
            assert!(
                titles.insert(r.title) && r.title.chars().count() <= 4,
                "{key}"
            );
            assert!(taps.insert(r.pats.map(|p| p.0)), "{key}");
            assert!(responses.insert([r.on_touch(0.), r.on_touch(1.3)]), "{key}");
            assert!(timelines.insert(r.cuts.map(f32::to_bits)), "{key}");
            let mut pet = Pet::new(true, 3);
            pet.set_look(look);
            pet.next_antic = Instant::now();
            pet.tick();
            assert_eq!(pet.antic().unwrap().0, Antic::Story);
            assert_eq!(pet.status(), "中文输入");
            assert!(pet.tricks().contains(&(Antic::Story, r.title)));
            for (action, line) in r.pats {
                pet.greet();
                assert_eq!(pet.antic().unwrap().0, action);
                assert_eq!(pet.status(), line);
            }
            pet.greet();
            if look != Look::Classic {
                assert_eq!(pet.status(), r.title);
                assert_eq!(pet.antic().unwrap().0, Antic::Story);
            }
            pet.antic = Some((
                Antic::Story,
                Instant::now() - Duration::from_secs_f32(end + 0.01),
            ));
            pet.tick();
            assert!(pet.antic.is_none());
            pet.play(Antic::Story);
            pet.set_activity(Activity::Translating);
            assert!(pet.antic().is_none());
            pet.set_activity(Activity::Idle);
            pet.play(Antic::Story);
            pet.set_animations(false);
            assert!(pet.antic().is_none());
        }
    }
    #[test]
    fn stories_animate_inside_the_window_above_the_plate() {
        let mut pet = Pet::new(true, 1);
        for (look, key, _) in super::super::skin::LOOKS {
            pet.set_look(look);
            let (w, h) = pet.size();
            let [x, y, _, _] = pet.sprite_box();
            let plate = pet.plate()[1] as usize;
            let mut previous = vec![];
            let mut changes = 0;
            for frame in 1..10 {
                let u = frame as f32 / 10.;
                let (dx, dy, tilt) = routine::movement(look, u);
                assert!(dx.abs() <= 10. && dy.abs() <= 8. && tilt.abs() <= 0.1);
                let mut c = Canvas::new(w, h);
                pet.paint_story(&mut c, x, y, u, false);
                assert!(
                    c.pixels[4 * w as usize * plate..].iter().all(|v| *v == 0),
                    "{key} touched the plate"
                );
                if c.pixels != previous && c.pixels.iter().any(|v| *v != 0) {
                    changes += 1;
                }
                previous = c.pixels;
            }
            assert!(changes >= 4, "{key} has too few distinct frames");
            pet.play(Antic::Story);
            pet.nudge(Nudge::Key);
            assert!(pet.antic().is_none());
        }
    }
    #[test]
    fn custom_idle_round_visits_each_action_once_and_resets_on_change() {
        let mut pet = Pet::new(true, 19);
        pet.set_look(Look::Tide);
        let mut expected = Antic::AWAKE.to_vec();
        expected.extend(Antic::COSTUME);
        expected.extend(Gesture::ALL.map(Antic::Gesture));
        while !expected.is_empty() {
            pet.next_antic = Instant::now();
            pet.tick();
            let action = pet.antic.take().unwrap().0;
            let index = expected
                .iter()
                .position(|a| *a == action)
                .expect("duplicate");
            expected.swap_remove(index);
            pet.last_antic = Some(action);
        }
        pet.next_antic = Instant::now();
        pet.tick();
        assert_ne!(pet.antic().unwrap().0, pet.last_antic.unwrap());
        pet.set_look(Look::Classic);
        assert!(pet.antic.is_none() && pet.idle_bag.is_empty());
        assert_eq!(pet.tricks().len(), 17);
    }
    #[test]
    fn reactions_have_distinct_transparent_frames_and_menu_entries() {
        use std::collections::HashSet;
        let mut frames = HashSet::new();
        let mut labels = HashSet::new();
        let mut pet = Pet::new(true, 11);
        for (look, key, _) in super::super::skin::LOOKS {
            assert!(gestures::load(look), "{key}");
            pet.set_look(look);
            assert!(pet.sprites.is_empty());
            let tricks = pet.tricks();
            assert_eq!(tricks.len(), if look == Look::Classic { 17 } else { 20 });
            let names: HashSet<_> = tricks.iter().map(|(_, label)| *label).collect();
            assert_eq!(names.len(), tricks.len(), "ambiguous menu for {key}");
            for (g, name) in Gesture::ALL.into_iter().zip(gestures::labels(look)) {
                assert!(labels.insert(name) && tricks.contains(&(Antic::Gesture(g), name)));
                let frame = gestures::ready(look, g).unwrap();
                assert_eq!(frame.dimensions(), (240, 240));
                assert!(
                    frames.insert(frame.as_raw()),
                    "{name} duplicates another pose"
                );
                let visible = frame.pixels().filter(|p| p[3] > 128).count();
                assert!((12000..54500).contains(&visible), "{key} {name}: {visible}");
                let index = pet.scaled(Pose::Extra(g), 80).unwrap();
                assert_eq!(pet.scaled(Pose::Extra(g), 80), Some(index));
            }
        }
        assert_eq!(
            frames.len(),
            super::super::skin::LOOKS.len() * Gesture::ALL.len()
        );
    }

    #[test]
    fn reaction_motion_and_effects_stay_clear_of_the_status_line() {
        let mut pet = Pet::new(true, 1);
        let mut celebrations = std::collections::HashSet::new();
        for (look, key, _) in super::super::skin::LOOKS {
            pet.set_look(look);
            let (w, h) = pet.size();
            let [x, y, _, _] = pet.sprite_box();
            let plate = pet.plate()[1] as usize;
            for g in Gesture::ALL {
                assert!(!g.visible(0.) && g.visible(0.5) && !g.visible(1.));
                for i in 1..20 {
                    let u = i as f32 / 20.;
                    let (dx, dy, tilt) = g.movement(look, u);
                    assert!(
                        dx.abs() <= 9. && dy.abs() <= 8. && tilt.abs() <= 0.11,
                        "{key} {g:?}"
                    );
                    let mut canvas = Canvas::new(w, h);
                    pet.paint_gesture(&mut canvas, x, y, g, u);
                    assert!(
                        canvas.pixels[4 * w as usize * plate..]
                            .iter()
                            .all(|v| *v == 0),
                        "{key} {g:?}"
                    );
                    assert!(
                        canvas.pixels.iter().any(|v| *v != 0),
                        "{key} {g:?} frame {i}"
                    );
                    if g == Gesture::Cheer && i == 10 {
                        assert!(
                            celebrations.insert(canvas.pixels),
                            "{key} reused a celebration"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn hover_rotates_once_per_visit_and_resets_when_changing_looks() {
        let mut pet = Pet::new(true, 9);
        let replies = [
            Antic::Nuzzle,
            Antic::Gesture(Gesture::Bashful),
            Antic::Gesture(Gesture::Cheer),
            Antic::Nuzzle,
        ];
        for expected in replies {
            pet.set_hover(PetHit::Sprite);
            pet.hover_since = Some(Instant::now() - Duration::from_secs(1));
            pet.tick();
            assert_eq!(pet.antic().unwrap().0, expected);
            pet.antic = None;
            assert!(!pet.set_hover(PetHit::Sprite));
            pet.tick();
            assert!(pet.antic.is_none() && pet.hover_since.is_none());
            pet.set_hover(PetHit::Outside);
        }
        pet.set_look(Look::Tide);
        assert_eq!(pet.hover_step, 0);
    }

    #[test]
    fn landing_and_fourth_pat_yield_to_input_and_reduced_motion() {
        let mut pet = Pet::new(true, 5);
        for (look, _, _) in super::super::skin::LOOKS {
            pet.set_look(look);
            pet.play(Antic::Land);
            assert_eq!(pet.gesture().unwrap().0, Gesture::Surprise);
            pet.antic = Some((Antic::Land, Instant::now() - Duration::from_millis(440)));
            let (g, u) = pet.gesture().unwrap();
            assert!(g.visible(u));
            for _ in 0..4 {
                pet.greet();
            }
            assert_eq!(pet.gesture().unwrap().0, Gesture::Cheer);
            for g in Gesture::ALL {
                let action = Antic::Gesture(g);
                pet.play(action);
                pet.nudge(Nudge::Key);
                assert!(pet.gesture().is_none());
                pet.set_activity(Activity::Translating);
                pet.play(action);
                assert!(pet.gesture().is_none());
                pet.set_activity(Activity::Idle);
                pet.set_animations(false);
                pet.play(action);
                assert!(pet.gesture().is_none());
                pet.set_animations(true);
            }
        }
    }
    #[test]
    fn story_hover_and_triple_pat_yield_to_typing() {
        let mut pet = Pet::new(true, 8);
        pet.set_look(Look::Nova);
        assert_eq!(pet.tricks().len(), 20);
        pet.set_hover(PetHit::Sprite);
        pet.hover_since = Some(Instant::now() - Duration::from_secs(1));
        pet.tick();
        assert_eq!(pet.antic().unwrap().0, Antic::Nuzzle);
        pet.play(Antic::Story);
        assert_eq!(pet.frame_mood(), Mood::Intro);
        assert_eq!(routine(pet.look).pose(pet.look, 1.2), Mood::Action);
        assert_eq!(routine(pet.look).pose(pet.look, 2.6), Mood::Finale);
        for mood in [Mood::Success, Mood::Peek, Mood::Intro] {
            pet.greet();
            assert_eq!(pet.frame_mood(), mood);
        }
        pet.nudge(Nudge::Key);
        assert!(pet.antic().is_none());
        pet.set_animations(false);
        pet.play(Antic::Story);
        assert!(pet.antic().is_none());
    }
    #[test]
    fn idle_actions_keep_the_mode_line_and_come_rarely() {
        let mut pet = Pet::new(true, 9);
        assert!(pet.next_antic >= Instant::now() + Duration::from_secs(FIRST_ANTIC - 1));
        for antic in Antic::AWAKE {
            pet.antic = Some((antic, Instant::now()));
            assert_eq!(pet.status(), "中文输入", "{antic:?}");
        }
        pet.antic = Some((Antic::Nap, Instant::now()));
        assert_eq!(pet.status(), "打盹中");
        pet.greet();
        assert_eq!(pet.status(), "嗨～");
        // Each character has her own minimum pause.
        pet.antic = Some((Antic::Hop, Instant::now() - Duration::from_secs(5)));
        pet.tick();
        assert!(
            pet.next_antic >= Instant::now() + Duration::from_secs(routine(pet.look).pause.0 - 1)
        );
    }
    #[test]
    fn pats_cycle_even_under_the_pointer_and_reset_after_a_pause() {
        let mut pet = Pet::new(true, 7);
        pet.set_hover(PetHit::Sprite);
        for (line, action) in [
            ("嗨～", Antic::Wave),
            ("比心！", Antic::Heart),
            ("好耶！", Antic::Wave),
            ("好开心", Antic::Gesture(Gesture::Cheer)),
            ("嗨～", Antic::Wave),
        ] {
            pet.greet();
            assert_eq!(pet.status(), line);
            assert_eq!(pet.antic().unwrap().0, action);
        }
        pet.pats.1 = Instant::now() - Duration::from_secs(2);
        pet.greet();
        assert_eq!(pet.status(), "嗨～");
        pet.nudge(Nudge::Key);
        assert!(pet.antic().is_none());
        assert_eq!(pet.status(), "拍拍陶陶");
    }
    #[test]
    fn manual_actions_yield_to_activity_collapse_and_reduced_motion() {
        let mut pet = Pet::new(true, 1);
        for action in [Antic::Heart, Antic::Bubbles, Antic::Land] {
            pet.play(action);
            assert_eq!(pet.tick_ms(), 33);
            pet.nudge(Nudge::Key);
            assert!(pet.antic().is_none());
        }
        for activity in [Activity::Translating, Activity::Failed, Activity::Done] {
            pet.set_activity(activity);
            pet.greet();
            pet.play(Antic::Land);
            assert!(pet.antic().is_none());
        }
        pet.set_activity(Activity::Idle);
        pet.play(Antic::Bubbles);
        pet.set_collapsed(true);
        pet.play(Antic::Heart);
        assert!(pet.antic().is_none());
        pet.set_collapsed(false);
        pet.play(Antic::Heart);
        pet.set_animations(false);
        pet.play(Antic::Land);
        pet.greet();
        assert!(pet.antic().is_none());
        assert_eq!(pet.status(), "中文输入");
        assert!(!pet.moving());
        assert_eq!(pet.tick_ms(), 400);
    }
    #[test]
    fn typing_finishes_on_the_keyboard_and_respects_quiet_mode() {
        let mut pet = Pet::new(true, 8);
        pet.set_look(Look::Amber);
        pet.set_activity(Activity::Typing);
        pet.nudge(Nudge::Key);
        assert_eq!(pet.frame_mood(), Mood::Peek);
        for event in [Nudge::Key, Nudge::Erase, Nudge::Pick, Nudge::Key] {
            pet.nudge(event);
            assert_eq!(pet.frame_mood(), Mood::Typing);
            assert_eq!(pet.lean(), 0.);
            assert_eq!(pet.stretch(), 1.);
        }
        // Match WM_CLAY_MASCOT report order, including the idle report.
        pet.set_activity(Activity::Idle);
        pet.nudge(Nudge::Commit);
        assert_eq!(pet.frame_mood(), Mood::Typing);
        assert_eq!(pet.hop(), 0.);
        pet.set_activity(Activity::Typing);
        pet.nudge(Nudge::Key);
        assert_eq!(pet.frame_mood(), Mood::Typing);
        assert!(pet.motion.confirmation().is_none());
        pet.set_activity(Activity::Idle);
        pet.nudge(Nudge::Commit);
        pet.set_activity(Activity::Translating);
        assert!(pet.motion.confirmation().is_none());
        assert_eq!(pet.frame_mood(), Mood::Thinking);
        pet.set_activity(Activity::Typing);
        pet.set_animations(false);
        pet.nudge(Nudge::Key);
        pet.nudge(Nudge::Key);
        assert_eq!(pet.frame_mood(), Mood::Peek);
        assert!(!pet.moving());
    }
    #[test]
    fn confirmation_stays_left_of_every_face_and_above_the_plate() {
        use finish::{Effect, Reply};
        let mut pet = Pet::new(true, 7);
        for (look, key, _) in super::super::skin::LOOKS {
            pet.set_look(look);
            for scale in [0.75, 1.5, 2.25] {
                pet.scale = scale;
                let (w, h) = pet.size();
                let [x, y, _, _] = pet.sprite_box();
                let plate = pet.plate()[1];
                for effect in [Effect::Story, Effect::Cheer] {
                    let mut painted = false;
                    for step in 0..=21 {
                        let Some(reply) = Reply::at(look, effect, step as f32 * 0.04) else {
                            break;
                        };
                        let (dx, dy) = reply.offset();
                        assert!(dx.abs() < 2.7 && dy.abs() < 2.4);
                        let mut canvas = Canvas::new(w, h);
                        pet.paint_confirmation(&mut canvas, x, y, reply);
                        for (i, pixel) in canvas.pixels.chunks_exact(4).enumerate() {
                            if pixel[3] > 0 {
                                painted = true;
                                let px = (i % w as usize) as f32;
                                let py = (i / w as usize) as f32;
                                assert!(px > 0. && px < x + pet.p(3.), "{key} {effect:?} x={px}");
                                assert!(py > 0. && py < plate, "{key} {effect:?} y={py}");
                            }
                        }
                    }
                    assert!(painted, "{key} {effect:?}");
                    assert!(Reply::at(look, effect, 0.88).is_none());
                }
            }
        }
    }
    #[test]
    fn every_look_uses_two_real_distinct_illustrations_on_output() {
        use super::super::skin::{sprite, LOOKS};
        use finish::{Effect, Reply};
        let mut pet = Pet::new(true, 7);
        let mut frames = std::collections::HashSet::new();
        sprite(Mood::Success);
        for (look, key, _) in LOOKS {
            assert!(look == Look::Classic || look.load_sheet());
            assert!(gestures::load(look));
            pet.set_look(look);
            for effect in [Effect::Story, Effect::Cheer] {
                let reply = Reply::at(look, effect, 0.25).unwrap();
                let image = match reply.pose {
                    Pose::Base(m) => look.ready(m),
                    Pose::Extra(g) => gestures::ready(look, g),
                }
                .unwrap();
                assert!(frames.insert(image.as_raw()), "{key} {effect:?}");
                for scale in [0.75, 1., 1.5, 2.25] {
                    pet.scale = scale;
                    let (w, h) = pet.size();
                    // Idle text occupies four full-width characters. Reserve
                    // another 4 DIPs before the nearest hair or prop.
                    let text_end = pet.text_left()
                        + pet.p(TEXT_PX).round() * pet.status().chars().count() as f32
                        + pet.p(4.);
                    assert!(text_end <= pet.text_right());
                    for i in 0..10 {
                        let mut reply = reply;
                        reply.u = i as f32 / 10.;
                        let mut canvas = Canvas::new(w, h);
                        pet.paint_sprite(&mut canvas, Some(reply));
                        assert!(pet.sprites.iter().any(|(pose, _, _)| *pose == reply.pose));
                        for y in pet.plate()[1] as i32..h {
                            let first = (y * w) as usize * 4;
                            let last = first + text_end as usize * 4;
                            assert!(
                                canvas.pixels[first..last].iter().all(|b| *b == 0),
                                "{key} {effect:?} at {scale}x"
                            );
                        }
                    }
                }
            }
        }
        assert_eq!(frames.len(), LOOKS.len() * 2);
    }
    #[test]
    fn only_a_visible_reply_advances_the_pair_and_the_next_key_interrupts_it() {
        use finish::Effect;
        let mut pet = Pet::new(true, 3);
        pet.set_look(Look::Aria);
        assert!(Look::Aria.load_sheet() && gestures::load(Look::Aria));
        let commit = |pet: &mut Pet| {
            pet.set_activity(Activity::Idle);
            pet.nudge(Nudge::Commit);
            // Advance a commit from rest, without waiting for a timer.
            pet.motion = Motion::default();
            pet.motion.kick_at(
                Reaction::Commit,
                Instant::now() - Duration::from_millis(290),
            );
        };
        commit(&mut pet);
        assert_eq!(pet.output_reply().unwrap().effect, Effect::Story);
        pet.set_collapsed(true);
        assert!(pet.output_reply().is_none());
        pet.set_collapsed(false);
        for effect in [Effect::Story, Effect::Cheer, Effect::Story] {
            commit(&mut pet);
            let reply = pet.output_reply().unwrap();
            assert_eq!(reply.effect, effect);
            let (w, h) = pet.size();
            let mut canvas = Canvas::new(w, h);
            pet.paint_sprite(&mut canvas, Some(reply));
            pet.paint_sprite(&mut canvas, Some(reply));
            pet.set_activity(Activity::Typing);
            pet.nudge(Nudge::Key);
            assert!(pet.output_reply().is_none());
        }
        commit(&mut pet);
        pet.play(Antic::Story);
        assert!(pet.output_reply().is_none());
        pet.set_look(Look::Celadon);
        assert!(pet.output_reply().is_none());
        commit(&mut pet);
        assert_eq!(pet.output_reply().unwrap().effect, Effect::Story);
        pet.set_activity(Activity::Translating);
        assert!(pet.output_reply().is_none());
    }
    #[test]
    fn cancelling_and_quiet_mode_never_confirm_a_word() {
        let mut pet = Pet::new(true, 9);
        pet.set_activity(Activity::Typing);
        pet.nudge(Nudge::Key);
        pet.nudge(Nudge::Key);
        pet.nudge(Nudge::Pick);
        pet.set_activity(Activity::Idle);
        assert!(pet.motion.confirmation().is_none());
        assert_eq!(pet.frame_mood(), Mood::Peek);
        pet.set_animations(false);
        pet.nudge(Nudge::Commit);
        assert!(pet.motion.confirmation().is_none());
        assert!(!pet.moving());
    }
    #[test]
    fn theme_changes_invalidate_the_cached_plate_and_avatar() {
        let mut pet = Pet::new(false, 1);
        for collapsed in [false, true] {
            pet.set_collapsed(collapsed);
            pet.theme = Theme::Paper;
            let key = pet.frame_key();
            pet.theme = Theme::Ink;
            assert_ne!(pet.frame_key(), key);
        }
    }
    #[test]
    fn three_quick_pats_make_her_hop_and_a_long_session_ends_with_a_stretch() {
        let mut pet = Pet::new(true, 13);
        pet.greet();
        pet.greet();
        assert!(pet.motion.sparkles().is_empty());
        pet.greet();
        assert!(!pet.motion.sparkles().is_empty(), "third pat: happy hop");
        let mut pet = Pet::new(true, 13);
        for _ in 0..LONG_SESSION {
            pet.nudge(Nudge::Key);
        }
        pet.motion = Motion::default();
        pet.poked = Instant::now() - Duration::from_secs_f32(SESSION_GAP + 0.5);
        pet.tick();
        assert!(matches!(pet.antic(), Some((Antic::Stretch, _))));
        // A short session does not.
        let mut pet = Pet::new(true, 13);
        pet.nudge(Nudge::Key);
        pet.motion = Motion::default();
        pet.poked = Instant::now() - Duration::from_secs_f32(SESSION_GAP + 0.5);
        pet.tick();
        assert!(pet.antic().is_none());
    }
}
