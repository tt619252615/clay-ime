//! Small animated props beside the mascot. Coordinates are in DIPs from
//! the upper-left of her resting sprite. The plate and badge stay clear.
use super::{Canvas, Gesture, Look, Pet};
use std::f32::consts::{PI, TAU};
type Color = [u8; 3];
const GOLD: Color = [244, 165, 37];
const CORAL: Color = [233, 92, 89];
const BLUE: Color = [63, 154, 226];
const MINT: Color = [46, 164, 133];
const PINK: Color = [242, 121, 178];
const VIOLET: Color = [155, 110, 214];
const CREAM: Color = [255, 246, 215];

struct Stage<'a> {
    canvas: &'a mut Canvas,
    origin: (f32, f32),
    scale: f32,
    alpha: f32,
}
impl Stage<'_> {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.origin.0 + x * self.scale,
            self.origin.1 + y * self.scale,
        )
    }
    fn dot(&mut self, x: f32, y: f32, r: f32, color: Color) {
        let (x, y) = self.at(x, y);
        let r = r * self.scale;
        self.canvas
            .round([x - r, y - r, x + r, y + r], r, color, self.alpha);
    }
    fn ring(&mut self, x: f32, y: f32, r: f32, color: Color) {
        let (x, y) = self.at(x, y);
        self.canvas
            .ring(x, y, self.scale * r, self.scale * 1.45, color, self.alpha);
    }
    fn shine(&mut self, x: f32, y: f32, r: f32, color: Color) {
        let (x, y) = self.at(x, y);
        self.canvas
            .sparkle(x, y, r * self.scale, color, CREAM, self.alpha);
    }
    // A round-ended stroke with sub-pixel coverage.
    fn stroke(&mut self, a: (f32, f32), b: (f32, f32), width: f32, color: Color) {
        let (x, y) = self.at(a.0, a.1);
        let (ex, ey) = self.at(b.0, b.1);
        self.canvas
            .stroke((x, y), (ex, ey), width * self.scale, color, self.alpha);
    }
    fn sprout(&mut self, x: f32, y: f32, angle: f32, color: Color) {
        let (a, b) = angle.sin_cos();
        self.stroke(
            (x - 4. * b, y - 4. * a),
            (x + 4. * b, y + 4. * a),
            4.,
            color,
        );
        self.stroke((x - 5. * b, y - 5. * a), (x + b, y + a), 1., CREAM);
    }
}

impl Pet {
    // Use the small space left of the character. Short replies play a
    // detail of her props at desk scale, without triggering an idle action.
    pub(super) fn paint_confirmation(
        &self,
        canvas: &mut Canvas,
        left: f32,
        top: f32,
        reply: super::finish::Reply,
    ) {
        use super::finish::Effect;
        let u = reply.u;
        let mut stage = Stage {
            canvas,
            origin: (left - self.p(6.), top + self.p(6.)),
            scale: self.scale * 0.66,
            alpha: (u * 7.).min(1.) * ((1. - u) * 5.).min(1.),
        };
        // Choose the part of the longer routine that fits a single beat.
        let (start, end) = match (reply.effect, self.look) {
            (Effect::Story, Look::Classic) => (0.28, 0.9),
            (Effect::Story, Look::Maple) => (0.47, 0.96),
            (Effect::Story, Look::DeepSeek) => (0.32, 0.90),
            (Effect::Story, Look::Matsuri) => (0.28, 0.98),
            (Effect::Story, Look::Gpt | Look::Tide) => (0.2, 0.85),
            (Effect::Story, Look::Dj | Look::Qwen | Look::Kite) => (0.21, 0.58),
            (Effect::Story, Look::Peach | Look::Panda | Look::Aria | Look::Rosin) => (0.22, 0.73),
            (
                Effect::Cheer,
                Look::Peach | Look::Dj | Look::Flurry | Look::Rosin | Look::DeepSeek | Look::Tide,
            ) => (0.12, 0.65),
            (Effect::Cheer, Look::Aria | Look::Matsuri | Look::Noir) => (0.12, 0.76),
            _ => (0., 1.),
        };
        let phase = start + (end - start) * u;
        match reply.effect {
            Effect::Story => self.paint_story_props(&mut stage, phase),
            Effect::Cheer => self.paint_cheer(&mut stage, phase),
        }
    }

