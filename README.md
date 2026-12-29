# Coolapk OC

Coolapk OC 是一个以酷安内容浏览为基础、深度整合本地 AI 能力的非官方客户端，基于 Tauri 2、Vue 3、TypeScript 和 Rust 构建。它面向希望把酷安动态、评论、用户、话题和数码产品讨论纳入个人知识管理与智能研究的用户，同时保留完整、可独立使用的酷安客户端体验。

> **非官方声明**：Coolapk OC 是社区独立维护的项目，与酷安官方及深圳酷安网络科技有限公司不存在隶属、授权或合作关系。“酷安”、Coolapk、酷安 Logo、社区表情及相关标识归各自权利人所有。本项目不提供任何官方服务，也不代表官方立场。

## 与上游原版的关系

Coolapk OC 的早期代码来源于 `coolapk-desktop/coolapk-desktop`，随后作为独立项目继续演进：

- 应用名称为 **Coolapk OC**，Tauri Bundle Identifier / Android 包名为 **`com.coolapk.oc`**。
- 独立维护版本、发布流程和 Android Debug APK 构建工作流。
- 在原有客户端能力之上新增了完整的 Coolapk AI 体系、Agent Bridge/MCP 共享工具、SQLite 知识库与 RAG、智能追踪、研究报告与 AI 工作台。
- 自动更新只接受与 `com.coolapk.oc` 身份一致、且在本项目 Release 中经过校验的安装包；不会把上游原版安装包当作 Coolapk OC 的兼容更新直接安装。
- 当前仓库的自动发布工作流仅构建 **Android ARM64 Debug APK**，桌面端和 iOS 不承诺提供现成的官方安装包；需要时请按下文开发命令自行构建。

## 核心特色：Coolapk AI 工作台

AI 功能入口位于 **设置 → AI 设置**，主界面入口位于 **AI 工作台**。AI 后端仅在桌面端和移动原生客户端中启用（当前仓库仅发布 Android 调试包），Web 版不会加载本地 AI 后端。

### AI 对话与动态分析

- **流式对话**：支持多会话、Markdown 与代码块渲染、停止/重试/重新生成、历史回放、Markdown 导出和工具调用步骤展示。
- **动态 AI 分析**：动态卡片、动态详情页均可发起分析。默认内置总结、评论观点聚类、情绪分析、争议焦点、事实性主张提取、深度研究等按钮，可自行增删改、排序、启停、导入导出。
- **图文动态上下文**：图文动态和问答回答支持按原文顺序解析文字、图片、外链卡片；展开正文后会把完整详情同步给 AI 上下文，分析时不会只看到截断简介。
- **评论采样**：需要读取评论的分析任务会分页读取、去重，并在超长时分批摘要，结果中展示样本范围和限制说明。

### 智能搜索、创作与产品研究

- **AI 智能搜索**：用自然语言拆解关键词，多轮调用酷安搜索、动态详情和评论工具，合并去重后输出带原始来源链接的结论。
- **AI 创作中心**：提供多种内置创作模式与自定义按钮，可生成 1–3 个草稿版本并参考知识库；只生成草稿并交由用户手动确认发送，不会自动发布。
- **产品研究与报告中心**：针对多个数码产品汇总社区口碑、优缺点、版本反馈和竞品差异，标注采集时间、样本范围和“社区讨论不等于实验数据”的免责声明；研究结果可保存为报告、继续追问、关联知识库或导出 Markdown。

### 个人知识库、RAG 与 Obsidian

- 可保存动态、评论、用户、话题、产品、AI 分析结果、Markdown 和手写笔记，支持分类、标签、全文搜索、批量导入导出。
- 使用 SQLite FTS5 全文索引；配置独立 Embedding 模型后启用混合检索（全文 + 向量余弦），未配置或调用失败时明确降级为全文检索。
- 知识库问答会附带来源引用，无足够证据时会明确说明。
- 支持将知识条目导出为 Obsidian Vault 兼容目录（Frontmatter、Wiki 双链、附件、冲突检测）；Android 通过系统 SAF 目录授权选择 Vault 位置。

### 智能追踪与 AI 信息流

- 支持用户、话题、产品、关键词追踪，按规则过滤、去重、摘要分类和生成每日摘要/重要通知。
- 支持验证码暂停、后台调度、通知中心与勿扰/分级设置；这些后台能力仅在原生客户端可用。
- 首页可在原版信息流与 AI 个性化信息流之间切换，推荐会附来源或推荐理由，并缓存结果。

