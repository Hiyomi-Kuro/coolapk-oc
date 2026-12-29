# Coolapk AI 架构说明

本文描述 Coolapk AI（在 `coolapk-oc` 基础上改造）的实际代码架构、模块职责与数据流。实现遵循“最大化复用现有酷安客户端能力、AI 原生嵌入、默认只读、Android/桌面统一”的原则。

## 1. 分层总览

```text
┌──────────────────────────────────────────────────────────────────┐
│ Vue 3 前端层                                                     │
│  AI 工作台（对话/搜索/知识库/创作/产品研究/报告/追踪通知/信息流/按钮）│
│  AI 设置页 / 动态 AI 分析弹层 / 首页 AI 信息流切换 / 通知事件中心   │
│  src/api/ai.ts（统一 IPC 封装+任务事件状态机）                     │
└───────────────────────────────┬──────────────────────────────────┘
                                │ Tauri invoke / event（ai:event / ai:notification）
┌───────────────────────────────▼──────────────────────────────────┐
│ Rust 命令与会话层（仅 native feature）                            │
│  src-tauri/src/ai/commands.rs：Tauri 命令、后台调度循环              │
│  src-tauri/src/ai/embedded.rs：EmbeddedToolExecutor 适配器          │
└───────────────────────────────┬──────────────────────────────────┘
                                │
┌───────────────────────────────▼──────────────────────────────────┐
│ Rust AI 核心（与 Tauri 解耦，可无头编译测试）                      │
│  provider/  OpenCode Go / OpenAI 兼容适配器（Chat/流式/工具/Embedding）│
│  agent/     多步 Agent 引擎（工具循环/取消/预算/重试/上下文裁剪）      │
│  tools/     ToolExecutor 抽象与工具结果裁剪                         │
│  security/  权限策略（与 Agent Bridge 权限一致）+ 安全存储抽象        │
│  context/   页面上下文/评论分页分批摘要/历史压缩                     │
│  prompts/   系统提示词/默认 12 个按钮/创作/搜索/研究提示词            │
│  storage.rs SQLite 持久化（会话/任务/按钮/知识库/索引/报告/追踪/通知） │
│  knowledge/ 切片/自动摘要标签/Embedding/RAG/Obsidian 导出            │
│  retrieval/ 混合检索（FTS5 trigram + LIKE + 向量余弦 + 去重排序）      │
│  scheduler/ 追踪检查/去重/验证码暂停/每日摘要/AI 信息流               │
└───────────────────────────────┬──────────────────────────────────┘
                                │ 共享工具定义/分发/限流/写闸门/审计
┌───────────────────────────────▼──────────────────────────────────┐
│ 现有酷安客户端基础设施                                            │
│  agent_bridge/tools.rs（唯一工具注册表，MCP 与内置 Agent 共用）       │
│  agent_bridge/ops.rs / write.rs / config.rs / audit.rs / http.rs    │
│  coolapk/client.rs（11500+ 行现有酷安 API 客户端与账号体系）          │
│  既有图片缓存、下载管理、Tauri 事件与确认弹窗（agent-bridge:write-confirm）│
└──────────────────────────────────────────────────────────────────┘
```

## 2. 目录与模块职责

### 2.1 Rust 新增模块 `src-tauri/src/ai/`

