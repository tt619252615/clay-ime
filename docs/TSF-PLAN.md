# Clay IME：正式 Windows 输入法实施路线

状态：技术设计，**不是已实现或已通过测试的功能**。当前快捷浮窗版本只负责验证“中文草稿 → 本机翻译 → 原窗口英文输入”；不应在说明或安装器中称为已完成的系统输入法。正式版本必须在 Windows 输入法列表中可选择，并拥有自己的中文组合、候选与提交状态。

## 1. 为什么不能直接把微软拼音包在里面

微软拼音本身就是一个由 TSF 激活的输入服务。另一个 TSF 服务不能把它当成公开的“拼音转汉字函数”来调用，切换输入服务也不等于形成可嵌套的引擎。监视其已提交文字再用退格替换，有误删、焦点切换、撤销破坏和密码字段等问题，不作为正式路径。

浮窗让微软拼音在浮窗自身的文本框里工作，是独立辅助应用；它可以作为第一阶段交付，但不能满足“直接在目标应用里看到中文组合串”的最终验收。

## 2. 推荐架构（设计选择）

```text
目标应用进程
  clay-tip.dll（Rust cdylib，x64；后续 x86）
    COM / TSF 生命周期、键事件、组合范围、显示属性
    不访问 Ollama，不做模型推理，不等待网络
             │ 当前用户 ACL 的本地命名管道、版本化消息
             ▼
  clay-host.exe（Rust，每用户单实例）
    librime C ABI → 拼音、候选、中文句子缓冲
    原创暖白/陶土橙候选 UI、设置与状态
    Ollama worker → 127.0.0.1:11434
```