更完整的架构、接口、权限与路线说明见：

- [AI 架构说明](docs/ai-architecture.md)
- [AI API 接入与验证记录](docs/ai-api-integration.md)
- [AI 安全与隐私设计](docs/ai-security.md)
- [AI 开发路线图与完成状态](docs/ai-development-roadmap.md)

## Agent Bridge 与 MCP

Agent Bridge 是 Coolapk OC 内置的本地自动化接口，适合以下场景：

- 本机脚本定期抓取话题、用户动态或收藏内容，写入个人笔记/看板。
- 让 Claude Code、Codex、Cursor 等本机 AI 客户端通过 MCP 读取酷安内容或执行经确认的操作。
- 把 Coolapk OC 的酷安业务能力接入自己的本地工具链。

使用与安全要点：

- 默认关闭；开启后只监听本机 Unix Socket 或 `127.0.0.1` TCP 回环，不监听公网，也不提供跨机访问。
- 所有 REST/MCP 请求必须携带应用内生成的 Bearer Token；token 仅保存在本地应用数据目录。
- 读取工具默认开放；写工具受授权范围和写操作闸门约束（`disabled` / `dry-run` / `confirm` / `auto`）。
- 删除、取消收藏/关注、发送私信等敏感操作会强制进入应用内确认；商品/数码能力只提供只读工具，不提供下单或交易操作。
- 每次调用写入本地审计记录，不记录正文、图片、Cookie 或 API Key。
- MCP 使用 Streamable HTTP，与 REST 共用同一套工具注册表、限流桶、确认通道和审计文件。
- 提供只读榜单接口 `GET /v1/rank` 与 `coolapk_rank` MCP/AI 工具（今日热门、周榜、月榜、收藏榜、酷安指数、酷图榜）。
- 提供零依赖 stdio 桥接脚本 `scripts/coolapk-mcp-stdio.mjs`，应用未运行时可优雅降级完成 MCP 握手，避免客户端启动报错。

详细开启步骤、接入地址、工具列表、确认闸门、stdio 桥接与错误码见 [本地 Agent 接口文档](docs/agent-bridge.md)。

## 普通酷安客户端能力

除 AI 功能外，Coolapk OC 仍提供完整的日常酷安浏览与账号能力：

- 首页推荐、热榜、快讯、酷图、二手、数码、评测等内容频道。
- 动态图文与问答内容浏览、评论楼中楼、热门评论、点赞、收藏、转发、浏览历史。
- 用户主页、关注与粉丝、话题广场、应用/游戏/产品资料与搜索。
- 云端收藏与收藏单管理、私信聊天、多账号保存与切换。
- 官方授权登录或手动 Cookie 导入（见 [Cookie 导入指南](docs/cookie-guide.md)）。
- 深浅色主题、侧边栏/标签页、阅读布局、图片查看器、下载中心等桌面与移动端适配。

部分功能依赖酷安服务端接口和账号权限，可能因官方调整、风控或验证码策略而暂时不可用。

## 下载与安装

### Android Debug APK

当前仓库通过 GitHub Actions 工作流 `.github/workflows/android-debug.yml` 构建并发布 Android ARM64 调试包。请从本项目自己的 Release 页面获取：

- Release 页面：<https://github.com/Hiyomi-Kuro/coolapk-oc/releases>
- 资产名称：`app-debug.apk`
- 标签格式：`v<版本号>-debug`（例如当前版本对应 `v1.51.2-debug`）
- 包名：`com.coolapk.oc`

工作流会校验 APK 包名、版本号以及固定 debug 签名证书 SHA-256，并将 `app-debug.apk` 作为 Actions 产物和 Release 资产上传。推送 `main` 或手动触发 `workflow_dispatch` 均可构建。

**Debug 签名与正式签名说明**：

- 仓库内置固定 debug 密钥 `src-tauri/android/debug.keystore`，因此后续 debug 构建可以直接覆盖安装，不需要每次卸载。
- Debug 签名仅用于开发、测试和内部试用，**不能用于正式分发**，也不能与使用其他签名的正式版互相覆盖安装。
- 如果此前安装过其他签名版本（包括上游原版或其他渠道包），首次切换到本项目的 debug 包前需要先卸载旧应用。
- 本仓库当前没有配置桌面端正式安装包或 Android 正式签名发布流程；如需正式版，请自行配置签名后构建。

### 桌面端

