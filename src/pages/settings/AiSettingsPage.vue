<template>
  <div class="settings-section ai-settings-page">
    <div class="ai-settings-head">
      <div>
        <h3 class="section-title">AI 设置</h3>
        <p class="ai-settings-sub">配置 OpenCode Go 模型服务、独立 Embedding、权限边界、隐私、知识库导出与后台追踪。密钥只保存在系统安全存储或受保护文件，不写入设置数据库与日志。</p>
      </div>
      <div class="ai-settings-head-actions">
        <router-link to="/ai" class="ai-link-btn"><i class="fas fa-wand-magic-sparkles"></i> 打开 AI 工作台</router-link>
        <AppButton variant="primary" icon="fas fa-floppy-disk" :loading="saving" :disabled="!loaded" @click="saveAll">保存 AI 设置</AppButton>
      </div>
    </div>

    <div v-if="!isAiBackendAvailable" class="warning-banner">
      <i class="fas fa-circle-info"></i>
      <span>当前 Web 网页版不提供本地 AI 后端（SQLite、安全存储与模型请求由桌面端/Android 客户端提供）。设置仅可查看默认值，无法保存。</span>
    </div>
    <div v-else-if="loadError" class="warning-banner">
      <i class="fas fa-triangle-exclamation"></i>
      <span>{{ loadError }}</span>
    </div>

    <div v-if="loaded" class="ai-settings-sections">
      <!-- 连接与认证 -->
      <section class="ai-card">
        <div class="ai-card-title"><i class="fas fa-plug"></i> OpenCode Go 连接与认证</div>
        <div class="setting-row">
          <div class="row-info">
            <span class="row-label">Base URL</span>
            <span class="row-sub">官方 Go 网关为 <code>https://opencode.ai/inference/go</code>（自动使用 /openai/v1/chat/completions、/v1/models、/openai/v1/embeddings、/v1/usage）。也可填写其他 OpenAI 兼容服务地址。</span>
          </div>
          <input v-model="settings.providerBaseUrl" class="text-input ai-url-input" placeholder="https://opencode.ai/inference/go" spellcheck="false" />
        </div>
        <div class="setting-row">
          <div class="row-info">
            <span class="row-label">API Key（Console API Key）</span>
            <span class="row-sub">
              当前状态：<strong :class="secrets.providerKeySet ? 'ok-text' : 'warn-text'">{{ secrets.providerKeySet ? '已配置' : '未配置' }}</strong>
              · 存储方式：{{ secrets.backend === 'system-keychain' ? '系统安全密钥环（Keychain / Credential Manager / Linux keyring）' : '应用私有目录受保护文件（当前平台/环境未提供可用系统密钥环）' }}
            </span>
          </div>
          <div class="row-actions ai-key-actions">
            <input v-model="providerKeyInput" type="password" class="text-input" :placeholder="secrets.providerKeySet ? '输入新 Key 以替换（留空不修改）' : '粘贴 OpenCode Go API Key'" autocomplete="off" spellcheck="false" />
            <AppButton variant="secondary" size="sm" :disabled="!providerKeyInput.trim() || busySecret" @click="saveSecret('provider')">保存 Key</AppButton>
            <AppButton v-if="secrets.providerKeySet" variant="secondary" size="sm" :disabled="busySecret" @click="clearSecret('provider')">清除</AppButton>
          </div>
        </div>
        <div class="setting-row">
          <div class="row-info">
            <span class="row-label">连接测试</span>
            <span class="row-sub">拉取官方模型列表，并在已选择默认模型时发送一次最小对话请求验证认证和模型可用性。</span>
          </div>
          <div class="row-actions">
            <AppButton variant="secondary" size="sm" icon="fas fa-plug-circle-check" :loading="testing" @click="testConnection">测试连接</AppButton>
            <AppButton variant="secondary" size="sm" icon="fas fa-list" :loading="modelsLoading" @click="loadModels(true)">获取模型列表</AppButton>
            <AppButton v-if="secrets.providerKeySet" variant="secondary" size="sm" icon="fas fa-gauge" :loading="usageLoading" @click="loadUsage(true)">查询用量</AppButton>
          </div>
        </div>
        <div v-if="testResult" class="ai-result-box" :class="{ 'is-error': testResult.ok === false }">
          <pre>{{ prettyJson(testResult) }}</pre>
        </div>
        <div v-if="testError" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ testError }}</div>
        <div v-if="usage && usage.usage" class="ai-usage-box">
          <strong><i class="fas fa-gauge-high"></i> Go 用量（接口实际返回）</strong>
          <div class="usage-meters">
            <div v-for="(meter, key) in usage.usage" :key="key" class="usage-meter">
              <span class="usage-label">{{ meterLabel(String(key)) }}</span>
              <div class="usage-bar"><span :style="{ width: `${Math.min(100, Number(meter.percent || 0))}%` }" :class="{ 'is-limited': meter.status === 'rate-limited' }"></span></div>
              <span class="usage-value">{{ meter.percent ?? '-' }}% · {{ meter.status === 'rate-limited' ? '已达限额' : '正常' }}<template v-if="meter.resetsAt"> · 重置 {{ meter.resetsAt }}</template></span>
            </div>
          </div>
        </div>
        <p v-else-if="secrets.providerKeySet && usageNote" class="tray-tip"><i class="fas fa-info-circle"></i> {{ usageNote }}</p>
      </section>

      <!-- 模型与参数 -->
      <section class="ai-card">
        <div class="ai-card-title"><i class="fas fa-microchip"></i> 模型选择与默认参数</div>
        <datalist id="ai-model-options">
          <option v-for="model in models" :key="model.id" :value="model.id">{{ model.name || model.id }}</option>
        </datalist>
        <div class="setting-row">
          <div class="row-info">
            <span class="row-label">默认模型</span>
            <span class="row-sub">模型 ID 不写死在代码中：从官方模型列表动态获取，也可以手动输入有效模型 ID。缓存模型 {{ models.length }} 个{{ modelsSource ? `（${modelsSource}）` : '' }}。</span>
          </div>
          <input v-model="settings.defaultModel" class="text-input" list="ai-model-options" placeholder="先获取模型列表或手动输入模型 ID" spellcheck="false" />
        </div>
        <div class="task-model-grid">
          <label v-for="task in taskModelOptions" :key="task.key" class="task-model-item">
            <span>{{ task.label }}</span>
            <input v-model="settings.taskModels[task.key]" class="text-input" list="ai-model-options" :placeholder="`留空使用默认模型`" spellcheck="false" />
          </label>
        </div>
        <div class="compact-grid">
          <label>请求超时（秒）<input v-model.number="settings.timeoutSecs" type="number" min="5" max="600" class="text-input" /></label>
          <label>最大上下文 Tokens<input v-model.number="settings.maxContextTokens" type="number" min="1024" max="1000000" class="text-input" /></label>
          <label>最大输出 Tokens<input v-model.number="settings.maxOutputTokens" type="number" min="64" max="128000" class="text-input" /></label>
          <label>Agent 最大步骤<input v-model.number="settings.maxAgentSteps" type="number" min="1" max="24" class="text-input" /></label>
          <label>最大工具调用次数<input v-model.number="settings.maxToolCalls" type="number" min="1" max="64" class="text-input" /></label>
          <label>单任务最大 Tokens 预算<input v-model.number="settings.maxTaskTokens" type="number" min="2000" max="5000000" class="text-input" /></label>
          <label>断线重试次数<input v-model.number="settings.maxRetries" type="number" min="0" max="6" class="text-input" /></label>
          <label>重试退避（毫秒）<input v-model.number="settings.retryBackoffMs" type="number" min="100" max="10000" class="text-input" /></label>
          <label class="switch-row"><span>流式输出</span><AppSwitch v-model="settings.stream" aria-label="流式输出" /></label>
        </div>
      </section>

      <!-- 权限与安全 -->
      <section class="ai-card">
        <div class="ai-card-title"><i class="fas fa-shield-halved"></i> 工具权限与写操作闸门</div>
        <div class="warning-inline"><i class="fas fa-lock"></i> 默认只读。写操作完全沿用 Agent Bridge 的权限体系（disabled / dry-run / confirm / auto），且删除与私信即使选择 auto 也会在代码层强制改为 confirm。任何模型都无法自行修改这里或 Agent Bridge 的权限。</div>
        <div class="setting-row">
          <div class="row-info">
            <span class="row-label">写操作模式</span>
            <span class="row-sub">{{ writeModeHint }}</span>
          </div>
          <select v-model="settings.writeMode" class="select-control" aria-label="AI 写操作模式">
            <option value="disabled">disabled · 只读（默认）</option>
            <option value="dry-run">dry-run · 只预演不提交</option>
            <option value="confirm">confirm · 每次应用内确认</option>
            <option value="auto">auto · 直接执行（删除/私信仍强制确认）</option>
          </select>
        </div>
        <div class="setting-row">
          <div class="row-info">
            <span class="row-label">授权范围</span>
            <span class="row-sub">读取始终开放；写操作需在这里与写模式同时允许，否则工具不会暴露给模型。</span>
          </div>
          <div class="row-actions scope-checks">
            <span class="badge-on">读取：始终开放</span>
            <label class="ai-inline-check"><input v-model="settings.writeScopes" type="checkbox" value="write.publish" :disabled="settings.writeMode === 'disabled'" /> 发布内容（发帖/评论/编辑/删除收藏单等）</label>
            <label class="ai-inline-check"><input v-model="settings.writeScopes" type="checkbox" value="write.interact" :disabled="settings.writeMode === 'disabled'" /> 互动操作（点赞/关注/收藏/私信等）</label>
          </div>
        </div>
        <div class="setting-row">
          <div class="row-info">
            <span class="row-label">允许私信工具</span>
            <span class="row-sub">私信默认不进入 AI 上下文、也不暴露给模型。开启后读取/发送私信工具才可用，发送仍需应用内确认收件人与内容。</span>
          </div>
          <AppSwitch v-model="settings.allowPrivateMessages" aria-label="允许私信工具" />
        </div>
        <p class="tray-tip"><i class="fas fa-circle-info"></i> 写操作确认复用 Agent Bridge 的确认弹窗；发帖、评论、私信会展示目标与具体内容预览。商品/数码能力保持只读，不提供下单、购买或交易工具。</p>
      </section>

      <!-- 隐私与上下文 -->
      <section class="ai-card">
        <div class="ai-card-title"><i class="fas fa-user-shield"></i> 隐私与上下文</div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">允许将内容发送给模型服务</span><span class="row-sub">开启后，你的提问与授权携带的页面上下文（动态正文、评论样本、选中文本等）会发送到你配置的模型服务。酷安 Cookie、MCP 访问 Token、API Key 永不会进入模型上下文。</span></div>
          <AppSwitch v-model="settings.allowRemoteContent" aria-label="允许发送内容到模型服务" />
        </div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">默认携带页面上下文</span><span class="row-sub">动态详情/分析时可自动附带当前动态、评论样本、话题/产品、选中文本；私信默认不进入上下文。</span></div>
          <AppSwitch v-model="settings.includePageContext" aria-label="携带页面上下文" />
        </div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">Danger 区域：清除本地 AI 数据</span><span class="row-sub">会话历史、任务与工具调用记录、模型调用历史与分析缓存仅保存在本机 AI 数据库。</span></div>
          <div class="row-actions">
            <AppButton variant="secondary" size="sm" icon="fas fa-clock-rotate-left" @click="clearCallHistory">清空调用历史</AppButton>
            <AppButton variant="danger" size="sm" icon="fas fa-broom" @click="clearHistory">清除全部对话</AppButton>
            <AppButton variant="danger" size="sm" icon="fas fa-book-medical" @click="clearKnowledge">清空知识库</AppButton>
          </div>
        </div>
      </section>

      <!-- Embedding / RAG -->
      <section class="ai-card">
        <div class="ai-card-title"><i class="fas fa-vector-square"></i> 个人知识库 Embedding（独立模型）</div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">启用语义检索</span><span class="row-sub">Embedding 模型必须单独配置，不会默认用聊天模型替代。未启用或未配置时，知识库搜索会明确降级为 SQLite FTS5 + 关键词全文检索。</span></div>
          <AppSwitch v-model="settings.embeddingEnabled" aria-label="启用 Embedding" />
        </div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">Embedding Base URL</span><span class="row-sub">留空则与主 Provider 相同（OpenCode Go 同时提供 /openai/v1/embeddings）。也可填本地 OpenAI 兼容服务，如 <code>http://127.0.0.1:11434/v1</code>。</span></div>
          <input v-model="settings.embeddingBaseUrl" class="text-input" placeholder="留空跟随主 Provider" spellcheck="false" />
        </div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">Embedding 模型 ID</span><span class="row-sub">从模型列表选择或手动填写（如官方文档列出的 embedding 模型 ID）；当前已向量化 {{ embeddingStats?.embeddedChunks ?? 0 }} / {{ embeddingStats?.chunks ?? 0 }} 个切片。</span></div>
          <input v-model="settings.embeddingModel" class="text-input" list="ai-model-options" placeholder="必须独立配置的 Embedding 模型 ID" spellcheck="false" />
        </div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">Embedding API Key（可选）</span><span class="row-sub">若使用与主 Provider 不同的 Embedding 服务，需要单独配置密钥（只写入安全存储）：{{ secrets.embeddingKeySet ? '已配置' : '未配置' }}。</span></div>
          <div class="row-actions ai-key-actions">
            <input v-model="embeddingKeyInput" type="password" class="text-input" :placeholder="secrets.embeddingKeySet ? '输入新 Key 以替换' : '可选 Embedding Key'" autocomplete="off" />
            <AppButton variant="secondary" size="sm" :disabled="!embeddingKeyInput.trim() || busySecret" @click="saveSecret('embedding')">保存 Key</AppButton>
            <AppButton v-if="secrets.embeddingKeySet" variant="secondary" size="sm" :disabled="busySecret" @click="clearSecret('embedding')">清除</AppButton>
          </div>
        </div>
        <div class="compact-grid">
          <label>向量维度（0=服务默认）<input v-model.number="settings.embeddingDimensions" type="number" min="0" max="8192" class="text-input" /></label>
          <label>切分大小（字符）<input v-model.number="settings.knowledgeChunkSize" type="number" min="200" max="4000" class="text-input" /></label>
          <label>切分重叠（字符）<input v-model.number="settings.knowledgeChunkOverlap" type="number" min="0" max="2000" class="text-input" /></label>
        </div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">Embedding 测试 / 索引维护</span><span class="row-sub">状态：{{ embeddingStatus?.ready ? '已启用' : '未启用/未配置（全文检索降级）' }} · 模型：{{ settings.embeddingModel || '未配置' }}</span></div>
          <div class="row-actions">
            <AppButton variant="secondary" size="sm" icon="fas fa-vial" :loading="testingEmbedding" @click="testEmbedding">测试 Embedding</AppButton>
            <AppButton variant="secondary" size="sm" icon="fas fa-vector-square" :loading="busyEmbedding" @click="buildEmbeddings">生成缺失向量</AppButton>
            <AppButton variant="secondary" size="sm" icon="fas fa-eraser" @click="clearEmbeddings">清除向量索引</AppButton>
          </div>
        </div>
        <div v-if="embeddingTestResult" class="ai-result-box"><pre>{{ prettyJson(embeddingTestResult) }}</pre></div>
      </section>

      <!-- Obsidian 与知识库导出 -->
      <section class="ai-card">
        <div class="ai-card-title"><i class="fas fa-folder-tree"></i> Obsidian Vault 与知识库导出</div>
        <div class="setting-row">
          <div class="row-info">
            <span class="row-label">Obsidian Vault 目录</span>
            <span class="row-sub">只访问你在此明确选择的目录，用于写入 Coolapk-Knowledge 结构的 Markdown 文件；不会扫描设备文件系统。尚未选择时导出会被拒绝。</span>
          </div>
          <div class="row-actions">
            <input v-model="settings.vaultPath" class="text-input ai-vault-input" placeholder="点击右侧按钮选择目录" spellcheck="false" />
            <AppButton variant="secondary" size="sm" icon="fas fa-folder-open" @click="chooseVault">选择目录</AppButton>
            <AppButton variant="secondary" size="sm" icon="fas fa-file-export" :disabled="!settings.vaultPath" @click="exportVault">导出知识库</AppButton>
          </div>
        </div>
        <p class="tray-tip"><i class="fas fa-info-circle"></i> 导出文件包含 Frontmatter（title / source / source_id / author / created_at / saved_at / updated_at / tags / category / url）、Wiki 双链、标签与附件目录；同名不同来源文件会检测冲突后再询问是否覆盖。</p>
      </section>

      <!-- 通知与后台调度 -->
      <section class="ai-card">
        <div class="ai-card-title"><i class="fas fa-satellite-dish"></i> 追踪调度与通知</div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">自动分析追踪到的新动态</span><span class="row-sub">开启后在模型可用时生成摘要、分类、相关性判断；模型不可用时使用本地启发式摘要。追踪检查由后台调度器在应用运行期间定时执行。</span></div>
          <AppSwitch v-model="settings.autoAnalyzeTrackers" aria-label="自动分析追踪内容" />
        </div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">AI 通知</span><span class="row-sub">追踪发现、每日摘要、验证码暂停提醒等写入通知中心；符合条件时触发实时提示。</span></div>
          <AppSwitch v-model="settings.notificationsEnabled" aria-label="启用 AI 通知" />
        </div>
        <div class="compact-grid">
          <label>最低通知级别
            <select v-model="settings.minNotificationLevel" class="select-control"><option value="info">全部通知</option><option value="important">仅重要</option></select>
          </label>
          <label>勿扰开始<input v-model="quietStartTime" type="time" class="text-input" /></label>
          <label>勿扰结束<input v-model="quietEndTime" type="time" class="text-input" /></label>
          <label>调度轮询间隔（秒）<input v-model.number="settings.schedulerIntervalSecs" type="number" min="5" max="3600" class="text-input" /></label>
        </div>
        <div v-if="schedulerStatus" class="ai-scheduler-note">
          <i class="fas fa-circle-info"></i> {{ schedulerStatus.platformNote }}
          <span v-if="schedulerStatus.pausedCaptcha"> · {{ schedulerStatus.pausedCaptcha }} 个追踪因验证码暂停</span>
        </div>
      </section>

      <!-- AI 信息流 -->
      <section class="ai-card">
        <div class="ai-card-title"><i class="fas fa-rss"></i> AI 信息流设置</div>
        <div class="compact-grid">
          <label class="switch-row"><span>包含关注时间线</span><AppSwitch v-model="settings.feedIncludeFollowing" aria-label="包含关注时间线" /></label>
          <label class="switch-row"><span>包含热门动态 / 最新快讯</span><AppSwitch v-model="settings.feedIncludeHot" aria-label="包含热门动态" /></label>
          <label class="switch-row"><span>包含兴趣/关键词搜索</span><AppSwitch v-model="settings.feedIncludeSearch" aria-label="包含关键词搜索" /></label>
          <label class="switch-row"><span>包含追踪话题动态</span><AppSwitch v-model="settings.feedIncludeTopic" aria-label="包含话题动态" /></label>
          <label class="switch-row"><span>包含追踪产品动态</span><AppSwitch v-model="settings.feedIncludeProduct" aria-label="包含产品动态" /></label>
          <label>信息流条数上限<input v-model.number="settings.feedSize" type="number" min="5" max="80" class="text-input" /></label>
        </div>
      </section>

      <!-- 调用历史与错误日志 -->
      <section class="ai-card">
        <div class="ai-card-title"><i class="fas fa-clock-rotate-left"></i> 模型调用历史与错误日志</div>
        <div class="setting-row">
          <div class="row-info"><span class="row-label">最近调用</span><span class="row-sub">记录模型、Token 用量、耗时与脱敏后的错误信息；不记录 API Key。</span></div>
          <AppButton variant="secondary" size="sm" icon="fas fa-rotate" :loading="historyLoading" @click="loadHistory">刷新</AppButton>
        </div>
        <div v-if="callHistory.length" class="history-table-wrap">
          <table class="history-table">
            <thead><tr><th>时间</th><th>模型</th><th>Token</th><th>耗时</th><th>结果</th></tr></thead>
            <tbody>
              <tr v-for="item in callHistory.slice(0, 30)" :key="item.id" :class="{ 'is-error': !item.success }">
                <td>{{ formatAiTime(item.createdAt) }}</td>
                <td>{{ item.model }}</td>
                <td>{{ item.totalTokens || '-' }}</td>
                <td>{{ item.durationMs }}ms</td>
                <td class="history-error-cell">{{ item.success ? '成功' : (item.error || '失败') }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <p v-else class="row-sub">暂无调用记录。</p>
      </section>

      <div class="ai-settings-footer">
        <AppButton variant="primary" icon="fas fa-floppy-disk" :loading="saving" @click="saveAll">保存 AI 设置</AppButton>
        <span v-if="dirty" class="dirty-hint"><i class="fas fa-circle-dot"></i> 有未保存的修改</span>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import AppButton from '../../components/common/AppButton.vue';
import AppSwitch from '../../components/common/AppSwitch.vue';
import { AiApi, isAiBackendAvailable, normalizeAiError } from '../../api/ai';
import type { AiCallRecord, AiModelInfo, AiSecretStatus, AiSettings } from '../../types/ai';
import { requestConfirmation } from '../../utils/confirm';
import { showToast } from '../../utils/toast';
import { formatAiTime } from '../../utils/aiExport';

const defaultSettings: AiSettings = {
  providerBaseUrl: 'https://opencode.ai/inference/go',
  defaultModel: '',
  taskModels: {},
  timeoutSecs: 120,
  maxContextTokens: 32000,
  maxOutputTokens: 4096,
  stream: true,
  maxRetries: 2,
  retryBackoffMs: 800,
  maxAgentSteps: 8,
  maxToolCalls: 12,
  maxTaskTokens: 200000,
  embeddingEnabled: false,
  embeddingBaseUrl: '',
  embeddingModel: '',
  embeddingDimensions: 0,
  knowledgeChunkSize: 900,
  knowledgeChunkOverlap: 120,
  writeMode: 'disabled',
  writeScopes: ['read'],
  allowRemoteContent: true,
  allowPrivateMessages: false,
  includePageContext: true,
  autoAnalyzeTrackers: true,
  vaultPath: '',
  notificationsEnabled: true,
  quietStartMinute: 23 * 60,
  quietEndMinute: 7 * 60,
  minNotificationLevel: 'info',
  schedulerIntervalSecs: 30,
  feedIncludeFollowing: true,
  feedIncludeHot: true,
  feedIncludeSearch: true,
  feedIncludeTopic: true,
  feedIncludeProduct: true,
  feedSize: 30,
};

const taskModelOptions = [
  { key: 'chat', label: 'AI 对话 / 知识库问答' },
  { key: 'analysis', label: '动态分析' },
  { key: 'search', label: 'AI 智能搜索' },
  { key: 'creation', label: '创作中心' },
  { key: 'research', label: '产品研究 / 报告追问' },
  { key: 'tracking', label: '追踪分析 / 信息流理由' },
  { key: 'digest', label: '每日摘要' },
];

const isAndroid = /android/i.test(navigator.userAgent);
const settings = reactive<AiSettings>({ ...defaultSettings, taskModels: {}, writeScopes: ['read'] });
const loaded = ref(false);
const loadError = ref('');
const saving = ref(false);
const dirty = ref(false);
const secrets = reactive<AiSecretStatus>({ backend: 'protected-file', providerKeySet: false, embeddingKeySet: false });
const providerKeyInput = ref('');
const embeddingKeyInput = ref('');
const busySecret = ref(false);
const models = ref<AiModelInfo[]>([]);
const modelsSource = ref('');
const modelsLoading = ref(false);
const testing = ref(false);
const testResult = ref<any>(null);
const testError = ref('');
const usage = ref<any>(null);
const usageLoading = ref(false);
const usageNote = ref('');
const embeddingStats = ref<any>(null);
const embeddingStatus = ref<any>(null);
const testingEmbedding = ref(false);
const embeddingTestResult = ref<any>(null);
const busyEmbedding = ref(false);
const schedulerStatus = ref<any>(null);
const callHistory = ref<AiCallRecord[]>([]);
const historyLoading = ref(false);
const quietStartTime = ref('23:00');
const quietEndTime = ref('07:00');
let suppressDirty = false;

const writeModeHint = computed(() => {
  switch (settings.writeMode) {
    case 'dry-run': return '完整校验参数并返回预览，不会调用酷安写接口。';
    case 'confirm': return '每次写操作在应用内弹出确认框（展示目标与内容），60 秒超时自动拒绝。';
    case 'auto': return '写操作直接提交，仅用于可信环境；删除、私信仍会在代码层强制改为 confirm。';
    default: return '拒绝所有写操作，只允许读取工具。';
  }
});

function prettyJson(value: any): string {
  try { return JSON.stringify(value, null, 2); } catch { return String(value); }
}

function minutesToTime(minutes: number): string {
  const m = ((Number(minutes) || 0) % 1440 + 1440) % 1440;
  return `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
}

function timeToMinutes(time: string): number {
  const [h, m] = time.split(':').map((v) => Number(v));
  if (!Number.isFinite(h) || !Number.isFinite(m)) return 0;
  return Math.max(0, Math.min(1439, h * 60 + m));
}

function meterLabel(key: string): string {
  return ({ rolling: '5 小时窗口', weekly: '每周限额', monthly: '每月额度' } as Record<string, string>)[key] || key;
}

function applySettings(next: AiSettings) {
  suppressDirty = true;
  Object.assign(settings, {
    ...defaultSettings,
    ...next,
    taskModels: { ...(next.taskModels || {}) },
    writeScopes: [...(next.writeScopes || ['read'])],
  });
  if (!settings.writeScopes.includes('read')) settings.writeScopes.unshift('read');
  quietStartTime.value = minutesToTime(settings.quietStartMinute);
  quietEndTime.value = minutesToTime(settings.quietEndMinute);
  dirty.value = false;
  requestAnimationFrame(() => { suppressDirty = false; });
}

async function loadAll() {
  if (!isAiBackendAvailable) { loaded.value = true; return; }
  try {
    const status = await AiApi.getSettings();
    applySettings(status.settings);
    Object.assign(secrets, status.secrets);
    embeddingStats.value = status.embedding?.stats || null;
    embeddingStatus.value = status.embedding || null;
    loaded.value = true;
    try {
      const modelsRes = await AiApi.listModels(false);
      models.value = modelsRes.models || [];
      modelsSource.value = modelsRes.source || '';
    } catch { /* 模型缓存为空时忽略 */ }
    try {
      embeddingStatus.value = await AiApi.embeddingStatus();
      embeddingStats.value = embeddingStatus.value?.stats || embeddingStats.value;
    } catch { /* ignore */ }
    try { schedulerStatus.value = await AiApi.schedulerStatus(); } catch { /* ignore */ }
    await loadHistory();
    if (secrets.providerKeySet) void loadUsage(false);
  } catch (err) {
    loadError.value = normalizeAiError(err);
    loaded.value = true;
  }
}

async function loadModels(force: boolean) {
  if (!isAiBackendAvailable) return;
  modelsLoading.value = true;
  try {
    const res = await AiApi.listModels(force);
    models.value = res.models || [];
    modelsSource.value = res.source || '';
    if (res.warning) showToast(res.warning, 'info', 5000);
    else if (force) showToast(`已获取 ${models.value.length} 个模型`, 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  } finally {
    modelsLoading.value = false;
  }
}

async function saveSecret(kind: 'provider' | 'embedding') {
  const value = kind === 'provider' ? providerKeyInput.value.trim() : embeddingKeyInput.value.trim();
  if (!value) return;
  busySecret.value = true;
  try {
    const status = await AiApi.setSecret(kind, value);
    Object.assign(secrets, status);
    if (kind === 'provider') providerKeyInput.value = ''; else embeddingKeyInput.value = '';
    showToast('密钥已保存到安全存储', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    busySecret.value = false;
  }
}

async function clearSecret(kind: 'provider' | 'embedding') {
  const ok = await requestConfirmation({ title: '清除 API 密钥', message: `确定从安全存储中清除${kind === 'provider' ? '模型服务' : ' Embedding '} API Key 吗？`, confirmText: '清除', danger: true });
  if (!ok) return;
  busySecret.value = true;
  try {
    const status = await AiApi.setSecret(kind, '');
    Object.assign(secrets, status);
    if (kind === 'provider') usage.value = null;
    showToast('密钥已清除', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    busySecret.value = false;
  }
}

async function saveAll() {
  if (!isAiBackendAvailable) return;
  saving.value = true;
  try {
    // 保存设置前先写入尚未点保存的密钥输入，避免用户误以为丢失。
    if (providerKeyInput.value.trim()) {
      const status = await AiApi.setSecret('provider', providerKeyInput.value.trim());
      Object.assign(secrets, status);
      providerKeyInput.value = '';
    }
    if (embeddingKeyInput.value.trim()) {
      const status = await AiApi.setSecret('embedding', embeddingKeyInput.value.trim());
      Object.assign(secrets, status);
      embeddingKeyInput.value = '';
    }
    settings.quietStartMinute = timeToMinutes(quietStartTime.value);
    settings.quietEndMinute = timeToMinutes(quietEndTime.value);
    if (settings.writeMode === 'disabled') {
      settings.writeScopes = ['read'];
    } else if (!settings.writeScopes.includes('read')) {
      settings.writeScopes.unshift('read');
    }
    const res = await AiApi.saveSettings(JSON.parse(JSON.stringify(settings)));
    applySettings(res.settings);
    Object.assign(secrets, res.secrets);
    embeddingStatus.value = await AiApi.embeddingStatus();
    embeddingStats.value = embeddingStatus.value?.stats;
    showToast('AI 设置已保存', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  } finally {
    saving.value = false;
  }
}

async function testConnection() {
  if (providerKeyInput.value.trim()) await saveSecret('provider');
  testing.value = true;
  testError.value = '';
  testResult.value = null;
  try {
    const result = await AiApi.testConnection(!!settings.defaultModel);
    testResult.value = result;
    if (result.chatOk === false) testError.value = result.chatError || '对话测试失败';
    else showToast('连接测试完成', 'success');
    try {
      const modelsRes = await AiApi.listModels(false);
      models.value = modelsRes.models || [];
    } catch { /* ignore */ }
  } catch (err) {
    testError.value = normalizeAiError(err);
  } finally {
    testing.value = false;
  }
}

async function loadUsage(manual: boolean) {
  if (!secrets.providerKeySet) return;
  usageLoading.value = true;
  usageNote.value = '';
  try {
    const res = await AiApi.getUsage();
    if (res.usage && res.usage.usage) {
      usage.value = res.usage;
      usageNote.value = '';
    } else {
      usage.value = null;
      usageNote.value = '当前模型服务未提供用量接口数据（仅在接口实际提供时显示）。';
    }
  } catch (err) {
    usage.value = null;
    usageNote.value = `未获取到用量信息：${normalizeAiError(err)}`;
    if (manual) showToast(normalizeAiError(err), 'info', 5000);
  } finally {
    usageLoading.value = false;
  }
}

async function testEmbedding() {
  if (embeddingKeyInput.value.trim()) await saveSecret('embedding');
  testingEmbedding.value = true;
  embeddingTestResult.value = null;
  try {
    if (dirty.value) await saveAll();
    embeddingTestResult.value = await AiApi.testEmbedding();
    showToast('Embedding 服务测试成功', 'success');
  } catch (err) {
    embeddingTestResult.value = { ok: false, error: normalizeAiError(err) };
    showToast(normalizeAiError(err), 'error', 6000);
  } finally {
    testingEmbedding.value = false;
  }
}

async function buildEmbeddings() {
  busyEmbedding.value = true;
  try {
    if (dirty.value) await saveAll();
    const res = await AiApi.buildEmbeddings();
    showToast(`已生成 ${res.embedded || 0} 个切片的 Embedding`, 'success');
    embeddingStatus.value = await AiApi.embeddingStatus();
    embeddingStats.value = embeddingStatus.value?.stats;
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  } finally {
    busyEmbedding.value = false;
  }
}

async function clearEmbeddings() {
  const ok = await requestConfirmation({ title: '清除向量索引', message: '语义检索将降级为全文检索，直到重新生成 Embedding。是否继续？', confirmText: '清除', danger: true });
  if (!ok) return;
  busyEmbedding.value = true;
  try {
    const res = await AiApi.clearEmbeddings();
    embeddingStats.value = res.stats;
    embeddingStatus.value = await AiApi.embeddingStatus();
    showToast(`已清除 ${res.cleared} 个切片向量`, 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    busyEmbedding.value = false;
  }
}

async function chooseVault() {
  try {
    // Android 的 dialog 插件不支持文件夹选择器，改走系统 SAF 目录选择。
    const selected = isAndroid
      ? await invoke<string>('pick_vault_directory')
      : await (async () => {
          const { open } = await import('@tauri-apps/plugin-dialog');
          return await open({ directory: true, multiple: false, title: '选择 Obsidian Vault 目录' });
        })();
    if (selected === 'permission_required') {
      showToast('请开启“所有文件访问权限”，返回应用后会自动打开目录选择器', 'info', 6000);
      return;
    }
    if (typeof selected === 'string' && selected.trim()) {
      settings.vaultPath = selected;
      dirty.value = true;
      showToast('已选择 Vault 目录，请保存设置', 'success');
    }
  } catch (err) {
    showToast(`选择目录失败：${normalizeAiError(err)}`, 'error');
  }
}

async function exportVault() {
  if (dirty.value) await saveAll();
  try {
    const res = await AiApi.obsidianExport(undefined, false, false);
    if (res.conflicts?.length) {
      const ok = await requestConfirmation({ title: '检测到文件冲突', message: `有 ${res.conflicts.length} 个同名文件不属于当前知识库，未覆盖。是否强制写入？`, confirmText: '强制覆盖', danger: true });
      if (ok) await AiApi.obsidianExport(undefined, true, false);
    }
    showToast(`导出完成：新建 ${res.created?.length || 0}，更新 ${res.updated?.length || 0}，未变 ${res.unchanged?.length || 0}`, 'success', 5000);
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  }
}

async function loadHistory() {
  if (!isAiBackendAvailable) return;
  historyLoading.value = true;
  try {
    const res = await AiApi.getCallHistory(50);
    callHistory.value = res.history || [];
  } catch { /* ignore */ } finally {
    historyLoading.value = false;
  }
}

async function clearCallHistory() {
  const ok = await requestConfirmation({ title: '清空调用历史', message: '确定清空模型调用历史与错误日志吗？', confirmText: '清空', danger: true });
  if (!ok) return;
  try {
    await AiApi.clearCallHistory();
    callHistory.value = [];
    showToast('调用历史已清空', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function clearHistory() {
  const ok = await requestConfirmation({ title: '清除全部 AI 对话', message: '将删除所有 AI 对话、任务、工具调用记录、会话消息与分析缓存（不会删除知识库与设置）。此操作不可恢复，是否继续？', confirmText: '清除全部对话', danger: true });
  if (!ok) return;
  try {
    await AiApi.clearHistory();
    showToast('AI 对话历史已清除', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function clearKnowledge() {
  const ok = await requestConfirmation({ title: '清空个人知识库', message: '将删除全部知识条目、切片、全文索引与 Embedding 向量，且不可恢复（Obsidian 已导出的文件不受影响）。是否继续？', confirmText: '清空知识库', danger: true });
  if (!ok) return;
  try {
    await AiApi.clearKnowledge();
    showToast('知识库已清空', 'success');
    embeddingStatus.value = await AiApi.embeddingStatus();
    embeddingStats.value = embeddingStatus.value?.stats;
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

watch(settings, () => { if (!suppressDirty && loaded.value) dirty.value = true; }, { deep: true });
watch([quietStartTime, quietEndTime], () => { if (!suppressDirty && loaded.value) dirty.value = true; });

onMounted(loadAll);
</script>

<style scoped>
.ai-settings-page { display: flex; flex-direction: column; gap: 12px; }
.ai-settings-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
.ai-settings-head .section-title { display: block !important; margin: 0 0 4px; font-size: 18px; color: var(--text-primary); }
.ai-settings-sub { margin: 0; font-size: 12.5px; color: var(--text-secondary); line-height: 1.65; max-width: 720px; }
.ai-settings-head-actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.ai-link-btn { display: inline-flex; align-items: center; gap: 5px; color: var(--brand-primary); text-decoration: none; font-size: 12.5px; font-weight: 600; padding: 5px 8px; border-radius: 8px; }
.ai-link-btn:hover { background: var(--brand-soft); }
.ai-settings-sections { display: flex; flex-direction: column; gap: 12px; padding-bottom: 20px; }
.ai-card { background: var(--surface); border: 1px solid var(--border-light); border-radius: 13px; padding: 12px 14px; display: flex; flex-direction: column; gap: 8px; }
.ai-card-title { display: flex; align-items: center; gap: 7px; font-size: 14px; font-weight: 700; color: var(--text-primary); padding-bottom: 6px; border-bottom: 1px dashed var(--border-light); }
.ai-card-title i { color: var(--brand-primary); }
.ai-card .setting-row { align-items: center; }
.text-input { border: 1px solid var(--border-light); border-radius: 8px; background: var(--background-secondary); color: var(--text-primary); font: inherit; font-size: 12.5px; padding: 7px 9px; outline: none; min-width: 0; box-sizing: border-box; }
.text-input:focus { border-color: var(--brand-primary); }
.ai-url-input { width: min(340px, 100%); }
.ai-vault-input { width: min(300px, 100%); }
.ai-key-actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.ai-key-actions .text-input { width: 220px; }
.task-model-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(190px, 1fr)); gap: 8px; }
.task-model-item { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-secondary); }
.compact-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap: 9px; align-items: end; }
.compact-grid > label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-secondary); }
.compact-grid > label.switch-row { flex-direction: row; align-items: center; justify-content: space-between; border: 1px solid var(--border-light); border-radius: 8px; padding: 7px 9px; background: var(--background-secondary); min-height: 34px; box-sizing: border-box; }
.warning-inline { font-size: 12px; line-height: 1.6; color: #92400e; background: color-mix(in srgb, #f59e0b 10%, var(--surface)); border: 1px solid color-mix(in srgb, #f59e0b 32%, var(--border-light)); border-radius: 9px; padding: 8px 10px; }
.scope-checks { display: flex; align-items: center; gap: 8px 12px; flex-wrap: wrap; }
.ai-inline-check { display: inline-flex; align-items: center; gap: 5px; font-size: 12px; color: var(--text-secondary); cursor: pointer; }
.ok-text { color: #047857; }
.warn-text { color: #b45309; }
.ai-result-box { background: var(--background-secondary); border: 1px solid var(--border-light); border-radius: 10px; padding: 9px 11px; overflow: auto; max-height: 240px; }
.ai-result-box pre { margin: 0; font-size: 11.5px; line-height: 1.55; white-space: pre-wrap; word-break: break-word; color: var(--text-secondary); }
.ai-result-box.is-error { border-color: color-mix(in srgb, var(--danger, #e5484d) 35%, var(--border-light)); }
.ai-error-box { display: flex; align-items: center; gap: 8px; background: color-mix(in srgb, var(--danger, #e5484d) 9%, var(--surface)); border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 35%, var(--border-light)); color: var(--danger, #e5484d); border-radius: 10px; padding: 8px 11px; font-size: 12.5px; line-height: 1.5; }
.ai-usage-box { border: 1px solid var(--border-light); border-radius: 10px; padding: 10px 12px; background: var(--background-secondary); display: flex; flex-direction: column; gap: 8px; }
.ai-usage-box > strong { font-size: 12.5px; color: var(--text-primary); display: inline-flex; align-items: center; gap: 6px; }
.usage-meters { display: flex; flex-direction: column; gap: 7px; }
.usage-meter { display: grid; grid-template-columns: 84px 1fr minmax(160px, auto); gap: 8px; align-items: center; font-size: 11.5px; color: var(--text-secondary); }
.usage-bar { height: 7px; border-radius: 999px; background: var(--surface-hover); overflow: hidden; }
.usage-bar span { display: block; height: 100%; border-radius: 999px; background: var(--brand-primary); }
.usage-bar span.is-limited { background: var(--danger, #e5484d); }
.usage-value { color: var(--text-tertiary); text-align: right; }
.ai-scheduler-note { font-size: 12px; color: var(--text-secondary); background: var(--background-secondary); border-radius: 9px; padding: 8px 10px; line-height: 1.55; }
.history-table-wrap { overflow-x: auto; border: 1px solid var(--border-light); border-radius: 10px; max-height: 320px; overflow-y: auto; }
.history-table { width: 100%; border-collapse: collapse; font-size: 12px; }
.history-table th, .history-table td { padding: 7px 9px; border-bottom: 1px solid var(--border-light); text-align: left; vertical-align: top; }
.history-table th { background: var(--surface-hover); color: var(--text-secondary); position: sticky; top: 0; }
.history-table td { color: var(--text-secondary); }
.history-table tr.is-error td { color: #b91c1c; }
.history-error-cell { max-width: 360px; word-break: break-word; }
.ai-settings-footer { display: flex; align-items: center; gap: 10px; padding: 8px 0 4px; }
.dirty-hint { font-size: 12px; color: #b45309; display: inline-flex; align-items: center; gap: 5px; }
@media (max-width: 760px) {
  .ai-card { padding: 10px 11px; }
  .ai-settings-head .section-title { font-size: 16px; }
  .usage-meter { grid-template-columns: 72px 1fr; }
  .usage-value { grid-column: 1 / -1; text-align: left; }
}
</style>
