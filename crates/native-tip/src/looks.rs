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
    Matsuri = 21,
    Helios = 22,
    Flurry = 23,
    Rosin = 24,
    Lumen = 25,
    Noir = 26,
    Celadon = 27,
    Amber = 28,
    Aria = 29,
}

// Persistent ids start at one. Zero means follow settings.json.
pub const LOOKS: [(Look, &str, &str); 29] = [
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
    (Look::Matsuri, "matsuri", "花火 · 祭典巫女"),
    (Look::Helios, "helios", "晴葵 · 向日葵摄影师"),
    (Look::Flurry, "flurry", "雪铃 · 雪兔邮差"),
    (Look::Rosin, "rosin", "绯奏 · 玫瑰小提琴手"),
    (Look::Lumen, "lumen", "森萤 · 森林灯语师"),
    (Look::Noir, "noir", "墨糖 · 黑猫魔术师"),
    (Look::Celadon, "celadon", "青瓷 · 水墨画师"),
    (Look::Amber, "amber", "琥珀 · 砂海寻宝家"),
    (Look::Aria, "aria", "汐音 · 水母歌姬"),
];

type Sheet = [RgbaImage; 9];
static KEYBOARDS: [OnceLock<Option<RgbaImage>>; LOOKS.len()] =
    [const { OnceLock::new() }; LOOKS.len()];
static SHEETS: [OnceLock<Option<Sheet>>; LOOKS.len() - 1] =
    [const { OnceLock::new() }; LOOKS.len() - 1];
static WARM: [AtomicU8; LOOKS.len()] = [const { AtomicU8::new(0) }; LOOKS.len()];

impl Look {
    pub fn portrait(self) -> bool {
        matches!(
            self,
            Self::Mint
                | Self::Nova
                | Self::Lyra
                | Self::Tide
                | Self::Kite
                | Self::Maple
                | Self::Matsuri
                | Self::Helios
                | Self::Flurry
                | Self::Rosin
                | Self::Lumen
                | Self::Noir
                | Self::Celadon
                | Self::Amber
                | Self::Aria
        )
    }

    pub fn state(self) -> &'static AtomicU8 {
        &WARM[self as usize - 1]
    }

    fn sheet(self) -> &'static OnceLock<Option<Sheet>> {
        &SHEETS[self as usize - 2]
    }

    // Keep the keyboard independent of the nine base poses so the
    // original, non-square mascot can share the same typing animation.
    fn images(self) -> (&'static [u8], &'static [u8]) {
        macro_rules! pair {
            ($key:literal) => {
                (
                    include_bytes!(concat!(env!("OUT_DIR"), "/", $key, ".png")),
                    include_bytes!(concat!(env!("OUT_DIR"), "/keyboard-", $key, ".png")),
                )
            };
        }
        match self {
            Self::Classic => (
                &[],
                include_bytes!(concat!(env!("OUT_DIR"), "/keyboard-peek.png")),
            ),
            Self::Cat => pair!("cat"),
            Self::Star => pair!("star"),
            Self::Peach => pair!("peach"),
            Self::Dj => pair!("dj"),
            Self::Cake => pair!("cake"),
            Self::Panda => pair!("panda"),
            Self::Gpt => pair!("gpt"),
            Self::Grok => pair!("grok"),
            Self::Gemini => pair!("gemini"),
            Self::DeepSeek => pair!("deepseek"),
            Self::Qwen => pair!("qwen"),
            Self::Claude => pair!("clay"),
            Self::Minto => pair!("minto"),
            Self::Mint => pair!("mint"),
            Self::Nova => pair!("nova"),
            Self::Lyra => pair!("lyra"),
            Self::Tide => pair!("tide"),
            Self::Kite => pair!("kite"),
            Self::Maple => pair!("maple"),
            Self::Matsuri => pair!("matsuri"),
            Self::Helios => pair!("helios"),
            Self::Flurry => pair!("flurry"),
            Self::Rosin => pair!("rosin"),
            Self::Lumen => pair!("lumen"),
            Self::Noir => pair!("noir"),
            Self::Celadon => pair!("celadon"),
            Self::Amber => pair!("amber"),
            Self::Aria => pair!("aria"),
        }
    }

    pub fn load_keyboard(self) -> bool {
        KEYBOARDS[self as usize - 1]
            .get_or_init(|| {
                image::load_from_memory_with_format(self.images().1, image::ImageFormat::Png)
                    .ok()
                    .map(|img| img.into_rgba8())
            })
            .is_some()
    }

    /// Blocking, only on the warm-up thread or in previews.
    pub fn load_sheet(self) -> bool {
        if self == Self::Classic {
            return false;
        }
        self.sheet()
            .get_or_init(|| {
                let atlas =
                    image::load_from_memory_with_format(self.images().0, image::ImageFormat::Png)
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
        if mood == Mood::Typing {
            return KEYBOARDS[self as usize - 1].get()?.as_ref();
        }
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
            Mood::Typing => unreachable!(),
        };
        Some(&frames[index])
    }
}
