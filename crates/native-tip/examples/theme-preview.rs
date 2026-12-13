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
use pet::{
    gestures::{self, Gesture},
    Antic,
};
use skin::{Canvas, Mood, Theme};
use skin::{Look, TextRaster, LOOKS};

const PAPER_BG: Rgba<u8> = Rgba([236, 232, 223, 255]);
const INK_BG: Rgba<u8> = Rgba([24, 24, 22, 255]);

fn place(sheet: &mut RgbaImage, canvas: Canvas, x: i64, bottom: i64) {
    let pixels =
        RgbaImage::from_raw(canvas.width as u32, canvas.height as u32, canvas.to_rgba()).unwrap();
    overlay(sheet, &pixels, x, bottom - canvas.height as i64);
}

#[derive(Clone, Copy, PartialEq)]
enum Show {
    Story,
    Reactions,
    Confirm,
}

fn animate(path: &str, cast: &[Look], show: Show) -> image::ImageResult<()> {
    use image::{Delay, Frame};
    use protocol::{Activity, Nudge};
    use std::time::{Duration, Instant};

    let story = !cast.is_empty();
    if !story {
        skin::sprite(Mood::Success);
        skin::sprite(Mood::SuccessWave);
        assert!(gestures::load(Look::Classic));
    }
    let height: u32 = if story { 236 } else { 200 };
    let count = cast.len().max(2);
    let columns = count.min(3);
    let mut backdrop = RgbaImage::from_pixel(
        320 * columns as u32,
        height * count.div_ceil(columns) as u32,
        PAPER_BG,
    );
    let mut actors = Vec::with_capacity(count);
    for i in 0..count {
        let x = 320 * (i % columns) as i64;
        let y = i64::from(height) * (i / columns) as i64;
        let dark = i % 2 == 1;
        let mut pet = pet::preview_pet(if dark { "ink" } else { "paper" }, 1.5);
        if let Some(&look) = cast.get(i) {
            if look == Look::Classic {
                skin::sprite(Mood::Peek);
                skin::sprite(Mood::Blink);
                skin::sprite(Mood::Success);
                skin::sprite(Mood::SuccessWave);
            } else {
                assert!(look.load_sheet());
            }
            if show == Show::Confirm {
                assert!(look.load_keyboard());
            }
            if matches!(show, Show::Reactions | Show::Confirm) {
                assert!(gestures::load(look));
            }
            pet.set_look(look);
            if show == Show::Confirm || look as u32 >= Look::Matsuri as u32 {
                pet.theme = Theme::Character { dark };
            }
        }
        if dark {
            overlay(
                &mut backdrop,
                &RgbaImage::from_pixel(320, height, INK_BG),
                x,
                y,
            );
        }
        actors.push((pet, x + 16, y + i64::from(height) - 24));
    }
    // Capture the actual pat sequence in real time. Encode afterwards so
    // quantisation cannot change the gaps between pats.
    let mut frames = Vec::new();
    let start = Instant::now();
    let (delay, frame_count) = match (show, story) {
        (Show::Confirm, _) => (50, 112),
        (_, true) => (90, 90),
        (_, false) => (50, 76),
    };
    for i in 0..frame_count {
        std::thread::sleep(Duration::from_millis(i * delay).saturating_sub(start.elapsed()));
        if story {
            for (pet, _, _) in &mut actors {
                match (show, i) {
                    // Select into the draft, commit, then type through a
                    // direct commit and pause before confirming from rest.
                    (Show::Confirm, 4 | 8 | 11 | 49 | 52 | 59 | 62) => {
                        pet.set_activity(Activity::Typing);
                        pet.nudge(Nudge::Key);
                    }
                    (Show::Confirm, 15 | 66) => pet.nudge(Nudge::Pick),
                    (Show::Confirm, 21 | 56 | 86) => {
                        pet.set_activity(Activity::Idle);
                        pet.nudge(Nudge::Commit);
                    }
                    (Show::Reactions, 4) => pet.play(Antic::Land),
                    (Show::Reactions, 21) => pet.play(Antic::Gesture(Gesture::Bashful)),
                    (Show::Reactions, 55) => pet.play(Antic::Gesture(Gesture::Cheer)),
                    (Show::Story, 5) => pet.play(Antic::Story),
                    (Show::Story, 68) => pet.play(Antic::Nuzzle),
                    _ => {}
                }
                pet.tick();
            }
        } else {
            match i {
                4 => {
                    actors[0].0.greet();
                    actors[1].0.play(pet::Antic::Bubbles);
                }
                24 | 48 => actors[0].0.greet(),
                60 => actors[1].0.play(pet::Antic::Land),
                _ => {}
            }
        }
        let mut frame = backdrop.clone();
        for (pet, x, y) in &mut actors {
            place(&mut frame, pet.paint(&mut Gdi), *x, *y);
        }
        frames.push(Frame::from_parts(
            frame,
            0,
            0,
            Delay::from_numer_denom_ms(delay as u32, 1),
        ));
    }
    write_gif(path, frames)
}

