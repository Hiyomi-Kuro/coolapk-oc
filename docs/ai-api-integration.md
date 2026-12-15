# OpenCode Go API 接入与验证记录

本文档记录 OpenCode Go 官方文档核实、真实端点探测结果、Provider 实现映射与认证/模型/流式/工具/Embedding 能力边界。

## 1. 官方文档来源（2026-12-15 核实）

- OpenCode Go 文档：<https://opencode.ai/docs/go/>
- Go 端点与模型列表：<https://opencode.ai/docs/console/go#endpoints>、<https://opencode.ai/docs/console/api/models>
- Console Inference API：<https://opencode.ai/docs/console/api/inference>
- Harness Base URLs：<https://opencode.ai/docs/console/harnesses#base-urls>

官方说明要点：

1. Go 使用 Console 个人 API Key 或 Service Account Key，通过 `Authorization: Bearer <token>` 认证；免费聊天模型仅限 OpenCode 客户端，其它客户端需使用付费/Go 模型。
2. Go Base URL 为 `https://opencode.ai/inference/go`，其它协议路径：
   - OpenAI Chat Completions：`/openai/v1/chat/completions`
   - OpenAI Responses：`/openai/v1/responses`
   - Anthropic Messages：`/anthropic/v1/messages`
   - Gemini：`/google/v1beta/models/<model>:generateContent`
   - Embeddings：`/openai/v1/embeddings`（Go 下为 `/inference/go/openai/v1/embeddings`）
3. 模型列表：
   - Go：`GET https://opencode.ai/inference/go/v1/models`，OpenAI list 形状，含 `id/name/type/limit/cost/capabilities/modalities/api/go` 等；无 Key 可读取公开目录，带 Key 只返回 Workspace 可用模型。
   - Console 全量：`GET https://opencode.ai/console/api/v1/models`（需要 Key，含 workspace 自定义连接；本项目使用 Go 公开列表 + 手动模型 ID，不依赖 Console 私有接口）。
4. 用量：`GET https://opencode.ai/inference/go/v1/usage`，返回 `usage.rolling/weekly/monthly` 的 `status/percent/resetsAt`。
5. 客户端要求：发送典型 coding agent 流量、使用自有 User-Agent（不要通用 SDK 名称）、每个对话发送稳定 `x-opencode-session` 以优化路由和 prompt caching；Embedding/Decision 请求不需要 session header。
6. 官方说明每个文本模型都有原生 API，但其它 API 也可通过 Console 翻译调用；因此本项目统一走 OpenAI Chat Completions 协议与官方工具调用能力，模型支持工具能力从 `/models` 的 `capabilities.tools.supported` 动态判断，不在代码中写死模型 ID。
7. Embedding 模型与聊天模型独立：Go 提供 `text-embedding-3-small`、`qwen3-embedding-8b`、`gemini-embedding-2`（以实时模型列表为准），需要单独配置模型 ID；不支持在未配置时默认用聊天模型代替。

## 2. 本机真实端点探测结果（UTC 2026-12-15）

使用 curl 通过环境网络访问官方端点，不发送任何伪造凭据：

| 请求 | 结果 |
|---|---|
| `GET https://opencode.ai/inference/go/v1/models`（不带 Key） | **HTTP 200**，`object=list`，`data` 共 **37** 个模型；首个 `deepseek-v4.1-flash`，含 `capabilities.tools.supported=true`、`api.chat-completions.base_url=https://opencode.ai/inference/go/openai/v1`、`limit.context=1000000`、`go.training=false`、`go.zdr=true`；模型类型包括 `chat`、`decision`、`embedding`，可见 embedding 模型 `text-embedding-3-small`、`qwen3-embedding-8b`、`gemini-embedding-2` |
| `GET https://opencode.ai/inference/go/v1/usage`（不带 Key） | **HTTP 401** `{"type":"error","error":{"type":"AuthError","message":"Unauthorized"}}` |
| `POST https://opencode.ai/inference/go/openai/v1/chat/completions`（不带 Key，含自有 UA 与 `x-opencode-session`） | **HTTP 401** `{"error":{"type":"authentication_error","message":"OpenCode Go requires an API key"}}`，验证路径与头要求正确到达网关 |
| `POST https://opencode.ai/inference/go/openai/v1/embeddings`（无效 Bearer probe） | **HTTP 401** `{"error":{"type":"authentication_error","message":"Invalid credential"}}` |

**未能执行的验证**：本环境没有用户的有效 OpenCode Go API Key，因此无法执行真实认证的 Chat/流式/工具调用/Embedding/Usage 200 响应测试；没有伪造或窃取凭据。应用内 AI 设置页提供“连接测试”（拉取模型列表 + 最小对话）与“测试 Embedding”，用户填入有效 Key 即可验证。协议、SSE 解析、工具调用合并、取消、错误脱敏已通过本地 Mock HTTP Server 集成测试覆盖。

## 3. Provider 实现映射

