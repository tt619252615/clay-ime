//! Tiny two-colour illustrations in the space below the mascot. Draw on
//! the cached card layer, never load a font, SVG or texture on the TSF thread.
use super::{Canvas, Look, Palette, Theme};
use std::f32::consts::TAU;

type Color = [u8; 3];
type Point = (f32, f32);

// A second pigment picked from each character's accessories.
fn trim(look: Look) -> Color {
    use Look::*;
    let rgb: u32 = match look {
        Classic => 0xf3a047,
        Cat => 0xef8b83,
        Star => 0xf4b542,
        Peach => 0xf4af54,
        Dj => 0xf3965e,
        Cake => 0x6db985,
        Panda => 0x91c655,
        Gpt => 0xf49e91,
        Grok => 0xf6b449,
        Gemini => 0x60b8f0,
        DeepSeek => 0x47c4ca,
        Qwen => 0xe89d52,
        Claude => 0x729c83,
        Mint => 0x8dcb78,
        Nova => 0x89a4c6,
        Lyra => 0xf1a1c9,
        Tide => 0x43c8cb,
        Kite => 0xe89589,
        Maple => 0xe9ac43,
        Minto => 0x61bce0,
        Matsuri => 0xeeb247,
        Helios => 0xf7b11a,
        Flurry => 0xe3a5c8,
        Rosin => 0xdf9e50,
        Lumen => 0xe6bf45,
        Noir => 0xe197df,
        Celadon => 0xe78799,
        Amber => 0x34b6ad,
        Aria => 0xf395cc,
    };
    [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
}

impl Canvas {
    // A wash of the secondary colour runs into the primary at the right
    // edge. Keep plain paper beneath the hints and candidate numbers.
    pub fn paper(&mut self, rect: [f32; 4], radius: f32, theme: Theme, look: Look, scale: f32) {
        let c = theme.palette(look);
        let Theme::Character { dark } = theme else {
            self.round(rect, radius, c.paper, 1.);
            return;
        };
        let [l, t, r, b] = rect;
        let span = (r - l).min(182. * scale);
        let height = (b - t).min(34. * scale);
        let trim = trim(look);
        let strength = if dark { 0.23 } else { 0.26 };
        self.round_fill(
            rect,
            radius,
            |x, y| {
                let u = 1. - (r - x) / span;
                let v = 1. - (y - t) / height;
                if u <= 0. || v <= 0. {
                    return c.paper;
                }
                let w = strength * u * v;
                let q = (1. - u) * 0.55;
                [0, 1, 2].map(|i| {
                    let other = trim[i] as f32 * (1. - q) + c.accent[i] as f32 * q;
                    (c.paper[i] as f32 * (1. - w) + other * w + 0.5) as u8
                })
            },
            1.,
        );
    }

    // Round-ended stroke shared with the desktop props.
    pub fn stroke(&mut self, (x, y): Point, (ex, ey): Point, width: f32, color: Color, alpha: f32) {
        let (dx, dy) = (ex - x, ey - y);
        let len2 = (dx * dx + dy * dy).max(0.001);
        let r = 0.5 * (width + 1.);
        for j in (y.min(ey) - r).floor() as i32..(y.max(ey) + r).ceil() as i32 {
            for i in (x.min(ex) - r).floor() as i32..(x.max(ex) + r).ceil() as i32 {
                let (px, py) = (i as f32 + 0.5 - x, j as f32 + 0.5 - y);
                let t = ((px * dx + py * dy) / len2).clamp(0., 1.);
                let d = (px - t * dx).hypot(py - t * dy);
                if d < r {
                    self.over(i, j, color, alpha * (r - d).min(1.));
                }
            }
        }
    }
}

struct Pen<'a> {
    canvas: &'a mut Canvas,
    x: f32,
    y: f32,
    scale: f32,
}
impl Pen<'_> {
    fn at(&self, (x, y): Point) -> Point {
        (self.x + x * self.scale, self.y + y * self.scale)
    }
    fn line(&mut self, a: Point, b: Point, w: f32, color: Color) {
        self.canvas
            .stroke(self.at(a), self.at(b), w * self.scale, color, 1.);
    }
    fn path(&mut self, points: &[Point], w: f32, color: Color) {
        for p in points.windows(2) {
            self.line(p[0], p[1], w, color);
        }
    }
    fn dot(&mut self, x: f32, y: f32, r: f32, color: Color) {
        let (x, y) = self.at((x, y));
        let r = r * self.scale;
        self.canvas
            .round([x - r, y - r, x + r, y + r], r, color, 1.);
    }
    fn star(&mut self, x: f32, y: f32, r: f32, color: Color) {
        let (x, y) = self.at((x, y));
        self.canvas.star(x, y, r * self.scale, color, 1.);
    }
    fn petals(&mut self, n: usize, reach: f32, width: f32, color: Color) {
        for i in 0..n {
            let (x, y) = (TAU * i as f32 / n as f32).sin_cos();
            self.line((x * 2., -y * 2.), (x * reach, -y * reach), width, color);
        }
    }
}