- 引擎首选 **librime**：成熟的中文候选、词库、用户词频和标点处理，Rust 通过 C ABI 做窄封装。`process_key` 后读取 context/candidates，消费 commit；每个函数返回的数据按对应 free API 释放，结构体 `data_size` 按 API 约定初始化。[librime 官方 C API](https://github.com/rime/librime/blob/master/src/rime_api.h)
- 将 librime 放在 host，避免其依赖或维护任务影响目标应用。首次部署词库和 schema 在设置界面运行，不在输入回调中运行。实际分发前逐项核对引擎、词库、schema 及 DLL 依赖许可。
- 不建议第一版自写“纯 Rust 全拼引擎”：单字映射不等于可用输入法，多音字、分词、长句、学习与候选排序都需要长期工作。汉字转拼音库也不是拼音输入引擎。
- host 消息包含 protocol_version、session_id、generation、request_id，限定帧大小与中文长度。管道只接受当前用户，拒绝远程客户端；不能依赖“管道名难猜”作为权限验证。

## 3. 交互状态机

```text
Idle → PinyinEditing → ChineseDraft → Translating → EnglishReady → Committed
                          ↑             │               │
                          └──── error / Escape / 修改 ──┘
任意状态 -- focus/context/profile 失效 --> Cancelled（迟到结果不得提交）
```

- 拼音候选的空格/数字键：只确认一个中文词，不启动翻译；确认的中文追加到本服务的句子缓冲，仍显示为组合串。
- 默认整句确认键 `Ctrl+Enter`：启动翻译；候选未确认时先确认候选再冻结当前中文句子。首版不使用普通 Enter，避免和候选确认、换行、聊天发送键混淆；后续可设置。
- 翻译期间保留中文组合显示，候选 UI 显示加载状态并允许取消。不要在目标文档中插入“翻译中”等额外内容。
- 成功后只替换**本输入服务仍拥有的组合范围**为英文，再结束组合；不得扫描/替换目标文档其他内容。
- 失败保留中文可编辑状态；用户显式选择“直接提交中文”才提交中文。取消不自动重试提交。
- 默认英文预览确认可选；开启“整句确认即自动上屏”时，翻译完成需再次验证组合和会话仍有效。
- 原创外观参考 Claude 的暖色、留白与朴素排版，不使用官方 logo、不暗示由 Anthropic 提供服务。高对比度、键盘导航、200% DPI 优先于装饰。

## 4. TSF 关键边界

TIP 实现 `ITfTextInputProcessorEx`、`ITfKeyEventSink`、`ITfCompositionSink`、焦点/上下文通知以及显示属性接口。激活时订阅，停用时成对退订，取消全部未完成请求；COM 引用与 DLL 模块引用应可审计，禁止 panic 跨 FFI。

TSF composition 是未最终提交的输入范围，可由应用提前终止；因此不能把“请求已经发出”视为仍拥有该范围。创建、更新、结束组合都必须在合法 edit session 中执行，并提供组合显示属性。[Microsoft composition 文档](https://learn.microsoft.com/en-us/windows/win32/tsf/compositions)

**异步返回流程：**

1. 在所属 TSF 线程/COM apartment 内捕获会话 generation 和当前组合标识，发送纯数据给 host。编辑 cookie 不得保存后跨回调复用，COM 指针不得随意跨线程传递。
2. host worker 完成翻译，回传 request_id 与英文；TIP 的本线程消息窗口/调度器收结果。worker 不直接写 TSF 对象。
3. 对照 generation、活动 profile、context、composition、焦点；无效则丢弃提交机会，必要时只在 host 留临时预览。
4. 调用 `RequestEditSession`，用 `TF_ES_ASYNC | TF_ES_READWRITE` 排队；检查调用 HRESULT 和 session HRESULT。真正写入在 `DoEditSession` 再校验一次，成功后结束组合。不得阻塞键事件等待模型，也不在 `OnEndEdit` 里要求同步写锁。[Microsoft edit session 约定](https://learn.microsoft.com/en-us/windows/win32/api/msctf/nf-msctf-itfcontext-requesteditsession)

安全输入上下文、禁用输入上下文、只读/非文本控件：不开始翻译，按该应用实际可识别的 TSF/input-scope 标志处理；未知应用需验收，不承诺通用。默认不存输入正文、不做跨会话历史，诊断只记状态、耗时和错误码。

## 5. 注册、安装与可逆卸载

- 首先在测试用户/虚拟机验证 x64 TIP，提供独立 registrar 工具，不让 GUI 启动时自动改注册表。
- 注册 COM in-proc server，再注册 TSF language profile 和键盘类别；正式 profile 使用独立 CLSID/GUID、简体中文 LANGID，并设置明确的 Clay IME 名称与原创图标。Vista 及以后优先评估 `ITfInputProcessorProfileMgr::RegisterProfile`；类别仍按 `ITfCategoryMgr` 管理。[Microsoft profile manager](https://learn.microsoft.com/en-us/windows/win32/api/msctf/nn-msctf-itfinputprocessorprofilemgr)、[注册要求](https://learn.microsoft.com/en-us/windows/win32/tsf/text-service-registration)
- 每一步登记成功项并可回滚。不要改变现有默认输入法，不删除微软拼音；安装后由用户在系统输入切换器主动选择。
- x64 DLL 不能用于 x86 进程；x86 支持需要对应 DLL、依赖和正确位数注册工具。ARM64、UWP、受保护或提权应用单独验证，不在首版兼容承诺里。
- 卸载先切换到已有输入法、取消会话、请求释放 profile、停止 host，再反注册 profile/category 和 COM。已加载 DLL 可能要等相关应用退出或注销后才能替换/删除，不强杀用户应用。
- 安装/卸载前后用**新进程**枚举 profile 验证；保存本产品写入的确切项，不导出整个系统注册表。签名、版本升级、回滚和延迟替换列为正式安装器门槛。

## 6. 按验收门槛推进

| 阶段 | 交付 | 通过标准 |
|---|---|---|
| A | Rust 浮窗 + 本机 Ollama | 真实模型翻译；目标窗口英文输入；不动剪贴板；焦点错位不提交 |
| B | 无模型的最小 TIP + 注册/卸载器 | 系统可选择；测试组合串输入、修改、取消、提交；卸载恢复 |
| C | librime host + 中文候选 | 全拼、分页、删改、多词句子；不先提交中文到文档 |
| D | 异步翻译 + generation 校验 | 中文组合变英文一次且仅一次；超时/失焦/关闭应用无迟到输入 |
| E | 外观、安装包与兼容性 | 下表通过；独立测试用户 clean install / uninstall / upgrade |

当前阶段是否通过，以仓库验证记录和实际测试为准，不能因本设计存在而自动勾选。

## 7. 必测矩阵

- **应用**：记事本/Win32 Edit、RichEdit、Edge/Chrome textarea、contenteditable、VS Code/Electron、Word、Windows Terminal。分别验证目标原有文字、选区替换、撤销和多行行为。
- **组合**：全拼长句、候选分页、数字选词、回删、标点、中英文混排、emoji、代理对、空输入、长输入限制；翻译不丢换行/代码/URL。
- **竞态**：翻译中切窗口/控件/输入法、鼠标移动光标、关闭文档、host 崩溃重启、模型加载失败、超时后迟到、快速连续确认、按键重复。预期绝不自动输入到新目标。
- **输入策略**：密码与 PIN、只读文本、非文本窗口、禁用上下文、不同完整性级别；不支持时清晰回退而非盲注入。
- **系统**：Windows 10/11 x64；100/150/200% DPI、多显示器、深色/高对比度、屏幕阅读与全键盘；x86 单独标记。
- **分发**：无 Rust 的干净机器安装、无 Ollama 时提示、已有模型不重复下载、卸载后 profile 消失且原输入法仍在；升级中 DLL 被占用时安全延迟替换。

每条测试记录系统版本、应用版本、输入、操作顺序、预期/实际结果；至少一个完整流程从干净安装重新复现，之后才能称正式输入法可用。
