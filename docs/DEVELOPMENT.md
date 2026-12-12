# 开发与发布

架构、构建与校验、安装与升级、热更新和验证边界。所有脚本在仓库根目录的 PowerShell 里运行；构建产物在 `dist\native\<版本>`，安装备份在 `outputs\install-backups`，都不进仓库。

## 架构与数据

- `crates/native-tip`：Rust COM/TSF DLL，拥有组合范围、键事件、显示属性及透明候选条。
- `crates/rime-host` + `crates/rime-client`：当前用户专用本地管道，单个host统一打开学习词库，每个应用连接拥有独立Rime session。TIP不在应用进程里加载librime，避免跨应用LevelDB独占锁冲突。
- `crates/rime-engine`：官方librime窄C ABI；安装工具预部署简体全拼词库。
- `crates/translation-worker` + `crates/translation-client`：独立进程通过私有stdin/stdout调用本机Ollama，输入线程不等待模型推理；可取消、限长、超时；只有选中翻译时按 Ctrl+C 才写剪贴板。
- `crates/registrar`：显式系统注册、启用、卸载、COM探测、版本化DLL指针切换及回滚。
- `crates/tip-loader`：热更新加载器 `clay_tip_loader.dll`。注册在系统里的是它，它按 `HKCU\Software\ClayIME\HotTip` 加载当前版本的 `clay_tip.dll`（见下文“热更新”）。
- `crates/desktop-mascot`：桌面陶陶 `clay-mascot.exe`，每个用户会话一个独立进程。输入法只向它报告中/英和正在做什么，不发送输入内容。
- `crates/native-test-host`：启用 TSF 的验收用测试窗口，不是产品。`crates/legacy-panel`：早期浮窗实验，已归档（[LEGACY-FLOAT.md](LEGACY-FLOAT.md)）。

0.3.3 默认使用本机 `kaelri/hy-mt2:1.8b-q4_K_M` 和 `127.0.0.1:11434`。翻译程序仅接受回环地址，禁用代理和重定向。普通中英文输入不会发送翻译请求，输入法界面不保存翻译历史。Rime 在 `%LOCALAPPDATA%/ClayIME/rime` 保存配置、缓存和用户词频。

## 核对翻译程序

0.3.3 的 `clay-translate.exe` 使用 `crates/translation-worker/src/ollama.rs` 中的 `DEFAULT_ENDPOINT`。若 Windows 保留了默认端口，先选择可用的本机端口，将 Ollama 的 `OLLAMA_HOST` 和该常量的端口设为一致，重启 Ollama，再用新的包版本号构建。常量使用完整的 HTTP 地址，主机保持 `127.0.0.1`。

可在 PowerShell 中用以下命令查看应用加载过的 Clay DLL。将 `notepad` 换成目标进程名。热更新后旧 DLL 可能仍在内存中，若出现多个路径，结合 `diagnostics.log` 的 `loader_hot_update_applied` 事件核对版本。

```powershell
Get-Process -Name notepad -Module | Where-Object ModuleName -eq 'clay_tip.dll' | Select-Object FileName
```

在仓库根目录运行以下命令。将版本号换成目标应用加载的 `clay_tip.dll` 所在目录名。若有多个版本，逐个测试。示例仅发送固定测试句。

```powershell
$version = '0.3.3'
$worker = (Resolve-Path -LiteralPath ".\dist\native\$version\clay-translate.exe").Path
cargo run --locked --manifest-path crates/translation-client/Cargo.toml --example smoke -- "$worker"
```

输出 `translation=...` 后，再到目标应用里用 Ctrl+Enter 验证英文上屏。事件判据见[测试记录](TESTING.md)。

## 构建与校验

需要 Windows x64、Rust MSVC、Visual C++ Build Tools/Windows SDK。当前Rust隔离在项目 `.tools`，不改系统PATH。