| 文件/目录 | 职责 |
|---|---|
| `mod.rs` | `AiCore`：打开数据目录（`app_data_dir/ai/ai.db`、`ai-settings.json`、`ai-secrets.json` 回退文件）、构建 Provider、提供设置与权限快照、模型列表刷新与缓存 |
| `types.rs` | 设置、ChatMessage、ToolCall、Usage、AiEvent、AgentRequest、ButtonRecord、KnowledgeDraft、TrackerRecord、NotificationRecord、ReportRecord、FeedRecommendation 等类型 |
| `provider/opencode_go.rs` | OpenCode Go 官方网关与 OpenAI 兼容服务适配：Chat Completions 非流式/SSE 流式、工具调用增量合并、取消、重试、模型列表、用量、Embeddings、错误脱敏；`edition 2024`，无 Tauri 依赖 |
| `agent/mod.rs` | 嵌入式 Agent：多轮模型调用、工具调用与结果回传、工具参数/权限后端校验、取消、超时/重试、最大步骤/工具次数/Token 预算、上下文压缩、工具调用持久化、事件流 |
| `tools/mod.rs` | `ToolExecutor` trait、`ToolDefinition`、工具结果裁剪、Token 估算 |
| `security/secret_store.rs` | 密钥存储抽象：桌面使用系统 Keychain（keyring：Windows Credential Manager / macOS Keychain / Linux kernel keyring），失败或移动端回退至 0600 应用私有文件；日志/错误脱敏 |
| `security/policy.rs` | AI 工具权限策略：默认只读、与 Agent Bridge 相同的写模式与 scope、删除/私信强制 confirm、JSON Schema 参数校验 |
| `context/mod.rs` | 页面上下文渲染、动态/评论分页读取与去重、长评论分批调用模型摘要（失败时本地抽取式摘要）、会话历史压缩与预算裁剪 |
| `prompts/mod.rs` | 统一系统提示词、不可信数据围栏、默认 12 个分析按钮模板、创作模式/搜索/产品研究/报告追问提示词、安全的 Prompt 变量单遍替换 |
| `storage.rs` | SQLite schema 与所有 CRUD；设置 JSON 持久化；FTS5 trigram 表（不支持时回退普通 FTS5） |
| `knowledge/mod.rs` | 知识条目自动摘要/标签（模型优先，本地启发式降级）、切片建索引、Embedding 批量生成、RAG 检索、Obsidian Markdown 导出（Frontmatter/Wiki 双链/附件/冲突检测） |
| `retrieval/mod.rs` | 文本切片（自然边界 + overlap）、内容哈希、增量索引复用 embedding、SQLite FTS5 + LIKE + 向量余弦混合检索、元数据过滤、去重排序、`[K#]` 引用格式化 |
| `scheduler/mod.rs` | 用户/话题/产品/关键词追踪抓取、过滤、已处理动态去重、批量分析、通知、每日摘要、验证码暂停、AI 信息流的候选聚合/打分/理由生成/缓存 |
| `embedded.rs`（native） | 将 Agent 的 `ToolExecutor` 调用转发到 `agent_bridge::tools` 共享注册表；构造进程内 `BridgeCtx`（无 HTTP 回环），复用同一套限流桶、写闸门、确认通道和审计文件 |
| `commands.rs`（native） | 全部 `ai_*` Tauri 命令、后台调度循环、任务启动与准备（评论/知识库/按钮 Prompt/缓存）、通知事件投递 |
| `tests.rs` | 15 个无头集成/单元测试：本地 Mock HTTP Server 验证 OpenCode 协议、SSE、工具调用、取消、存储、FTS/混合检索、Obsidian、调度去重、验证码暂停、信息流等 |

### 2.2 前端新增模块