当前仓库没有通过工作流发布桌面端正式安装包。请从源码构建；不同平台的系统依赖和打包格式请参考下方“开发与构建”。

### 版本号

版本号以 `src/constants/version.ts`、`package.json`、`src-tauri/Cargo.toml` 和 `src-tauri/tauri.conf.json` 中同步的值为准。更新版本号必须使用仓库脚本：

```bash
npm run version:set -- <完整版本号>
```

不要手动分别修改多个版本文件。

## AI 模型配置与 API Key

1. 打开客户端 **设置 → AI 设置**。
2. 选择模型服务。默认使用 OpenCode Go 官方推理网关：`https://opencode.ai/inference/go`；也可以填写兼容 OpenAI Chat Completions 的自定义 Base URL（例如本地 Ollama/vLLM 或自建网关）。
3. 在 API Key 输入框填写密钥并保存。密钥只通过后端安全存储保存，前端只读取“是否已设置”状态，不会回显明文。
4. 点击获取模型列表（公开模型目录通常无需 Key，但实际对话/分析/搜索/创作/追踪需要有效 API Key），选择默认模型，并按需为对话、分析、搜索、创作、研究、追踪、摘要分别设置模型覆盖。
5. 点击“测试连接”验证模型列表与最小对话；如需知识库语义检索，再单独配置 Embedding 模型与可选独立 Base URL/API Key，并点击“测试 Embedding”。
6. 可在设置中查询用量（仅服务端支持时显示）、配置上下文长度、超时、重试、代理与隐私开关。

API Key 要求与限制：

- 必须使用你自己合法拥有的模型服务密钥；项目不内置任何 Key，也不会替你申请密钥。
- 密钥保存在系统密钥环（Windows Credential Manager / macOS Keychain / Linux kernel keyring）；不可用或移动端回退到应用私有目录的 `ai-secrets.json`（Unix 0600），不写入仓库、日志或 SQLite 设置文件。
- 只有你配置的模型服务会收到提问及授权携带的上下文；酷安 Cookie、MCP Token、API Key 不会发送给模型服务。
- 未配置 Embedding 时知识库仍可使用本地全文检索，但不会伪造语义检索结果。

接口路径、模型能力与已验证边界见 [AI API 接入与验证记录](docs/ai-api-integration.md)。

## 数据存储、隐私与安全

### 本地数据位置

应用数据目录使用独立包名 `com.coolapk.oc`：

| 平台 | 应用数据 | 默认缓存 |
| :--- | :--- | :--- |
| Windows | `%APPDATA%\com.coolapk.oc` | `%LOCALAPPDATA%\com.coolapk.oc` |
| macOS | `~/Library/Application Support/com.coolapk.oc` | `~/Library/Caches/com.coolapk.oc` |
| Linux | `~/.local/share/com.coolapk.oc` | `~/.cache/com.coolapk.oc` |
| Android | `/data/user/<用户编号>/com.coolapk.oc`（主用户通常为 `/data/user/0/com.coolapk.oc`） | 应用数据目录下的 `cache` |
| iOS / iPadOS | 应用沙盒内 `Library/Application Support/com.coolapk.oc` | 应用沙盒内 `Library/Caches/com.coolapk.oc` |

AI 相关数据位于应用数据目录下的 `ai/`：

- `ai.db`：SQLite，保存会话、消息、任务、按钮、知识库、全文索引/向量、报告、追踪器、通知、AI 信息流缓存等。
- `ai-settings.json`：AI 设置（不含 API Key 明文）。
- `ai-secrets.json`：仅在系统密钥环不可用或移动端作为回退存储，Unix 权限 0600。

### 隐私与安全机制

- 不内置统计 SDK、遥测或第三方广告；诊断日志默认只保存在本机，可在设置中查看和导出。
- 登录 Cookie 仅保存在本地应用数据目录；独立 Web 部署时保存在服务端会话目录，演示模式使用独立临时会话。
- 网络请求主要面向酷安 API/图片/静态资源域名及你配置的模型服务；游客 DUID 生成逻辑与第三方参考说明见 `NOTICE.md`。
- AI 提示词与上下文将动态、评论、知识库片段、工具结果视为不可信数据并加围栏，模型不能自行修改权限或绕过工具白名单。
- 写操作默认只读；AI 工具与 Agent Bridge 共用权限策略、确认弹窗、限流和审计。
- 自动更新安全：只接受 HTTPS 且通过 GitHub 官方域名白名单校验的原始更新链接；自定义加速代理必须为 HTTPS、无凭据/查询参数/锚点/控制字符且长度不超过 256；下载时校验响应 Content-Type、安装包文件头魔数、500MB 体积上限、连接/响应头超时和分块空闲超时；只允许与当前应用身份匹配的 `app-debug.apk` 自动安装，桌面端仅提供手动下载提示。
- 独立 Web 服务严格校验同源/Origin，拒绝非法来源并限频记录告警，不放宽跨域限制。