fn write_gif(path: &str, frames: Vec<image::Frame>) -> image::ImageResult<()> {
    use image::codecs::gif::{GifEncoder, Repeat};
    let mut gif =
        GifEncoder::new_with_speed(std::io::BufWriter::new(std::fs::File::create(path)?), 10);
    gif.set_repeat(Repeat::Infinite)?;
    gif.encode_frames(frames)
}

// One row per character. Render three stages at the same scale as the
// desktop menu's large setting at 150% DPI, with real labels and badges.
fn gallery(path: &str, looks: &[(Look, &str, &str)]) -> image::ImageResult<()> {
    let mut sheet = RgbaImage::from_pixel(1650, 300 * looks.len() as u32, PAPER_BG);
    for (row, &(look, _, label)) in looks.iter().enumerate() {
        assert!(look.load_sheet());
        let dark = row % 2 == 1;
        let mut band = RgbaImage::from_pixel(1650, 300, if dark { INK_BG } else { PAPER_BG });
        let theme = if dark { Theme::Ink } else { Theme::Paper };
        let mut pet = pet::Pet::new(true, 7);
        pet.set_look(look);
        pet.scale = 2.25;
        pet.theme = theme;
        let mut caption = Canvas::new(316, 150);
        let (name, title) = label.split_once(" · ").unwrap_or((label, ""));
        Gdi.draw(
            &mut caption,
            name,
            [35, 16, 315, 78],
            41,
            theme.palette(look).ink,
            true,
            false,
        );
        Gdi.draw(
            &mut caption,
            title,
            [36, 78, 315, 140],
            28,
            theme.palette(look).accent,
            false,
            false,
        );
        place(&mut band, caption, 10, 225);
        let tricks = pet.tricks();
        for (slot, &(antic, _)) in tricks[tricks.len() - 3..].iter().enumerate() {
            pet.play(antic);
            place(&mut band, pet.paint(&mut Gdi), 305 + 445 * slot as i64, 291);
        }
        overlay(&mut sheet, &band, 0, row as i64 * 300);
    }
    sheet.save(path)
}

