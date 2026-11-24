# 验证说明

## 本机历史结果
最近 0.2.3 构建中七个组件单测共 50 项通过；72 个发行包文件校验和基础 COM probe 通过。升级后曾在真实应用触发服务路径拒绝，安装已回滚 0.2.2，不能将成功构建解释为稳定升级成功。

用户反馈中文和英文直输可用；中文测试宿主有实际中文已提交证据。真实应用 Ctrl+Enter 调用本地模型后英文最终上屏尚无完整独立验收。具体输入内容、进程日志和安装备份不上传仓库。

## 无注册测试
在 Windows x64 + Rust MSVC + Visual C++ Build Tools/Windows SDK 上逐个运行：

```powershell
$crates = 'translation-client','translation-worker','rime-engine','rime-client','rime-host','native-tip','registrar'
foreach ($crate in $crates) {
    cargo test --manifest-path "$crate/Cargo.toml" --locked
    if ($LASTEXITCODE -ne 0) { throw "$crate tests failed" }
}
```

皮肤预览只验证外观；基础 COM 探测不注册、不激活系统 TIP，也不验证实际组合和翻译。

## 完整包构建前置
Rust 依赖按各 Cargo.lock 获取。仓库保留 Rime 数据、配置、头文件及许可证；不上传预编译 DLL、PDB、下载压缩包或静态库。须按 vendor/SOURCES.md 的精确官方版本和哈希取得 rime.dll，放到 vendor/rime/dist/lib/rime.dll 后再运行 build-native.ps1。当前尚缺自动化全新机器依赖恢复脚本，列为草稿 PR 未完成项。

## 合并/发布前
参见 KNOWN-ISSUES.md。至少补齐跨版本驻留进程升级回归、真实应用翻译提交、快捷键冲突处理和多 DPI 外观/性能验收；不以本页的历史结果代替新提交的测试。
