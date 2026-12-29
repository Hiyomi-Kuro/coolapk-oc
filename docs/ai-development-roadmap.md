# Coolapk AI 开发路线图与完成状态

本文档记录 P0 → P3 各阶段实际实现与验收状态。状态仅基于当前代码与真实执行的测试，不把未实现或环境无法验证的项目标为完成。

## 阶段 1：代码审计（已完成）

- 审计仓库：Tauri 2 + Vue 3 + Rust（edition 2024），Android/Windows/macOS/Linux/iOS/Web 构建配置与现有 `android-debug.yml` 工作流。
- 现有能力：`CoolapkClient`（11500+ 行）、账号/多账号/Cookie、动态/评论/用户/话题/搜索/收藏/收藏单/产品/通知/私信/互动写入；Agent Bridge（REST + MCP Streamable HTTP + token + scope + 写闸门 confirm/dry-run/auto/disabled + 限流 + 审计）；前端 Pinia 状态、Markdown/确认弹窗/设置页体系。
- 审计发现并修复/注意：
  - MCP 工具表原位于 `agent_bridge/mcp.rs`，已抽到 `agent_bridge/tools.rs` 共享；
  - 缺话题动态、热榜/最新快讯工具，已基于现有 client 方法新增 `coolapk_topic_feeds`、`coolapk_hot_feeds`、`coolapk_latest_feeds`，并同步官方榜单只读工具 `coolapk_rank`；
  - 原 Agent Bridge 写操作确认弹窗只展示摘要，已扩展为展示内容/目标/收件人预览；
  - 本项目环境默认无 Node/Rust/Android SDK，已在本地验证环境安装 Rust（含测试用最小依赖）与 Node 依赖；原生 Android SDK/NDK 不在本机时需用 GitHub Actions 或自行准备。

## 阶段 2：架构设计（已完成）

- `docs/ai-architecture.md`
- `docs/ai-api-integration.md`
- `docs/ai-security.md`
- `docs/ai-development-roadmap.md`（本文）

## P0：AI 核心基础设施

| 功能 | 状态 | 实现位置 / 验证 |
|---|---|---|
| OpenCode Go API 直接集成（Chat/流式/工具/模型列表/Usage/Embedding） | 已完成（真实密钥请求需用户提供） | `ai/provider/opencode_go.rs`；公开 `/v1/models` 实测 HTTP 200 返回 37 个模型，未认证 `/cha`t 返回 401；无有效 API Key 无法执行真实付费对话，已由本地 Mock HTTP Server 覆盖协议与 SSE |
| AI 设置页面（连接/认证/模型/参数/历史/错误/Obsidian/隐私/调度） | 已完成 | `settings/AiSettingsPage.vue` + 全部 `ai_*` 命令 |
| API 密钥安全存储 | 已完成桌面/移动回退 | `ai/security/secret_store.rs`；桌面 keyring（Linux-native/Windows/macOS），Android/iOS 回退 0600 应用私有文件（非 Android Keystore；见已知限制） |
| AI 对话中心（流式/Markdown/代码块/复制/重新生成/停止/多轮/会话 CRUD/搜索/持久化/模型切换/上下文/重试/导出/工具步骤展示） | 已完成 | `AiChatPanel.vue` + `AiResultView.vue` + `AiToolSteps.vue` + agent 流式事件 |
| 嵌入式 Agent 引擎（多轮工具循环/中断/超时/重试/工具上限/上下文压缩/预算/调用记录） | 已完成 | `ai/agent/mod.rs`；集成测试覆盖多步工具调用、取消、事件流、持久化 |
| 酷安工具统一注册中心（MCP 与内置 Agent 共用） | 已完成 | `agent_bridge/tools.rs` + `ai/embedded.rs`；未走 HTTP 回环；新增话题/热榜/快讯/官方榜单（`coolapk_rank`）只读工具 |
| 统一权限管理（默认只读、disabled/dry-run/confirm/auto、删除/私信强制 confirm、确认展示内容、统一审计） | 已完成 | `security/policy.rs`、`ai/embedded.rs`、`agent_bridge/write.rs`、`agentBridgeConfirm.ts`；单测覆盖强制降级 |
| AI 上下文系统（页面上下文/动态/评论分页分批摘要/历史压缩/知识库片段） | 已完成 | `ai/context/mod.rs`；动态分析自动分页读取评论并在超预算时分批摘要；评论/样本限制在结果中展示 |

