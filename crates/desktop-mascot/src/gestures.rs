//! Desktop-only reactions. The first and last beats use ordinary poses,
//! so the UI can still animate while the selected strip is being decoded.
use super::{routine, Look, Mood, RgbaImage};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gesture {
    Surprise,
    Bashful,
    Cheer,
}

impl Gesture {
    pub(super) const ALL: [Self; 3] = [Self::Surprise, Self::Bashful, Self::Cheer];

    pub(super) fn seconds(self, look: Look) -> f32 {
        // Keep the pace of her own routine, from a quick salute to a slow cuddle.
        let beat = routine(look).cuts[2];
        match self {
            Self::Surprise => 0.85 + 0.15 * beat,
            Self::Bashful => 1.5 + 0.22 * beat,
            Self::Cheer => 1.2 + 0.21 * beat,
        }
    }

    pub(super) fn visible(self, u: f32) -> bool {
        match self {
            Self::Surprise => (0.12..0.88).contains(&u),
            Self::Bashful => (0.09..0.91).contains(&u),
            Self::Cheer => (0.08..0.86).contains(&u),
        }
    }

    pub(super) fn bookend(self, u: f32) -> Mood {
        match self {
            Self::Cheer if u >= 0.86 => Mood::Success,
            Self::Bashful if u < 0.09 => Mood::Peek,
            _ => Mood::Blink,
        }
    }

    pub(super) fn movement(self, look: Look, u: f32) -> (f32, f32, f32) {
        use std::f32::consts::PI;
        let arch = |a: f32, b: f32| (PI * ((u - a) / (b - a)).clamp(0., 1.)).sin();
        let (x, y, tilt) = routine::movement(look, u);
        match self {
            Self::Surprise => {
                let jump = arch(0.09, 0.37);
                (
                    0.45 * x,
                    5.5 * jump - 1.6 * arch(0., 0.09) + 0.3 * y,
                    0.5 * tilt + 0.048 * jump,
                )
            }
            Self::Bashful => {
                let duck = arch(0., 0.85);
                (0.45 * x, -4.2 * duck + 0.35 * y, 0.52 * tilt - 0.05 * duck)
            }
            Self::Cheer => {
                let bounce = 4.5 * arch(0.06, 0.32) + 3. * arch(0.32, 0.52);
                (0.8 * x, 0.45 * y + bounce, 0.9 * tilt)
            }
        }
    }
}

type Strip = [RgbaImage; Gesture::ALL.len()];
const COUNT: usize = super::super::skin::LOOKS.len();
static STRIPS: [OnceLock<Option<Strip>>; COUNT] = [const { OnceLock::new() }; COUNT];

macro_rules! strip {
    ($key:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/gesture-", $key, ".png"))
    };
}

fn definition(look: Look) -> (&'static [u8], [&'static str; 3]) {
    match look {
        Look::Classic => (strip!("peek"), ["捧脸惊叹", "躲进毛衣", "握拳加油"]),
        Look::Cat => (strip!("cat"), ["按住猫耳", "蹭蹭肉垫", "猫爪击掌"]),
        Look::Star => (strip!("star"), ["扶稳魔法帽", "帽檐下偷看", "指尖弯月"]),
        Look::Peach => (strip!("peach"), ["惊喜捧脸", "闭眼闻花", "吹散桃花"]),
        Look::Dj => (strip!("dj"), ["摘起耳机", "嘘，听听看", "举拳打拍子"]),
        Look::Cake => (strip!("cake"), ["鼻尖沾奶油", "擦擦脸颊", "分享爱心饼干"]),
        Look::Panda => (strip!("panda"), ["探出熊猫帽", "低头对手指", "咬一口青团"]),
        Look::Gpt => (strip!("gpt"), ["提起兔耳", "揉揉脸", "双手比耶"]),
        Look::Grok => (strip!("grok"), ["扶护目镜", "围巾遮脸", "眨眼敬礼"]),
        Look::Gemini => (strip!("gemini"), ["星星眼捂嘴", "托腮偷看", "鬼脸吐舌"]),
        Look::DeepSeek => (strip!("deepseek"), ["手搭望远镜", "缩进袖口", "河豚鼓腮"]),
        Look::Qwen => (strip!("qwen"), ["捂住狐耳", "掩扇偷笑", "小狐亮爪"]),
        Look::Claude => (strip!("clay"), ["接住贝雷帽", "轻推眼镜", "颜料鼻点赞"]),
        Look::Mint => (strip!("mint"), ["灵光一闪", "双手托脸", "眨眼点赞"]),
        Look::Nova => (strip!("nova"), ["攥住衣领", "耳边挽发", "眼前比耶"]),
        Look::Lyra => (strip!("lyra"), ["合掌惊叹", "指尖轻嘘", "手指取景"]),
        Look::Tide => (strip!("tide"), ["掩口惊呼", "含笑抚颊", "轻点海豚鼻"]),
        Look::Kite => (strip!("kite"), ["纸蝶落鼻尖", "掩袖浅笑", "指尖比心"]),
        Look::Maple => (strip!("maple"), ["扶正镜框", "埋进格纹围巾", "请吃肉桂卷"]),
        Look::Minto => (strip!("minto"), ["单眼放大镜", "指尖碰一碰", "抱紧小拼图"]),
        Look::Matsuri => (strip!("matsuri"), ["捂耳听花火", "狐面藏笑", "摇响神乐铃"]),
        Look::Helios => (strip!("helios"), ["偶遇瓢虫", "躲在花后", "分享相片"]),
        Look::Flurry => (strip!("flurry"), ["鼻尖落雪", "围巾里偷看", "递上红心"]),
        Look::Rosin => (strip!("rosin"), ["琴弦断了", "红着脸托腮", "俯身谢幕"]),
        Look::Lumen => (strip!("lumen"), ["接住眼镜", "轻嗅铃兰", "送你小树苗"]),
        Look::Noir => (strip!("noir"), ["纸牌贴额头", "牌后眨眼", "变出白鸽"]),
    }
}

pub(super) fn labels(look: Look) -> [&'static str; 3] {
    definition(look).1
}

pub(crate) fn load(look: Look) -> bool {
    STRIPS[look as usize - 1]
        .get_or_init(|| {
            let img =
                image::load_from_memory_with_format(definition(look).0, image::ImageFormat::Png)
                    .ok()?
                    .into_rgba8();
            let side = img.height();
            if img.width() != 3 * side {
                return None;
            }
            Some(std::array::from_fn(|i| {
                image::imageops::crop_imm(&img, i as u32 * side, 0, side, side).to_image()
            }))
        })
        .is_some()
}

pub(crate) fn warm(look: Look) {
    if STRIPS[look as usize - 1].get().is_none() {
        let _ = std::thread::Builder::new()
            .name("taotao-gesture-warmup".into())
            .spawn(move || load(look));
    }
}

pub(crate) fn ready(look: Look, g: Gesture) -> Option<&'static RgbaImage> {
    Some(&STRIPS[look as usize - 1].get()?.as_ref()?[g as usize])
}
