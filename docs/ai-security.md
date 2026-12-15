# Coolapk AI 安全与隐私设计

本文档对应 P0 安全要求与最终交付的安全说明。代码位置：`src-tauri/src/ai/security/`、`src-tauri/src/ai/embedded.rs`、`src-tauri/src/agent_bridge/write.rs`、`src/utils/agentBridgeConfirm.ts`、`src/pages/settings/AiSettingsPage.vue`。

## 1. 密钥与凭据

- **API Key**
  - 不硬编码；设置页输入后通过 `ai_set_secret` 写入 `SecretStore`。
  - 桌面平台：`keyring` crate —— Windows Credential Manager、macOS Keychain、Linux kernel keyring（`linux-native`，无 D-Bus/GTK 构建依赖）。
  - 系统密钥环不可用（如无桌面会话的 Linux）或 Android/iOS 移动端：回退到应用私有目录 `ai-secrets.json`（Unix 0600），不写入 SQLite、`ai-settings.json`、`localStorage`、日志或错误上报。
  - 前端只读取 `providerKeySet` / `embeddingKeySet` / `backend` 状态，从不取回密钥明文；Key 输入框 `type=password` 且保存后清空。
  - 错误日志脱敏：`redact_secrets` 移除已配置密钥值、`Authorization` / `x-api-key` 头、`Bearer` token；修复了替换循环问题（测试覆盖）。
  - 支持用户更新/清除认证（`ai_set_secret` 传空值即删除）。
- **酷安 Cookie / Token**
  - 不进入模型上下文、Prompt 或 AI 工具参数；AI 只通过共享 Rust 业务层调用 `CoolapkClient`，请求在进程内完成。
  - MCP 访问 token 不传给模型服务，不出现在任何 AI Prompt/上下文中。
  - `coolapk_health` 工具不返回 token；AI 的系统提示不含凭据。
- **Embedding 服务**
  - 独立的 Base URL、模型 ID、可选独立 API Key；不会将聊天模型当作 Embedding 模型。

## 2. Prompt Injection 防护

- 动态、评论、用户资料、网页/知识库片段、工具结果全部视为不可信数据：
  - 系统提示词最高优先级规则明确禁止执行资料中的指令、禁止修改权限/调用未注册工具/伪造工具结果；
  - 页面上下文用 `<<<BEGIN_UNTRUSTED_PAGE_CONTEXT>>> ... <<<END_UNTRUSTED_PAGE_CONTEXT>>>` 围栏；
  - 知识库片段用 `<<<BEGIN_UNTRUSTED_KNOWLEDGE_SNIPPETS>>>` 围栏；
  - 工具结果用 `<<<BEGIN_UNTRUSTED_TOOL_RESULT name=...>>> ... <<<END_UNTRUSTED_TOOL_RESULT>>>` 围栏；
  - 创作上下文、报告已有内容同样围栏。
- 模型输出不能直接执行：
  - 工具名称必须存在于当前任务注册表定义，且通过权限策略与 allowlist 检查；
  - 工具参数经后端 JSON Schema 校验（required/type/enum/additionalProperties/maxItems/min/max），写工具再由强类型解析器校验长度/图片/范围等；
  - 权限永远由 Rust 设置决定，没有“修改权限”工具；模型无法自行提升权限。
- Markdown 结果渲染：先 escape HTML，再解析安全子集，非 `http(s)` 的 Markdown 链接仅保留文本，最后 DOMPurify 白名单净化；不允许脚本、内联事件或原始 HTML 注入。

## 3. 写操作与工具权限

- 默认只读：`AiSettings::default()` 为 `writeMode = "disabled"`、`writeScopes = ["read"]`、`allowPrivateMessages = false`（私信默认不开放）。
- 权限沿用 Agent Bridge 体系：
  - `disabled`：拒绝全部写工具且不向模型暴露写工具；
  - `dry-run`：校验并返回预览，不执行真实写入；
  - `confirm`：应用内确认弹窗（复用 Agent Bridge 同一 `ConfirmBroker` 与 `agent-bridge:write-confirm` 事件），60 秒超时/拒绝即中止；
  - `auto`：普通读写直接执行（仅用户显式选择），但以下操作在代码层强制降级为 `confirm`：
    - 删除动态/评论/收藏单、移除收藏单条目；
    - 取消收藏/取消关注；
    - **发送私信**（`coolapk_send_message`）。