| 文件 | 职责 |
|---|---|
| `src/types/ai.ts` | AI 设置、会话、消息、工具步骤、知识条目、报告、追踪、通知、信息流等 TypeScript 类型 |
| `src/api/ai.ts` | 统一 `AiApi` IPC 封装（不重试写操作、不上报密钥），全局 `ai:event` / `ai:notification` 监听，响应式任务状态机 `aiTaskStates`，未读通知计数订阅 |
| `src/utils/aiMarkdown.ts` | AI Markdown 渲染（标题/列表/表格/代码块/引用/链接/引用标记），DOMPurify 净化，禁止非 http(s) 链接与原始 HTML |
| `src/utils/aiExport.ts` | 桌面保存对话框 + 移动端导出目录 / Web Blob 下载的 Markdown 导出，复制与时间格式化 |
| `src/pages/AiWorkspacePage.vue` | AI 工作台壳：9 个功能标签（KeepAlive 缓存状态），与 `/ai?tab=` 路由同步 |
| `src/components/ai/AiChatPanel.vue` | 多会话对话、搜索/重命名/删除、模型选择、工具开关、流式输出、工具步骤、停止/重新生成/错误重试、Markdown 导出、历史工具步骤回放 |
| `src/components/ai/AiSearchPanel.vue` | 自然语言智能搜索、时间/话题/用户/产品筛选、多轮追问、搜索历史、工具过程、来源链接、保存知识库/导出 |
| `src/components/ai/AiKnowledgePanel.vue` | 资料库列表/搜索/筛选/分类管理/笔记编辑/导入 Markdown/导入酷安收藏/重建索引/Embedding/清除向量/Obsidian 导出/详情编辑删除、知识库 RAG 问答 |
| `src/components/ai/AiCreationPanel.vue` | 10 种内置创作模式 + 自定义创作按钮、1-3 个版本、知识库增强、草稿编辑器、手动发送到既有发帖框（不自动发布） |
| `src/components/ai/AiResearchPanel.vue` | 多产品/对比维度研究、工具过程、流式结果、一键保存报告、社区数据免责声明与采集时间 |
| `src/components/ai/AiReportsPanel.vue` | 报告列表/新建/编辑/预览/保存/删除/导出 Markdown/复制分享/添加知识库资料/存入知识库/继续追问并追加到正文 |
| `src/components/ai/AiTrackingPanel.vue` | 追踪任务表单与列表、关键词组合条件、立即检查/暂停/恢复/删除、调度状态、通知中心、调度执行日志 |
| `src/components/ai/AiFeedPanel.vue` | AI 信息流分类、推荐理由、兴趣偏好管理、刷新、打开动态、保存知识库、不感兴趣反馈 |
| `src/components/ai/AiButtonsPanel.vue` | 自定义 AI 按钮 CRUD、图标预设、变量插入、适用页面、模型覆盖、工具勾选、顺序调整、启停、导入/导出 JSON |
| `src/components/ai/AiFeedAnalysis.vue` | 动态卡片/详情页 AI 分析弹层：默认按钮、缓存结果、流式过程、样本范围提示、保存知识库、导出、重新分析 |
| `src/components/ai/AiResultView.vue` | 统一 AI 结果展示：Markdown/表格/代码块、引用来源列表与动态跳转、复制/存知识库/导出/重新分析 |
| `src/components/ai/AiToolSteps.vue` | 统一工具调用步骤展示（状态、耗时、参数/结果折叠、需确认标识） |
| `src/pages/settings/AiSettingsPage.vue` | AI 设置：连接/认证/模型/参数/权限/隐私/Embedding/Obsidian/通知调度/信息流/调用历史 |
| 既有文件修改 | `router/index.ts`、`SettingsLayout.vue`、`MainSidebar.vue`、`MobileTopBar.vue`、`MorePage.vue`、`App.vue`、`MobileHomePager.vue`、`FeedActionBar.vue`、`FeedCard.vue`、`FeedDetailPage.vue`、`agentBridgeConfirm.ts` |

### 2.3 共享工具注册表重构

- 从 `agent_bridge/mcp.rs` 抽出 ToolSpec 表、schema、`dispatch` 与参数 helper 到 `agent_bridge/tools.rs`。
- `agent_bridge::tools::execute_with_audit(ctx, auth, name, args, label)` 统一校验：工具存在、授权 scope、限流桶、业务分派、只读审计；写工具由 `write::execute` 走写操作闸门与写审计。
- 新增 `coolapk_topic_feeds`、`coolapk_hot_feeds`、`coolapk_latest_feeds` 只读工具，补充话题追踪/信息流所需能力（复用 `CoolapkClient` 既有方法）。
- 同步上游榜单能力新增 `coolapk_rank` 只读工具，并与 `GET /v1/rank`（`day/week/month/favorite/index/picture`）共用 `ops::rank_feeds` 实现与 `read` 授权检查。
- MCP 的 `tools/list` / `tools/call` 与内置 Agent 都调用同一实现；内置 Agent 不请求 localhost HTTP，直接调用 `embedded_ctx` + `execute_shared_tool`。

## 3. OpenCode Go 接入

- 默认 Base URL：`https://opencode.ai/inference/go`（官方文档 `/console/go#endpoints`、`/console/harnesses#base-urls`）。
- 路径自动派生：
  - Chat Completions：`/openai/v1/chat/completions`
  - Models：`/v1/models`
  - Embeddings：`/openai/v1/embeddings`
  - Usage：`/v1/usage`
