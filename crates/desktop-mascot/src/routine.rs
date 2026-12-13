//! Character direction. All times are seconds from the start of the gesture.
//! A single timeline drives the character, the prop and the window timer.
use super::{Antic, Look, Mood};

pub(super) struct Routine {
    pub title: &'static str,
    pub cuts: [f32; 3],
    pub pats: [(Antic, &'static str); 2],
    touch: [Mood; 2],
    pub pause: (u64, u64),
}

// The first two pats are short replies. A third pat or long press tells
// the whole story. Reuse the same art as the menu, including the rest pose.
pub(super) fn routine(look: Look) -> Routine {
    use Antic::{Action, Bubbles, Dance, Finale, Heart, Hop, Hum, Intro, Read, Stars, Sway, Wave};
    use Mood as M;
    let cue = |title, cuts, pats, touch, pause| Routine {
        title,
        cuts,
        pats,
        touch,
        pause,
    };
    match look {
        Look::Classic => cue(
            "寄出心意",
            [0.65, 1.65, 3.2],
            [(Wave, "嗨～"), (Heart, "比心！")],
            [M::Blink, M::Success],
            (14, 30),
        ),
        Look::Cat => cue(
            "追毛线球",
            [0.86, 1.55, 3.1],
            [(Sway, "蹭蹭你"), (Finale, "抱小猫")],
            [M::Intro, M::Action],
            (14, 21),
        ),
        Look::Star => cue(
            "点亮北斗",
            [1.64, 2.48, 4.6],
            [(Stars, "看天上"), (Finale, "接住啦")],
            [M::Blink, M::Finale],
            (18, 27),
        ),
        Look::Peach => cue(
            "花落茶盏",
            [1.5, 3.28, 5.1],
            [(Intro, "猜猜我"), (Hum, "听一曲")],
            [M::Intro, M::Blink],
            (21, 30),
        ),
        Look::Dj => cue(
            "踩拍打碟",
            [0.96, 2.88, 3.84],
            [(Hum, "试个音"), (Dance, "跟上呀")],
            [M::Action, M::Finale],
            (14, 19),
        ),
        Look::Cake => cue(
            "点亮蛋糕",
            [1.78, 3.1, 4.5],
            [(Action, "刚出炉"), (Finale, "尝一口")],
            [M::Finale, M::Heart],
            (16, 24),
        ),
        Look::Panda => cue(
            "竹叶摇篮",
            [1.35, 2.75, 5.2],
            [(Finale, "抱抱它"), (Heart, "贴贴呀")],
            [M::Finale, M::Nap],
            (23, 30),
        ),
        Look::Gpt => cue(
            "放纸飞机",
            [1.18, 2.72, 3.95],
            [(Hop, "蹦一下"), (Action, "送给你")],
            [M::Blink, M::Heart],
            (14, 22),
        ),
        Look::Grok => cue(
            "倒数升空",
            [0.68, 2.04, 3.38],
            [(Intro, "准备好"), (Hop, "起飞啦")],
            [M::Success, M::Action],
            (14, 20),
        ),
        Look::Gemini => cue(
            "双星绕舞",
            [1.38, 3.18, 4.42],
            [(Sway, "转一圈"), (Stars, "许个愿")],
            [M::Action, M::Heart],
            (16, 23),
        ),
        Look::DeepSeek => cue(
            "小鲸吐泡",
            [1.9, 3.54, 5.14],
            [(Bubbles, "咕噜噜"), (Finale, "抱小鲸")],
            [M::Blink, M::Nap],
            (21, 29),
        ),
        Look::Qwen => cue(
            "指尖引蝶",
            [1.26, 2.2, 4.24],
            [(Intro, "折一下"), (Finale, "轻点哦")],
            [M::Peek, M::Finale],
            (18, 26),
        ),
        Look::Claude => cue(
            "画向日葵",
            [2.05, 3.62, 4.94],
            [(Intro, "别动哦"), (Action, "画好啦")],
            [M::Blink, M::Intro],
            (20, 29),
        ),
        Look::Mint => cue(
            "唤醒助手",
            [1.55, 2.95, 4.08],
            [(Read, "让我想"), (Action, "通电啦")],
            [M::Thinking, M::Action],
            (17, 26),
        ),
        Look::Nova => cue(
            "绕行土星",
            [0.88, 1.84, 3.72],
            [(Wave, "登机啦"), (Stars, "看星环")],
            [M::Success, M::Heart],
            (14, 23),
        ),
        Look::Lyra => cue(
            "星座连线",
            [1.09, 3.34, 4.72],
            [(Action, "星光呀"), (Hum, "唱给你")],
            [M::Action, M::Blink],
            (18, 25),
        ),
        Look::Tide => cue(
            "小鲸跃海",
            [1.75, 2.94, 4.88],
            [(Intro, "听海呀"), (Bubbles, "吹泡泡")],
            [M::Nap, M::Finale],
            (22, 30),
        ),
        Look::Kite => cue(
            "纸鹤乘风",
            [1.44, 3.05, 4.36],
            [(Sway, "起风啦"), (Action, "飞高点")],
            [M::Intro, M::Success],
            (17, 27),
        ),
        Look::Maple => cue(
            "可可暖手",
            [1.33, 2.45, 5.05],
            [(Finale, "暖手呀"), (Read, "读一页")],
            [M::Finale, M::Blink],
            (22, 29),
        ),
        Look::Matsuri => cue(
            "灯下花火",
            [1.06, 2.53, 4.58],
            [(Intro, "借个火"), (Stars, "看天上")],
            [M::Blink, M::Action],
            (18, 27),
        ),
        Look::Helios => cue(
            "定格夏天",
            [1.32, 2.13, 3.68],
            [(Action, "看镜头"), (Wave, "笑一个")],
            [M::Peek, M::Action],
            (14, 21),
        ),
        Look::Flurry => cue(
            "雪兔来信",
            [1.62, 3.06, 5.26],
            [(Read, "谁的信"), (Finale, "兔兔来")],
            [M::Thinking, M::Finale],
            (21, 30),
        ),
        Look::Rosin => cue(
            "玫瑰小调",
            [0.83, 3.77, 5.28],
            [(Intro, "调个音"), (Dance, "跳支舞")],
            [M::Action, M::Success],
            (18, 28),
        ),
        Look::Lumen => cue(
            "萤火归林",
            [1.87, 3.19, 5.45],
            [(Stars, "有光呀"), (Action, "轻轻捧")],
            [M::Intro, M::Heart],
            (22, 30),
        ),
        Look::Noir => cue(
            "帽里藏猫",
            [1.11, 2.43, 4.06],
            [(Action, "别眨眼"), (Hop, "喵！")],
            [M::Success, M::Finale],
            (15, 22),
        ),
        Look::Celadon => cue(
            "墨鲤游扇",
            [1.51, 3.42, 5.42],
            [(Intro, "蘸点墨"), (Sway, "鱼游啦")],
            [M::Intro, M::Finale],
            (20, 29),
        ),
        Look::Amber => cue(
            "寻宝奇旅",
            [1.38, 2.86, 4.53],
            [(Action, "看罗盘"), (Stars, "发现啦")],
            [M::Action, M::Intro],
            (16, 23),
        ),
        Look::Aria => cue(
            "浮海轻歌",
            [0.94, 3.21, 4.97],
            [(Hum, "听我唱"), (Bubbles, "咕噜噜")],
            [M::Heart, M::Finale],
            (15, 25),
        ),
        Look::Minto => cue(
            "拼好伙伴",
            [1.74, 2.64, 4.16],
            [(Action, "哔哔～"), (Sway, "碰一下")],
            [M::Peek, M::Heart],
            (15, 24),
        ),
    }
}

impl Routine {
    pub fn pose(&self, look: Look, t: f32) -> Mood {
        let [a, b, _] = self.cuts;
        let stage = usize::from(t >= a) + usize::from(t >= b);
        if look == Look::Classic {
            return [Mood::Thinking, Mood::Blink, Mood::Success][stage];
        }
        // Momentary reactions between the three illustrated poses.
        match look {
            Look::Cat if (0.35..0.57).contains(&t) => Mood::Peek,
            Look::Dj if (1..6).contains(&((t / 0.48) as i32)) && t % 0.48 < 0.13 => Mood::Blink,
            Look::Panda if t > 4.45 => Mood::Nap,
            Look::Grok if (1.73..1.91).contains(&t) => Mood::Blink,
            Look::Claude if (0.82..1.12).contains(&t) => Mood::Peek,
            Look::Lyra if (2.98..3.22).contains(&t) => Mood::Blink,
            Look::Tide if (3.64..3.98).contains(&t) => Mood::Success,
            Look::Mint if (2.4..2.72).contains(&t) => Mood::Heart,
            Look::Cake if (3.9..4.18).contains(&t) => Mood::Blink,
            Look::Matsuri if (2.36..2.53).contains(&t) => Mood::Blink,
            Look::Helios if (1.98..2.13).contains(&t) => Mood::Blink,
            Look::Flurry if (2.84..3.06).contains(&t) => Mood::Heart,
            Look::Noir if (2.30..2.43).contains(&t) => Mood::Blink,
            _ => [Mood::Intro, Mood::Action, Mood::Finale][stage],
        }
    }

    pub fn on_touch(&self, t: f32) -> Mood {
        self.touch[usize::from(t >= 0.32 + self.cuts[0] * 0.27)]
    }
}

/// Displacement in DIPs, measured relative to the anchored hands. The
/// envelope returns to rest at both ends, even when playing one beat.
pub(super) fn movement(look: Look, u: f32) -> (f32, f32, f32) {
    use std::f32::consts::{PI, TAU};
    let pulse = |a: f32, b: f32| (PI * ((u - a) / (b - a)).clamp(0., 1.)).sin().max(0.);
    let fade = (u * 9.).min(1.) * ((1. - u) * 9.).min(1.);
    let wave = |beats: f32| (TAU * beats * u).sin();
    let (x, y, tilt) = match look {
        Look::Classic => (0., 3. * pulse(0.42, 0.84), -0.04 * wave(1.)),
        Look::Cat => (
            -9. * pulse(0.22, 0.67),
            6. * pulse(0.28, 0.54) - 3. * pulse(0., 0.28),
            -0.09 * wave(1.5),
        ),
        Look::Star => (-2. * u, 3. * u, -0.09 * pulse(0., 0.65)),
        Look::Peach => (-3. * wave(1.), -2. * pulse(0.24, 0.62), 0.04 * wave(1.5)),
        Look::Dj => (3. * wave(4.), 4. * wave(4.).abs(), 0.065 * wave(4.)),
        Look::Cake => (-2. * wave(3.), 4. * pulse(0.35, 0.57), -0.04 * wave(4.)),
        Look::Panda => (-4. * u, -4. * u, -0.075 * u + 0.03 * wave(1.)),
        Look::Gpt => (
            -6. * pulse(0.3, 0.8),
            5. * pulse(0.26, 0.46) + 3. * pulse(0.5, 0.7),
            -0.045 * wave(2.),
        ),
        Look::Grok => (
            -8. * pulse(0.31, 0.8),
            7. * pulse(0.31, 0.67) - 3. * pulse(0.12, 0.31),
            -0.075 * pulse(0.28, 0.8),
        ),
        Look::Gemini => (4. * wave(2.), 2.3 * wave(2.5), -0.048 * wave(2.)),
        Look::DeepSeek => (-3. * wave(1.5), 2.4 * wave(1.5), -0.06 * pulse(0.28, 0.69)),
        Look::Qwen => (
            -6. * pulse(0.55, 0.91),
            -2. * pulse(0., 0.32),
            0.055 * wave(1.),
        ),
        Look::Claude => (
            -2. * pulse(0., 0.5),
            if u < 0.42 {
                -1.8 * wave(6.).abs()
            } else {
                3. * pulse(0.42, 0.57)
            },
            -0.055 * pulse(0., 0.44),
        ),
        Look::Mint => (2. * wave(3.), 2.5 * pulse(0.35, 0.48), 0.055 * wave(1.5)),
        Look::Nova => (-8. * pulse(0.17, 0.78), 4. * wave(1.), 0.07 * wave(1.)),
        Look::Lyra => (-4. * wave(1.), 4. * pulse(0.18, 0.74), -0.04 * wave(3.)),
        Look::Tide => (
            -3. * wave(2.),
            5. * pulse(0.5, 0.8) - 2. * pulse(0.24, 0.5),
            -0.04 * wave(1.5),
        ),
        Look::Kite => (
            -6. * pulse(0.32, 0.84),
            3.5 * pulse(0.31, 0.8),
            -0.06 * wave(1.),
        ),
        Look::Maple => (0., -3. * pulse(0.45, 0.92), 0.06 * pulse(0.38, 0.9)),
        Look::Minto => (3. * wave(2.5), 4.5 * pulse(0.37, 0.55), -0.05 * wave(2.5)),
        Look::Celadon => (-3.2 * wave(1.), 2.2 * wave(2.), -0.04 * pulse(0.28, 0.72)),
        Look::Amber => (3.6 * wave(1.6), 5.8 * pulse(0.55, 0.81), 0.036 * wave(2.)),
        Look::Aria => (3.2 * wave(2.5), 2.6 * wave(3.), 0.032 * wave(2.5)),
        Look::Matsuri => (
            -3.5 * pulse(0.2, 0.56),
            5.4 * pulse(0.50, 0.79),
            -0.065 * pulse(0.47, 1.),
        ),
        Look::Helios => (
            -5. * pulse(0.13, 0.52),
            3. * pulse(0.48, 0.62) - 2. * pulse(0.24, 0.48),
            0.045 * wave(1.5),
        ),
        Look::Flurry => (
            -2.5 * wave(1.),
            -2. * pulse(0., 0.31) + 4. * pulse(0.48, 0.72),
            -0.07 * pulse(0.56, 1.),
        ),
        Look::Rosin => (
            3.5 * wave(2.5),
            1.9 * wave(5.) - 2.5 * pulse(0.71, 0.93),
            0.066 * wave(2.5),
        ),
        Look::Lumen => (-5. * pulse(0.52, 1.), 2.4 * wave(1.5), 0.052 * wave(1.)),
        Look::Noir => (
            -6. * pulse(0.24, 0.57),
            6.4 * pulse(0.56, 0.76) - 3.8 * pulse(0.44, 0.56),
            -0.074 * wave(2.),
        ),
    };
    (x * fade, y * fade, tilt * fade)
}