```powershell
cd <your-checkout>\clay-ime
.\scripts\build.ps1 -Version 0.2.2
.\scripts\verify.ps1 -Version 0.2.2 -Probe
```

输出 `dist/native/0.2.2`，含DLL、统一拼音host、翻译worker、词库、控制器和注册器，携带SHA256文件清单与许可证。版本目录不可覆盖；修改后必须输出新版本。构建/校验本身不注册输入法；COM probe也不代表真实输入验收。

## 安装与升级

```powershell
# 首次安装：显式UAC许可，仅接受同一Windows账号的提升
.\scripts\install.ps1 -Version 0.2.2 -RequestElevation
# 已装0.2.1：关闭使用旧版输入法的应用后，保留profile并切换DLL路径
.\scripts\upgrade.ps1 -ExpectedOldVersion 0.2.1 -NewVersion 0.2.2
.\scripts\install.ps1 -Version 0.2.2 -Status
# 卸载本项目注册，不删除用户词库
.\scripts\install.ps1 -Version 0.2.2 -Uninstall -RequestElevation
```

安装涉及当前用户COM、需要管理员许可的TSF系统注册、当前用户启用列表；不替换微软拼音、不修改默认输入法。UAC必须由用户手动确认，不自动提权。新版先预部署并启动统一词库服务，避免首次在目标应用里编译词库。

`scripts\upgrade.ps1` 只用于当前注册的是完整安装包 `clay_tip.dll` 的机器：`.\scripts\install.ps1 -Version <已装版本> -Status` 显示的 “Current-user COM DLL” 是 `clay_tip.dll`，且所在目录里没有 `BROKER-VERSION.txt`；`-ExpectedOldVersion` 填那个安装包的版本。显示 `clay_tip_loader.dll`（用过热更新）时目前没有升级方式；切到兼容包的机器先回到完整包，见下面“复用现有拼音服务”一节。条件不满足时它可能在拒绝前已停掉拼音服务并重新部署词库。升级仅切换本项目HKCU DLL指针，备份在 `outputs/install-backups`；使用 `scripts\upgrade.ps1 -Rollback <该备份绝对路径>` 回滚。已加载的旧DLL不会瞬时升级，必须退出对应应用再打开，保留旧目录。旧版C ABI仍占用词库、旧host有活动session或服务路径不匹配时明确停止操作，不能删除LOCK文件、禁用学习或强杀其它应用来冒充成功。

卸载后如仍有活动session，需先关闭相关应用，再运行匹配包的 `clay-rime-control.exe --shutdown <host.exe绝对路径>`；不要把注册移除等同于全部运行进程已退出。

## 热更新：已打开的应用不用重启

只改了输入法 DLL（候选条、按键、翻译、动画）时：

```powershell
.\scripts\build.ps1 -Version 0.3.1 -CompatibleBrokerVersion 0.2.2
.\scripts\hot-update.ps1 -NewVersion 0.3.1
```

已经打开的应用约 1 秒内换成新版本；正在打字、翻译或显示卡片时等空闲再换，不会打断输入。不用关闭应用、不用重启电脑。回退：用旧版本号再运行一次 `scripts\hot-update.ps1`。每个应用换版本后会在 `%LOCALAPPDATA%\ClayIME\diagnostics.log` 记一行 `loader_hot_update_applied 0.3.0 -> 0.3.1`。

原理：注册的 DLL 换成固定的 `clay_tip_loader.dll`（热更新加载器）。它从 `HKCU\Software\ClayIME\HotTip` 读出当前要用的 `clay_tip.dll`，每秒检查一次版本号，空闲时在原线程里停用旧输入法、启用新输入法。