- 认证：`Authorization: Bearer <Console API Key>`；请求头使用自有 `User-Agent: CoolapkAI/<version> (Tauri; coolapk-oc)`，每次对话使用稳定的 `x-opencode-session: ses_<conversation>`。
- 统一接口：`list_models`、`stream_chat`（含流式 SSE 解析、工具调用增量合并、usage 合并、取消、重试）、`embeddings`、`usage`、`test_connection`。
- 其它 OpenAI 兼容服务（如本地 Ollama/vLLM）只需修改 Base URL，路径自动使用 `/v1/chat/completions`、`/v1/models`、`/v1/embeddings`；本机回环地址自动绕过系统代理。
- 详细验证记录见 `docs/ai-api-integration.md`。

## 4. Agent 执行流程

```text
用户请求（含按钮/页面上下文/知识库检索片段）
 → 创建/加载会话，加载并压缩历史上下文
 → 计算候选工具：权限策略过滤（读/写 scope、私信、模型 tools 能力）
 → 组装 system prompt（安全规则 + 工具规则 + 自定义/任务 Prompt + 输出格式）
 → 包装不可信页面上下文为 <<<BEGIN_UNTRUSTED_PAGE_CONTEXT>>> 数据块
 → for step in 0..max_steps:
     调用模型（流式或非流式，事件 delta/reasoning_delta）
     记录 ai_call_history（token/耗时/错误，不含密钥）
     若返回 tool_calls:
        turn_reset（丢弃过渡文本）
        对每个工具调用：后端校验名称/allowlist/权限/JSON Schema → tool_start →
        经共享注册表执行 → 工具结果以 UNTRUSTED_TOOL_RESULT 包裹回传 → tool_result
        超出 max_tool_calls 时拒绝继续并提示模型收尾
     否则得到最终回答
 → 超出步骤时追加一次无工具收尾调用
 → 持久化用户/助手消息与工具记录，写入分析缓存（动态分析）
 → 发送 done / error / cancelled 事件
```

- 取消：`TaskRegistry` 保存 `watch::Sender`，Provider 在发送、读取流、重试等待中 `select!` 取消信号。
- 超时/重试：单次请求 `timeout_secs`，暂态网络/5xx/429 按 `maxRetries` 与退避重试；401/403/404 等不重试。
- 预算：`max_task_tokens` 与 `max_tool_calls`，任务结束写入 `ai_tasks` 状态。
- 缓存：动态分析按 `feedId + buttonId + selectedTextHash` 在 `ai_analysis_cache` 缓存 7 天，前端可选择“重新分析”(force=true)。

## 5. 数据存储方案

数据目录：`<app_data_dir>/ai/`

- `ai.db`（SQLite，WAL）表：`ai_meta`、`ai_models`、`ai_conversations`、`ai_messages`、`ai_tasks`、`ai_tool_calls`、`ai_call_history`、`ai_analysis_cache`、`ai_buttons`、`knowledge_items`、`knowledge_chunks`、`knowledge_fts`(FTS5 trigram)、`ai_reports`、`ai_trackers`、`ai_tracker_seen`、`ai_tracker_runs`、`ai_notifications`、`ai_interests`、`ai_feed_history`、`ai_feed_cache`。
- `ai-settings.json`：非敏感设置（权限 UUID 等），0600 写入，临时文件原子替换，读取时自动规范化和默认值补齐（迁移机制）。
- 密钥：不进入 SQLite / 设置 JSON / localStorage / 日志；通过 `SecretStore` 写入系统密钥环或回退受保护文件 `ai-secrets.json`（0600，移动端应用私有目录）。
- 现有酷安账号、Cookie、图片缓存、下载管理、Agent Bridge 数据文件保持不变，新功能复用 `AppState` 与共享工具层。

## 6. RAG 实现

