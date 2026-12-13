//! A short, interruptible reply after output. The hands stay on the keys
//! during the grace period in skin::Motion. No timers or input text here.
use super::{Gesture, Look, Mood, Pose};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Effect {
    #[default]
    Story,
    Cheer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Movement {
    Send,
    Double,
    Cuddle,
    Pop,
    Trace,
    Lift,
    Bow,
    Sway,
    Float,
}

// Pick a single illustration and its matching prop. Timings in ms leave
// room after the keyboard hold within the existing 1.2 s motion window.
fn cues(look: Look) -> [(Pose, Movement, u16); 2] {
    use Gesture::{Bashful, Cheer, Encourage};
    use Mood::{Action, Finale, Intro, Success};
    use Movement::*;
    use Pose::{Base, Extra};
    match look {
        Look::Classic => [(Base(Success), Send, 760), (Extra(Cheer), Double, 520)],
        Look::Cat => [(Base(Finale), Cuddle, 790), (Extra(Cheer), Pop, 540)],
        Look::Star => [(Base(Action), Trace, 730), (Extra(Cheer), Lift, 630)],
        Look::Peach => [(Extra(Bashful), Bow, 820), (Extra(Cheer), Send, 750)],
        Look::Dj => [(Base(Intro), Double, 570), (Extra(Cheer), Pop, 530)],
        Look::Cake => [(Base(Action), Lift, 730), (Extra(Cheer), Sway, 640)],
        Look::Panda => [(Base(Action), Cuddle, 810), (Extra(Cheer), Bow, 670)],
        Look::Gpt => [(Base(Action), Send, 670), (Extra(Encourage), Double, 650)],
        Look::Grok => [(Base(Action), Lift, 660), (Extra(Cheer), Pop, 500)],
        Look::Gemini => [(Base(Action), Sway, 710), (Extra(Cheer), Pop, 580)],
        Look::DeepSeek => [(Base(Action), Float, 740), (Extra(Cheer), Cuddle, 630)],
        Look::Qwen => [(Base(Finale), Trace, 800), (Extra(Cheer), Pop, 520)],
        Look::Claude => [(Base(Action), Lift, 780), (Extra(Cheer), Double, 600)],
        Look::Mint => [(Base(Action), Double, 620), (Extra(Cheer), Lift, 560)],
        Look::Nova => [(Base(Finale), Float, 740), (Base(Intro), Send, 540)],
        Look::Lyra => [(Base(Action), Trace, 780), (Extra(Cheer), Pop, 560)],
        Look::Tide => [(Base(Finale), Float, 800), (Extra(Cheer), Bow, 670)],
        Look::Kite => [(Base(Action), Send, 780), (Extra(Cheer), Sway, 620)],
        Look::Maple => [(Base(Finale), Cuddle, 820), (Extra(Cheer), Lift, 710)],
        Look::Minto => [(Base(Action), Pop, 590), (Extra(Cheer), Cuddle, 660)],
        Look::Matsuri => [(Base(Finale), Lift, 750), (Extra(Cheer), Double, 650)],
        Look::Helios => [(Base(Action), Pop, 580), (Extra(Cheer), Send, 710)],
        Look::Flurry => [(Base(Intro), Float, 790), (Extra(Cheer), Lift, 720)],
        Look::Rosin => [(Base(Action), Sway, 800), (Extra(Cheer), Bow, 750)],
        Look::Lumen => [(Base(Action), Float, 820), (Extra(Cheer), Lift, 790)],
        Look::Noir => [(Base(Finale), Pop, 670), (Extra(Cheer), Send, 680)],
        Look::Celadon => [(Base(Action), Trace, 820), (Extra(Cheer), Lift, 770)],
        Look::Amber => [(Base(Action), Trace, 730), (Extra(Cheer), Sway, 620)],
        Look::Aria => [(Base(Finale), Float, 810), (Extra(Cheer), Double, 650)],
    }
}

#[derive(Clone, Copy)]
pub(super) struct Reply {
    pub pose: Pose,
    pub effect: Effect,
    pub u: f32,
    movement: Movement,
}

impl Reply {
    pub fn at(look: Look, effect: Effect, elapsed: f32) -> Option<Self> {
        let (pose, movement, ms) = cues(look)[usize::from(effect == Effect::Cheer)];
        let u = elapsed * 1000. / ms as f32;
        (0.0..1.0).contains(&u).then_some(Self {
            pose,
            movement,
            u,
            effect,
        })
    }

    // Keep the plate fixed. An illustration carries the hand gesture,
    // with a little follow-through in DIPs and no shear or stretch.
    pub fn offset(self) -> (f32, f32) {
        let u = self.u;
        let beat = |start: f32, end: f32| {
            (PI * ((u - start) / (end - start)).clamp(0., 1.))
                .sin()
                .powi(2)
        };
        let arc = beat(0., 1.);
        let sway = (TAU * u).sin() * arc;
        match self.movement {
            Movement::Send => (-2.3 * beat(0., 0.82), 1.2 * beat(0.15, 0.95)),
            Movement::Double => (0., 1.9 * beat(0., 0.48) + 1.2 * beat(0.44, 0.93)),
            Movement::Cuddle => (0.9 * arc, -1.8 * arc),
            Movement::Pop => (0., -0.8 * beat(0., 0.25) + 2.1 * beat(0.2, 0.74)),
            Movement::Trace => (-2.4 * sway, 1.1 * arc),
            Movement::Lift => (0., 2.2 * beat(0., 0.85)),
            Movement::Bow => (0., -2.3 * beat(0.06, 0.97)),
            Movement::Sway => (2.6 * sway, 0.8 * arc),
            Movement::Float => (-1.4 * arc, 1.9 * beat(0.12, 1.)),
        }
    }
}

// Advance only after an actual frame. Fast typing, a collapsed avatar
// and cold sprite caches must not silently consume the next variation.
#[derive(Default)]
pub(super) struct Turns {
    current: Effect,
    shown: bool,
}

impl Turns {
    pub fn begin(&mut self) {
        if self.shown {
            self.current = match self.current {
                Effect::Story => Effect::Cheer,
                Effect::Cheer => Effect::Story,
            };
            self.shown = false;
        }
    }
    pub fn sample(&self, look: Look, elapsed: f32) -> Option<Reply> {
        Reply::at(look, self.current, elapsed)
    }
    pub fn mark_shown(&mut self) {
        self.shown = true;
    }
}