// Pairs use the actual idle sprites, including their alpha on both backgrounds.
fn pairs(path: &str) -> image::ImageResult<()> {
    const HEIGHT: u32 = 484;
    let mut sheet = RgbaImage::from_pixel(1200, 2 * HEIGHT, PAPER_BG);
    for (i, (anime, doll)) in LOOKS[13..19].iter().zip(&LOOKS[7..13]).enumerate() {
        let dark = i % 2 == 0;
        let mut card = RgbaImage::from_pixel(400, HEIGHT, if dark { INK_BG } else { PAPER_BG });
        let theme = if dark { Theme::Ink } else { Theme::Paper };
        let mut caption = Canvas::new(400, 70);
        Gdi.draw(
            &mut caption,
            &format!("{}  ·  {}", anime.2, doll.2.split_once(" · ").unwrap().1),
            [0, 8, 400, 70],
            22,
            theme.palette(anime.0).ink,
            true,
            true,
        );
        place(&mut card, caption, 0, 76);
        for (look, x) in [(anime.0, 8), (doll.0, 204)] {
            assert!(look.load_sheet());
            let tile = look.ready(Mood::Peek).unwrap();
            let img =
                image::imageops::resize(tile, 188, 188, image::imageops::FilterType::Lanczos3);
            overlay(&mut card, &img, x, 84);
        }
        let mut strip = skin::preview_skin("candidate", 1.);
        strip.set_look(doll.0);
        strip.theme = theme;
        let (w, _) = strip.layout(&mut Gdi, 396);
        place(
            &mut card,
            strip.paint(&mut Gdi),
            ((400 - w) / 2).into(),
            i64::from(HEIGHT) - 12,
        );
        overlay(
            &mut sheet,
            &card,
            400 * (i % 3) as i64,
            i64::from(HEIGHT) * (i / 3) as i64,
        );
    }
    sheet.save(path)
}

// Each cell uses the same packed sprites and menu labels as the app.
enum Gallery {
    Expressions,
    Portraits,
    Desk,
}
fn expressions(path: &str, cast: &[(Look, &str, &str)], group: Gallery) -> image::ImageResult<()> {
    let (columns, header) = match group {
        Gallery::Expressions => (4, 0),
        Gallery::Portraits => (3, 240),
        Gallery::Desk => (if cast.len() == 9 { 3 } else { 4 }, 0),
    };
    let height = header + 220;
    let mut sheet = RgbaImage::from_pixel(
        420 * columns as u32,
        height * cast.len().div_ceil(columns) as u32,
        PAPER_BG,
    );
    for (i, &(look, _, label)) in cast.iter().enumerate() {
        let (col, row) = (i % columns, i / columns);
        let dark = (col + row) % 2 == 1;
        let theme = if dark { Theme::Ink } else { Theme::Paper };
        let mut card = RgbaImage::from_pixel(420, height, if dark { INK_BG } else { PAPER_BG });
        if matches!(group, Gallery::Portraits) {
            assert!(look.load_sheet());
            let frame = look.ready(Mood::Peek).unwrap();
            let portrait =
                image::imageops::resize(frame, 232, 232, image::imageops::FilterType::Lanczos3);
            overlay(&mut card, &portrait, 94, 8);
        }
        let desk = matches!(group, Gallery::Desk);
        let theme = if matches!(group, Gallery::Expressions) {
            theme
        } else {
            Theme::Character { dark }
        };
        let mut caption = Canvas::new(420, 220);
        Gdi.draw(
            &mut caption,
            label,
            [4, 6, 416, 40],
            21,
            theme.palette(look).ink,
            true,
            true,
        );
        let mut pet = pet::Pet::new(true, 1);
        pet.set_look(look);
        assert!(gestures::load(look));
        let mut slot = 0;
        for (action, name) in pet.tricks() {
            let frame = match action {
                Antic::Type if desk => {
                    assert!(look.load_keyboard());
                    look.ready(Mood::Typing).unwrap()
                }
                Antic::Gesture(g) if desk == matches!(g, Gesture::Break | Gesture::Encourage) => {
                    gestures::ready(look, g).unwrap()
                }
                _ => continue,
            };
            let x = 140 * slot;
            let tile =
                image::imageops::resize(frame, 128, 128, image::imageops::FilterType::Lanczos3);
            overlay(&mut card, &tile, i64::from(x) + 6, i64::from(header) + 44);
            Gdi.draw(
                &mut caption,
                name,
                [x, 174, x + 140, 210],
                17,
                theme.palette(look).accent,
                false,
                true,
            );
            slot += 1;
        }
        assert_eq!(slot, 3);
        place(&mut card, caption, 0, i64::from(height));
        overlay(
            &mut sheet,
            &card,
            col as i64 * 420,
            row as i64 * i64::from(height),
        );
    }
    sheet.save(path)
}

