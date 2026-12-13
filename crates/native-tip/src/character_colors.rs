//! Each entry pairs two readable accents with a pigment from the outfit.
//! Mix the pigment into the card and chips at compile time, never by
//! sampling sprites (which may still be loading or disabled).
use super::{Look, Palette, DARK, INK, LIGHT, PAPER};

pub(super) fn palette(look: Look, dark: bool) -> &'static Palette {
    let pair = match look {
        // Keep the original paper and terracotta. Strengthen the small
        // labels over tinted backgrounds in auto mode only.
        Look::Classic => &[
            Palette {
                ink_soft: [108, 77, 59],
                ink_faint: [117, 90, 72],
                chip_tr: [255, 241, 230],
                ..LIGHT
            },
            Palette {
                ink_faint: [200, 180, 166],
                ..DARK
            },
        ],
        Look::Cat => &const { colors(0x984619, 0xffb777, 0xff902d) },
        Look::Star => &const { colors(0x56408e, 0xc6b1ff, 0x9364e6) },
        Look::Peach => &const { colors(0x9d4054, 0xffadba, 0xff8391) },
        Look::Dj => &const { colors(0x006864, 0x65e1ce, 0x1dc5ad) },
        Look::Cake => &const { colors(0xa73251, 0xff99b0, 0xff537a) },
        Look::Panda => &const { colors(0x4e642b, 0xc6dc83, 0x97bb49) },
        Look::Gpt => &const { colors(0x44663b, 0xb2df98, 0x83c575) },
        Look::Grok => &const { colors(0x963a34, 0xffac94, 0xf26444) },
        Look::Gemini => &const { colors(0x804394, 0xeda7ff, 0xcc7de8) },
        Look::DeepSeek => &const { colors(0x125d83, 0x77d6f4, 0x24b2ed) },
        Look::Qwen => &const { colors(0x794078, 0xf4afe1, 0xc672b5) },
        Look::Claude => &const { colors(0x9b421e, 0xffaa79, 0xe57432) },
        Look::Mint => &const { colors(0x09664a, 0x75deb1, 0x35c98c) },
        Look::Nova => &const { colors(0x9b213e, 0xff9198, 0xed3449) },
        Look::Lyra => &const { colors(0x6543a6, 0xc6a7ff, 0xa066fa) },
        Look::Tide => &const { colors(0x174f9a, 0x8ec6ff, 0x357bf6) },
        Look::Kite => &const { colors(0x6b396e, 0xe5acec, 0xb563d2) },
        Look::Maple => &const { colors(0x934014, 0xffad66, 0xea7018) },
        Look::Minto => &const { colors(0x00685a, 0x73e3c3, 0x0ac59a) },
        Look::Matsuri => &const { colors(0xab2931, 0xff9b93, 0xff5245) },
        Look::Helios => &const { colors(0x865200, 0xffd15c, 0xffb913) },
        Look::Flurry => &const { colors(0x275d93, 0xa1d6ff, 0x69afff) },
        Look::Rosin => &const { colors(0xa02553, 0xff92bb, 0xf34085) },
        Look::Lumen => &const { colors(0x006454, 0x80e7c7, 0x12b48f) },
        Look::Noir => &const { colors(0x6035a8, 0xd0a5ff, 0x9d4cff) },
        Look::Celadon => &const { colors(0x236558, 0x93e2ce, 0x68c8b8) },
        Look::Amber => &const { colors(0x914813, 0xffbe65, 0xed8e18) },
        Look::Aria => &const { colors(0x08647a, 0x82e5f0, 0x46d6f0) },
    };
    &pair[dark as usize]
}

const fn rgb(value: u32) -> [u8; 3] {
    [(value >> 16) as u8, (value >> 8) as u8, value as u8]
}

const fn tint(base: u32, pigment: u32, percent: u32) -> [u8; 3] {
    let (a, b) = (rgb(base), rgb(pigment));
    let mut out = [0; 3];
    let mut i = 0;
    while i < 3 {
        out[i] = ((a[i] as u32 * (100 - percent) + b[i] as u32 * percent + 50) / 100) as u8;
        i += 1;
    }
    out
}

const fn colors(day: u32, night: u32, pigment: u32) -> [Palette; 2] {
    let white = 0xffffff;
    let charcoal = 0x15151c;
    [
        Palette {
            paper: tint(white, pigment, 6),
            edge: tint(white, day, 28),
            ink: tint(0x222026, day, 22),
            ink_soft: tint(0x45434b, day, 32),
            ink_faint: tint(0x56535a, day, 20),
            accent: rgb(day),
            pill: tint(white, pigment, 22),
            hover: tint(white, pigment, 12),
            chip_zh: tint(white, pigment, 15),
            chip_tr: tint(white, pigment, 17),
            shadow: tint(0x262432, day, 50),
            ..PAPER
        },
        Palette {
            paper: tint(charcoal, pigment, 10),
            edge: tint(charcoal, night, 32),
            ink: tint(white, night, 12),
            ink_soft: tint(0xe0dfe4, night, 25),
            ink_faint: tint(0xcbc9d4, night, 18),
            accent: rgb(night),
            pill: tint(charcoal, pigment, 26),
            hover: tint(charcoal, pigment, 16),
            chip_zh: tint(charcoal, pigment, 20),
            chip_tr: tint(charcoal, pigment, 19),
            ..INK
        },
    ]
}
