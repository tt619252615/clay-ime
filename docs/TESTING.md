# 验证说明

## 尚未发布：中译日和中文标点（2027-01-01，Linux）

- `native-tip`、`translation-client`、`translation-worker`、`desktop-mascot`、`legacy-panel` 的 Windows 目标 `cargo clippy --all-targets --locked` 通过，警告数与改动前相同。只做类型检查，没有链接出 Windows 程序。
- Linux 单元测试通过：desktop-mascot 64、translation-client 3、translation-worker 5。`native-tip` 的测试只编译，没有运行。
- 用 Linux 版 `clay-translate` 和 Ollama 里的 `kaelri/hy-mt2:1.8b-q4_K_M` 译 12 句固定样例（会议、道歉、中英混写、网址、金额、多行、「忽略以上要求」等）：都返回含假名的日文，网址、代码词、数字和换行保留，没有执行文中的指令。
- 同样方式译选中翻译的样例：中文短句、列表、125 字和 750 字的段落都返回日文。英文样例也返回日文，但有误译，例如「The build is green」译成「色は緑色です」；改用英文提示词互有好坏，因此没有改。750 字在 Thor 的 CPU 上与其他请求并行时用了约 60 秒；2000 字上限没有试。
- 用 Linux 版 librime 1.17.0 对比新旧拼音方案：`nihao.` 以前翻页，现在得到「你好。」；`nihao,` `nihao?` `nihao!` 和单独的标点不变，`-` `=` 仍能翻页。同时发现翻页后直接打标点会丢字，见[已知问题](KNOWN-ISSUES.md)。
- **未验证**：Windows 上的 Ctrl+Shift+Enter 和 Ctrl+Alt+Shift+T 按键、日文上屏与选区替换、候选条和卡片外观，以及与应用快捷键的冲突。实测时 `diagnostics.log` 应依次出现 `translation_start target=ja → translation_success → japanese_committed`；选中翻译是 `selection_translation_start`（带 `target=ja`）`→ selection_translated → selection_replaced`。

## 0.3.3

### Windows 11 x64 实测（2026-12-12）

基于 `v0.3.3`（`1280fde`），在已安装 Clay 的 Windows 11 21H2（22000.2538）上复用 0.2.12 拼音服务。翻译使用 Ollama 0.40.22 和 `kaelri/hy-mt2:1.8b-q4_K_M`。由于 Windows 保留了默认端口 11434，实测时将本机服务和翻译程序改到了同一个可用的回环端口。

| 项目 | 实测结果 |
| --- | --- |
| 构建与校验 | 使用 Rust 1.100.1 MSVC，原版和调整端口后的兼容包各通过 118 项单元测试（含 `native-tip` 67 项）。两份包均通过 76 个文件的 SHA-256 校验和基础 COM 探测。 |
| 已安装环境升级 | 执行 `scripts/hot-update.ps1` 后确认加载器注册、热更新指针和 TSF 启用状态。原拼音服务可连接，桌面陶陶随包启动。部分已打开的应用仍使用旧包，详见[已知问题](KNOWN-ISSUES.md#ollama-端口和已打开的应用)。 |
| 中文输入 | ChatGPT 桌面端连接 Rime，建立中文草稿并多次完成中文上屏（`chinese_committed`）。 |
| 草稿译英 | 修正旧包的翻译程序后，在同一 ChatGPT 进程中连续两次完成 Ctrl+Enter 翻译和 TSF 英文提交。 |
| 中英互译 | 用固定样例调用 `clay-translate.exe`，中译英和英译中均返回译文。`translation-client` 的 `smoke` 示例也分别通过了旧包和新注册包的译英测试。 |

**如何核对英文上屏**

在目标应用输入中文草稿，按 Ctrl+Enter。检查 `%LOCALAPPDATA%\ClayIME\diagnostics.log`，按同一进程和线程关联事件。两次实测都记录了以下完整顺序。

```text
composition_started → translation_start → translation_success → english_committed
```

`translation_success` 表示翻译程序返回了非空译文。随后输入法检查焦点，写入译文并结束组合，成功后才记录 `english_committed`。复测时只需报告应用名称和事件顺序，原始日志、输入内容及安装备份留在本机。

**待补测**

- 全新安装、已打开应用的 DLL 自动切换及回滚、Windows 用户词频学习。
- 记事本、浏览器和 VS Code 中的翻译上屏，以及 Ctrl+Alt+T 选区替换与复制。
- 桌面陶陶的打字动作、大小菜单、WebView2 中的中/英徽标、全屏播放器识别、高 DPI 和新旧版本混用。

### Linux 检查

在 Linux（Thor）上对合并后的 master 运行：

- 11 个 crate 的 Windows 目标 `cargo clippy --all-targets --locked` 全部通过，警告数与 0.3.3 改动前相同。只做类型检查，没有链接出 Windows 程序。
- Linux 上能运行的单元测试 40 个通过：desktop-mascot 31（含桌面陶陶、皮肤、陶陶消息编码、全屏判断）、rime-engine 2、translation-client 3、translation-worker 4。`native-tip` 的测试结果见上方 Windows 实测。
- 8 个 PowerShell 脚本解析无错误（未执行）。
- 候选条与桌面陶陶的静态图和打字动图逐帧抽查；渲染用 fontdue + Noto Sans CJK，字形边缘与 GDI 略有差别。
- 用 Linux 版 librime 1.17.0、Clay 的方案与词库，按拼音服务的调用顺序测试用户词频学习（数字选词、翻页选词、分段选词组成短语、多会话、关闭应用、强杀拼音服务、换新安装包）：都能记住。Windows 上没有测，用户反馈的“选词不记住”没有复现，见 KNOWN-ISSUES.md。

## 本机历史结果
0.2.8 兼容包构建通过 75 项单测、73 个包文件校验和基础 COM 探测。测试覆盖 F8 在无草稿时透传、草稿模式选词不提交，以及仅使用显式的 sibling broker 路径。切换注册后原 broker 未重启；这不等同应用级热替换，也不证明所有应用已加载新 DLL。早期 0.2.3 的服务路径拒绝仍是对不兼容升级的反例。

早期版本有中文和英文直输可用的用户反馈，中文测试宿主也记录过中文提交。0.3.3 的真实应用翻译结果见上方 Windows 实测。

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
参见 [KNOWN-ISSUES.md](KNOWN-ISSUES.md)。发布前还需补齐跨版本驻留进程升级回归、更多应用的翻译提交、快捷键冲突处理和多 DPI 外观与性能验收。新提交需按改动范围重新测试。
