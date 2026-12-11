# 陶陶主题 / Clay Windows 原生输入法

Rust 编写的 Windows x64 TSF 输入法开发版。它注册为真正的系统输入服务，在原应用里产生拼音候选与组合，不需要另开输入面板。旧浮窗仅保留为历史实验，默认构建不会交付它。

## 正常中文、正常英文、按需翻译

| 操作 | 行为 |
| --- | --- |
| 默认中文 | **中文输入就是草稿**：空格/数字选词进入草稿（带下划线），可以分多段继续打；标点也进草稿。不调用模型 |
| Enter（有草稿时） | 草稿按原样上屏：已选中文 + 英文 + 未转换的拼音字母（`nihao` → nihao）。不调用模型 |
| Ctrl+Enter（有草稿时） | 整个草稿本机翻译，**只有英文上屏**。还没选词的拼音按整句首选转换，所以也可以一口气打完拼音直接 Ctrl+Enter。翻译中 Esc 停止并保留草稿 |
| 短按左/右 Shift | 中英文切换。**有草稿时草稿不结束**：之后打的英文直接写进同一个草稿，再按 Shift 回到中文继续打拼音。正在打的拼音切到英文时按字母保留。Shift 参与大写、符号或其它组合键时不切换 |
| Ctrl+Space | 中英文切换备用快捷方式（与 Shift 相同） |
| 英文模式（没有草稿） | 字母、数字、符号、编辑键和应用快捷键原样透传，不经过 Rime 或 Ollama |
| Esc | 翻译中：停止翻译、保留草稿。草稿里既有已选中文又有拼音时：只去掉拼音。否则取消本次输入 |
| 鼠标 | 点击候选直接选词；点击 ‹ › 或滚轮翻页；悬停有高亮。候选条不抢焦点 |
| - / =、PageUp / PageDown | 候选翻页 |

## 草稿：中英混输，最后决定输出

例：`wo ming tian yong` 空格 → 短按 Shift → `Python` → 短按 Shift → `xie dai ma` 空格。草稿是「我明天用Python写代码」。

- **Enter** → 中文原样上屏。
- **Ctrl+Enter** → 整句译成英文，只有英文上屏。
- 不想选词：一口气打 `womingtiansandiankaihui`，直接 Ctrl+Enter → "I have a meeting at 3 tomorrow."。

候选条第一格显示当前语言（中 / 英），底部提示下一步可以按什么。草稿未上屏时切换窗口、点击别处或切换输入法，草稿按原样保留在原处（拼音按字母），不会被删除；只有 Esc 会主动丢弃。

不再需要 F8 / Ctrl+Shift+F12 / Ctrl+Alt+E：草稿就是默认中文输入，这些键交还给应用。

可选设置（settings.json）：

- `"commit_on_select": true`：改回「选词立即上屏」的传统方式；只有正在打的拼音是草稿，Shift 先把拼音按字母上屏再切换。
- `"translate_typed": true`（需同时 `"commit_on_select": true`）：没有拼音时，Ctrl+Enter 翻译本输入法刚连续上屏的那段中文并替换为英文（会占用应用里的 Ctrl+Enter 发送，默认关闭）。

## 选中翻译（Ctrl+Alt+T）

与拼音输入无关的独立操作，中、英文模式都可用：

1. 在任意可编辑的地方选中一段文字（最多 2000 字）。
2. 按 **Ctrl+Alt+T**：卡片出现在选区下方，显示原文与“本地翻译中 · N 秒”。以中文为主的文字译成英文，以英文为主的译成中文。
3. 结果出来后：**Enter** 或点击卡片 → 用译文替换选中文字（可 Ctrl+Z 撤销）；**Ctrl+C** → 只复制译文；**Esc** → 关闭。继续打字会关闭卡片，按键照常输入。

确认前不改动文档。如果选区或其中的文字在等待期间变了，不会替换，只提示重新选中。密码框和私密输入框不会读取。

没有正在输入的内容时，Enter、空格、退格等按键始终交给应用。组合进行中如果用户点击别处/光标被移走，已输入内容按“中文 + 未转换拼音字母”原样保留，不会被删除；翻译结果返回时光标已移走，也只写回原组合位置。