    pub(super) fn paint_gesture(
        &self,
        canvas: &mut Canvas,
        left: f32,
        top: f32,
        g: Gesture,
        u: f32,
    ) {
        let mut s = Stage {
            canvas,
            origin: (left, top),
            scale: self.scale,
            alpha: (u * 8.).min(1.) * ((1. - u) * 6.).min(1.),
        };
        let accent = match self.look {
            Look::Mint | Look::Gpt | Look::Minto | Look::Panda | Look::Lumen => MINT,
            Look::DeepSeek | Look::Tide | Look::Flurry => BLUE,
            Look::Star | Look::Qwen | Look::Kite | Look::Lyra | Look::Noir => VIOLET,
            Look::Peach | Look::Cake | Look::Gemini | Look::Rosin => PINK,
            Look::Helios => GOLD,
            _ => CORAL,
        };
        match g {
            Gesture::Surprise => {
                // Quick fan of rays. Retract toward the outer ends.
                let start = 7. + 8. * u;
                let end = start + 11. * (PI * u.sqrt()).sin();
                for i in 0..3 {
                    let angle = 0.08 + 0.51 * i as f32;
                    let p = |r| (2. - r * angle.cos(), 12. - r * angle.sin());
                    s.stroke(p(start), p(end), 3.2, if i == 1 { accent } else { GOLD });
                }
            }
            Gesture::Bashful => {
                // Two small hearts drift up in succession.
                for (lag, x, r) in [(0., -11., 5.), (0.28, -23., 3.6)] {
                    let t = ((u - lag) / 0.72).clamp(0., 1.);
                    let (x, y) = s.at(x + 3. * (TAU * t).sin(), 26. - 34. * t);
                    self.heart(s.canvas, x, y, self.p(r), s.alpha * (PI * t).sin().max(0.));
                }
            }
            Gesture::Break => {
                // Two slow drifting motes beside the cup or snack.
                for j in 0..2 {
                    let v = (u + j as f32 * 0.5).fract();
                    let x = -18. - j as f32 * 10. + 4. * (TAU * v).sin();
                    s.ring(
                        x,
                        32. - 36. * v,
                        1.6 + 1.8 * (PI * v).sin(),
                        self.palette().accent,
                    );
                }
            }
            Gesture::Encourage => {
                let a = TAU * u;
                for i in 0..3 {
                    let t = a + TAU * i as f32 / 3.;
                    s.shine(
                        -23. + 14. * t.cos(),
                        12. + 13. * t.sin(),
                        3.6 + 1.5 * t.sin(),
                        if i == 0 { GOLD } else { self.palette().accent },
                    );
                }
            }
            Gesture::Cheer => self.paint_cheer(&mut s, u),
        }
    }

