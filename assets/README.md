# 陶陶主题 / 素材与动画规范

参考：`style-reference.png` 为用户提供的方向参考，不直接作为输入法背景贴图。

生成方式：内置 image_gen，透明 PNG。项目消费副本位于 `assets/mascot`；原始生成结果保留在 Codex generated_images，不覆盖。角色为棕橙短发、琥珀眼、奶油发夹、针织开衫的原创 chibi。

## 提示词组（生产用途）

- Peek：参考暖奶油/陶土插画风格，头肩与双手趴在虚拟候选条边缘，透明底，无文字/界面/背景，缩小后清晰。
- Blink：编辑 Peek，仅闭合双眼，保持画布、角色位置、头发、双手、服装、颜色与透明度一致。
- Thinking：同一角色闭眼抱小号 Enter 键，键上仅回车箭头，透明底，无实际候选框。
- Success：同一角色一手抱 Enter 键，另一手举起挥手，睁眼微笑，透明底。
- Success Wave：编辑 Success，仅将挥手手腕向外偏转，头脸身体与其它区域不变，作为第二帧。

## 时间设计（实现/验收以实际 renderer 为准）

- 候选出现：约140ms柔和淡入，不抢焦点。
- Idle：约3.2秒轻微呼吸周期，约4.2秒一次120ms眨眼；不大幅跳动。
- 选词：选中背景短缓动，文字不位移。
- 翻译中：抱键思考姿态，低幅轻晃；等待点用渐变节奏而非闪烁。
- 完成：短挥手双帧，约1秒后淡出，不显示输入正文、不遮挡新输入。
- 设置 animations=false 或系统减少动画时不做持续位移/眨眼；mascot=false 可完全关闭角色。
- 窗口隐藏时停止动画timer；按DPI缓存解码/缩放，禁止每帧加载PNG。

## 资产

### 二次元角色与陶陶玩偶

![六组二次元和玩偶对照及候选条](previews/looks-pairs.png)

![星航少女、薄荷垂耳兔、云朵双星、海星小汐、折纸小狐和秋日小画师](previews/looks-chibi.gif)

![星燃绕行土星、澜汐的小鲸鱼跃出海面、小棉芯拼好伙伴，随后各自回应摸头](previews/looks-show.gif)

[薄荷、星燃等六位女生](previews/looks-portraits.gif) · [六套换装动图](previews/looks-wardrobe.gif)

![花火、晴葵、雪铃、绯奏、森萤和墨糖的招牌动作与摸头回应](previews/looks-stories.gif)

![青瓷的锦鲤、琥珀的罗盘和汐音的水母](previews/looks-voyage.gif)

以上动图里的角色同时开始演出，随后同时触发摸头回应。`desktop-mascot/src/routine.rs` 定义各自的动作时长、出场顺序、连拍和摸头反应。`props.rs` 绘制与动作配合的纸飞机、星轨、花瓣和其他道具。

![六位女生落地、害羞和开心的动作](previews/looks-reactions.gif)

[原有 20 款形象的 60 个互动表情](previews/looks-expressions.png)存放在 `mascot/gestures-<组名>-v1.png`，每行一款形象，三列依次为惊讶、害羞和开心。[花火等九位新角色的 27 个表情](previews/looks-story-cast.png)放在各自图集的第四行，顺序相同。

[模拟连续输入、退格、选词与上屏](previews/looks-typing.gif)时，输入法与桌面陶陶共用同一张敲键图。敲键时左右键帽分别响应，头像保持稳定。[原有 20 款](previews/looks-desk-classics.png)和[新增九款](previews/looks-desk.png)各有三种新姿势。[六款形象的上屏对照](previews/looks-confirm.gif)依次演示选词后上屏、直接上屏后马上续打、停顿后再上屏。

上屏动作复用角色已有的手绘姿势。[玩偶](previews/looks-finish-dolls.png)和[二次元角色](previews/looks-finish-portraits.png)的对照图中，每行是同一位角色的两种回应。`crates/desktop-mascot/src/finish.rs` 为每种回应选取姿势、位移和时长（0.50 到 0.82 秒），`props.rs` 截取相应的道具动画并缩小到脸侧的留白内。只有绘制出该姿势，下一次上屏才会切换到另一种。

`mascot/desk-<组名>-v1.png` 每行一位角色，依次为敲键、休息和鼓励。`crates/pack-looks.rs` 单独打包敲键图，再把休息和鼓励接到原有三个表情后面，生成每位角色的五帧表情图。桌面端 `gestures.rs` 定义动作名、时长和位移，输入法 DLL 不嵌入这五帧表情。

