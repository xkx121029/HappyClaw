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
  args?: string;
  result?: string;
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

export interface BaoTask {
  task_id: string;
  title: string;
  status: "pending" | "running" | "done" | "failed" | "blocked" | string;
  target_agent_id?: string | null;
  target_name?: string | null;
  created_at?: number;
  updated_at?: number;
  summary?: string | null;
  unread?: boolean;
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