- 第一次运行 `scripts\hot-update.ps1` 会把注册切到加载器；在此之前已打开的应用还需要最后重启一次，之后的更新都不用。
- 新 DLL 加载失败时，应用继续用当前版本，不会失去输入法。
- 旧 DLL 不会从应用里卸载（DLL 正在用时卸载不安全），每次更新每个应用多占几 MB，应用退出后释放。
- 以管理员身份运行的应用不读当前用户的热更新指针，始终使用加载器所在包里的版本。
- 拼音服务（rime-host）协议或词库变了时不能热更新；用过热更新的机器目前也没有其它升级方式：不要运行 `scripts\upgrade.ps1`（它在拒绝前会停掉拼音服务并重新部署词库），`scripts\switch-compatible-tip.ps1` 也会拒绝。
- 桌面陶陶（`clay-mascot.exe`）同时换成新版本，位置和收起状态保留。

## 复用现有拼音服务的免注销升级

当变更仅涉及 TIP/界面/翻译且确认旧 broker 的协议、词库及候选行为兼容时，可构建兼容包：

```powershell
.\scripts\build.ps1 -Version 0.2.6 -CompatibleBrokerVersion 0.2.2
.\scripts\switch-compatible-tip.ps1 -ExpectedOldVersion 0.2.4 -NewVersion 0.2.6
```

这次从 PR 提交 `3db7db7` 构建；客户端的 broker 协议与 0.2.2 兼容，词库清单一致。安装前通过该版本客户端在独立会话查询了拼音候选，未提交文字。兼容包锁定具体 sibling 包并校验其清单，保留路径、SID 和协议校验，切换时不停止已运行的共享 broker。必须保留共享 broker 版本目录；此做法不适用于不兼容的协议或词库升级。一般安装/升级脚本会拒绝兼容包，避免误换共享 broker。之后要做完整升级：用切换时打印的回滚快照运行 `clay-registrar.exe --rollback-dll <快照>`，切换过多次的从最近一次起逐个回滚，直到 `install.ps1 -Status` 显示完整包的 `clay_tip.dll`。关闭应用后，如果正在运行的拼音服务（`(Get-Process clay-rime-host).Path`）不在那个完整包的目录里，先用它所在目录的 `clay-rime-control.exe --shutdown <那个 clay-rime-host.exe 的绝对路径>` 停掉它，再运行 `scripts\upgrade.ps1`，`-ExpectedOldVersion` 填那个完整包的版本。

新启动的应用进程加载新 TIP；已经驻留旧 DLL 的应用不会自动热替换，需要完整退出后重开该应用，但无需注销 Windows。不重新打开的 0.2.2 应用仍与原服务匹配；依赖其他路径的旧版本（如 0.2.4）不因本步骤变得兼容。

## 运行验证边界

这是开发测试版，不承诺全应用兼容。当前证据和未完成项见 [TESTING.md](TESTING.md) / [PLAN.md](PLAN.md)。独立 `crates/native-test-host` 是启用TSF的验收控件，明确不是产品输入面板；其截图、动画、单元测试或注册成功均不能替代真实中文/英文/翻译上屏证据。

ChatGPT 桌面端已完成中文提交和草稿译英提交。记事本、浏览器和 VS Code 仍需覆盖普通输入、候选、快捷键、选区漂移、取消、模型失败和密码/私密输入范围。首版仅面向 x64 桌面应用，x86、UWP/AppContainer、UI-less 及系统托盘按钮兼容性待验证。模型译文可能不准确，重要内容请检查。

依赖来源见 [vendor/SOURCES.md](../vendor/SOURCES.md)；官方预编译Rime含GPL-3.0 octagram插件，不能把整个发行包标为纯MIT/BSD。完整许可证随词库和包保留，公开分发时必须审查对应义务。

## 草稿开发与已知问题

当前项目按 Draft PR 维护，尚未达到稳定发布条件。旧 TIP 与新 broker 路径冲突已实际复现；不要仅强杀 broker 后宣称热更新成功。快捷键配置、应用兼容及字体视觉验收仍待完善。详见 [已知问题](KNOWN-ISSUES.md)。本机测试记录不等同远端 CI 通过。
