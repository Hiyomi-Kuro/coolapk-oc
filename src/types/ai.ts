export type AiWriteMode = 'disabled' | 'dry-run' | 'confirm' | 'auto';

export interface AiTaskModels {
  [key: string]: string;
}

export interface AiSettings {
  providerBaseUrl: string;
  defaultModel: string;
  taskModels: AiTaskModels;
  timeoutSecs: number;
  maxContextTokens: number;
  maxOutputTokens: number;
  stream: boolean;
  maxRetries: number;
  retryBackoffMs: number;
  maxAgentSteps: number;
  maxToolCalls: number;
  maxTaskTokens: number;
  embeddingEnabled: boolean;
  embeddingBaseUrl: string;
  embeddingModel: string;
  embeddingDimensions: number;
  knowledgeChunkSize: number;
  knowledgeChunkOverlap: number;
  writeMode: AiWriteMode;
  writeScopes: string[];
  allowRemoteContent: boolean;
  allowPrivateMessages: boolean;
  includePageContext: boolean;
  autoAnalyzeTrackers: boolean;
  vaultPath: string;
  notificationsEnabled: boolean;
  quietStartMinute: number;
  quietEndMinute: number;
  minNotificationLevel: 'info' | 'important' | string;
  schedulerIntervalSecs: number;
  feedIncludeFollowing: boolean;
  feedIncludeHot: boolean;
  feedIncludeSearch: boolean;
  feedIncludeTopic: boolean;
  feedIncludeProduct: boolean;
  feedSize: number;
}

export interface AiSecretStatus {
  backend: string;
  providerKeySet: boolean;
  embeddingKeySet: boolean;
}

export interface AiPolicyStatus {
  writeMode: AiWriteMode;
  scopes: string[];
  allowPrivateMessages: boolean;
  defaultReadOnly: boolean;
}

export interface AiEmbeddingStats {
  chunks: number;
  embeddedChunks: number;
  items: number;
}

export interface AiSettingsStatus {
  settings: AiSettings;
  secrets: AiSecretStatus;
  policy: AiPolicyStatus;
  providerConfigured: boolean;
  embedding: {
    enabled: boolean;
    model: string;
    dimensions: number;
    ready: boolean;
    stats: AiEmbeddingStats;
  };
  modelsCache: { count: number; fetchedAt: number | null };
  ftsTrigram: boolean;
}

export interface AiModelInfo {
  id: string;
  name?: string;
  type?: string;
  kind?: string;
  supportsTools?: boolean;
  limit?: { context?: number; output?: number };
  cost?: any;
  [key: string]: any;
}

export interface AiButton {
  id: string;
  name: string;
  icon: string;
  description: string;
  systemPrompt: string;
  userPromptTemplate: string;
  outputFormat: 'markdown' | 'text' | 'json' | string;
  applicableContext: string[];
  modelOverride: string;
  enabledTools: string[];
  allowComments: boolean;
  knowledgeEnabled: boolean;
  webSearchEnabled: boolean;
  enabled: boolean;
  sortOrder: number;
  createdAt: number;
  updatedAt: number;
  builtin?: boolean;
}

export interface AiConversation {
  id: string;
  title: string;
  kind: string;
  model: string;
  createdAt: number;
  updatedAt: number;
  messageCount?: number;
  preview?: string;
}

export interface AiMessageRecord {
  id: string;
  role: 'user' | 'assistant' | string;
  content: string;
  reasoning?: string;
  model?: string;
  usage?: any;
  extra?: any;
  createdAt: number;
}

export interface AiToolCallRecord {
  id: string;
  taskId?: string;
  conversationId?: string;
  name: string;
  arguments: any;
  resultSummary: string;
  success: boolean;
  error: string;
  durationMs: number;
  requiresConfirmation?: boolean;
  scope?: string;
  createdAt: number;
}

export interface AiToolStep {
  callId: string;
  name: string;
  arguments: any;
  status: 'running' | 'done' | 'error';
  summary?: string;
  preview?: string;
  error?: string;
  durationMs?: number;
  requiresConfirmation?: boolean;
  startedAt: number;
}

export interface AiSourceRef {
  index?: number;
  label?: string;
  itemId?: string;
  title?: string;
  sourceUrl?: string;
  sourceId?: string;
  sourceType?: string;
  author?: string;
  score?: number;
  snippet?: string;
}

