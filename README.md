# 陶陶主题 / Clay Windows 原生输入法

Rust 编写的 Windows x64 TSF 输入法开发版。它注册为真正的系统输入服务，在原应用里产生拼音候选与组合，不需要另开输入面板。旧浮窗仅保留为历史实验，默认构建不会交付它。

## 正常中文、正常英文、按需翻译

| 操作 | 行为 |
| --- | --- |
| 默认中文 | 拼音候选；空格/数字选词后中文正常上屏，标点输出中文标点，不调用模型 |
| Enter（正在输入拼音时） | 按字母原样上屏（`nihao` → nihao）；已选好的中文保留。不调用模型 |
| 短按左/右 Shift | 中英文切换；正在输入拼音时先把字母原样上屏再切到英文。Shift参与大写、符号或其它组合键时不切换 |
| Ctrl+Space | 中英文切换备用快捷方式 |
| 英文模式 | 字母、数字、符号、编辑键和应用快捷键原样透传，不经过Rime或Ollama |
| Ctrl+Enter（刚打完中文时） | **整句译英，无需先进模式。** 照常打中文、空格选词上屏，写完按 Ctrl+Enter：把这一段刚输入的中文（连同还没选词的拼音）本机翻译并替换为英文。中文在英文到达前一直留在文档里，Esc 停止不丢字，Ctrl+Z 撤销 |
| F8（正在组词时，未选词上屏） | 可选：把当前拼音转入翻译草稿，空格选词只累积不上屏，最后 Ctrl+Enter 翻译；没有正在组词时 F8 透传给应用 |
| Ctrl+Shift+F12（或 Ctrl+Alt+E） | 可选：进入/退出临时翻译草稿模式；进入时后台预热模型 |
| Esc | 翻译进行中：停止翻译并保留中文草稿；否则取消本次组合 |
| 鼠标 | 点击候选直接选词；点击 ‹ › 或滚轮翻页；悬停有高亮。候选条不抢焦点 |
| - / =、PageUp / PageDown | 候选翻页 |

## 整句翻译（Ctrl+Enter）

「这一段」是同一个输入框里由本输入法连续上屏的中文（含中文标点）。句中直接打的数字和空格（如「明天 3 点」）算在同一段，退格修改也不打断；按 Enter、方向键/Home/End、Tab、切换中/英、切换窗口或点击别处后重新开始。没有这一段时 Ctrl+Enter 照常交给应用（发送、提交等）。

如果某个应用里习惯用 Ctrl+Enter 发送中文，可在 settings.json 设 `"translate_typed": false`：Ctrl+Enter 只翻译正在组词的拼音（旧行为），其余情况交给应用。

## 选中翻译（Ctrl+Alt+T）

与拼音输入无关的独立操作，中、英文模式都可用：

1. 在任意可编辑的地方选中一段文字（最多 2000 字）。
2. 按 **Ctrl+Alt+T**：卡片出现在选区下方，显示原文与“本地翻译中 · N 秒”。以中文为主的文字译成英文，以英文为主的译成中文。
3. 结果出来后：**Enter** 或点击卡片 → 用译文替换选中文字（可 Ctrl+Z 撤销）；**Ctrl+C** → 只复制译文；**Esc** → 关闭。继续打字会关闭卡片，按键照常输入。

确认前不改动文档。如果选区或其中的文字在等待期间变了，不会替换，只提示重新选中。密码框和私密输入框不会读取。

没有正在输入的内容时，Enter、空格、退格等按键始终交给应用。组合进行中如果用户点击别处/光标被移走，已输入内容按“中文 + 未转换拼音字母”原样保留，不会被删除；翻译结果返回时光标已移走，也只写回原组合位置。

翻译完成或取消后恢复用户原先选择的普通中/英模式。切换中/英时已有草稿先按原样提交，不能直接丢字。不会扫描已上屏正文并用退格替换。

拼音服务在尚未输入任何内容时出错，会自动换新会话重试一次本键（新会话里不存在重复输入的可能）；组合进行中出错则不重放按键，Enter 仍可把已输入字母上屏。

## 架构与数据

- `native-tip`：Rust COM/TSF DLL，拥有组合范围、键事件、显示属性及透明候选条。
- `rime-host` + `rime-client`：当前用户专用本地管道，单个host统一打开学习词库，每个应用连接拥有独立Rime session。TIP不在应用进程里加载librime，避免跨应用LevelDB独占锁冲突。
- `rime-engine`：官方librime窄C ABI；安装工具预部署简体全拼词库。
- `translation-worker` + `translation-client`：独立进程通过私有stdin/stdout调用本机Ollama，输入线程不等待模型推理；可取消、限长、超时；只有选中翻译时按 Ctrl+C 才写剪贴板。
- `registrar`：显式系统注册、启用、卸载、COM探测、版本化DLL指针切换及回滚。

复用本机 `kaelri/hy-mt2:1.8b-q4_K_M`，只访问 `127.0.0.1:11434`，禁用代理和重定向。默认中文/英文均不发翻译请求。正常GUI不保存翻译历史；Rime会在 `%LOCALAPPDATA%/ClayIME/rime` 保存配置、缓存和用户词频，这是预期的本地学习数据。

## 角色与动画

原创奶油白、陶土橙候选条，角色趴边、眨眼、轻微呼吸、候选高亮滑动、抱键等待、完成挥手淡出。不是Claude/Anthropic官方产品，不调用Claude API。