翻译完成或取消后恢复用户最后选择的中/英模式。切换中/英不会结束草稿，也不会丢字。不会扫描已上屏正文并用退格替换。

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
{"animations": false, "mascot": false, "hints": false, "theme": "auto", "desktop_mascot": true}
```

- `hints: false`：去掉候选下方的按键提示行，变成更接近系统输入法的两行候选条（出错提示仍会显示）。
- `theme`：`auto`（默认，跟随 Windows“应用模式”的深浅色）、`light` 或 `dark`。

动画预览在 `assets/previews/english-mode-animation.gif`，透明源图与提示词说明在 `assets/README.md`。预览只验证皮肤，不证明系统输入链已通过。

### 桌面陶陶

桌面陶陶是独立的小程序 `clay-mascot.exe`，安装或热更新时启动，之后每次登录 Windows 自动出现，**一直待在桌面上**，不依赖当前用的是哪个应用或输入法。默认在屏幕右下角，趴在一条状态条上：

- 状态条左边是 **中/英** 徽标，右边写着正在做什么：中文输入 / 英文输入 / 草稿中 / 翻译中 3s / 已上屏 / 翻译失败。不显示任何输入内容。
- 打字时：每个键轻轻一跳；翻译时抱着回车键冒“…”；英文上屏时挥手。
- **空闲时自己做小动作**，每隔几秒换一个：挥手打招呼、蹦一蹦、左右晃、看看那边、想事情（冒“?”）、哼歌（飘音符）、伸懒腰；闲久了会打个盹（冒“z”），醒来先伸个懒腰。一打字就停下来看你打。
- **点 中/英 徽标**：切换前台应用里陶陶输入法的中英文（与短按 Shift 相同，草稿不会结束）。
- **点陶陶**：她会挥手。**拖动**：放到任意位置，下次登录还在那里。
- 悬停时左上角的 **–**：收起成小头像；点头像展开。
- **右键**：收起/展开、安静模式（不做小动作）、全屏时也显示、退出（下次登录再出现）。
- 她始终在所有窗口上面，**最大化的窗口也挡不住她**（任务栏自动隐藏或多显示器时也一样）。只有她所在屏幕上真正全屏的应用（视频全屏、播放器独占全屏、浏览器 F11、游戏、幻灯片放映）会让她暂时躲开，退出全屏后回来；右键勾选“全屏时也显示”则从不躲开。从不抢焦点。

```powershell
.\mascot-native.ps1 -Version 0.3.2     # 立即启动并设为登录自启（会替换正在运行的旧版本）
.\mascot-native.ps1 -Remove            # 关闭并取消登录自启
```

`settings.json` 里 `"desktop_mascot": false` 可彻底关闭（程序启动后直接退出，输入法也不再发送状态）；系统“关闭动画效果”或 `"animations": false` 时她安静待着不做小动作。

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


### 热更新：已打开的应用不用重启

只改了输入法 DLL（候选条、按键、翻译、动画）时：

```powershell
.\build-native.ps1 -Version 0.3.1 -CompatibleBrokerVersion 0.2.2
.\hot-update-native.ps1 -NewVersion 0.3.1
```

已经打开的应用约 1 秒内换成新版本；正在打字、翻译或显示卡片时等空闲再换，不会打断输入。不用关闭应用、不用重启电脑。回退：用旧版本号再运行一次 `hot-update-native.ps1`。每个应用换版本后会在 `%LOCALAPPDATA%\ClayIME\diagnostics.log` 记一行 `loader_hot_update_applied 0.3.0 -> 0.3.1`。

原理：注册的 DLL 换成固定的 `clay_tip_loader.dll`（热更新加载器）。它从 `HKCU\Software\ClayIME\HotTip` 读出当前要用的 `clay_tip.dll`，每秒检查一次版本号，空闲时在原线程里停用旧输入法、启用新输入法。

- 第一次运行 `hot-update-native.ps1` 会把注册切到加载器；在此之前已打开的应用还需要最后重启一次，之后的更新都不用。
- 新 DLL 加载失败时，应用继续用当前版本，不会失去输入法。
- 旧 DLL 不会从应用里卸载（DLL 正在用时卸载不安全），每次更新每个应用多占几 MB，应用退出后释放。
- 以管理员身份运行的应用不读当前用户的热更新指针，始终使用加载器所在包里的版本。
- 拼音服务（rime-host）协议或词库变了时不能热更新，仍按下面的兼容升级或完整升级流程。
- 桌面陶陶（`clay-mascot.exe`）同时换成新版本，位置和收起状态保留。

### 复用现有拼音服务的免注销升级

当变更仅涉及 TIP/界面/翻译且确认旧 broker 的协议、词库及候选行为兼容时，可构建兼容包：

```powershell
.\build-native.ps1 -Version 0.2.6 -CompatibleBrokerVersion 0.2.2
.\switch-compatible-tip.ps1 -ExpectedOldVersion 0.2.4 -NewVersion 0.2.6
```

这次从 PR 提交 `3db7db7` 构建；客户端的 broker 协议与 0.2.2 兼容，词库清单一致。安装前通过该版本客户端在独立会话查询了拼音候选，未提交文字。兼容包锁定具体 sibling 包并校验其清单，保留路径、SID 和协议校验，切换时不停止已运行的共享 broker。必须保留共享 broker 版本目录；此做法不适用于不兼容的协议或词库升级。一般安装/升级脚本会拒绝兼容包，避免误换共享 broker。

新启动的应用进程加载新 TIP；已经驻留旧 DLL 的应用不会自动热替换，需要完整退出后重开该应用，但无需注销 Windows。不重新打开的 0.2.2 应用仍与原服务匹配；依赖其他路径的旧版本（如 0.2.4）不因本步骤变得兼容。