    // The fourth pat pairs each girl's hand pose with a small moving prop.
    fn paint_cheer(&self, s: &mut Stage, u: f32) {
        let a = TAU * u;
        let rise = (PI * u).sin();
        let part = |offset: f32, span: f32| ((u - offset) / span).clamp(0., 1.);
        let ink = self.palette().ink;
        match self.look {
            Look::Classic => {
                // A pair of bursts following the two hops.
                for i in 0..9 {
                    let t = ((u - (i % 2) as f32 * 0.22) / 0.78).clamp(0., 1.);
                    let x = 1. - t * (15. + 6. * (i % 5) as f32);
                    let y = 15. + 20. * t - (22. + 5. * (i % 3) as f32) * (PI * t).sin();
                    let r = (PI * t).sin().max(0.);
                    if i % 3 == 0 {
                        s.shine(x, y, 4. * r, GOLD);
                    } else if r > 0.1 {
                        let (a, b) = (TAU * t + i as f32).sin_cos();
                        s.stroke(
                            (x, y),
                            (x + 4. * r * a, y + 4. * r * b),
                            2.3 * r,
                            if i % 2 == 0 { CORAL } else { PINK },
                        );
                    }
                }
            }
            Look::Cat => {
                // Tiny paw prints climb away from the high five.
                for i in 0..4 {
                    let k = i as f32;
                    let r = part(k * 0.16, 0.12);
                    let x = -9. - k * 12.;
                    let y = 30. - k * 9. - (i % 2) as f32 * 6.;
                    s.dot(x, y, r * 3.7, CORAL);
                    for j in [-1., 0., 1.] {
                        s.dot(x + j * 3.7, y - 6.7 + 1.7 * j.abs(), r * 1.6, PINK);
                    }
                }
            }
            Look::Star => {
                let y = 26. - 24. * rise;
                for i in 0..10 {
                    let b = 0.85 + i as f32 * 0.49;
                    s.dot(
                        -24. + b.cos() * 8.,
                        y + b.sin() * 8.,
                        1.45 + 2.6 * (b * 0.5).sin(),
                        GOLD,
                    );
                }
                s.shine(-20. + a.cos() * 7., y + 6. * a.sin(), 4., VIOLET);
            }
            Look::Peach => {
                for i in 0..6 {
                    let t = (u + i as f32 / 6.).fract();
                    s.sprout(
                        -5. - 55. * t,
                        16. + 13. * (TAU * t + a).sin(),
                        a + 4. * t,
                        PINK,
                    );
                }
            }
            Look::Dj => {
                for i in 0..3 {
                    let t = (u + i as f32 / 3.).fract();
                    let (x, y) = s.at(-8. - 42. * t, 32. - 29. * t + 5. * (TAU * t).sin());
                    self.note(
                        s.canvas,
                        x,
                        y,
                        s.scale * 14.,
                        [MINT, PINK, GOLD][i],
                        s.alpha * (PI * t).sin(),
                    );
                }
            }
            Look::Cake => {
                // Rotate sugar pearls around a candy heart.
                let (x, y) = s.at(-26., 12.);
                self.heart(s.canvas, x, y, s.scale * (8. + rise * 2.), s.alpha);
                for i in 0..8 {
                    let b = a + i as f32 * TAU / 8.;
                    s.dot(
                        -26. + 16. * b.cos(),
                        12. + 16. * b.sin(),
                        2.,
                        [PINK, GOLD][i % 2],
                    );
                }
            }
            Look::Panda => {
                // A tiny panda bobs along and drops a few crumbs.
                let y = 23. - 12. * rise;
                for d in [-1., 1.] {
                    s.dot(-25. + 8. * d, y - 7., 4., ink);
                }
                s.dot(-25., y, 11., MINT);
                s.dot(-25., y - 1., 9., CREAM);
                for d in [-1., 1.] {
                    s.dot(-25. + 4. * d, y - 2., 2.4, [63, 55, 48]);
                }
                s.dot(-25., y + 1.5, 1.35, [63, 55, 48]);
                for i in 0..3 {
                    s.dot(-17. + 8. * u + i as f32 * 3., y + 14. * u, 2.4 * rise, GOLD);
                }
            }
            Look::Gpt => {
                let y = 29. - 27. * part(0., 0.5);
                s.stroke((-26., 31.), (-26., y), 2.8, MINT);
                for d in [-1., 1.] {
                    let b = (0.72 + 0.3 * (2. * a).sin()) * d;
                    s.sprout(-26. + d * 6., y - 3., -b, MINT);
                }
                s.shine(-12., y - 7., 4. * rise, GOLD);
                s.shine(-41., y - 1., 3. * rise, MINT);
            }
            Look::Grok => {
                // Shooting star across the sky above the salute.
                for i in (0..7).rev() {
                    let t = (u - i as f32 * 0.033).max(0.);
                    let x = -5. - 64. * t;
                    let y = 24. - 28. * t - 8. * (PI * t).sin();
                    if i == 0 {
                        s.shine(x, y, 8., GOLD);
                    } else {
                        s.dot(x, y, 3. - i as f32 * 0.35, [CORAL, GOLD][i % 2]);
                    }
                }
            }
            Look::Gemini => {
                for (d, color) in [(-1., BLUE), (1., PINK)] {
                    let x = -28. + d * 18. * (1.5 * a).cos();
                    let y = 14. + d * 12. * (1.5 * a).sin();
                    s.shine(x, y, 5. + 2. * rise, color);
                    s.shine(x + 5., y - 9., 2.5, GOLD);
                }
            }
            Look::DeepSeek => {
                for i in 0..4 {
                    let t = (u + i as f32 * 0.25).fract();
                    let x = -10. - 34. * t + 5. * (2. * TAU * t).sin();
                    let y = 30. - 41. * t;
                    let r = 3. + 4. * (PI * t).sin();
                    s.ring(x, y, r, BLUE);
                    s.dot(x - 0.32 * r, y - 0.38 * r, 1.3, CREAM);
                }
            }
            Look::Qwen => {
                // Stagger the three claw marks.
                for i in 0..3 {
                    let t = part(0.06 * i as f32, 0.65);
                    let x = -9. - 8. * i as f32;
                    s.stroke((x, 0.), (x - 17. * t, 24. * t), 2.6, VIOLET);
                    s.shine(x - 17. * t, 24. * t, 3., PINK);
                }
            }
            Look::Claude => {
                for (i, color) in [MINT, CORAL, BLUE, GOLD, PINK].into_iter().enumerate() {
                    let t = part(0.075 * i as f32, 0.55);
                    let x = -8. - t * (12. + 9. * i as f32);
                    let y = 20. + 10. * (i as f32 * 1.5).cos() * t - 23. * (PI * t).sin();
                    s.dot(x, y, 2. + 3. * t, color);
                    s.dot(x - 6. * t, y - 5. * t, 1.65, color);
                }
            }
            Look::Mint => {
                // An idea lights up, one ray at a time.
                s.dot(-28., 10., 9., GOLD);
                s.stroke((-32., 21.), (-24., 21.), 3., ink);
                s.stroke((-30., 25.), (-26., 25.), 2., ink);
                for i in 0..7 {
                    let b = -0.35 + i as f32 * 0.64;
                    let p = |r| (-28. + r * b.cos(), 10. - r * b.sin());
                    s.stroke(p(13.), p(14. + 6. * part(i as f32 * 0.06, 0.16)), 2., GOLD);
                }
            }
            Look::Nova => {
                for (i, color) in [CORAL, GOLD, MINT].into_iter().enumerate() {
                    let x = -46. + 17. * i as f32;
                    s.ring(x, 11., 7., ink);
                    s.dot(x, 11., 5. * part(0.19 * i as f32, 0.14), color);
                }
                s.shine(-12., -2., 5. * part(0.53, 0.15), MINT);
            }
            Look::Lyra => {
                let size = 18. - 7. * rise;
                for dx in [-1., 1.] {
                    for dy in [-1., 1.] {
                        let (x, y) = (-25. + size * dx, 12. + size * dy);
                        s.stroke((x, y), (x - 7. * dx, y), 2., VIOLET);
                        s.stroke((x, y), (x, y - 7. * dy), 2., VIOLET);
                    }
                }
                s.shine(-25., 12., 9. * rise.powi(6), PINK);
            }
            Look::Tide => {
                for i in 0..7 {
                    let k = i as f32 - 3.;
                    let t = (u * 1.5 + 0.15 * k.abs()).fract();
                    let x = -29. + k * 8. * t;
                    let y = 32. - (38. - 5. * k.abs()) * (PI * t).sin();
                    s.stroke(
                        (x, y),
                        (x + k * 0.6, y - 4. * (TAU * t).cos()),
                        3.3,
                        if i % 2 == 0 { BLUE } else { MINT },
                    );
                }
            }
            Look::Kite => {
                for i in 0..5 {
                    let t = i as f32 * 0.2;
                    let (x, y) = s.at(-12. - 45. * t, 20. - 22. * (t * PI).sin());
                    self.heart(
                        s.canvas,
                        x,
                        y,
                        s.scale * (4. + 2. * (a - TAU * t).sin()),
                        s.alpha,
                    );
                }
            }
            Look::Maple => {
                // Trace a cinnamon swirl.
                for i in 0..=(part(0., 0.74) * 64.) as usize {
                    let t = i as f32 / 64.;
                    let b = t * TAU * 2.4 + 0.5 * a;
                    s.dot(-26. + 16. * t * b.cos(), 12. + 16. * t * b.sin(), 1.8, GOLD);
                }
                s.shine(-8., -4., 5. * rise, CORAL);
            }
            Look::Matsuri => {
                // Gold chimes swing together, the small one trailing the big one.
                for (x, phase) in [(-40., 0.), (-20., 0.7)] {
                    let dx = 6. * (a * 3. + phase).sin() * rise;
                    s.stroke((x, 0.), (x + dx, 15.), 2., CORAL);
                    s.dot(x + dx, 21., 7., GOLD);
                    s.stroke((x + dx - 3., 22.), (x + dx + 3., 22.), 1.5, ink);
                    s.shine(x + dx - 2., 18., 2.5, CREAM);
                }
            }
            Look::Helios => {
                // A sunflower turns with the double snapshot.
                for i in 0..10 {
                    let b = a * 0.35 + TAU * i as f32 / 10.;
                    let r = 8. + 5. * rise;
                    s.sprout(-29. + r * b.cos(), 13. + r * b.sin(), b, GOLD);
                }
                s.dot(-29., 13., 7., [139, 76, 40]);
                s.shine(-12., -2., 4. * rise, MINT);
            }
            Look::Flurry => {
                for i in 0..4 {
                    let t = (u + i as f32 / 4.).fract();
                    let x = -10. - 13. * i as f32 + 4. * (t * TAU).sin();
                    let y = -9. + 48. * t;
                    for j in 0..3 {
                        let b = a * 0.33 + PI * j as f32 / 3.;
                        let (dx, dy) = (5. * b.cos(), 5. * b.sin());
                        s.stroke((x - dx, y - dy), (x + dx, y + dy), 1.5, BLUE);
                    }
                    s.dot(x, y, 1.5, CREAM);
                }
            }
            Look::Rosin => {
                // Rose petals tumble as she takes a bow.
                for i in 0..7 {
                    let t = (u + i as f32 / 7.).fract();
                    let x = -11. - 8. * i as f32 + 5. * (TAU * t).sin();
                    s.sprout(
                        x,
                        -8. + 46. * t,
                        2. * a + i as f32,
                        if i % 2 == 0 { CORAL } else { PINK },
                    );
                }
            }
            Look::Lumen => {
                let y = 31. - 28. * part(0., 0.7);
                s.stroke((-29., 34.), (-29., y), 2.6, MINT);
                for i in 0..4 {
                    let d = if i % 2 == 0 { -1. } else { 1. };
                    let h = part(i as f32 * 0.16, 0.24);
                    s.sprout(
                        -29. + 6. * d * h,
                        29. - 6. * i as f32 - 3. * h,
                        -d * 0.6,
                        MINT,
                    );
                }
                s.shine(-29., y - 5., 4., GOLD);
            }
            Look::Noir => {
                // Three white doves lift off at different heights.
                for i in 0..3 {
                    let t = part(i as f32 * 0.14, 0.72);
                    let (x, y) = (
                        -8. - 55. * t,
                        30. - 31. * t - 10. * (PI * t).sin() + i as f32 * 4.,
                    );
                    for d in [-1., 1.] {
                        let wing = (x + 7. * d, y - 4. - 4. * (a * 4. + i as f32).sin());
                        s.stroke((x, y), wing, 4., VIOLET);
                        s.stroke((x, y), wing, 2., CREAM);
                    }
                }
            }
            Look::Celadon => {
                for i in 0..5 {
                    let t = (i as f32 - 2.) * rise * 0.62;
                    s.sprout(-29. + t.sin() * 10., 22. - t.cos() * 10., t - PI / 2., PINK);
                }
                s.dot(-29., 22., 3.2, GOLD);
                s.sprout(-39., 25., 0.24, MINT);
            }
            Look::Amber => {
                let x = -34. + 10. * a.sin();
                s.stroke((-42., -8.), (x, 16.), 1.5, GOLD);
                s.stroke((-25., -8.), (x, 16.), 1.5, GOLD);
                s.shine(x, 20., 9. + 2. * rise, GOLD);
            }
            Look::Aria => {
                for (x, phase, color) in [(-42., 0., BLUE), (-20., 0.7, PINK)] {
                    let dx = 8. * (a * 2. + phase).sin();
                    s.stroke((x, 30.), (x + dx, 5.), 5., color);
                    s.stroke((x, 30.), (x + 0.35 * dx, 21.), 5., CREAM);
                    s.shine(x + dx, 1., 4. * rise, color);
                }
            }
            Look::Minto => {
                for (i, color) in [MINT, BLUE, GOLD, CORAL].into_iter().enumerate() {
                    let r = 6. + 15. * (1. - part(0.1 * i as f32, 0.44));
                    let x = -27. + if i % 2 == 0 { -r } else { r };
                    let y = 13. + if i < 2 { -r } else { r };
                    s.stroke((x - 2., y), (x + 2., y), 9., color);
                    s.dot(x, y - 5., 2., color);
                }
                s.shine(-27., 13., 6. * part(0.68, 0.12), GOLD);
            }
        }
    }
    pub(super) fn paint_story(
        &self,
        canvas: &mut Canvas,
        left: f32,
        top: f32,
        u: f32,
        touch: bool,
    ) {
        let mut s = Stage {
            canvas,
            origin: (left, top),
            scale: self.scale,
            alpha: (u * 10.).min(1.) * ((1. - u) * 8.).min(1.),
        };
        // On hover, show a brief detail from the middle of the routine.
        let u = if touch { 0.32 + 0.43 * u } else { u };
        self.paint_story_props(&mut s, u);
    }
    fn paint_story_props(&self, s: &mut Stage, u: f32) {
        let part = |start: f32, duration: f32| ((u - start) / duration).clamp(0., 1.);
        let a = TAU * u;
        let ink = self.palette().ink;
        match self.look {
            Look::Classic => {
                // Unfold the envelope, then let its heart float away.
                let lift = part(0.33, 0.48);
                for d in [-1., 1.] {
                    s.stroke((-36., 24.), (-36. + d * 12., 16. - 14. * lift), 2., CORAL);
                    s.stroke((-36. + d * 12., 16.), (-36. + d * 12., 31.), 2., ink);
                }
                s.stroke((-48., 31.), (-24., 31.), 2., ink);
                let (x, y) = s.at(-36. + 4. * a.sin(), 18. - 22. * lift);
                self.heart(s.canvas, x, y, s.scale * 7. * lift, s.alpha);
            }
            Look::Cat => {
                let x = -62. + 47. * (PI * u).sin();
                let y = 31. - 18. * (a * 1.5).sin().abs() * (1. - u);
                s.stroke((-65., 33.), (x, y + 6.), 1.6, CORAL);
                s.dot(x, y, 8., CORAL);
                for i in [-1., 0., 1.] {
                    let t = a * 2. + i * 0.55;
                    s.stroke(
                        (x - 6. * t.cos(), y - 6. * t.sin()),
                        (x + 6. * t.cos(), y + 6. * t.sin()),
                        1.1,
                        CREAM,
                    );
                }
            }
            Look::Star | Look::Lyra => {
                let points: &[(f32, f32)] = if self.look == Look::Star {
                    &[
                        (-70., 3.),
                        (-58., 0.),
                        (-47., 3.),
                        (-38., 13.),
                        (-18., 10.),
                        (-20., 26.),
                        (-35., 29.),
                    ]
                } else {
                    &[
                        (-64., 18.),
                        (-42., 22.),
                        (-31., 4.),
                        (-16., 21.),
                        (-42., 22.),
                        (-49., 32.),
                        (-64., 18.),
                    ]
                };
                let color = if self.look == Look::Star {
                    GOLD
                } else {
                    VIOLET
                };
                let progress = part(0.18, 0.65) * (points.len() - 1) as f32;
                for (i, &p) in points.iter().enumerate() {
                    let k = progress - i as f32;
                    if k < 0. {
                        break;
                    }
                    if let Some(&(x, y)) = points.get(i + 1) {
                        s.stroke(
                            p,
                            (p.0 + (x - p.0) * k.min(1.), p.1 + (y - p.1) * k.min(1.)),
                            1.3,
                            color,
                        );
                    }
                    s.shine(p.0, p.1, 3.5 + 1.4 * (a * 2. + i as f32).sin(), color);
                }
            }
            Look::Peach | Look::Panda => {
                let petals = self.look == Look::Peach;
                for i in 0..if petals { 6 } else { 3 } {
                    let t = (u + i as f32 * 0.23).fract();
                    let x = -25. - i as f32 * 5. + (TAU * t).sin() * 11.;
                    let y = -10. + t * 46.;
                    if petals {
                        let r = 2.8 * (PI * t).sin();
                        s.dot(x, y, r, PINK);
                        s.dot(x + r, y - r, r, [255, 178, 181]);
                    } else {
                        s.sprout(x, y, 1.3 * (t * TAU).cos(), MINT);
                    }
                }
            }
            Look::Dj => {
                for i in 0..7 {
                    let x = -61. + 7. * i as f32;
                    let amp = 5. + 18. * (a * 4. + i as f32 * 0.73).sin().abs();
                    s.stroke((x, 30.), (x, 30. - amp), 4., [MINT, GOLD, PINK][i % 3]);
                    s.dot(x, 26. - amp, 1.4, ink);
                }
            }
            Look::Cake => {
                let h = part(0., 0.37);
                for i in 0..4 {
                    let r = 10. - 2. * i as f32;
                    let y = 30. - i as f32 * 4. * h;
                    s.stroke(
                        (-37. - r, y),
                        (-37. + r, y),
                        5.,
                        if i % 2 == 0 { PINK } else { GOLD },
                    );
                }
                s.stroke((-37., 18.), (-37., 18. - 10. * h), 3., CORAL);
                if u > 0.37 && u < 0.74 {
                    s.shine(-37. + (a * 7.).sin(), 3., 5. + (a * 6.).sin(), GOLD);
                } else if u >= 0.74 {
                    s.ring(
                        -37. - part(0.74, 0.26) * 8.,
                        4. - part(0.74, 0.26) * 10.,
                        2. + part(0.74, 0.26) * 3.,
                        ink,
                    );
                }
            }
            Look::Gpt => {
                let flight = part(0.23, 0.54);
                let (x, y) = (
                    -12. - 49. * flight,
                    28. - 12. * flight - 23. * (PI * flight).sin(),
                );
                for i in 0..10 {
                    let t = i as f32 / 10.;
                    if t + 0.1 < flight {
                        s.dot(
                            -12. - 49. * t,
                            28. - 12. * t - 23. * (PI * t).sin(),
                            1.15,
                            MINT,
                        );
                    }
                }
                let tip = (x - 9., y - 3. + 7. * flight);
                s.stroke(tip, (x + 9., y - 6.), 2.5, MINT);
                s.stroke((x + 9., y - 6.), (x + 4., y), 2., MINT);
                s.stroke(tip, (x + 4., y), 2., MINT);
                s.stroke((x + 4., y), (x + 6., y + 6.), 2., ink);
                s.stroke((x + 6., y + 6.), tip, 2., ink);
            }
            Look::Grok => {
                // Ignition, upward flight and a radiating burst.
                let p = part(0.21, 0.41);
                let (x, y) = (-16. - 34. * p, 32. - 34. * p * p);
                if p < 1. {
                    s.stroke(
                        (x + 4., y + 4.),
                        (x + 9. + (a * 11.).sin(), y + 10.),
                        4.,
                        GOLD,
                    );
                    s.stroke((x - 6., y - 6.), (x + 4., y + 4.), 8., CORAL);
                    s.dot(x, y, 2.5, CREAM);
                    s.stroke((x + 6., y), (x + 8., y + 4.), 2.5, BLUE);
                    s.stroke((x, y + 6.), (x + 4., y + 8.), 2.5, BLUE);
                } else {
                    let spread = part(0.62, 0.38).sqrt();
                    for i in 0..7 {
                        let b = i as f32 * TAU / 7.;
                        s.shine(
                            x + 20. * spread * b.cos(),
                            y + 14. * spread * b.sin() + 9. * spread * spread,
                            4.5 - 2. * spread,
                            if i % 2 == 0 { GOLD } else { CORAL },
                        );
                    }
                }
            }
            Look::Gemini => {
                for (d, color) in [(1., PINK), (-1., BLUE)] {
                    let r = 6. + 17. * (PI * u).sin();
                    s.shine(
                        -38. + d * r * (a * 1.5).cos(),
                        13. + d * r * 0.72 * (a * 1.5).sin(),
                        7. + d * (2. * a).cos() * 2.,
                        color,
                    );
                }
            }
            Look::DeepSeek => {
                let u = part(0.29, 0.64);
                for i in 0..4 {
                    let t = (u - 0.13 * i as f32) / 0.59;
                    if !(0.0..1.0).contains(&t) {
                        continue;
                    }
                    let (x, y) = (
                        -15. - (18. + 8. * i as f32) * t + 4. * (TAU * t).sin(),
                        34. - 39. * t,
                    );
                    let r = 3. + t * 5.;
                    if t < 0.87 {
                        s.ring(x, y, r, BLUE);
                        s.dot(x - r * 0.36, y - r * 0.38, r * 0.26, CREAM);
                    } else {
                        for d in [-1., 1.] {
                            s.shine(x + d * r, y, 3., BLUE);
                        }
                    }
                }
            }
            Look::Qwen | Look::Kite => {
                let butterfly = self.look == Look::Qwen;
                let x = if butterfly {
                    -66. + 55. * u
                } else {
                    -12. - 54. * u
                };
                let y = if butterfly {
                    16. + 10. * (a * 2.).cos()
                } else {
                    30. - 30. * u + 3. * (2. * a).sin()
                };
                let wing = (a * 5.).sin();
                for d in [-1., 1.] {
                    if butterfly {
                        let w = 5. + wing * 3.;
                        s.stroke((x, y), (x + d * w, y - 6.), 6., VIOLET);
                        s.dot(x + d * w * 0.8, y + 4., 3.4, PINK);
                    } else {
                        s.stroke((x, y), (x + d * 10., y + 10. * wing), 3., VIOLET);
                        s.stroke((x, y + 4.), (x + d * 10., y + 10. * wing), 1.6, PINK);
                    }
                }
                if butterfly {
                    s.stroke((x, y - 4.), (x, y + 4.), 2., ink);
                } else {
                    s.stroke((x - 3., y + 3.), (x - 10., y - 5.), 2., ink);
                }
            }
            Look::Claude => {
                // The artist builds the flower one petal at a time.
                let (x, y) = (-37., 9.);
                s.stroke((x, 34.), (x, y), 2.4, MINT);
                s.sprout(x + 5., 26., -0.65, MINT);
                for i in 0..10 {
                    let t = TAU * i as f32 / 10.;
                    let length = part(i as f32 * 0.047, 0.09) * 12.;
                    s.stroke(
                        (x, y),
                        (x + length * t.cos(), y + length * t.sin()),
                        5.2,
                        GOLD,
                    );
                }
                s.dot(x, y, 5.4, [143, 73, 36]);
            }
            Look::Mint => {
                let y = 15. + 3. * (a * 2.).cos();
                s.stroke((-38., y - 9.), (-38., y - 16.), 2., ink);
                s.dot(-38., y - 16., 3., if u < 0.34 { CORAL } else { MINT });
                s.stroke((-46., y), (-30., y), 19., MINT);
                s.stroke((-46., y), (-30., y), 14., [35, 48, 58]);
                for d in [-1., 1.] {
                    let x = -38. + 5. * d;
                    if u < 0.34 || (0.63..0.71).contains(&u) {
                        s.stroke((x - 2., y), (x + 2., y), 1.6, CREAM);
                    } else {
                        s.stroke((x, y - 2.), (x, y + 2.), 2.5, CREAM);
                    }
                }
            }
            Look::Nova => {
                s.dot(-38., 14., 11., GOLD);
                for i in 0..32 {
                    let t = TAU * i as f32 / 32.;
                    if t.sin() > 0. || t.cos().abs() > 0.49 {
                        s.dot(
                            -38. + 21. * t.cos(),
                            14. + 5. * t.sin() - 6. * t.cos(),
                            1.9,
                            CORAL,
                        );
                    }
                }
                s.shine(
                    -38. + 25. * a.cos(),
                    14. + 9. * a.sin() - 8. * a.cos(),
                    5.4,
                    BLUE,
                );
            }
            Look::Tide => {
                let t = part(0.19, 0.65);
                let x = -16. - 43. * t;
                let y = 29. - 27. * (PI * t).sin();
                s.dot(x, y, 8.5, BLUE);
                s.stroke((x + 4., y + 2.), (x + 13., y - 1.), 6., BLUE);
                s.stroke((x + 13., y - 1.), (x + 17., y - 7.), 3.8, BLUE);
                s.stroke((x + 13., y - 1.), (x + 20., y), 3.8, BLUE);
                s.dot(x - 3., y - 2., 1.6, CREAM);
                for i in 0..6 {
                    let x = -65. + i as f32 * 10.;
                    s.stroke(
                        (x, 34.),
                        (x + 5., 32. + 2. * (a * 2. + i as f32).sin()),
                        2.,
                        MINT,
                    );
                }
            }
            Look::Maple => {
                s.alpha *= part(0.42, 0.08);
                s.ring(-29., 24., 5., CORAL);
                s.stroke((-46., 24.), (-34., 24.), 14., CORAL);
                s.stroke((-49., 18.), (-31., 18.), 2., GOLD);
                for i in 0..3 {
                    let t = (u + i as f32 / 3.).fract();
                    s.stroke(
                        (-40. + 3. * (t * TAU).sin(), 14. - 21. * t),
                        (-40. + 3. * (t * TAU + 1.).sin(), 10. - 21. * t),
                        2.,
                        ink,
                    );
                }
            }
            Look::Matsuri => {
                let lift = part(0.18, 0.37);
                let x = -36. + 4. * a.sin();
                let y = 37. - 30. * lift;
                s.shine(x, y, 4., GOLD);
                if u >= 0.55 {
                    let t = part(0.55, 0.45);
                    for i in 0..12 {
                        let b = TAU * i as f32 / 12.;
                        let r = 22. * t.sqrt();
                        let p = |r| (-36. + r * b.cos(), 7. + r * b.sin() + 14. * t * t);
                        s.stroke(p(0.65 * r), p(r), 2., if i % 2 == 0 { GOLD } else { CORAL });
                    }
                }
            }
            Look::Helios => {
                // Focus the lens, flash once, then expose a small print.
                let y = 13. + 6. * part(0.58, 0.34);
                let w = 18. - 5. * part(0., 0.37);
                for d in [-1., 1.] {
                    for e in [-1., 1.] {
                        let (x, y) = (-33. + w * d, y + w * e);
                        s.stroke((x, y), (x - d * 7., y), 2., MINT);
                        s.stroke((x, y), (x, y - e * 7.), 2., MINT);
                    }
                }
                let flash = 1. - ((u - 0.49) / 0.1).abs().min(1.);
                s.shine(-33., y, 12. * flash, GOLD);
                if u > 0.58 {
                    s.stroke((-33., y - 4.), (-33., y + 4.), 16., CREAM);
                    s.dot(-33., y - 2., 6. * part(0.58, 0.23), GOLD);
                    s.dot(-33., y - 2., 3. * part(0.58, 0.23), [139, 76, 40]);
                }
            }
            Look::Flurry => {
                // A little winged letter glides in, then releases a heart.
                let x = -72. + 47. * part(0., 0.54);
                let y = 19. + 4. * (2. * a).sin();
                for d in [-1., 1.] {
                    s.stroke(
                        (x + d * 10., y),
                        (x + d * 18., y - 6. - 4. * (4. * a).sin()),
                        3.5,
                        BLUE,
                    );
                }
                s.stroke((x - 6., y), (x + 6., y), 14., BLUE);
                for d in [-1., 1.] {
                    s.stroke((x + d * 10., y - 5.), (x, y + 1.), 1.6, CREAM);
                }
                let t = part(0.4, 0.58);
                let (hx, hy) = s.at(x, y - 27. * t);
                self.heart(s.canvas, hx, hy, s.scale * (3. + 4. * t), s.alpha);
            }
            Look::Rosin => {
                // Let the notes travel along the staff while the bow moves.
                for line in 0..5 {
                    let y = 9. + line as f32 * 4.;
                    s.stroke((-64., y), (-10., y), 0.8, VIOLET);
                }
                for i in 0..3 {
                    let t = (u * 1.65 + i as f32 / 3.).fract();
                    let (x, y) = s.at(-59. + 44. * t, 17. + 7. * (t * TAU).sin());
                    self.note(
                        s.canvas,
                        x,
                        y,
                        s.scale * 13.,
                        if i == 1 { GOLD } else { CORAL },
                        s.alpha * (PI * t).sin(),
                    );
                }
            }
            Look::Lumen => {
                let spread = 1. - 0.82 * part(0.25, 0.22) + 0.95 * part(0.58, 0.41);
                for i in 0..6 {
                    let b = a * 0.8 + i as f32 * TAU / 6.;
                    let x = -34. + 24. * b.cos() * spread;
                    let y = 15. + 16. * b.sin() * spread - 7. * part(0.64, 0.36);
                    s.shine(
                        x,
                        y,
                        3. + 1.6 * (a * 2. + b).sin(),
                        if i % 2 == 0 { GOLD } else { MINT },
                    );
                }
            }
            Look::Noir => {
                // A card flips edge-on and transforms into a little cat face.
                let x = -34. + 8. * a.sin();
                let y = 18. - 11. * (u * PI).sin();
                if u < 0.6 {
                    let w = 12. * (a * 2.).cos().abs();
                    for d in [-1., 1.] {
                        s.stroke((x + d * w, y - 13.), (x + d * w, y + 13.), 2., VIOLET);
                        s.stroke((x - w, y + d * 13.), (x + w, y + d * 13.), 2., VIOLET);
                    }
                    let (x, y) = s.at(x, y);
                    self.heart(s.canvas, x, y, s.scale * 0.52 * w, s.alpha);
                } else {
                    let color = [69, 48, 99];
                    s.dot(x, y, 12., VIOLET);
                    s.dot(x, y, 10., color);
                    for d in [-1., 1.] {
                        s.stroke((x + 7. * d, y - 6.), (x + 9. * d, y - 12.), 4., color);
                        s.dot(x + 4. * d, y, 1.9, GOLD);
                    }
                    s.dot(x, y + 4., 1.4, PINK);
                    s.shine(x + 15., y - 9., 4., GOLD);
                }
            }
            Look::Celadon => {
                // Ink ripples give way to the swimming koi.
                let t = part(0.24, 0.76);
                s.ring(-34., 17., 5. + 17. * t, MINT);
                let (x, y) = (-60. + 46. * t, 18. + 8. * (TAU * t).sin());
                s.stroke((x - 5., y), (x + 3., y), 8., CREAM);
                s.dot(x, y, 4., CORAL);
                s.dot(x + 3., y - 1., 1.1, ink);
                for d in [-1., 1.] {
                    s.stroke(
                        (x - 6., y),
                        (x - 11., y + 4. * d + 3. * (a * 3.).sin()),
                        3.,
                        GOLD,
                    );
                }
            }
            Look::Amber => {
                s.ring(-34., 16., 16., GOLD);
                let b = 3. * PI * part(0., 0.64) - PI * 1.25;
                for d in [-1., 1.] {
                    s.stroke(
                        (-34., 16.),
                        (-34. + 12. * d * b.sin(), 16. - 12. * d * b.cos()),
                        3.4,
                        if d > 0. { CORAL } else { MINT },
                    );
                }
                s.dot(-34., 16., 2.5, CREAM);
                s.shine(-14., -1., 7. * part(0.61, 0.2), GOLD);
            }
            Look::Aria => {
                // A jellyfish pulses, with trailing streamers and bubbles.
                let (x, y) = (-36. + 10. * a.sin(), 11. + 6. * (a * 2.).cos());
                for i in -1..=1 {
                    let dx = 6. * i as f32;
                    s.stroke(
                        (x + dx, y),
                        (x + dx + 4. * (a * 2. + dx).sin(), y + 15.),
                        2.,
                        BLUE,
                    );
                }
                s.dot(x, y, 9. + a.cos(), PINK);
                s.shine(x - 3., y - 2., 4., CREAM);
                s.ring(-13., 29. - 33. * u, 3., BLUE);
            }
            Look::Minto => {
                let gap = 19. * (1. - part(0.05, 0.38)).powi(2);
                for d in [-1., 1.] {
                    let x = -38. + (7. + gap) * d;
                    s.stroke((x, 9.), (x, 21.), 13., if d > 0. { MINT } else { BLUE });
                }
                s.dot(-38. - gap, 15., 4., BLUE);
                if u > 0.43 {
                    s.shine(-38., -3., 5.5, GOLD);
                }
            }
        }
    }
}
