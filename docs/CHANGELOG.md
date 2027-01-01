# 更新记录

版本号即安装包目录名（`dist\native\<版本>`），由 `scripts\build.ps1 -Version` 指定；安装包只在 Windows 上构建，不随仓库提交。

## 尚未发布

**中译日**
- 有草稿时按 Ctrl+Shift+Enter，整句译成日文上屏。Ctrl+Enter 仍然译成英文。沿用现有的 `kaelri/hy-mt2:1.8b-q4_K_M`，不用下载新模型。以前 Ctrl+Shift+Enter 与 Ctrl+Enter 一样译成英文。
- 开启 `translate_typed` 时，Ctrl+Shift+Enter 也能把刚上屏的中文替换为日文。
- 选中文字按 Ctrl+Alt+Shift+T 译成日文，中文和英文都可以。Ctrl+Alt+T 仍是中英互译。
- 只改输入法 DLL 和翻译程序，可以热更新。尚未在 Windows 真实应用里确认，见[已知问题](KNOWN-ISSUES.md)。

**默认中文和中文标点**
- 切到陶陶输入法时总是从中文开始，标点直接是 ，。？！。新打开的应用、从别的键盘或输入法切回来，以及热更新之后都是如此。以前会沿用 Windows、应用或上一个输入法留下的英文状态，候选条显示「英」，要先按一次 Shift。用 Shift 切到英文后，在同一个应用里继续保持英文。
- 打拼音时按 `.` 不再翻到下一页候选，`nihao.` 得到「你好。」。以前会翻页，接着按空格还会选中第二页的字。翻页仍用 `-` `=` 和 PageUp / PageDown。这一项改的是拼音方案，要用完整安装包；热更新只换输入法 DLL，拼音服务仍读旧包的方案，见[已知问题](KNOWN-ISSUES.md)。

**角色配色**
- 默认主题 `auto` 根据所选形象给候选条、翻译卡片和桌面状态条配色，明暗跟随 Windows。固定主题继续有效，右键选「主题 → 跟随形象（明暗随系统）」即可恢复联动。[查看效果](../assets/previews/looks-linked.png)
- 29 款形象各有专属图案和配饰色。候选条与桌面状态条使用相同渐变，候选高亮增加细描边。[玩偶主题](../assets/previews/looks-theme-dolls.png) · [二次元角色主题](../assets/previews/looks-theme-portraits.png)