// Draw exactly the same palette on a composition and the desktop plate.
fn linked(path: &str) -> image::ImageResult<()> {
    const W: u32 = 652;
    const H: u32 = 222;
    let mut sheet = RgbaImage::new(2 * W, 5 * H);
    for (i, look) in [
        Look::Matsuri,
        Look::Flurry,
        Look::Noir,
        Look::Helios,
        Look::Lumen,
        Look::Rosin,
        Look::Amber,
        Look::Celadon,
        Look::Gpt,
        Look::Aria,
    ]
    .into_iter()
    .enumerate()
    {
        let dark = (i % 2 + i / 2) % 2 == 1;
        let theme = Theme::Character { dark };
        assert!(look.load_sheet());
        let mut sample = RgbaImage::from_pixel(W, H, if dark { INK_BG } else { PAPER_BG });
        let mut strip = skin::preview_skin("candidate", 1.);
        strip.theme = theme;
        strip.set_look(look);
        let (width, _) = strip.layout(&mut Gdi, 396);
        let mut mascot = pet::Pet::new(false, 1);
        mascot.set_look(look);
        mascot.theme = theme;
        mascot.scale = 1.2;
        let plate = mascot.paint(&mut Gdi);
        let gap = (W as i32 - width - plate.width) / 3;
        place(
            &mut sample,
            strip.paint(&mut Gdi),
            gap.into(),
            i64::from(H) - 16,
        );
        place(
            &mut sample,
            plate,
            (gap * 2 + width).into(),
            i64::from(H) - 16,
        );
        overlay(
            &mut sheet,
            &sample,
            (i % 2) as i64 * i64::from(W),
            (i / 2) as i64 * i64::from(H),
        );
    }
    sheet.save(path)
}

// Paired samples of the auto theme, using the menu's own labels.
fn themes(path: &str, portraits: bool) -> image::ImageResult<()> {
    const W: u32 = 400;
    const H: u32 = 198;
    let cast: Vec<_> = LOOKS
        .into_iter()
        .filter(|(look, _, _)| look.portrait() == portraits)
        .collect();
    let mut sheet = RgbaImage::new(2 * W, H * cast.len() as u32);
    for (row, (look, _, name)) in cast.into_iter().enumerate() {
        if look == Look::Classic {
            skin::sprite(Mood::Peek);
        } else {
            assert!(look.load_sheet());
        }
        for dark in [false, true] {
            let mut cell = RgbaImage::from_pixel(W, H, if dark { INK_BG } else { PAPER_BG });
            let mut strip = skin::preview_skin("candidate", 1.);
            strip.set_look(look);
            strip.theme = Theme::Character { dark };
            let (w, _) = strip.layout(&mut Gdi, W as i32);
            let offset = (i64::from(W) - i64::from(w)) / 2;
            let mut label = Canvas::new(260, 36);
            Gdi.draw(
                &mut label,
                name,
                [0, 0, 260, 36],
                16,
                strip.theme.palette(look).accent,
                true,
                false,
            );
            place(&mut cell, label, offset + 12, 53);
            place(&mut cell, strip.paint(&mut Gdi), offset, i64::from(H) - 6);
            overlay(
                &mut sheet,
                &cell,
                i64::from(dark) * i64::from(W),
                row as i64 * i64::from(H),
            );
        }
    }
    sheet.save(path)
}