1. 入库：正文清洗 → 切片（`knowledgeChunkSize` 200-4000，`knowledgeChunkOverlap` ≤ 一半）→ 计算 MD5 → 删除旧切片但按哈希保留未变切片的 embedding（增量索引）。
2. 全文索引：FTS5 trigram（中文友好），查询词加引号 OR 拼接；短词/特殊字符使用 LIKE 回退。
3. 语义索引：独立 Embedding 模型（模型 ID 必须配置；不会自动使用聊天模型），向量以 f32 little-endian BLOB 存 SQLite；支持独立 Base URL / API Key；批量 16 条生成。
4. 检索：关键词/FTS 候选 + 向量余弦相似度（阈值 0.35，映射到 0..1，与关键词分 0.55/0.45 加权），元数据过滤（来源类型、分类、标签、时间范围），内容哈希去重，同条目最多 2 个切片，按分数排序。
5. 降级：未配置/未启用 Embedding 时返回 `mode=full_text`、`embeddingUsed=false` 和明确 warning；前端展示“全文检索（未配置/未启用 Embedding）”，不伪装语义检索。
6. RAG 回答：`[K#]` 上下文块 + 来源列表；system prompt 要求关键结论句末标注来源；无足够证据必须明说；回答消息 extra 持久化 sources。

## 7. 后台调度机制

- 原生应用启动时 `initialize_ai` 打开核心并启动后台异步循环；读取 `schedulerIntervalSecs`（5-3600 秒）轮询 `due_trackers(now)`。
- 追踪器保存：类型(user/topic/product/keyword)、目标、标签、额外信息（如解析后的 productId）、过滤条件、间隔（5-10080 分钟）、通知开关/级别、上次检查/下次执行/状态/错误/上次摘要时间。
- 执行流程：`run_tracker_check` 开始日志 → 共享工具或直接只读查询 → 过滤 → `ai_tracker_seen` 主键去重 → 每批最多 15 条新动态 → 模型批量生成摘要/分类/相关性/值得读（不可用时本地启发式） → 写通知（dedupe_key 唯一）→ 每 24h 生成每日摘要 → 更新下次执行时间。
- 验证码：工具错误包含 `captcha`/`captcha_required`/HTTP 428 时标记 `paused_captcha`、清空 next_run、发出重要提醒并停止自动请求；恢复需用户手动在酷安内完成验证后点击“恢复”。
- 其他错误：记录日志、5 分钟后重试，失败不会丢失已处理去重表。
- 前端也可手动调用 `ai_scheduler_tick`（立即调度一次）与 `ai_run_tracker_now`；手动和后台共用同一共享限流桶（读 60 次/分钟，写 1 次/分钟、10 次/小时）。
- 平台限制：Android 上只保证应用进程存活或系统允许的后台窗口内执行；应用被强制停止/`force-stop` 后不会运行，不尝试绕过电池优化或后台限制。桌面端仅应用运行期间调度。Web 网页版未内置本地 AI 后端（见已知限制）。

## 8. 权限控制与审计

- `ToolPolicy` 由 AI 设置中的 `writeMode` 与 `writeScopes` 生成，默认 `disabled` + 仅 `read`。
- 即使写模式为 `auto`，`coolapk_delete_*`、`coolapk_collection_delete`、`coolapk_unfavorite_*`、`coolapk_unfollow_*`、`coolapk_collection_remove_item`、`coolapk_send_message` 也会在执行层降级为 `confirm`。
- 最终执行仍走 `agent_bridge::write::execute`，与原 Agent Bridge 使用同一写操作闸门和确认 broker（前端已有 `agent-bridge:write-confirm` 弹窗监听），无法通过 AI 设置绕过。
- 确认弹窗展示具体操作、内容预览、目标（动态 ID、收件人 UID、私信正文、图片数、可见范围等）；私信额外确认收件人与消息内容。
- 审计：只读调用写入 `agent-bridge-audit.jsonl`（`AI <tool>`），写调用由原 `write.rs` 审计（含目标、字数、图片数、dryRun、deduplicated，不记录正文），同时所有 AI 工具调用写入 `ai_tool_calls` 表供界面回放。
- 模型不可读取或修改应用权限，系统提示与工具表均不暴露任何权限配置工具。