export interface AiTaskStreamState {
  taskId: string;
  conversationId: string;
  kind: string;
  stage: string;
  detail: string;
  content: string;
  reasoning: string;
  toolSteps: AiToolStep[];
  status: 'starting' | 'running' | 'done' | 'error' | 'cancelled';
  error: string;
  messageId?: string;
  model?: string;
  usage?: any;
  sources: AiSourceRef[];
  analysisMeta?: any;
  extra?: any;
  startedAt: number;
  finishedAt?: number;
}

export interface AiEvent {
  taskId: string;
  conversationId: string;
  event: string;
  data: any;
}

export interface AiStartResult {
  taskId?: string;
  conversationId?: string;
  cached?: boolean;
  cacheKey?: string;
  createdAt?: number;
  result?: any;
}

export interface KnowledgeItem {
  id: string;
  title: string;
  content: string;
  summary: string;
  sourceType: string;
  sourceUrl: string;
  sourceId: string;
  author: string;
  publishedAt?: number | null;
  savedAt: number;
  tags: string[];
  category: string;
  keywords: string[];
  topics: string[];
  products: string[];
  analysis: string;
  images: string[];
  updatedAt: number;
  chunkCount: number;
  embeddedCount: number;
  enrichMode?: string;
}

export interface KnowledgeDraft {
  id?: string;
  title?: string;
  content?: string;
  summary?: string;
  sourceType?: string;
  sourceUrl?: string;
  sourceId?: string;
  author?: string;
  publishedAt?: number | null;
  tags?: string[];
  category?: string;
  keywords?: string[];
  topics?: string[];
  products?: string[];
  analysis?: string;
  images?: string[];
  note?: string;
  enrich?: boolean;
}

export interface RetrievalHit {
  chunkId: number;
  itemId: string;
  title: string;
  content: string;
  sourceUrl: string;
  sourceId: string;
  sourceType: string;
  author: string;
  score: number;
  keywordScore: number;
  semanticScore?: number | null;
  chunkIndex: number;
}

export interface RetrievalOutcome {
  hits: RetrievalHit[];
  mode: string;
  warning?: string | null;
  embeddingUsed: boolean;
}

export interface AiReport {
  id: string;
  title: string;
  kind: string;
  topic: string;
  question: string;
  contentMarkdown: string;
  sources: any;
  tags: string[];
  conversationId?: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface AiTracker {
  id: string;
  trackerType: 'user' | 'topic' | 'product' | 'keyword' | string;
  target: string;
  label: string;
  extra: Record<string, any>;
  filters: Record<string, any>;
  enabled: boolean;
  notifyEnabled: boolean;
  notifyLevel: string;
  intervalMinutes: number;
  createdAt: number;
  lastCheckedAt?: number | null;
  nextRunAt?: number | null;
  lastStatus: string;
  lastError: string;
  lastDigestAt?: number | null;
  recentSeen?: Array<{
    feedId: string;
    firstSeenAt: number;
    score: number;
    summary: string;
    categories: string;
    worthReading: boolean;
    relation: string;
  }>;
}

export interface AiTrackerRun {
  id: string;
  trackerId: string;
  startedAt: number;
  finishedAt?: number | null;
  status: string;
  message: string;
  itemsFound: number;
  newItems: number;
}

export interface AiNotification {
  id: string;
  trackerId?: string | null;
  notificationType: string;
  title: string;
  body: string;
  feedId?: string | null;
  level: string;
  read: boolean;
  createdAt: number;
  dedupeKey?: string;
}

export interface AiFeedRecommendation {
  feedId: string;
  title: string;
  summary: string;
  reason: string;
  category: string;
  score: number;
  author: string;
  url: string;
  feed: any;
  shownAt?: number | null;
}

export interface AiCallRecord {
  id: string;
  taskId: string;
  conversationId: string;
  model: string;
  endpoint: string;
  promptTokens: number;
  completionTokens: number;
  totalTokens: number;
  cost?: number | null;
  durationMs: number;
  success: boolean;
  error: string;
  createdAt: number;
}

export interface AiInterest {
  id: string;
  kind: string;
  value: string;
  weight: number;
  updatedAt: number;
}
