//! Render the real candidate strip and desktop mascot side by side. No
//! registry, live windows, IME activation, or input data.
#![allow(dead_code)]
#[path = "../src/gdi.rs"]
mod gdi;
#[path = "../../desktop-mascot/src/pet.rs"]
mod pet;
#[path = "../src/mascot_protocol.rs"]
mod protocol;
#[path = "../src/skin.rs"]
mod skin;

use gdi::Gdi;
use image::{imageops::overlay, Rgba, RgbaImage};
use skin::{Canvas, Mood, Theme};

const PAPER_BG: Rgba<u8> = Rgba([236, 232, 223, 255]);
const INK_BG: Rgba<u8> = Rgba([24, 24, 22, 255]);

fn place(sheet: &mut RgbaImage, canvas: Canvas, x: i64, bottom: i64) {
    let pixels =
        RgbaImage::from_raw(canvas.width as u32, canvas.height as u32, canvas.to_rgba()).unwrap();
    overlay(sheet, &pixels, x, bottom - canvas.height as i64);
}

fn animate(path: &str) -> image::ImageResult<()> {
    use image::{
        codecs::gif::{GifEncoder, Repeat},
        Delay, Frame,
    };
    use std::time::{Duration, Instant};

    skin::sprite(Mood::Success);
    skin::sprite(Mood::SuccessWave);
    let mut left = pet::preview_pet("paper", 1.5);
    let mut right = pet::preview_pet("ink", 1.5);
    let mut backdrop = RgbaImage::from_pixel(640, 200, PAPER_BG);
    overlay(
        &mut backdrop,
        &RgbaImage::from_pixel(320, 200, INK_BG),
        320,
        0,
    );
    // Capture the actual pat sequence in real time. Encode afterwards so
    // quantisation cannot change the gaps between pats.
    let mut frames = Vec::new();
    let start = Instant::now();
    for i in 0..76 {
        std::thread::sleep(Duration::from_millis(i * 50).saturating_sub(start.elapsed()));
        match i {
            4 => {
                left.greet();
                right.play(pet::Antic::Bubbles);
            }
            24 | 48 => left.greet(),
            60 => right.play(pet::Antic::Land),
            _ => {}
        }
        let mut frame = backdrop.clone();
        place(&mut frame, left.paint(&mut Gdi), 16, 176);
        place(&mut frame, right.paint(&mut Gdi), 336, 176);
        frames.push(Frame::from_parts(
            frame,
            0,
            0,
            Delay::from_numer_denom_ms(50, 1),
        ));
    }
    let mut gif =
        GifEncoder::new_with_speed(std::io::BufWriter::new(std::fs::File::create(path)?), 10);
    gif.set_repeat(Repeat::Infinite)?;
    gif.encode_frames(frames)
}

fn main() -> image::ImageResult<()> {
    let path = std::env::args().nth(1).expect("output PNG or GIF path");
    for mood in [Mood::Peek, Mood::Blink] {
        skin::sprite(mood);
    }
    if path.ends_with(".gif") {
        return animate(&path);
    }
    let mut sheet = RgbaImage::new(1240, 760);
    for (row, theme, action, background) in [
        (0, Theme::Paper, "heart", PAPER_BG),
        (1, Theme::Ink, "bubbles", INK_BG),
    ] {
        let mut band = RgbaImage::from_pixel(1240, 380, background);
        let mut strip = skin::preview_skin("candidate", 2.0);
        strip.theme = theme;
        strip.layout(&mut Gdi, 1200);
        place(&mut band, strip.paint(&mut Gdi), 38, 350);
        let mut mascot = pet::preview_pet(action, 2.0);
        mascot.theme = theme;
        place(&mut band, mascot.paint(&mut Gdi), 806, 346);
        overlay(&mut sheet, &band, 0, row * 380);
    }
    sheet.save(path)
}