// One pair of representative desktop frames per character, including the
// same prop placement and plate occlusion as the live mascot.
fn finishes(path: &str, portraits: bool) -> image::ImageResult<()> {
    const H: u32 = 222;
    let cast: Vec<_> = LOOKS
        .into_iter()
        .filter(|(look, _, _)| look.portrait() == portraits)
        .collect();
    let mut sheet = RgbaImage::new(848, H * cast.len() as u32);
    skin::sprite(Mood::Peek);
    skin::sprite(Mood::Success);
    skin::sprite(Mood::SuccessWave);
    for (i, (look, _, name)) in cast.into_iter().enumerate() {
        assert!(look == Look::Classic || look.load_sheet());
        assert!(gestures::load(look));
        let dark = i % 2 == 1;
        let mut row = RgbaImage::from_pixel(848, H, if dark { INK_BG } else { PAPER_BG });
        let mut pet = pet::Pet::new(true, 7);
        pet.scale = 1.5;
        pet.set_look(look);
        pet.theme = Theme::Character { dark };
        let mut label = Canvas::new(200, 80);
        let (brand, role) = name.split_once(" · ").unwrap_or((name, ""));
        let colors = pet.theme.palette(look);
        Gdi.draw(
            &mut label,
            brand,
            [0, 0, 200, 40],
            24,
            colors.ink,
            true,
            false,
        );
        Gdi.draw(
            &mut label,
            role,
            [0, 42, 200, 78],
            18,
            colors.accent,
            false,
            false,
        );
        place(&mut row, label, 30, 154);
        for (second, x) in [(false, 225), (true, 539)] {
            let t = match (look, second) {
                (Look::Matsuri, false) => 0.54,
                (Look::Helios, false) => 0.285,
                (Look::Noir | Look::Amber | Look::Classic, false) => 0.51,
                (Look::Lyra, true) => 0.28,
                _ => 0.37,
            };
            place(
                &mut row,
                pet.preview_finish(&mut Gdi, second, t),
                x,
                H as i64 - 12,
            );
        }
        overlay(&mut sheet, &row, 0, i as i64 * H as i64);
    }
    sheet.save(path)
}

// A scripted draft, never a real user's keys or input. Exercise both
// renderers together, including the pause after a pick and a correction.
fn typing(path: &str) -> image::ImageResult<()> {
    use image::{Delay, Frame};
    use protocol::{Activity, Nudge};
    use skin::Reaction;
    use std::time::{Duration, Instant};
    let mut backdrop = RgbaImage::from_pixel(816, 560, PAPER_BG);
    overlay(
        &mut backdrop,
        &RgbaImage::from_pixel(816, 280, INK_BG),
        0,
        280,
    );
    let mut actors = [Look::Gpt, Look::Aria].map(|look| {
        assert!(look.load_sheet() && look.load_keyboard() && gestures::load(look));
        let theme = Theme::Character {
            dark: look == Look::Aria,
        };
        let mut strip = skin::preview_skin("candidate", 1.25);
        strip.set_look(look);
        strip.theme = theme;
        strip.prefs.animations = true;
        let mut pet = pet::preview_pet("typing", 1.5);
        pet.set_look(look);
        pet.theme = theme;
        (strip, pet)
    });
    let mut frames = Vec::new();
    let start = Instant::now();
    for i in 0..64 {
        std::thread::sleep(Duration::from_millis(i * 70).saturating_sub(start.elapsed()));
        let mut frame = backdrop.clone();
        let update = match i {
            0 => Some("n"),
            5 => Some("ni"),
            8 => Some("ni h"),
            11 => Some("ni he"),
            15 => Some("ni h"),
            18 => Some("ni ha"),
            21 => Some("ni hao"),
            26 => Some("你好"),
            30 => Some("你好m"),
            33 => Some("你好ma"),
            39 => Some("你好吗"),
            _ => None,
        };
        for (row, (strip, pet)) in actors.iter_mut().enumerate() {
            if let Some(text) = update {
                let action =
                    skin::reaction_for(if i == 0 { "" } else { &strip.text }, text).unwrap();
                strip.react(action);
                pet.nudge(match action {
                    Reaction::Erase => Nudge::Erase,
                    Reaction::Pick => Nudge::Pick,
                    _ => Nudge::Key,
                });
                strip.text = text.into();
                strip.raw_preview = text.replace(' ', "");
                strip.candidates = match text {
                    "n" => vec!["你", "那", "能", "呢", "年"],
                    "ni" => vec!["你", "尼", "呢", "泥", "拟"],
                    "ni he" => vec!["你和", "拟合", "你喝", "你", "呢"],
                    "你好" | "你好吗" => vec![],
                    "你好m" | "你好ma" => vec!["吗", "嘛", "妈", "马", "码"],
                    _ => vec!["你好", "拟好", "你", "妮", "尼"],
                }
                .into_iter()
                .map(String::from)
                .collect();
                strip.has_next_page = !strip.candidates.is_empty();
                strip.layout(&mut Gdi, 485);
            }
            if i == 44 {
                pet.set_activity(Activity::Idle);
                pet.nudge(Nudge::Commit);
            }
            pet.tick();
            let floor = row as i64 * 280 + 258;
            if i < 44 {
                // Like a real below-caret window, anchor the top of the
                // card as the candidate row appears and disappears.
                let canvas = strip.paint(&mut Gdi);
                let bottom = row as i64 * 280 + 128 + i64::from(canvas.height - strip.card_top());
                place(&mut frame, canvas, 21, bottom);
            }
            place(&mut frame, pet.paint(&mut Gdi), 506, floor);
        }
        frames.push(Frame::from_parts(
            frame,
            0,
            0,
            Delay::from_numer_denom_ms(70, 1),
        ));
    }
    write_gif(path, frames)
}

