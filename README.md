<p align="center">
  <img src="assets/mascot/taotao-success-wave-v1.png" width="240" alt="陶陶">
</p>

<h1 align="center">陶陶主题 / Clay 输入法</h1>

<p align="center">
  Rust 编写的 Windows x64 原生 TSF 输入法：Rime 拼音、本机 Ollama 翻译，还有一直待在桌面上的陶陶。
</p>

> [!NOTE]
> 0.3.3 仍处于开发测试阶段。在 Windows 11 x64 的 ChatGPT 桌面端，已验证中文上屏和 Ctrl+Enter 草稿译英上屏。此次实测使用了适配本机 Ollama 端口的翻译程序。详见[测试记录](docs/TESTING.md)和[已知问题](docs/KNOWN-ISSUES.md)。

## 看看陶陶

<p align="center">
  <img src="assets/previews/looks-chibi.gif" alt="六位手绘 Q 版女生同时表演招牌动作，随后回应摸头">
</p>

<p align="center">
  <img src="assets/previews/looks-reactions.gif" alt="六位女生落地、害羞和开心的小表情">
</p>

<p align="center">
  <img src="assets/previews/paper-ink-actions.gif" alt="素纸与墨夜主题下，原版陶陶挥手、比心、跳跃和吹泡泡">
</p>

[九位二次元女生](assets/previews/looks-story-cast.png)各有一段招牌动作。长按后松开，看[花火点灯、晴葵拍照、墨糖变出黑猫](assets/previews/looks-stories.gif)，或看[青瓷画锦鲤、琥珀找宝藏、汐音唱歌](assets/previews/looks-voyage.gif)。

动图由桌面陶陶的绘制代码导出，只展示外观和动作，不代表真实应用里的输入已验证。更多形象见[薄荷、星燃等六位女生](assets/previews/looks-portraits.gif)、[六套换装](assets/previews/looks-wardrobe.gif)和[星燃、澜汐与小棉芯](assets/previews/looks-show.gif)。

## 功能

- **真正的系统输入法**：注册为 Windows 输入服务，在原应用里出拼音候选，不另开面板；不替换微软拼音，不改默认输入法。
- **中文默认就是草稿**：选词先留在草稿里，Enter 原样上屏，Ctrl+Enter 整句译成英文上屏，Ctrl+Shift+Enter 译成日文；短按 Shift 在同一个草稿里中英混输。
- **选中翻译**：选中文字按 Ctrl+Alt+T 中英互译，按 Ctrl+Alt+Shift+T 译成日文，本机翻译后 Enter 替换、Ctrl+C 复制。
- **只用本机模型**：通过 `127.0.0.1` 上的 Ollama 翻译；普通中文、英文输入从不调用模型。
- **热更新**：已启用加载器的普通应用会在输入空闲时检查新版本。首次启用后请重开已打开的应用。管理员应用使用加载器所在包的版本。
- **桌面陶陶** 会显示中/英和输入状态。默认情况下，[候选条、翻译卡片和桌面状态条随角色换色](assets/previews/looks-linked.png)，明暗跟随 Windows。右键可调大小、[固定主题](docs/GUIDE.md#选择主题)，也可以让她[比心或吹泡泡](assets/previews/paper-ink-actions.gif)。
- **角色主题** 将发饰和道具画在角色下方，候选高亮和卡片渐变也会随角色变化。查看[玩偶的 14 组配色](assets/previews/looks-theme-dolls.png)和[二次元角色的 15 组配色](assets/previews/looks-theme-portraits.png)。
- **[陶陶形象](docs/GUIDE.md#选择陶陶形象)** 可在 15 位二次元女生与 14 款陶陶玩偶之间切换。长按后松开看[星航少女倒数升空、小画师画向日葵](assets/previews/looks-chibi.gif)。拖动松手、反复摸头和连拍四下还能看到[各自的小表情和动作](assets/previews/looks-reactions.gif)。
- **[陪你敲键](assets/previews/looks-typing.gif)** 连续输入时，陶陶会拿出小键盘，左右键帽轮流亮起。选词时空格键轻亮，中文上屏后，[每位桌面角色会轮流做两种上屏动作](assets/previews/looks-confirm.gif)。接着打字时，她会优先陪你敲键。29 款形象都增加了敲键、休息和鼓励姿势，可对照查看[九位新角色](assets/previews/looks-desk.png)和[原有 20 款](assets/previews/looks-desk-classics.png)。

## 快速开始

需要 Windows x64、Rust（MSVC）、Visual C++ Build Tools / Windows SDK，以及按 [vendor/SOURCES.md](vendor/SOURCES.md) 取得、放到 `vendor/rime/dist/lib/rime.dll` 的 Rime。在仓库根目录的 PowerShell 里：

```powershell
.\scripts\build.ps1 -Version 0.3.0                      # 构建到 dist\native\0.3.0
.\scripts\verify.ps1 -Version 0.3.0 -Probe              # 校验文件清单与 COM 注册入口
.\scripts\install.ps1 -Version 0.3.0 -RequestElevation  # 首次安装（需要手动确认 UAC）
```

之后只改了输入法时用热更新，已打开的应用不用重启（第一次热更新时需重开一次）：

```powershell
.\scripts\build.ps1 -Version 0.3.1 -CompatibleBrokerVersion 0.3.0
.\scripts\hot-update.ps1 -NewVersion 0.3.1
```

升级、回滚、卸载和兼容升级见 [开发与发布](docs/DEVELOPMENT.md)。

## 文档

| 文档 | 内容 |
| --- | --- |
| [使用说明](docs/使用说明.txt) | 一页纸的简明说明 |
| [使用指南](docs/GUIDE.md) | 按键、草稿、选中翻译、外观设置、桌面陶陶 |
| [开发与发布](docs/DEVELOPMENT.md) | 架构、构建与校验、安装与升级、热更新、验证边界 |
| [已知问题](docs/KNOWN-ISSUES.md) | 发布前必须解决的问题 |
| [测试记录](docs/TESTING.md) | 已运行的检查与尚未覆盖的范围 |
| [更新记录](docs/CHANGELOG.md) | 每个版本改了什么、怎么升级 |
| [实施计划](docs/PLAN.md) · [TSF 设计](docs/TSF-PLAN.md) | 计划与设计 |

## 目录结构

```text
crates/
  native-tip/           输入法本体 clay_tip.dll：TSF、候选条、草稿与翻译
  tip-loader/           热更新加载器 clay_tip_loader.dll
  desktop-mascot/       桌面陶陶 clay-mascot.exe
  rime-engine/          librime 封装与词库预部署
  rime-host/            每个用户共享的拼音服务
  rime-client/          拼音服务客户端与控制工具
  translation-worker/   本机 Ollama 翻译进程
  translation-client/   翻译进程客户端
  registrar/            注册、启用、回滚与热更新指针
  native-test-host/     TSF 验收用测试窗口（不是产品）
  legacy-panel/         早期浮窗实验（已归档）
scripts/                构建、校验、安装、升级、热更新、桌面陶陶
docs/                   使用与开发文档
assets/                 陶陶素材与预览
vendor/                 Rime 方案、词库与第三方许可证
```

构建产物在 `dist/`，安装备份在 `outputs/`，都不进仓库。

## 第三方组件

第三方组件来源与许可证见 [vendor/SOURCES.md](vendor/SOURCES.md)。官方预编译 Rime 含 GPL-3.0 的 octagram 插件，公开分发前必须审查对应义务。陶陶是原创角色；本项目不是 Claude / Anthropic 官方产品，也不调用 Claude API。