**P0 验收对照：**

- 认证/模型列表：公开模型列表已验证，认证流程由设置页 + Provider + Mock 测试覆盖；真实 API Key 连接测试需用户在应用内填入后执行（本环境无凭据）。
- 流式输出、酷安搜索工具调用、读取动态与评论、多步查询、工具过程展示、停止任务：Rust 测试 + 事件状态机测试 + 前端构建通过。
- 写操作默认受控：单测与策略代码确认。
- Android 真机连接测试：本环境无真实 Android 设备/模拟器，未执行（见测试报告/已知限制）。

## P1：AI 内容分析、智能搜索与创作

| 功能 | 状态 | 位置 |
|---|---|---|
| 动态 AI 分析 12 个默认按钮（独立 Prompt、可编辑可删除） | 已完成 | `ai/prompts.rs`（`default_buttons`，12 项覆盖要求字段） |
| 动态卡片/详情页 AI 分析入口 | 已完成 | `FeedActionBar.vue` AI 按钮、`FeedDetailPage.vue` 入口、`AiFeedAnalysis.vue` 弹层 |
| 评论区总结分页处理 | 已完成 | `context::collect_feed_bundle` 翻页去重 + `summarize_comments_batched` 分批摘要/本地降级；结果展示样本范围 |
| 观点聚类/情绪/事实性主张等结构化约束 | 已完成 | 各自系统 Prompt 明确要求代表评论、支持/反对数量、样本限制；事实性主张区分来源/未证实且不得伪称已完成核查 |
| 自定义 AI 按钮管理器（CRUD/图标/Prompt/输出格式/适用页面/模型/工具/评论/知识库/排序/启停/导入导出/持久化） | 已完成 | `AiButtonsPanel.vue` + `ai_buttons` 表；默认按钮同样可修改删除；重启不重新覆盖已删除默认项 |
| Prompt 变量安全替换 | 已完成 | `prompts::render_prompt_template` 单遍替换、不递归解析插入值；支持 `feed_content/feed_id/author_name/comments/topic/product/selected_text` |
| AI 智能搜索（自然语言、多关键词、多轮工具、详情/评论、合并去重排序、原始链接、筛选、追问） | 已完成 | `AiSearchPanel.vue` + `smart_search` Prompt + 共享工具；测试验证链接来源展示 |
| AI 创作中心（10 种模式、自定义创作按钮、多版本、草稿编辑、手动发帖确认） | 已完成 | `AiCreationPanel.vue` + `prompts::creation_mode_prompt` + `prepare_creation` 自定义按钮支持 |
| 统一 AI 结果组件（Markdown/标题/列表/表格/代码/引用/来源/动态跳转/复制/收藏分析/导出/重新分析） | 已完成 | `AiResultView.vue` + `aiMarkdown.ts`（DOMPurify 净化） |

## P2：个人知识库、RAG、Obsidian、产品研究与报告