[角色配色对照](previews/looks-linked.png)使用候选条和桌面陶陶的实际绘制代码。`crates/native-tip/src/character_colors.rs` 在编译时为每款形象生成浅色和深色两套配色，不依赖图集解码。`character_art.rs` 用角色配饰的颜色给卡片加上渐变，在角色下方原有的留白里绘制专属图案。图案随卡片底图缓存，隐藏人物时不绘制。可查看[玩偶主题](previews/looks-theme-dolls.png)和[二次元角色主题](previews/looks-theme-portraits.png)的明暗对照。

[二次元角色的三连动作](previews/looks-cast.png) · [玩偶的三连动作](previews/looks-ai.png) · [其他六套换装](previews/looks-costumes.png)

这组透明插画用 image_gen 为本项目生成。二次元角色和 Q 版玩偶都采用女性形象。Q 版以原版陶陶和 Claude 秋日小画师为参考，保留细棕色线条、明亮眼神、针织袖口和双手趴在状态条上的姿势。六位女生通过垂耳、银色高马尾、双色发髻、海浪双马尾、狐耳和橘色短发区分轮廓。设计时也参考了 [Live2D 示例](https://www.live2d.com/en/learn/sample/)中的表情呈现和 [BongoCat 社区图库](https://github.com/ayangweb/Awesome-BongoCat)里的桌面互动构图。仓库没有打包这些网站的模型或图片。

除原版散图外，`mascot/taotao-<名称>-v1.png` 每张有 3 列。`matsuri`、`helios`、`flurry`、`rosin`、`lumen`、`noir`、`celadon`、`amber`、`aria` 各有 4 行，其余图集有 3 行。第一行是平视、闭眼、读书，第二行是挥手、比心、打盹，第三行是三个专属动作。`crates/pack-looks.rs` 构建时逐格打包成 240 × 240 像素的帧。`crates/native-tip/src/looks.rs` 维护持久化编号、菜单名称和姿势映射。桌面和候选条共用同一份定义，各进程只在选中对应形象时解码，后续复用缓存。

在 Windows 仓库根目录可重建预览。对照图使用待机帧和候选条示例，三连动作图与 GIF 使用桌面陶陶的绘制代码。

```powershell
foreach ($group in 'pairs', 'cast', 'ai', 'costumes', 'expressions', 'story-cast', 'linked', 'theme-dolls', 'theme-portraits', 'desk', 'desk-classics', 'finish-dolls', 'finish-portraits') {
    cargo run --release --locked --manifest-path crates/native-tip/Cargo.toml --example theme-preview -- "assets/previews/looks-$group.png" $group
}
foreach ($group in 'show', 'chibi', 'portraits', 'wardrobe', 'reactions', 'stories', 'voyage', 'typing', 'confirm') {
    cargo run --release --locked --manifest-path crates/native-tip/Cargo.toml --example theme-preview -- "assets/previews/looks-$group.gif" $group
}
```

`stories`、`voyage`、`typing` 和 `confirm` 四段动图导出后用 [gifsicle](https://www.lcdf.org/gifsicle/) 压缩，文件约小一半，人物和文字看不出差别，只有刚开始淡入的浅色道具会晚几帧出现。重新导出后照此处理，例如 `gifsicle -b -O3 --colors 192 assets/previews/looks-confirm.gif`（`-b` 直接改写原文件）。

### 素纸与墨夜预览

在 Windows 仓库根目录运行以下命令。示例直接调用候选条和桌面陶陶的绘制代码，使用示例文字，不注册输入法，也不会更改桌面设置。

```powershell
cargo run --release --locked --manifest-path crates/native-tip/Cargo.toml --example theme-preview -- assets/previews/paper-ink.png
cargo run --release --locked --manifest-path crates/native-tip/Cargo.toml --example theme-preview -- assets/previews/paper-ink-actions.gif
```

![素纸与墨夜的候选条和桌面陶陶](previews/paper-ink.png)

![左侧依次展示挥手、比心、跳跃，右侧展示吹泡泡与落地](previews/paper-ink-actions.gif)

### 角色原图

`taotao-peek-v1.png`、`taotao-blink-v1.png`、`taotao-thinking-v1.png`、`taotao-success-v1.png`、`taotao-success-wave-v1.png`。

已读文件验证前两张为 RGBA 1536×1024，透明角像素alpha=0。其它帧会在构建/renderer加载测试中检查。动态图效果不应仅凭这些静态素材宣称通过。