**九位新角色**
- 「陶陶形象 → 二次元角色」新增花火、晴葵、雪铃、绯奏、森萤、墨糖、青瓷、琥珀和汐音。原有 20 款形象的编号和配置名保持不变。[查看立绘和 27 个互动表情](../assets/previews/looks-story-cast.png)
- 每位都有自己的待机节奏、连拍回应和三段招牌动作。长按后松开可以看晴葵拍照、绯奏拉琴或墨糖变出黑猫。[花火等六人](../assets/previews/looks-stories.gif) · [青瓷、琥珀与汐音](../assets/previews/looks-voyage.gif) · [配置名与互动表](GUIDE.md#选择陶陶形象)

**打字与互动**
- 连续输入时保持敲键姿势，键帽交替亮起。降低单次按键的位移，取消打字时反复左右倾斜、拉伸和选词后突然比心。[模拟输入动图](../assets/previews/looks-typing.gif)
- 选词时轻亮空格键，鼠标移入候选区不再打断敲键。候选行收起时保持草稿宽度。
- 中文上屏后，29 款桌面角色各有两种回应，动作、道具和节奏随角色变化。快速续打时沿用敲键姿势，跳过的动作留到下次播放。[六人动图](../assets/previews/looks-confirm.gif) · [玩偶动作](../assets/previews/looks-finish-dolls.png) · [二次元角色动作](../assets/previews/looks-finish-portraits.png)
- 每款形象新增敲键、休息和鼓励姿势，共 87 张。待机与「和陶陶互动」菜单均可看到。[原有 20 款形象](../assets/previews/looks-desk-classics.png) · [九位新角色](../assets/previews/looks-desk.png)

## [0.3.4](https://github.com/tt619252615/clay-ime/releases/tag/v0.3.4)

**主题**
- 新增「素纸」和「墨夜」主题。右键桌面陶陶 →「主题」可切换候选条、翻译卡片和桌面陶陶的配色，也可以在 `settings.json` 里设置 `theme`。原有默认主题保持不变。详见[使用指南](GUIDE.md#选择主题)。

**陶陶形象**
- 「陶陶形象」加入 6 位二次元女生和 13 款新玩偶，默认保留原版。桌面、候选条和翻译卡片共用所选形象。[两种风格对照](../assets/previews/looks-pairs.png)
- [六位手绘 Q 版女生](../assets/previews/looks-chibi.gif)沿用原版陶陶的画风，各有独立的发型、眼睛与装饰。Grok 可选「星航少女」或「星燃」。

**桌面陶陶互动**
- 20 款形象各有招牌动作、摸头反应、连拍组合与待机节奏。长按后松开即可播放，也可在「和陶陶互动」菜单中按名称点播。[查看动作对照](GUIDE.md#选择陶陶形象)
- 每款形象另有 3 个姿势。拖放后会露出惊讶表情，多次摸头会轮换回应，连拍第四下可触发专属庆祝动作。[动作演示](../assets/previews/looks-reactions.gif) · [20 款形象对照](../assets/previews/looks-expressions.png)
- 新增比心、吹泡泡、跳舞、读书、追流星等通用动作，待机时按轮次随机播放。鼠标移入候选词时陶陶会探头看一眼。[操作说明](GUIDE.md#桌面陶陶)

**验证范围**　Windows x64 上 `native-tip` 和 `desktop-mascot` 的单元测试与发布版构建通过，预览图由实际绘制代码导出。还没有替换已安装的输入法实测，右键菜单、长按和拖动、多屏切换、跨应用刷新仍待在真实输入环境确认。

## 0.3.3 · 2026-12-11

**桌面陶陶**
- 变大一号：右键菜单新增“大小”（小 / 中 / 大），默认“中”，比原来大 25%；改大小时右下角位置不变，下次登录保留（#10）
- 打字时跟着动（中文草稿里；英文模式直接输入时她不动）：按键点头、左右交替摇；退格往后一缩、闭眼；选中候选跳一下、冒一颗星星；上屏跳得更高、冒三颗星星；切换中/英看向徽标，徽标荡开一圈；一口气打了很久，停下后伸个懒腰；连拍三下开心地跳（#10）
- 空闲小动作更少打扰：约 15–30 秒一个，期间状态条文字不变（打盹时显示“打盹中”）（#10）
- 中/英 徽标跟随 WebView2 等键盘焦点在别的线程的窗口（按代码推断，未实机验证；UWP 商店应用仍不支持）（#8）
- 全屏判断：盖住她所在整个屏幕的应用让她躲开；最大化、手动拉满或 FancyZones 铺满、标题栏可见的普通窗口不算（#8）
- 徽标和状态文字与候选条同字号、常规字重（#8）

**输入法**
- 候选条上的陶陶 64→72，也会跟着打字点头、跳、冒星星（#10）
- 陶陶只收到“按了哪类键”（按键 / 退格 / 选词 / 上屏），从不收到输入内容；动作种类用新的 `WM_CLAY_MASCOT_NUDGE` 消息发送，原报告编码不变，新旧版本输入法与陶陶可以混用（#10）

**仓库与安装包**
- Rust crate 移到 `crates/`，脚本移到 `scripts/` 并去掉 `-native` 后缀（`build-native.ps1` → `scripts\build.ps1` 等），文档移到 `docs/`（#9）
- 安装包里的 `README.md` 改为使用指南，另附 `DEVELOPMENT.md`（安装、升级、卸载）（#9）
- 新增 `CLAUDE.md`（#11）和本更新记录

**升级方式**
- 本版只改了输入法 DLL 和桌面陶陶，拼音服务的协议和词库没变，可以做成热更新包：
  ```powershell
  # 正在运行的拼音服务属于哪个版本（刚登录、还没打过中文时它没启动：先打几个中文字）：
  (Get-Process clay-rime-host).Path   # …\dist\native\<版本>\clay-rime-host.exe
  # 或者看正在用的安装包里的 BROKER-VERSION.txt；没有这个文件，就是那个安装包自己的版本
  .\scripts\build.ps1 -Version 0.3.3 -CompatibleBrokerVersion <上面的版本>
  .\scripts\verify.ps1 -Version 0.3.3 -Probe
  .\scripts\hot-update.ps1 -NewVersion 0.3.3   # 已打开的应用空闲后约 1 秒内换新；桌面陶陶同时换成新版本
  ```
- 以管理员身份运行的应用不跟随热更新，一直用热更新加载器旁边的 DLL，重开后也一样。
- 热更新会重启桌面陶陶并重新设为登录自启；之前用 `mascot.ps1 -Remove` 关掉的，更新后再运行一次 `-Remove`。
- 首次安装用 `.\scripts\install.ps1 -Version 0.3.3 -RequestElevation`（不带 `-CompatibleBrokerVersion` 构建）。
- 第一次用热更新时，之前已打开的应用需要重开一次（注册改为热更新加载器）；之后不用。
- 已经用过热更新的机器，以后只能继续用热更新，目前没有改拼音服务或词库的升级方式。不要运行 `upgrade.ps1`：它会先停掉拼音服务、重新部署词库，最后才在注册检查处拒绝。`switch-compatible-tip.ps1` 也会拒绝。
- Windows 上的旧检出更新后，原来根目录下的 `native-tip\` 等文件夹里可能剩下被忽略的 `target\` 构建缓存，可以删掉。

**2026-12-12 补测**　Windows 11 x64 已通过兼容包构建、文件校验和基础 COM 探测，并在已有安装上启用了热更新。对齐 Ollama 与翻译程序的端口后，ChatGPT 桌面端已验证中文上屏和两次 Ctrl+Enter 译英上屏。全新安装及已打开应用的自动换版仍待验证。详见[测试记录](TESTING.md)。

## 更早

0.3.2 及以前没有单独的更新记录：见 PR #2–#7 和 [PLAN.md](PLAN.md)。
