//! Costume sheets use the same 3x3 order. Only the chosen sheet is decoded.
//! Keep dimensions equal between poses so that the character's hands stay
//! anchored on the strip. The original five images have their own alignment.
use super::{sprite_ready, Mood};
use image::RgbaImage;
use std::sync::{atomic::AtomicU8, OnceLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Look {
    #[default]
    Classic = 1,
    Cat = 2,
    Star = 3,
    Peach = 4,
    Dj = 5,
    Cake = 6,
    Panda = 7,
    Gpt = 8,
    Grok = 9,
    Gemini = 10,
    DeepSeek = 11,
    Qwen = 12,
    Claude = 13,
    Mint = 14,
    Nova = 15,
    Lyra = 16,
    Tide = 17,
    Kite = 18,
    Maple = 19,
    Minto = 20,
}

// Persistent ids start at one. Zero means follow settings.json.
pub const LOOKS: [(Look, &str, &str); 20] = [
    (Look::Classic, "classic", "原版 · 针织衫"),
    (Look::Cat, "cat", "橘猫 · 铃铛爪爪"),
    (Look::Star, "star", "星月 · 小魔法师"),
    (Look::Peach, "peach", "桃花 · 春日汉服"),
    (Look::Dj, "dj", "音律 · 耳机 DJ"),
    (Look::Cake, "cake", "草莓 · 甜点师"),
    (Look::Panda, "panda", "竹林 · 熊猫饲养员"),
    (Look::Gpt, "gpt", "GPT · 薄荷垂耳兔"),
    (Look::Grok, "grok", "Grok · 星航少女"),
    (Look::Gemini, "gemini", "Gemini · 云朵双星"),
    (Look::DeepSeek, "deepseek", "DeepSeek · 海星小汐"),
    (Look::Qwen, "qwen", "千问 · 折纸小狐"),
    (Look::Claude, "claude", "Claude · 秋日小画师"),
    (Look::Mint, "mint", "GPT · 薄荷"),
    (Look::Nova, "nova", "Grok · 星燃"),
    (Look::Lyra, "lyra", "Gemini · 星弦"),
    (Look::Tide, "tide", "DeepSeek · 澜汐"),
    (Look::Kite, "kite", "千问 · 纸鸢"),
    (Look::Maple, "maple", "Claude · 秋枫"),
    (Look::Minto, "minto", "GPT · 小棉芯（玩偶）"),
];

type Sheet = [RgbaImage; 9];
static SHEETS: [OnceLock<Option<Sheet>>; LOOKS.len() - 1] =
    [const { OnceLock::new() }; LOOKS.len() - 1];
static WARM: [AtomicU8; LOOKS.len()] = [const { AtomicU8::new(0) }; LOOKS.len()];

impl Look {
    pub fn portrait(self) -> bool {
        matches!(
            self,
            Self::Mint | Self::Nova | Self::Lyra | Self::Tide | Self::Kite | Self::Maple
        )
    }

    pub fn state(self) -> &'static AtomicU8 {
        &WARM[self as usize - 1]
    }

    fn sheet(self) -> &'static OnceLock<Option<Sheet>> {
        &SHEETS[self as usize - 2]
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Classic => unreachable!("original frames are stored separately"),
            Self::Cat => include_bytes!(concat!(env!("OUT_DIR"), "/cat.png")),
            Self::Star => include_bytes!(concat!(env!("OUT_DIR"), "/star.png")),
            Self::Peach => include_bytes!(concat!(env!("OUT_DIR"), "/peach.png")),
            Self::Dj => include_bytes!(concat!(env!("OUT_DIR"), "/dj.png")),
            Self::Cake => include_bytes!(concat!(env!("OUT_DIR"), "/cake.png")),
            Self::Panda => include_bytes!(concat!(env!("OUT_DIR"), "/panda.png")),
            Self::Gpt => include_bytes!(concat!(env!("OUT_DIR"), "/gpt.png")),
            Self::Grok => include_bytes!(concat!(env!("OUT_DIR"), "/grok.png")),
            Self::Gemini => include_bytes!(concat!(env!("OUT_DIR"), "/gemini.png")),
            Self::DeepSeek => include_bytes!(concat!(env!("OUT_DIR"), "/deepseek.png")),
            Self::Qwen => include_bytes!(concat!(env!("OUT_DIR"), "/qwen.png")),
            Self::Claude => include_bytes!(concat!(env!("OUT_DIR"), "/clay.png")),
            Self::Mint => include_bytes!(concat!(env!("OUT_DIR"), "/mint.png")),
            Self::Nova => include_bytes!(concat!(env!("OUT_DIR"), "/nova.png")),
            Self::Lyra => include_bytes!(concat!(env!("OUT_DIR"), "/lyra.png")),
            Self::Tide => include_bytes!(concat!(env!("OUT_DIR"), "/tide.png")),
            Self::Kite => include_bytes!(concat!(env!("OUT_DIR"), "/kite.png")),
            Self::Maple => include_bytes!(concat!(env!("OUT_DIR"), "/maple.png")),
            Self::Minto => include_bytes!(concat!(env!("OUT_DIR"), "/minto.png")),
        }
    }

    /// Blocking, only on the warm-up thread or in previews.
    pub fn load_sheet(self) -> bool {
        if self == Self::Classic {
            return false;
        }
        self.sheet()
            .get_or_init(|| {
                let atlas =
                    image::load_from_memory_with_format(self.bytes(), image::ImageFormat::Png)
                        .ok()?
                        .into_rgba8();
                if atlas.width() < 3 || atlas.width() != atlas.height() {
                    return None;
                }
                let side = atlas.width() / 3;
                Some(std::array::from_fn(|i| {
                    let row = i as u32 / 3;
                    let col = i as u32 % 3;
                    image::imageops::crop_imm(&atlas, col * side, row * side, side, side).to_image()
                }))
            })
            .is_some()
    }

    /// Nonblocking even when a different app has just selected a new look.
    pub fn ready(self, mood: Mood) -> Option<&'static RgbaImage> {
        if self == Self::Classic {
            return sprite_ready(mood);
        }
        let frames = self.sheet().get()?.as_ref()?;
        let index = match mood {
            Mood::Peek => 0,
            Mood::Blink => 1,
            Mood::Thinking => 2,
            Mood::Success | Mood::SuccessWave => 3,
            Mood::Heart => 4,
            Mood::Nap => 5,
            Mood::Intro => 6,
            Mood::Action => 7,
            Mood::Finale => 8,
        };
        Some(&frames[index])
    }
}