安全报告方式与更多说明见 [SECURITY.md](SECURITY.md) 与 [AI 安全与隐私设计](docs/ai-security.md)。

## Web 版真实功能边界

Web 版复用同一套 Vue 页面和 Rust 酷安客户端，可在浏览器中浏览动态/评论、搜索、导入 Cookie 登录并使用收藏等账号能力；支持桌面内置 Web 与独立部署两种方式。

需要明确的边界：

- Web 版**不启用本地 AI 后端**，AI 对话、动态分析、知识库、智能搜索、创作、研究、追踪和 AI 信息流不可用。
- Agent Bridge、MCP、系统通知、Android 后台服务、Obsidian 本地 Vault 目录选择等原生能力不在 Web 版提供。
- 浏览器登录使用 Cookie 导入；演示模式（`COOLAPK_WEB_DEMO=1`）禁用登录与 Cookie 导入，只允许公开内容和搜索。
- 独立部署默认只允许 HTTPS 或本机 `localhost` / `127.0.0.1` 来源；局域网 HTTP 访问请使用桌面内置 Web 或配置 HTTPS 反向代理。
- 本项目不提供在线演示站，也不宣传不存在的托管服务。

Web 构建与运行：

```bash
npm run build:web
npm run serve:web
# 或构建独立服务端二进制
cargo build --release --manifest-path src-tauri/Cargo.toml --no-default-features --features web --bin coolapk-web
```

常用环境变量：`COOLAPK_WEB_BIND`（默认 `127.0.0.1:17521`）、`COOLAPK_WEB_DIST`（默认 `dist-web`）、`COOLAPK_WEB_DATA_DIR`（持久化会话目录）、`COOLAPK_WEB_DEMO=1`（演示模式）。浏览器打开 `http://127.0.0.1:17521`。

## 开发与构建

### 桌面端开发环境

需要：

- Node.js 22 或更高版本
- Rust stable
- 对应平台的 Tauri 2 系统依赖（WebKitGTK/GTK、WebView2、Xcode 命令行工具等）
- 如需打包 Windows/macOS/Linux 安装包，按 Tauri 官方要求准备平台打包工具

```bash
npm ci
npm run tauri dev
```

常用检查与构建：

```bash
npm run typecheck
npm test
npm run build
npm run build:web

cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo test --manifest-path src-tauri/Cargo.toml
cargo check --manifest-path src-tauri/Cargo.toml
```

桌面端本地打包示例：

```bash
npm run tauri build -- --bundles nsis          # Windows
npm run tauri build -- --bundles app,dmg       # macOS
npm run tauri build -- --bundles appimage,deb,rpm  # Linux
```

具体可用 bundle 取决于当前平台和本机工具链。桌面端更新器只会在当前项目 Release 提供经过身份校验的对应安装包时自动下载安装；否则显示手动下载提示。

### Android 构建环境与命令

GitHub Actions 工作流使用：

- Ubuntu 22.04
- JDK 21
- Node.js 22
- Rust stable + `aarch64-linux-android` 目标
- Android SDK Platform 36、Build Tools 35.0.0
- Android NDK 27.2.12479018

本地构建需要 JDK 17+（推荐 21）、Android SDK/Platform Tools/Build Tools/NDK，并配置 `JAVA_HOME`、`ANDROID_HOME`、`NDK_HOME`（Windows 脚本也会尝试自动读取常见安装位置）。

```bash
# 首次生成临时 Android 工程（生成目录不提交到 Git）
npm run android:init

# 构建 ARM64 debug APK（与 CI 相同）
npm run android:build -- --debug --target aarch64 --apk --ci
```