// Local coordinates in DIPs about the centre of the motif. Keep the artwork
// inside ±32 horizontally and ±9 vertically, including the outer flourishes.
pub(super) fn emblem(canvas: &mut Canvas, look: Look, c: &Palette, x: f32, y: f32, scale: f32) {
    use Look::*;
    let (ink, foil, paper) = (c.accent, trim(look), c.paper);
    let mut p = Pen {
        canvas,
        x,
        y,
        scale,
    };
    for d in [-1., 1.] {
        p.star(d * 15., -1., 3.5, foil);
        p.dot(d * 21., 1., 1., ink);
        p.line((25. * d, 1.), (31. * d, 1.), 1., c.edge);
    }
    match look {
        Classic => {
            // Letter with a heart seal.
            p.line((-3., 0.), (3., 0.), 10., ink);
            p.path(&[(-6., -2.), (0., 2.), (6., -2.)], 1.2, paper);
            p.path(&[(-1.5, 0.), (0., 1.6), (1.5, 0.)], 2.8, foil);
        }
        Cat => {
            for (x, y) in [(-6., -1.), (-2.4, -4.5), (2.4, -4.5), (6., -1.)] {
                p.dot(x, y, 1.8, ink);
            }
            p.path(&[(-2.8, 4.), (0., 1.5), (2.8, 4.)], 5., foil);
        }
        Star => {
            p.dot(-1., 0., 7., ink);
            p.dot(2., -2., 5.9, paper);
            p.star(5., -2., 4.5, foil);
        }
        Peach | Helios => {
            if look == Peach {
                p.petals(5, 4.8, 5.1, ink);
                p.dot(0., 0., 2.5, foil);
            } else {
                p.petals(10, 6., 3.1, foil);
                p.dot(0., 0., 3.7, ink);
            }
            p.dot(-0.8, -0.8, 0.9, paper);
        }
        Dj => {
            p.path(&[(-3., 4.), (-3., -4.), (5., -6.), (5., 2.)], 1.8, ink);
            p.line((-3., -2.), (5., -4.), 1.6, ink);
            p.dot(-5., 4., 2.6, foil);
            p.dot(3., 2., 2.6, ink);
        }
        Cake => {
            p.path(&[(-3., -1.), (0., 4.), (3., -1.), (-3., -1.)], 6., ink);
            for d in [-1., 1.] {
                p.line((0., -3.), (4. * d, -6.), 2.6, foil);
                p.dot(2. * d, 0., 0.85, paper);
            }
            p.dot(0., 3., 0.85, paper);
        }
        Panda | Gpt => {
            for d in [-1., 1.] {
                if look == Gpt {
                    p.line((2. * d, -1.), (4. * d, -6.), 3.6, ink);
                } else {
                    p.dot(d * 5., -3., 3., ink);
                }
            }
            p.line((-1., 2.), (1., 2.), 10., ink);
            for d in [-1., 1.] {
                p.dot(d * 2.5, 1., 1., paper);
            }
            p.dot(0., 3.5, 1.3, foil);
        }
        Grok => {
            p.line((-5., 5.), (-2., 2.), 3.4, foil);
            p.line((-2., 2.), (4., -4.), 6., ink);
            p.path(&[(-6., 0.), (-1., 0.), (0., 6.)], 2., ink);
            p.dot(2., -2., 1.5, paper);
        }
        Gemini | Lyra => {
            if look == Gemini {
                p.star(-3., 1., 7., ink);
                p.star(4., -3., 5., foil);
            } else {
                p.star(0., 0., 8., ink);
                p.star(0., 0., 4., foil);
                p.dot(6., -5., 1.4, foil);
            }
        }
        DeepSeek => {
            for (y, color) in [(-1., ink), (3.5, foil)] {
                p.path(
                    &[(-7., y), (-4., y - 2.), (0., y), (4., y + 2.), (7., y)],
                    2.2,
                    color,
                );
            }
            p.dot(4., -5., 1.8, foil);
        }
        Qwen => {
            for d in [-1., 1.] {
                p.path(
                    &[
                        (d * 6., -6.),
                        (d * 6., 0.),
                        (0., 6.),
                        (d * 2., -2.),
                        (d * 6., -6.),
                    ],
                    2.2,
                    ink,
                );
                p.dot(d * 3., 1., 1., foil);
            }
            p.dot(0., 5., 1.5, foil);
        }
        Claude => {
            p.line((-1., 1.), (5., -5.), 3.4, ink);
            p.line((-6., 6.), (-3., 3.), 3.6, foil);
            p.line((-4., 0.), (0., 4.), 1.7, ink);
            p.dot(5., 4., 1.8, foil);
        }
        Mint | Lumen => {
            p.line((-1., 6.), (1., -1.), 1.6, ink);
            p.line((1., 0.), (5., -4.), 4.8, ink);
            p.line(
                (-1., 2.),
                (-5., -1.),
                4.,
                if look == Mint { foil } else { ink },
            );
            if look == Lumen {
                p.star(-3., -5., 4., foil);
                p.dot(5., 4., 1.4, foil);
            }
        }
        Nova => {
            p.dot(0., 0., 6.1, ink);
            p.line((-8., 3.), (8., -3.), 3.5, paper);
            p.line((-8., 3.), (8., -3.), 1.7, foil);
        }
        Tide => {
            for d in [-1., 1.] {
                p.path(&[(0., 4.), (d * 2., 0.), (d * 6., -3.)], 3.4, ink);
                p.line((d * 3., -2.), (d * 6., -3.), 4., ink);
                p.dot(d * 4., 5., 1.3, foil);
            }
            p.dot(0., -5., 1.5, foil);
        }
        Kite => {
            p.path(
                &[(-7., 0.), (7., -6.), (2., 6.), (-1., 2.), (-7., 0.)],
                1.7,
                ink,
            );
            p.line((-1., 2.), (5., -4.), 1.6, foil);
        }
        Maple => {
            for d in [-1., 1.] {
                p.line((0., 3.), (d * 5., -3.), 3., ink);
                p.line((0., 3.), (d * 6., 2.), 2.4, foil);
            }
            p.line((0., 3.), (0., -6.), 3.3, ink);
            p.line((0., 4.), (-1., 7.), 1.3, ink);
        }
        Minto => {
            p.line((0., -6.), (0., 0.), 1.5, ink);
            p.dot(0., -6., 1.8, foil);
            p.line((-2.5, 1.), (2.5, 1.), 10., ink);
            for d in [-1., 1.] {
                p.dot(2.8 * d, 1., 1.4, paper);
            }
        }
        Matsuri => {
            p.petals(8, 6.7, 1.8, ink);
            p.dot(0., 0., 3.5, paper);
            p.star(0., 0., 4., foil);
        }
        Flurry => {
            p.petals(6, 7., 1.6, ink);
            for i in 0..6 {
                let (x, y) = (i as f32 * TAU / 6.).sin_cos();
                p.dot(x * 5., y * 5., 1.45, ink);
            }
            p.dot(0., 0., 2.1, foil);
        }
        Rosin => {
            p.path(&[(1., 3.), (1., -6.), (6., -2.)], 2.2, ink);
            p.line((-3., 4.), (-1., 3.), 6.5, ink);
            p.star(-2., 3., 3., foil);
        }
        Noir => {
            p.line((-2., -2.), (2., -2.), 8., ink);
            p.line((-5., 1.), (5., 1.), 2., foil);
            p.line((-7., 4.), (7., 4.), 2.6, ink);
            p.star(3., 0., 3., paper);
        }
        Celadon => {
            for d in [-1., 1.] {
                p.line((0., 5.), (d * 7., 3.), 2.7, ink);
                p.line((0., 2.), (d * 5., -2.), 3.8, foil);
            }
            p.line((0., 1.), (0., -5.), 4., foil);
            p.dot(0., 2., 1.2, paper);
        }
        Amber => {
            p.path(
                &[
                    (-7., -2.),
                    (-4., -5.),
                    (4., -5.),
                    (7., -2.),
                    (0., 6.),
                    (-7., -2.),
                ],
                1.8,
                ink,
            );
            p.path(&[(-3., -2.), (3., -2.), (0., 2.), (-3., -2.)], 2., foil);
        }
        Aria => {
            for d in [-1., 0., 1.] {
                let x = d * 4.;
                p.path(&[(x, 0.), (x + 1., 3.), (x, 6. - d.abs())], 1.8, ink);
            }
            p.dot(0., -1., 6.2, foil);
            p.line((-5., 1.), (5., 1.), 3., ink);
            p.dot(-2., -4., 1., paper);
        }
    }
}
