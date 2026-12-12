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