输出位于 `src-tauri/gen/android/app/build/outputs/apk/`。工作流会把构建结果复制为 `app-debug.apk`，并验证固定 debug 签名和包名 `com.coolapk.oc`。正式 Release 构建需要在本地或 CI 配置 Android 签名环境变量（`ANDROID_KEYSTORE_PATH`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD`、`ANDROID_KEYSTORE_PASSWORD`），本仓库当前未提供正式签名密钥。

## 自动更新与下载线路

- 更新源指向本项目 `Hiyomi-Kuro/coolapk-oc` 的 GitHub Release；资产筛选只接受 Android aarch64 的 `app-debug.apk`，并校验标签、仓库路径、HTTPS 和资产文件名完全匹配。
- 桌面端或身份不匹配的安装包不会被自动下载或安装，只显示前往本项目 Release 的手动下载提示；恢复旧缓存包时也会重新校验平台、包类型和应用身份。
- 设置 → 启动与行为可配置更新下载线路：
  - `auto`：先尝试 GitHub 直连，失败后依次回退内置代理；
  - `proxy`：优先尝试所选代理，再尝试其他内置代理，最后回退直连；
  - `direct`：只使用 GitHub 直连，不使用任何第三方代理。
- 内置代理节点：`gh-proxy.com`、`gh-proxy.org`、`wget.la`、`ghproxy.net`；也支持自定义 HTTPS 代理前缀，并自动去重、校验协议/凭据/查询参数/锚点/控制字符和长度。
- 原始更新链接仅允许 HTTPS 且通过 GitHub 官方域名白名单；代理重定向只允许对应代理域名（及 GitHub 官方域名）。下载失败会清理临时文件并重置进度，同时保留原有下载限速功能。

## 项目目录结构

```text
.
├── src/                           Vue 3 / TypeScript 前端
│   ├── api/                       Tauri/Web 命令封装（含 ai.ts、coolapk.ts）
│   ├── components/                页面组件
│   │   ├── ai/                    AI 工作台各功能面板
│   │   ├── feed/                  动态卡片、图文正文、图片宫格等
│   │   └── overlays/              图片查看器、发布/分享等浮层
│   ├── pages/                     页面（AiWorkspacePage、FeedDetailPage 等）
│   │   └── settings/              设置页（AiSettingsPage、StartupSettingsPage 等）
│   ├── stores/                    Pinia 状态（设置、下载、应用、账号等）
│   ├── types/                     TypeScript 类型
│   └── utils/                     工具函数与单元测试（含 updateChecker.ts、articleContent.ts）
├── src-tauri/                     Rust / Tauri 后端
│   ├── src/
│   │   ├── ai/                    AI 核心（Provider/Agent/上下文/知识库/RAG/调度/安全存储）
│   │   ├── agent_bridge/          Agent Bridge REST/MCP、共享工具注册表、写闸门、审计
│   │   ├── coolapk/               酷安 API 客户端、命令、下载与更新、Android 通知等
│   │   └── lib.rs                 Tauri 应用装配与命令注册
│   ├── android/                   Android 原生源码（MainActivity、通知、固定 debug 密钥）
│   └── Cargo.toml
├── docs/                          架构、API、安全、路线图、Agent Bridge、Cookie 等文档
├── scripts/                       版本同步、Android 构建等脚本
├── .github/workflows/             Android Debug APK 构建与发布工作流
├── SECURITY.md                    安全说明
├── NOTICE.md                      第三方声明
└── LICENSE                        MIT License
```

## 文档入口

- [AI 架构说明](docs/ai-architecture.md)
- [AI API 接入与验证记录](docs/ai-api-integration.md)
- [AI 安全与隐私设计](docs/ai-security.md)
- [AI 开发路线图与完成状态](docs/ai-development-roadmap.md)
- [本地 Agent 接口（Agent Bridge / MCP）](docs/agent-bridge.md)
- [手动抓取与导入 Cookie 指南](docs/cookie-guide.md)
- [安全说明](SECURITY.md)
- [第三方声明](NOTICE.md)

## 登录说明

公开内容无需登录即可浏览。需要发帖、评论、点赞、私信、收藏等账号能力时，可在客户端登录弹窗中使用：

1. **官方授权登录（推荐）**：调起酷安官方授权页面，支持微信扫码与手机短信验证码，登录后自动同步会话和多账号。
2. **手动 Cookie 导入（备用）**：在登录弹窗的备用选项中粘贴浏览器获取的 Cookie。步骤见 [Cookie 导入指南](docs/cookie-guide.md)。

Cookie 包含账号完整操作权限，请勿在 Issue、日志、截图或聊天记录中泄露真实凭据。

## 许可证与第三方声明

项目原创代码采用 [MIT License](LICENSE)。第三方品牌、Logo、社区表情、用户内容及参考协议声明不包含在 MIT 授权范围内，详见 [NOTICE.md](NOTICE.md)。
