# 更新记录

版本号即安装包目录名（`dist\native\<版本>`），由 `scripts\build.ps1 -Version` 指定；安装包只在 Windows 上构建，不随仓库提交。

## 0.3.3 · 2026-12-11

**桌面陶陶**
- 变大一号：右键菜单新增“大小”（小 / 中 / 大），默认“中”，比原来大 25%；改大小时右下角位置不变，下次登录保留（#10）
- 打字时跟着动：按键点头、左右交替摇；退格往后一缩、闭眼；选中候选跳一下、冒一颗星星；上屏跳得更高、冒三颗星星；切换中/英看向徽标，徽标荡开一圈；一口气打了很久，停下后伸个懒腰；连拍三下开心地跳（#10）
- 空闲小动作更少打扰：约 15–30 秒一个，期间状态条文字不变（#10）
- 中/英 徽标跟随商店应用、WebView2 等焦点在别的线程的应用；切到英文模式的这类应用也会跟上（#8）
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
  # 正在运行的拼音服务属于哪个版本：
  (Get-Process clay-rime-host).Path   # …\dist\native\<版本>\clay-rime-host.exe
  .\scripts\build.ps1 -Version 0.3.3 -CompatibleBrokerVersion <上面的版本>
  .\scripts\verify.ps1 -Version 0.3.3 -Probe
  .\scripts\hot-update.ps1 -NewVersion 0.3.3   # 已打开的应用约 1 秒内换新；桌面陶陶同时换成新版本
  ```
- 首次安装用 `.\scripts\install.ps1 -Version 0.3.3 -RequestElevation`（不带 `-CompatibleBrokerVersion` 构建）。
- 第一次用热更新时，之前已打开的应用需要重开一次（注册改为热更新加载器）；之后不用。
- 已经用过热更新的机器，`upgrade.ps1`、`switch-compatible-tip.ps1` 会拒绝执行，继续用热更新。
- Windows 上的旧检出更新后，原来根目录下的 `native-tip\` 等文件夹里可能剩下被忽略的 `target\` 构建缓存，可以删掉。

**验证范围**：见 [TESTING.md](TESTING.md)。本版还没有在 Windows 上构建、安装或实际打字验证。

## 更早

0.3.2 及以前没有单独的更新记录：见 PR #2–#7 和 [PLAN.md](PLAN.md)。
