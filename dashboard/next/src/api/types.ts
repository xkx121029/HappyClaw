/** Domain types shared by the console. Shapes mirror the FastAPI responses. */

export type AgentState = "running" | "stopped" | "failed" | "starting" | "stopping" | "created" | string;

export interface Agent {
  id: number;
  agent_id: string;
  name: string;
  description: string | null;
  persona_mbti: string | null;
  default_model: string | null;
  system_prompt: string | null;
  template_name: string | null;
  state: AgentState;
  last_error: string | null;
  /** Cloud-collab shadow expert whose bridge connection dropped. */
  bridge_disconnected?: boolean;
  icon: string | null;
  icon_name: string | null;
  icon_url: string | null;
  color: string | null;
  config: Record<string, unknown>;
  knowledge_base_ids?: string[];
  mcp_servers?: string[];
  skill_package_ids?: string[];
  unread_count?: number;
  bootstrap_pending?: boolean;
  kind?: "expert" | "team" | "bao" | string;
  bao_scope?: "global" | "project" | "team" | null;
  member_ids?: string[];
  origin?: string;
  welcome_message?: string | null;
  is_shared?: boolean;
  is_owner?: boolean;
  owner_username?: string | null;
  setup_hint?: string;
  capability_summary?: string;
  capabilities?: {
    domains: string[];
    tools: string[];
    skills: string[];
    model_tier: string;
    io: Record<string, unknown>;
  };
}

export interface AgentCreateBody {
  name: string;
  description?: string | null;
  template_name?: string | null;
  system_prompt?: string | null;
  default_model?: string | null;
  config?: Record<string, unknown>;
  knowledge_base_ids?: string[];
  mcp_servers?: string[];
  icon_name?: string | null;
  color?: string | null;
}

export interface Thread {
  thread_id: string;
  title: string | null;
  channel_type: string;
  session_key: string;
  last_active: number;
  created_at: number;
  is_active?: boolean;
  has_messages?: boolean;
  pinned?: boolean;
  unread_count?: number;
  model_ref?: string | null;
  reasoning_mode?: "auto" | "enabled" | "disabled" | null;
  reasoning_effort?: string | null;
  conversation_mode?: "ask" | "plan" | "craft" | null;
  pending_plan_path?: string | null;
  artifacts?: Array<string | { path: string; agent_id?: string }>;
  artifact_refs?: Array<{ path: string; agent_id?: string }>;
  turn_active?: boolean;
  awaiting_user?: boolean;
  quick_chat?: boolean;
  workspace_kind?: string | null;
  workspace_dir?: string | null;
  project_id?: string | null;
  project_name?: string | null;
}

export type ChatRole = "user" | "assistant" | "system" | "tool";

export interface ChatAttachment {
  url: string;
  kind: "image" | "file";
  filename?: string;
  mediaType?: string;
}

export interface ToolCallView {
  id: string;
  name: string;
  displayName?: string;
  args?: string;
  result?: string;
  artifact?: unknown;
  status: "running" | "done" | "error";
}

export interface ChatMessage {
  id: string;
  role: ChatRole;
  content: string;
  reasoning?: string;
  timestamp?: number;
  status?: "streaming" | "done" | "error";
  errorCode?: string;
  attachments?: ChatAttachment[];
  toolCalls?: ToolCallView[];
  usage?: { input_tokens?: number; output_tokens?: number; total_tokens?: number };
  durationMs?: number;
  speakerAgentId?: string;
}

export interface ThreadHistory {
  thread_id: string;
  messages: Array<{
    role: string;
    content: unknown;
    id?: string;
    timestamp?: number;
    status?: string;
    error_code?: string;
    usage?: unknown;
    agent_id?: string;
  }>;
  pinned?: boolean;
  model_ref?: string | null;
  reasoning_mode?: "auto" | "enabled" | "disabled" | null;
  conversation_mode?: "ask" | "plan" | "craft" | null;
  pending_plan_path?: string | null;
  has_more?: boolean;
  limit?: number;
  offset?: number;
  next_cursor?: string | null;
  turn_active?: boolean;
  hitl_pending?: HitlPending | null;
  artifact_refs?: Array<{ path: string; agent_id?: string }>;
}

