# 验证说明

## 0.3.3
在 Linux（Thor）上对合并后的 master 运行：

- 11 个 crate 的 Windows 目标 `cargo clippy --all-targets --locked` 全部通过，警告数与 0.3.3 改动前相同。只做类型检查，没有链接出 Windows 程序。
- Linux 上能运行的单元测试 40 个通过：desktop-mascot 31（含桌面陶陶、皮肤、陶陶消息编码、全屏判断）、rime-engine 2、translation-client 3、translation-worker 4。`native-tip` 自己的测试只能在 Windows 上运行，本版没有运行。
- 8 个 PowerShell 脚本解析无错误（未执行）。
- 候选条与桌面陶陶的静态图和打字动图逐帧抽查；渲染用 fontdue + Noto Sans CJK，字形边缘与 GDI 略有差别。
- 用 Linux 版 librime 1.17.0、Clay 的方案与词库，按拼音服务的调用顺序测试用户词频学习（数字选词、翻页选词、分段选词组成短语、多会话、关闭应用、强杀拼音服务、换新安装包）：都能记住。Windows 上没有测，用户反馈的“选词不记住”没有复现，见 KNOWN-ISSUES.md。

尚未验证：Windows 上构建与打包、安装与热更新、真实应用里的打字反应和大小菜单、中/英 徽标在商店应用与 WebView2 中跟随、全屏播放器的识别、高 DPI、新旧版本输入法与陶陶混用。

## 本机历史结果
0.2.8 兼容包构建通过 75 项单测、73 个包文件校验和基础 COM 探测。测试覆盖 F8 在无草稿时透传、草稿模式选词不提交，以及仅使用显式的 sibling broker 路径。切换注册后原 broker 未重启；这不等同应用级热替换，也不证明所有应用已加载新 DLL。早期 0.2.3 的服务路径拒绝仍是对不兼容升级的反例。

用户反馈中文和英文直输可用；中文测试宿主有实际中文已提交证据。真实应用 Ctrl+Enter 调用本地模型后英文最终上屏尚无完整独立验收。具体输入内容、进程日志和安装备份不上传仓库。

## 无注册测试
在 Windows x64 + Rust MSVC + Visual C++ Build Tools/Windows SDK 上逐个运行：

```powershell
$crates = 'translation-client','translation-worker','rime-engine','rime-client','rime-host','native-tip','tip-loader','desktop-mascot','registrar'
foreach ($crate in $crates) {
    cargo test --manifest-path "crates/$crate/Cargo.toml" --locked
    if ($LASTEXITCODE -ne 0) { throw "$crate tests failed" }
}
```

皮肤预览只验证外观；基础 COM 探测不注册、不激活系统 TIP，也不验证实际组合和翻译。

## 完整包构建前置
Rust 依赖按各 Cargo.lock 获取。仓库保留 Rime 数据、配置、头文件及许可证；不上传预编译 DLL、PDB、下载压缩包或静态库。须按 vendor/SOURCES.md 的精确官方版本和哈希取得 rime.dll，放到 vendor/rime/dist/lib/rime.dll 后再运行 `scripts\build.ps1`。当前尚缺自动化全新机器依赖恢复脚本，列为草稿 PR 未完成项。

## 合并/发布前
参见 [KNOWN-ISSUES.md](KNOWN-ISSUES.md)。至少补齐跨版本驻留进程升级回归、真实应用翻译提交、快捷键冲突处理和多 DPI 外观/性能验收；不以本页的历史结果代替新提交的测试。