| 功能 | 状态 | 位置/说明 |
|---|---|---|
| 个人知识库（保存动态/评论/用户/话题/产品/AI分析/笔记/Markdown，字段完整，离线可用） | 已完成 | `knowledge_items` + `AiKnowledgePanel.vue`；编辑表单支持多种来源类型；导入酷安收藏、导入本地 Markdown、新建笔记、分析结果保存 |
| 自动摘要、自动标签、标签/分类编辑、批量导入导出、全文搜索、分类管理 | 已完成 | 模型优先 + 本地启发式降级；FTS5 trigram + LIKE；分类重命名/清空；Markdown 批量导出 |
| 语义搜索/RAG（切片、混合检索、元数据过滤、去重、排序、来源展示、增量索引、删除、重建 Embedding、降级） | 已完成 | `retrieval/mod.rs`、`knowledge/mod.rs`；独立 Embedding 模型配置；未配置时明确 `full_text` 降级；SQLite 向量存储 |
| 知识库 AI 问答（附来源、可追溯、无证据明确说明） | 已完成 | `AiKnowledgePanel.vue` 问答标签 + `prepare_knowledge_qa` + `ragContext/sources` |
| Obsidian 兼容（Vault 选择、目录结构、Frontmatter、Wiki 双链、标签、附件、单条/批量/增量、冲突检测） | 已完成；PDF 导出除外 | `knowledge::export_items_to_vault`、附件下载、Templates；用户选择目录后才写入；单条 Markdown 导出 |
| 数码产品智能研究中心（多产品、口碑、优缺点、竞品对比、版本/价格、问题汇总、样本时间来源、免责声明） | 已完成 | `AiResearchPanel.vue` + `product_research_prompt` + 产品工具；模型按需读取产品版本/到手价 |
| 研究报告中心（列表/新建/保存/编辑/全文预览/继续追问/添加知识库资料/关联知识库/导出 Markdown/复制分享/删除） | 已完成；PDF 未实现 | `AiReportsPanel.vue` + `ai_reports`；PDF 导出需系统打印，当前环境未引入 CJK PDF 字库依赖 |

## P3：智能追踪、自动化与 AI 信息流

| 功能 | 状态 | 位置/说明 |
|---|---|---|
| 用户追踪（解析 UID/用户名、去重、AI/启发式摘要分类、值得读、关系、通知、取消） | 已完成 | `scheduler` + `AiTrackingPanel`；已处理动态表唯一约束去重 |
| 话题追踪（话题动态查询、关键词过滤、去重、相关性分数、每日摘要、重要通知） | 已完成 | 新增 `coolapk_topic_feeds`；每日摘要每追踪器每日一次 |
| 产品追踪（产品解析、产品动态、新问题/版本讨论、通知、版本/价格配置变化监测） | 已完成 | 产品追踪使用 `coolapk_product_feeds`，并对 `coolapk_product_versions` 快照摘要比对，变化时生成重要通知 |
| 关键词监控（多关键词、必须/任一/排除、最低赞组合条件） | 已完成 | `filters.keywords/anyKeywords/excludeKeywords/minLikes` |
| 后台调度（定时/队列/重试/间隔/去重/暂停/恢复/删除/日志/上次与下次时间/限流/验证码停止） | 已完成（原生）；Web 不支持 | `scheduler/mod.rs` + `commands.rs` 后台循环；验证码暂停 `paused_captcha`；Android 后台限制已写入 UI 与文档 |
| 智能通知中心（实时/定时摘要/每日汇总/勿扰/级别/单追踪关闭/已读删除清空） | 已完成 | `ai_notifications` + 事件 `ai:notification`/`ai:notifications-changed` + `AiTrackingPanel` + 系统通知调用 |
| AI 个性化信息流（关注/热门/快讯/兴趣/追踪/质量/相关性/去重/时效/理由/分类/缓存/反馈 + 保留原版首页切换） | 已完成 | `scheduler::refresh_ai_feed` + `AiFeedPanel.vue` + `MobileHomePager.vue` 切换按钮；每类推荐理由均来自模型或基于真实来源的启发式规则 |

### 后续可增强项（不阻塞当前验收）

2. Android 端安全存储目前使用应用私有目录受保护文件回退；后续可接入 Android Keystore JNI/原生插件。
3. Web 网页版只提供前端壳与构建兼容，不含本地 AI 后端/后台调度；桌面嵌入 Web 服务（`desktopWeb`）也尚未注册 AI 命令。
4. PDF 导出需系统 WebView 打印或额外字体/PDF 依赖，当前交付 Markdown 导出与复制分享。
5. 若要完全离线本地 Embedding，可配置本地 OpenAI 兼容服务（如 Ollama 的 embedding 模型）；当前未内置本地模型推理引擎。