export interface HitlPending {
  pending_id?: string;
  action_requests?: Array<{
    name?: string;
    description?: string;
    args?: unknown;
    tool_name?: string;
  }>;
  question?: string;
  options?: string[];
  kind?: string;
}

export interface AskOption {
  label: string;
  description?: string;
}

/** One structured question inside an ``ask_user_question`` HITL pause. */
export interface AskQuestion {
  question: string;
  header?: string;
  options?: AskOption[];
  multi_select?: boolean;
}

/** One paused HITL turn, projected for the Home inbox. */
export interface PendingHitlItem {
  pendingId: string;
  agentId: string;
  threadId: string;
  sessionTitle: string | null;
  createdAtMs: number;
  /** ``question`` is ``ask_user_question``; ``approval`` needs the chat page. */
  kind: "question" | "approval";
  questions: AskQuestion[];
  actionRequests: Array<{ name: string; description?: string | null }>;
}

export interface CronJob {
  cron_id: string;
  agent_id: string;
  name: string;
  schedule: string;
  prompt: string;
  enabled: boolean;
  timezone?: string | null;
  last_run_at?: number | null;
  last_status?: string | null;
  next_run_at?: number | null;
  created_at?: number;
  updated_at?: number;
}

export interface CronRun {
  run_id: string;
  cron_id: string;
  status: "running" | "ok" | "error" | "missed" | "skipped" | string;
  started_at: number;
  finished_at?: number | null;
  output?: string | null;
  error?: string | null;
}

export interface Provider {
  provider_id: string;
  name: string;
  kind: string;
  base_url?: string | null;
  api_key_set?: boolean;
  models?: string[];
  enabled?: boolean;
  is_default?: boolean;
}

export interface ResolvedModel {
  ref: string;
  provider_id: string;
  provider_name: string;
  model: string;
  label?: string;
  context_window?: number | null;
  supports_tools?: boolean;
}

export interface SkillPackage {
  package_id: string;
  name: string;
  description?: string | null;
  version?: string | null;
  author?: string | null;
  icon_url?: string | null;
  skill_count?: number;
  installed?: boolean;
  writable?: boolean;
  source?: string | null;
}

export interface KnowledgeBase {
  kb_id: string;
  name: string;
  description?: string | null;
  document_count?: number;
  embedding_model?: string | null;
  status?: string | null;
  created_at?: number;
  updated_at?: number;
}

export interface KnowledgeDocument {
  doc_id: string;
  kb_id: string;
  name: string;
  size?: number;
  status?: string | null;
  chunk_count?: number;
  updated_at?: number;
}

export interface ConnectorInstance {
  instance_id: string;
  kind: string;
  name: string;
  status?: string | null;
  enabled?: boolean;
  config?: Record<string, unknown>;
  created_at?: number;
}

export interface PluginUiSurfaceDeclaration {
  id: string;
  slot: string;
  title: string;
  supported: boolean;
  reason_code: string | null;
}

export interface PluginUiPageDeclaration {
  id: string;
  path: string;
  title: string;
  titles?: Record<string, string>;
  supported: boolean;
  reason_code: string | null;
}

export interface PluginUiNavDeclaration {
  id: string;
  title: string;
  titles?: Record<string, string>;
  icon?: string | null;
  order: number;
  supported: boolean;
  reason_code: string | null;
}

export interface PluginUiInvokeDeclaration {
  tools: string[];
  timeout_seconds: number;
}

export interface PluginUiDescriptor {
  entry?: string;
  manifest?: string;
  surfaces?: PluginUiSurfaceDeclaration[];
  pages?: PluginUiPageDeclaration[];
  nav?: PluginUiNavDeclaration | null;
  invoke?: PluginUiInvokeDeclaration | null;
}

export interface PluginToolMeta {
  name: string;
  description?: string;
  config_fields?: Array<{ name: string; label?: string }>;
}

/**
 * Installed / catalog plugin row. Backend ``GET /api/plugins`` uses the
 * legacy manifest shape (``id``); ``plugin_id`` is normalised in the API
 * layer so call sites can use either name.
 */