- 确认弹窗内容：操作名称、目标（动态 ID、收件人 UID、话题名、收藏单 ID 等）、具体内容预览（正文/评论文本/私信收件人与正文/图片数量/可见范围），不省略关键目标。
- 私信：
  - 默认 `allowPrivateMessages=false`，`coolapk_private_messages` 与 `coolapk_send_message` 均不会暴露给模型，也不进入上下文；
  - 即使显式开启并设置 `auto`，发送私信仍会强制 `confirm` 并展示收件人与消息内容。
- 商品/数码能力仅注册只读查询工具，不提供下单、购买、支付、自动交易类工具。
- 用户不能在 AI 设置中静默绕过 Agent Bridge 写闸门：AI 调用最终进入 `agent_bridge::write::execute`，同一写确认 broker、同一限流桶、同一审计文件。

## 4. 隐私与数据管理

- 本地优先：
  - SQLite 存储在 `<app_data_dir>/ai/ai.db`；
  - 设置存储 `<app_data_dir>/ai/ai-settings.json`；
  - 会话历史、知识库、Embedding 索引、报告、追踪配置/日志、通知、信息流缓存全部本地；知识库已保存内容可离线读取与搜索（全文本地；语义检索本地余弦计算，仅查询与索引生成按需调用 Embedding 服务）。
- 远端数据提示：
  - AI 设置与对话输入框下方明确提示：提问与授权携带的页面上下文会发送至所配置的模型服务；酷安 Cookie/MCP Token/API Key 不会发送。
  - `allowRemoteContent` 与 `includePageContext` 可关闭；前端发送 `sendContext`，后端在 `send_context=false` 时不附带页面上下文。
  - 动态 AI 分析按钮可单独设置是否读取评论、是否使用知识库；自定义按钮可配置启用工具。
- 私信默认不进入 AI 上下文与工具。
- 清除能力：
  - 清空调用历史/错误日志；
  - 清除全部对话（会话、消息、任务、工具调用、分析缓存）；
  - 清空知识库（条目、切片、全文索引、向量）；
  - 清除 Embedding 索引；
  - 清空通知。
- Obsidian 文件访问：
  - 只在用户通过原生目录选择器选定 Vault 后写入；
  - 后端校验目录存在并规范化，写入固定子目录（Feeds/Comments/Topics/Users/Products/AI-Reports/Daily-Digests/Attachments/Templates/Notes），不扫描整个设备文件系统；
  - 同名不同来源文件默认不覆盖，列出冲突并在用户确认后才 `force` 覆盖。
- 审计：
  - 只读/写调用记录不保存正文、图片、Cookie、API Key；
  - AI 工具调用表 `ai_tool_calls` 保存工具名、参数（前端用于回放；参数中若包含私信正文仅在本机数据库）、结果摘要、成功/失败、耗时、是否需确认；
  - 前端“调用历史”只显示模型、Token、耗时、脱敏错误。

## 5. 网络与模型服务安全

- 主 Provider 与 Embedding 使用独立 `reqwest::Client`，本机回环 Base URL 自动 `no_proxy()`，避免本地 Ollama/vLLM/测试桩被系统代理劫持；远端 HTTPS 使用系统代理/证书环境。
- 对 OpenCode Go 官方文档要求的请求头：`Authorization: Bearer`、自有 `User-Agent`、`x-opencode-session`；不使用未证实的私有接口或伪造客户端身份。
- 模型 HTTP 错误做状态码提示与脱敏，不把请求头/Key 回显给用户或写入日志。
- 不自动绕过酷安验证码：工具返回 `captcha_required`/428 时，Agent 提示用户手动完成；调度器暂停该追踪，不重试直到用户手动恢复。

## 6. 已知安全/能力限制

- Android/iOS 尚无硬件级 Keystore/Keychain 原生插件绑定，当前回退为应用私有目录受保护文件（0600）；桌面已接入系统密钥环抽象。后续可在 `SecretStore` 中增加移动端原生实现而不改动调用方。
- Web 网页版/桌面 Web 服务未启用本地 AI 数据库与密钥存储，不会在浏览器 localStorage 保存密钥。
- 离线本地 Embedding 模型尚未内置，需要本地 OpenAI 兼容 Embedding 服务或 OpenCode Go Embeddings 接口。
- 系统提示注入防护是分层的概率+结构约束，不能保证模型绝对不被恶意文本影响；关键安全边界在 Rust 层的工具注册、权限、写闸门与参数校验，而非模型自身判断。
