//! Small animated props beside the mascot. Coordinates are in DIPs from
//! the upper-left of her resting sprite. The plate and badge stay clear.
use super::{Canvas, Look, Pet};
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
        let (dx, dy) = (ex - x, ey - y);
        let len2 = (dx * dx + dy * dy).max(0.001);
        let r = 0.5 * (width * self.scale + 1.);
        for j in (y.min(ey) - r).floor() as i32..(y.max(ey) + r).ceil() as i32 {
            for i in (x.min(ex) - r).floor() as i32..(x.max(ex) + r).ceil() as i32 {
                let (px, py) = (i as f32 + 0.5 - x, j as f32 + 0.5 - y);
                let t = ((px * dx + py * dy) / len2).clamp(0., 1.);
                let d = (px - t * dx).hypot(py - t * dy);
                if d < r {
                    self.canvas.over(i, j, color, self.alpha * (r - d).min(1.));
                }
            }
        }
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
                self.heart(s.canvas, x, y, self.p(7. * lift), s.alpha);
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