export interface PluginInfo {
  plugin_id: string;
  id?: string;
  version?: string | null;
  name?: string | null;
  description?: string | null;
  author?: string | null;
  kind?: string | null;
  icon?: string | null;
  icon_url?: string | null;
  group?: string | null;
  source?: string | null;
  path?: string | null;
  requires?: string[];
  loaded?: boolean;
  enabled?: boolean;
  visibility?: "all" | "groups";
  group_ids?: string[];
  error?: string | null;
  capabilities?: string[];
  ui?: PluginUiDescriptor | null;
  tools?: PluginToolMeta[];
  /** DSH client bundle endpoint served by `/api/dsh-compat/ui/{native_id}/client.js`. */
  client_url?: string | null;
  client_code?: string | null;
  client_slots?: string[];
  client_unsupported_slots?: string[];
}

export interface PluginUiCapabilities {
  api_version: number;
  trust: {
    model: string;
    sandboxed: boolean;
    warning: string;
  };
  slots: Array<{ id: string; title: string }>;
  data: Array<{ domain: string; description: string; refresh_seconds: number | null }>;
  events: Array<{ name: string; description: string }>;
  data_domains?: string[];
  event_names?: string[];
  pages?: {
    api_version: number;
    max_pages: number;
    route: string;
    description: string;
  };
  invoke?: {
    endpoint: string;
    content_types: string[];
    max_timeout_seconds: number;
    file_fields: string;
    data_endpoint: string;
  };
}

export interface MarketPlugin extends PluginInfo {
  installed?: boolean;
  installed_version?: string | null;
  update_available?: boolean;
  install_kind?: "bundled" | "archive";
}

export interface UnifiedPluginRow extends PluginInfo {
  source?: "happyclaw" | "dsh" | string;
  native_id?: string;
  global_enabled?: boolean;
  agent_enabled?: boolean;
  state?: string | null;
  reason_code?: string | null;
  reason?: string;
  versions?: string[];
  install_dir?: string | null;
  source_url?: string | null;
}

export type PluginBackendMode = "happyclaw" | "dsh" | "fusion";
export type PluginBackendScope = "global" | "project" | "agent" | "thread";

export interface PluginBackendResolution {
  mode: PluginBackendMode;
  source: "thread" | "agent" | "project" | "global" | "default";
  scope_id?: string | null;
  ignored: Array<{ scope: string; value: string }>;
  available: PluginBackendMode[];
  default: PluginBackendMode;
  overrides: Record<string, string>;
  dsh_runtime: {
    enabled: boolean;
    override: boolean | null;
    preference: boolean | null;
  };
}

export interface DshRuntimeStatus {
  status: "missing" | "visible" | "not_visible" | "not_loaded" | "broken" | string;
  visible_to_agents: boolean;
  executable: boolean;
  error_code: string | null;
  reason: string;
  notes: string[];
  surface_supported?: boolean;
  surface_reason_code?: string | null;
  surface_reason?: string;
}

export interface DshMarketError {
  code: string;
  message: string;
  details?: Record<string, unknown>;
}

export interface DshMarketSource {
  url: string;
  builtin?: boolean;
  status: "ok" | "stale" | "slow" | "error" | "unknown";
  error?: DshMarketError | null;
  entry_count: number;
  diagnostics?: string;
  fetched_at: string | null;
  stale?: boolean;
  budget_seconds?: number | null;
  elapsed_ms?: number | null;
}

export interface DshMarketEntry {
  plugin_id: string;
  package_name?: string | null;
  name: string;
  description?: string | null;
  icon?: string | null;
  homepage?: string | null;
  tags?: string[];
  source_url?: string | null;
  versions: string[];
  recommended_version?: string | null;
  installed: boolean;
  installed_version?: string | null;
  update_available: boolean;
  runtime: DshRuntimeStatus;
}

export interface DshMarketView {
  market_root?: string;
  sources: DshMarketSource[];
  entries: DshMarketEntry[];
  total: number;
  page: number;
  page_size: number;
  total_pages: number;
  query: string;
  fetched_at?: string;
  cached?: boolean;
}

export interface DshStageState {
  name: string;
  env: string;
  configured: boolean;
  effective: boolean;
  gated_by_master: boolean;
}

export interface DshFailureRecord {
  at: string;
  kind: "load" | "execute" | string;
  plugin_id: string;
  code: string;
  reason: string;
  detail: string;
}