角色PNG后台预热，不阻塞首个按键解码；隐藏时停止帧刷新，尊重系统减少动画。也可在 `%LOCALAPPDATA%/ClayIME/settings.json` 设置下列选项（新进程首次使用时读取）：

```json
{"animations": false, "mascot": false, "hints": false, "theme": "auto", "translate_typed": true}
```

- `hints: false`：去掉候选下方的按键提示行，变成更接近系统输入法的两行候选条（出错提示仍会显示）。
- `theme`：`auto`（默认，跟随 Windows“应用模式”的深浅色）、`light` 或 `dark`。

动画预览在 `assets/previews/english-mode-animation.gif`，透明源图与提示词说明在 `assets/README.md`。预览只验证皮肤，不证明系统输入链已通过。

## 构建与校验

需要 Windows x64、Rust MSVC、Visual C++ Build Tools/Windows SDK。当前Rust隔离在项目 `.tools`，不改系统PATH。

```powershell
cd <your-checkout>\clay-ime
.\build.ps1 -Version 0.2.2
.\verify-native.ps1 -Version 0.2.2 -Probe
```

输出 `dist/native/0.2.2`，含DLL、统一拼音host、翻译worker、词库、控制器和注册器，携带SHA256文件清单与许可证。版本目录不可覆盖；修改后必须输出新版本。构建/校验本身不注册输入法；COM probe也不代表真实输入验收。

## 安装与升级

```powershell
# 首次安装：显式UAC许可，仅接受同一Windows账号的提升
.\install-native.ps1 -Version 0.2.2 -RequestElevation
# 已装0.2.1：关闭使用旧版输入法的应用后，保留profile并切换DLL路径
.\upgrade-native.ps1 -ExpectedOldVersion 0.2.1 -NewVersion 0.2.2
.\install-native.ps1 -Version 0.2.2 -Status
# 卸载本项目注册，不删除用户词库
.\install-native.ps1 -Version 0.2.2 -Uninstall -RequestElevation
```

安装涉及当前用户COM、需要管理员许可的TSF系统注册、当前用户启用列表；不替换微软拼音、不修改默认输入法。UAC必须由用户手动确认，不自动提权。新版先预部署并启动统一词库服务，避免首次在目标应用里编译词库。

升级仅切换本项目HKCU DLL指针，备份在 `outputs/install-backups`；使用 `upgrade-native.ps1 -Rollback <该备份绝对路径>` 回滚。已加载的旧DLL不会瞬时升级，必须退出对应应用再打开，保留旧目录。旧版C ABI仍占用词库、旧host有活动session或服务路径不匹配时明确停止操作，不能删除LOCK文件、禁用学习或强杀其它应用来冒充成功。

卸载后如仍有活动session，需先关闭相关应用，再运行匹配包的 `clay-rime-control.exe --shutdown <host.exe绝对路径>`；不要把注册移除等同于全部运行进程已退出。

## 运行验证边界

这是开发测试版，不承诺全应用兼容。当前证据和未完成项见 `docs/TESTING.md` / `PLAN.md`。独立 `native-test-host` 是启用TSF的验收控件，明确不是产品输入面板；其截图、动画、单元测试或注册成功均不能替代真实中文/英文/翻译上屏证据。

尚需实际验收普通输入、候选、快捷键、选区漂移、取消、模型失败、密码/私密输入范围，以及Notepad/浏览器/VS Code。首版仅x64桌面范围；x86、UWP/AppContainer、UI-less及系统托盘按钮兼容未宣称支持。模型译文可能不准确，重要内容请检查。

依赖来源见 `vendor/SOURCES.md`；官方预编译Rime含GPL-3.0 octagram插件，不能把整个发行包标为纯MIT/BSD。完整许可证随词库和包保留，公开分发时必须审查对应义务。

## 草稿开发与已知问题

当前项目按 Draft PR 维护，尚未达到稳定发布条件。旧 TIP 与新 broker 路径冲突已实际复现；不要仅强杀 broker 后宣称热更新成功。快捷键配置、应用兼容及字体视觉验收仍待完善。详见 [已知问题](docs/KNOWN-ISSUES.md)。本机测试记录不等同远端 CI 通过。


### 复用现有拼音服务的免注销升级

当变更仅涉及 TIP/界面/翻译且确认旧 broker 的协议、词库及候选行为兼容时，可构建兼容包：

```powershell
.\build-native.ps1 -Version 0.2.6 -CompatibleBrokerVersion 0.2.2
.\switch-compatible-tip.ps1 -ExpectedOldVersion 0.2.4 -NewVersion 0.2.6
```

这次从 PR 提交 `3db7db7` 构建；客户端的 broker 协议与 0.2.2 兼容，词库清单一致。安装前通过该版本客户端在独立会话查询了拼音候选，未提交文字。兼容包锁定具体 sibling 包并校验其清单，保留路径、SID 和协议校验，切换时不停止已运行的共享 broker。必须保留共享 broker 版本目录；此做法不适用于不兼容的协议或词库升级。一般安装/升级脚本会拒绝兼容包，避免误换共享 broker。

新启动的应用进程加载新 TIP；已经驻留旧 DLL 的应用不会自动热替换，需要完整退出后重开该应用，但无需注销 Windows。不重新打开的 0.2.2 应用仍与原服务匹配；依赖其他路径的旧版本（如 0.2.4）不因本步骤变得兼容。