代码：`src-tauri/src/ai/provider/opencode_go.rs`、`src-tauri/src/ai/provider/mod.rs`

| 统一能力 | OpenCode Go 路径/实现 | OpenAI 兼容自定义服务 |
|---|---|---|
| `list_models()` | `GET {base}/v1/models`（模型可无 Key 获取） | `GET {base}/v1/models` |
| `stream_chat()` | `POST {base}/openai/v1/chat/completions`，`stream=true` + `stream_options.include_usage=true`；解析 SSE `data:` 行，合并 `delta.content`、`reasoning_content`/`reasoning`、`tool_calls[index]`、`finish_reason`、usage chunk | `POST {base}/v1/chat/completions` |
| `chat()` | 同一路径 `stream=false`（通过 `stream_chat` 统一入口、SSE/非流式自适应） | 同左 |
| `tool_call()` | 使用 Chat Completions `tools` + `tool_choice=auto`；模型返回 `tool_calls` 后由 Agent 执行并回传 role=tool 消息；从 `/models` 的 `supportsTools` 动态判断，不支持时不伪造工具调用 | 同左 |
| `embeddings()` | `POST {base}/openai/v1/embeddings`，请求 `{model,input,dimensions?}`，按 `index` 排序返回向量；与聊天模型独立配置 | `POST {base}/v1/embeddings` |
| `usage()` | `GET {base}/v1/usage`；仅 Go 使用，404/405 返回 None，前端仅在接口实际返回 `usage` 时展示 | 非 Go 不调用，返回 None |
| `cancel()` | `watch::Receiver<bool>` 在每个等待点 `tokio::select!` 取消（连接、SSE 流读取、重试退避） | 同左 |
| 重试 | `maxRetries` 次，指数/线性退避；401/403/404/取消等不重试；429/5xx/网络错误重试 | 同左 |
| 认证/头 | `Authorization: Bearer`、`User-Agent: CoolapkAI/<version> (Tauri; coolapk-oc)`、`x-opencode-session: ses_<conversation>`；Embedding 不带 session | 可选 Bearer，同样 UA |
| 代理 | 非本机地址使用系统代理环境；localhost/127.0.0.1/::1 自动 `no_proxy`，便于本地 Ollama/vLLM/测试桩 | 同左 |

## 4. 模型列表与设置

- 设置页“获取模型列表”调用 `ai_list_models(force=true)` 写入 `ai_models` SQLite 缓存；网络失败自动回退缓存并带 warning。
- 前端使用 `<datalist>` + 输入框：既可下拉选择动态模型，也可手动输入有效模型 ID；没有硬编码单一模型 ID。
- 任务模型覆盖：`chat / analysis / search / creation / research / tracking / digest` 均可单独指定，其余留空使用默认模型。
- `supportsTools` 来自 `/models`：模型明确标记 tools 不支持时，Agent 清空工具定义并提示用户，仅直接回答，不伪造工具调用。
- 若所选模型仅原生支持 Responses/Anthropic/Gemini 协议，本实现仍按官方“所有文本模型可通过其它 API 由 Console 翻译”的说明使用 Chat Completions；若未来官方调整该能力，可扩展 `provider/` 增加原生协议适配而不改 Agent。

## 5. Embedding 能力边界

- 本实现**不假设聊天模型一定能 Embedding**：只有用户在 AI 设置中显式开启 `embeddingEnabled` 并填写 `embeddingModel`（以及可选独立 Base URL/Key）时，知识库才调用 Embedding 接口。
- 未配置或调用失败时，检索结果明确标记 `mode=full_text`、`embeddingUsed=false` 和 warning；知识库界面显示“全文检索降级”，不展示虚假语义分数。
- 支持独立 Embedding Provider（OpenAI 兼容 `/v1/embeddings`），例如本地 Ollama 或其它服务；也可以使用 Go 官方 Embedding 模型。
- 切片与向量本地存储于 SQLite `knowledge_chunks.embedding` BLOB；查询时本地计算余弦相似度，仅查询文本和待索引切片内容发送给 Embedding 服务。

## 6. 验证命令（用户可复现）

```bash
# 公开模型列表（无需 Key）
curl https://opencode.ai/inference/go/v1/models

# 在应用内：设置 → AI 设置 → 填 API Key → 获取模型列表 → 选择默认模型 → 测试连接 → 查询用量
# 或直接测试无 Key 应返回 401
curl -i https://opencode.ai/inference/go/v1/usage
```

## 7. 不在本次范围/限制

- Go Console 的 OAuth 浏览器登录流程未实现（官方文档推荐 Harness 使用 Console API Key；应用使用用户手动创建/粘贴的 API Key）。
- 未使用任何未公开/逆向的私有接口；未伪造 OpenCode 客户端身份或 User-Agent；不绕过 Go 的用量/区域/隐私限制。
- 未验证真实付费请求的账单、限流额度与模型输出质量，需要在用户提供有效 Go Key 后于应用内完成最终联调。