export interface DshStatusView {
  schema_version: number;
  generated_at: string;
  runtime: {
    enabled: boolean;
    ready: boolean;
    reason_code: string | null;
    reason: string;
    node: { required: boolean; available: boolean | null; version: string | null };
  };
  stages: DshStageState[];
  sources?: {
    checked_at: string | null;
    probed: boolean;
    items: DshMarketSource[];
  };
  installed?: unknown[];
  last_failure: DshFailureRecord | null;
  recent_failures?: DshFailureRecord[];
}

export interface DshDependencyReport {
  status: "skipped" | "present" | "installed" | "failed" | string;
  manager: string | null;
  missing: string[];
  code: string | null;
  cause: "network" | "permission" | "resolve" | "tool" | "unknown" | string | null;
  message: string;
  output_tail?: string;
  duration_ms: number;
}

export interface DshInstallResult {
  plugin_id: string;
  version: string;
  previous_version?: string | null;
  source?: string;
  install_dir?: string;
  status: string;
  dependency?: DshDependencyReport | null;
  runtime: DshRuntimeStatus;
}

export interface DshInstallProgress {
  plugin_id: string;
  action: "install" | "upgrade";
  phase: "queued" | "download" | "dependencies" | "probe" | "done" | string;
  status: "running" | "ok" | "not_ready" | "failed" | string;
  progress: number;
  message: string;
  detail: string;
  error_code: string | null;
  started_at?: string;
  updated_at?: string;
  finished_at?: string | null;
}

export interface DshUninstallResult {
  plugin_id: string;
  version: string;
  install_dir?: string;
  cleaned: boolean;
  remaining_versions: string[];
}

export interface UsageBucket {
  key: string;
  label: string;
  input_tokens: number;
  output_tokens: number;
  total_tokens: number;
  turns: number;
}

export interface UsageSummary {
  window: string;
  granularity: string;
  range_start: number | null;
  range_end: number | null;
  input_tokens: number;
  output_tokens: number;
  total_tokens: number;
  turns: number;
  avg_per_turn: number;
  buckets: UsageBucket[];
}

export interface HealthInfo {
  status?: string;
  version?: string;
  commit?: string;
  dashboard_built_at?: string;
  [key: string]: unknown;
}

/** One row of Bao's server-side dispatch ledger (``/bao/tasks``). */
export interface BaoTask {
  id: string;
  agent_id: string;
  agent_name: string;
  thread_id: string;
  session_title: string;
  project_key?: string;
  project_name?: string | null;
  task_text: string;
  source?: string;
  route_reason?: {
    code: string;
    params: Record<string, string | number>;
  } | null;
  status: "pending" | "running" | "awaiting" | "done" | "failed" | string;
  result_text?: string | null;
  error_text?: string | null;
  created_at: number;
  dispatched_at?: number;
  updated_at: number;
  completed_at?: number | null;
  acknowledged_at?: number | null;
  followup_count?: number;
  last_followup_at?: number | null;
  eval_status?: string | null;
  run_id?: string | null;
}

export interface BridgeConnection {
  connection_id: string;
  display_name: string;
  status: "connected" | "disconnected" | string;
  icon_name?: string | null;
  inbound?: boolean;
  has_password?: boolean;
  is_owner?: boolean;
  owner_username?: string | null;
  owner_display_name?: string | null;
  created_at?: number;
}

export interface AcpRunner {
  runner: string;
  name: string;
  installed?: boolean;
  version?: string | null;
  description?: string | null;
  /** Raw runner config, echoed back on update so PUT does not reset fields. */
  raw?: Record<string, unknown>;
}

export interface DeviceLinkStatus {
  paired: boolean;
  device_name?: string | null;
  connected?: boolean;
  last_seen?: number | null;
  address?: string | null;
}

export interface PhoneAccessState {
  enabled: boolean;
  bind_host?: string | null;
  token?: string | null;
  restart_required?: boolean;
  urls?: string[];
}

export interface RuntimeActivity {
  agents?: Array<{
    agent_id: string;
    name: string;
    state: string;
    active_threads?: number;
    last_active?: number | null;
  }>;
  [key: string]: unknown;
}