fn main() -> image::ImageResult<()> {
    let path = std::env::args().nth(1).expect("output PNG or GIF path");
    if let Some(group) = std::env::args().nth(2) {
        let group = match group.as_str() {
            "linked" => return linked(&path),
            "theme-dolls" | "theme-portraits" => return themes(&path, group == "theme-portraits"),
            "typing" => return typing(&path),
            "expressions" => return expressions(&path, &LOOKS[..20], Gallery::Expressions),
            "story-cast" => return expressions(&path, &LOOKS[20..], Gallery::Portraits),
            "desk" => return expressions(&path, &LOOKS[20..], Gallery::Desk),
            "desk-classics" => return expressions(&path, &LOOKS[..20], Gallery::Desk),
            "finish-dolls" | "finish-portraits" => return finishes(&path, group == "finish-portraits"),
            "confirm" => return animate(&path, &[Look::Classic, Look::Cat, Look::Grok, Look::Helios, Look::Celadon, Look::Aria], Show::Confirm),
            "voyage" => return animate(&path, &[Look::Celadon,Look::Amber,Look::Aria], Show::Story),
            "stories" => {
                let cast: Vec<_> = LOOKS[20..26].iter().map(|entry| entry.0).collect();
                return animate(&path, &cast, Show::Story);
            }
            "show" => return animate(&path, &[Look::Nova, Look::Tide, Look::Minto], Show::Story),
            "portraits" => {
                return animate(
                    &path,
                    &[
                        Look::Nova,
                        Look::Mint,
                        Look::Lyra,
                        Look::Tide,
                        Look::Kite,
                        Look::Maple,
                    ], Show::Story,
                )
            }
            "wardrobe" => {
                return animate(
                    &path,
                    &[
                        Look::Cat,
                        Look::Star,
                        Look::Peach,
                        Look::Dj,
                        Look::Cake,
                        Look::Panda,
                    ], Show::Story,
                )
            }
            "chibi" | "reactions" => {
                return animate(
                    &path,
                    &[
                        Look::Grok,
                        Look::Gpt,
                        Look::Gemini,
                        Look::DeepSeek,
                        Look::Qwen,
                        Look::Claude,
                    ], if group == "reactions" {Show::Reactions} else { Show::Story },
                )
            }
            "pairs" => return pairs(&path),
            "costumes" => &LOOKS[1..7],
            "ai" => &LOOKS[7..13],
            "cast" => &LOOKS[13..19],
            _ => panic!("specify costumes, ai, cast, pairs, chibi, portraits, wardrobe, show, expressions, reactions, story-cast, stories, voyage, linked, theme-dolls, theme-portraits, desk, desk-classics, typing, finish-dolls, finish-portraits or confirm"),
        };
        return gallery(&path, group);
    }
    for mood in [Mood::Peek, Mood::Blink] {
        skin::sprite(mood);
    }
    if path.ends_with(".gif") {
        return animate(&path, &[], Show::Story);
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
