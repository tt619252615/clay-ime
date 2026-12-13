//! Shared build script for the TIP and desktop mascot. Pack only the DPI
//! resolution the windows need, keeping the source sheets out of both binaries.
use image::imageops::FilterType;
use std::{env, path::PathBuf};

// 80 DIP at 150% mascot size on a 200% display.
const TILE: u32 = 240;
// Four-row portraits carry their own desktop-only reactions in the last row.
const STORY_PORTRAITS: [&str; 9] = [
    "matsuri", "helios", "flurry", "rosin", "lumen", "noir", "celadon", "amber", "aria",
];

fn tile(src: &image::DynamicImage, key: &str, x: &[u32], y: &[u32]) -> image::RgbaImage {
    let mut tile = src
        .crop_imm(x[0], y[0], x[1] - x[0], y[1] - y[0])
        .resize(TILE, TILE, FilterType::Triangle)
        .into_rgba8();
    // A soft oval crop keeps the ends of long hair inside the
    // portrait, even where it meets the neighbouring tile.
    if STORY_PORTRAITS.contains(&key)
        || matches!(key, "mint" | "nova" | "lyra" | "tide" | "kite" | "maple")
    {
        let (tile_w, tile_h) = (tile.width() as f32, tile.height() as f32);
        for (x, y, pixel) in tile.enumerate_pixels_mut() {
            let dx = (x as f32 + 0.5 - 0.5 * tile_w) / (0.49 * tile_w);
            let dy = (y as f32 + 0.5 - 0.54 * tile_h) / (0.64 * tile_h);
            let mask = ((1.0 - dx * dx - dy * dy) * 20.).clamp(0., 1.);
            pixel[3] = (pixel[3] as f32 * mask) as u8;
        }
    }
    tile
}

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut reactions = std::collections::HashMap::new();
    for key in [
        "cat", "star", "peach", "dj", "cake", "panda", "gpt", "grok", "gemini", "deepseek", "qwen",
        "clay", "mint", "nova", "lyra", "tide", "kite", "maple", "minto",
    ]
    .into_iter()
    .chain(STORY_PORTRAITS)
    {
        let path = format!("../../assets/mascot/taotao-{key}-v1.png");
        println!("cargo:rerun-if-changed={path}");
        let src = image::open(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(src.color().has_alpha(), "{path}");
        let mut packed = image::RgbaImage::new(3 * TILE, 3 * TILE);
        let w = src.width();
        let h = if STORY_PORTRAITS.contains(&key) {
            assert!(w % 3 == 0 && src.height() == 4 * (w / 3), "{path}");
            let strip = reaction_strip(&src, key, w, w / 3);
            reactions.insert(key, strip);
            w
        } else {
            src.height()
        };
        // The horizontal gutters of some sheets are slightly above centre.
        let ys = match key {
            "mint" | "maple" | "nova" => [0, 416, 834, h],
            _ => [0, h / 3, 2 * h / 3, h],
        };
        for (row, y) in ys.windows(2).enumerate() {
            let xs = match (key, row) {
                ("nova", 1) => [0, 421, 818, w],
                _ => [0, w / 3, 2 * w / 3, w],
            };
            for (col, x) in xs.windows(2).enumerate() {
                let tile = tile(&src, key, x, y);
                let left = col as u32 * TILE + (TILE - tile.width()) / 2;
                let top = (row as u32 + 1) * TILE - tile.height();
                image::imageops::replace(&mut packed, &tile, left.into(), top.into());
            }
        }
        packed.save(out.join(format!("{key}.png"))).unwrap();
    }

    // The desktop mascot and its preview include these strips. The TIP
    // never embeds them. Split by look so changing one never loads another.
    for (group, names) in [
        ("sky", &["grok", "gpt", "gemini"][..]),
        ("sea", &["deepseek", "qwen", "clay"]),
        ("forest", &["cat", "star", "peach"]),
        ("sweet", &["dj", "cake", "panda"]),
        ("orbit", &["nova", "mint", "lyra"]),
        ("garden", &["tide", "kite", "maple"]),
        ("friends", &["peek", "minto"]),
    ] {
        let path = format!("../../assets/mascot/gestures-{group}-v1.png");
        println!("cargo:rerun-if-changed={path}");
        let src = image::open(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let side = src.width() / 3;
        assert!(
            src.color().has_alpha() && src.height() == side * names.len() as u32,
            "{path}"
        );
        for (row, key) in names.iter().enumerate() {
            let strip = reaction_strip(&src, key, side * row as u32, side);
            reactions.insert(*key, strip);
        }
    }

    // One row per character. Both windows need the keyboard, only the
    // desktop mascot needs the two extra gestures (break and encouragement).
    for (group, names) in [
        ("studio", &["peek", "cat", "star", "peach"][..]),
        ("picnic", &["dj", "cake", "panda"][..]),
        ("sky", &["gpt", "grok", "gemini", "deepseek"][..]),
        ("garden", &["qwen", "clay", "minto"][..]),
        ("orbit", &["mint", "nova", "lyra", "tide"][..]),
        ("seasons", &["kite", "maple", "matsuri", "helios"][..]),
        ("stage", &["flurry", "rosin", "lumen", "noir"][..]),
        ("voyage", &["celadon", "amber", "aria"][..]),
    ] {
        let path = format!("../../assets/mascot/desk-{group}-v1.png");
        println!("cargo:rerun-if-changed={path}");
        let src = image::open(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let side = src.width() / 3;
        assert!(
            src.color().has_alpha() && src.height() == side * names.len() as u32,
            "{path}"
        );
        for (i, &key) in names.iter().enumerate() {
            let mut strip = reactions
                .remove(key)
                .expect("missing or duplicate reaction strip");
            let gutter = |row: usize| match (group, row) {
                ("studio", 1) => 381,
                ("studio", 2) => 730,
                ("studio", 3) => 1089,
                _ => side * row as u32,
            };
            let ys = [gutter(i), gutter(i + 1)];
            for col in 0..3 {
                let img = tile(&src, key, &[col * side, (col + 1) * side], &ys);
                let x = (TILE - img.width()) / 2;
                let y = TILE - img.height();
                if col == 0 {
                    let mut typing = image::RgbaImage::new(TILE, TILE);
                    image::imageops::replace(&mut typing, &img, x.into(), y.into());
                    typing
                        .save(out.join(format!("keyboard-{key}.png")))
                        .unwrap();
                } else {
                    image::imageops::replace(
                        &mut strip,
                        &img,
                        ((col + 2) * TILE + x).into(),
                        y.into(),
                    );
                }
            }
            strip.save(out.join(format!("gesture-{key}.png"))).unwrap();
        }
    }
    assert!(reactions.is_empty(), "every character needs a desk row");
}

fn reaction_strip(src: &image::DynamicImage, key: &str, top: u32, side: u32) -> image::RgbaImage {
    let mut strip = image::RgbaImage::new(5 * TILE, TILE);
    for col in 0..3 {
        let left = col * side;
        let frame = tile(src, key, &[left, left + side], &[top, top + side]);
        image::imageops::replace(&mut strip, &frame, (col * TILE).into(), 0);
    }
    strip
}
