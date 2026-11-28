# Clay / 言译

Rust + egui 的 Windows 本地中文→英文输入辅助工具。暖白、陶土橙、留白排版；原创设计，非 Claude / Anthropic 官方产品，也不调用 Claude API。

## 当前版本的真实边界

这是 **快捷输入浮窗，不是注册到 Windows 语言栏的 TSF 输入法**。中文输入继续使用你的微软拼音等系统输入法。最终 TSF 版本仍在计划中，见 [PLAN.md](PLAN.md) 和 [TSF-PLAN.md](TSF-PLAN.md)。

## 使用

1. 保持 Ollama 运行，已有模型 `kaelri/hy-mt2:1.8b-q4_K_M` 可直接使用。
2. 启动 `dist/Clay.exe`（构建后提供）。不要求管理员权限，不改默认输入法、不设置自启动。
3. 在记事本等目标应用中点击输入位置，按 **Ctrl+Alt+Space** 唤起 Clay。
4. 使用系统中文输入法输入中文，中文只出现在 Clay 草稿里。
5. 完成中文候选确认后，点“确认并译成英文”或按 **Ctrl+Enter**。默认翻译完成自动将英文输入原窗口，不额外按 Enter，不发送聊天消息。
6. 取消勾选自动提交可先编辑英文；也可手动复制译文。**Esc** 收起并取消等待结果；窗口关闭按钮完全退出。

普通 Enter 保留给系统中文候选/换行，不作为整句翻译确认键，以免拼音选词时误提交。首次启动没有目标窗口，只能预览；必须从目标输入框使用快捷键才能绑定目标。

## 安全和限制

- 只访问 `127.0.0.1:11434` 的本地 Ollama，不用外部 API；禁用 HTTP 代理和重定向。
- 正常 GUI 不保存草稿、译文或历史；复制按钮仅在你点击时修改剪贴板。
- 不使用全局键盘钩子，不监视其他应用输入，不通过退格删改原文。
- 使用 Windows Unicode SendInput；部分应用、终端、游戏或管理员窗口可能不支持。程序不提升权限，不保证通用。
- 不要用于密码、支付、身份验证等敏感字段。浮窗版不能可靠识别目标应用中的所有密码/安全输入范围。
- 提交前校验原窗口及焦点。翻译期间请勿切换目标输入框；浏览器/Electron 中多个网页字段可能共用 HWND，无法仅凭窗口句柄完全区分。
- 若操作系统只接收部分输入事件，程序保留译文但不自动重试；先检查目标，避免重复输入。
- 模型翻译可能不准确；重要内容建议关闭自动提交、先看英文。

## 构建与验证

依赖 Windows x64、Rust MSVC 工具链、Visual C++ Build Tools / Windows SDK。当前工具链隔离安装在项目 `.tools`，不修改系统 PATH。

```powershell
cd <仓库目录>
.\crates\legacy-panel\build.ps1
# 本机 Ollama 集成测试（将固定非敏感样例写到 smoke-test.json）
.\crates\legacy-panel\dist\Clay.exe --smoke-test
```

该测试不会向其他应用注入文本；真实回填需要在独立测试窗口验收。`crates/legacy-panel/Cargo.lock` 固定依赖版本。删除项目文件即可移除浮窗版（先退出程序）；未注册系统输入法、未改注册表。

参考：[Ollama Chat API](https://docs.ollama.com/api/chat)、[egui](https://github.com/emilk/egui)、[微软 TSF](https://learn.microsoft.com/en-us/windows/win32/tsf/text-services-framework)。
