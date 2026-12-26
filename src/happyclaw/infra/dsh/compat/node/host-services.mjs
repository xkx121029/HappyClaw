/**
 * Host services handed to a DSH bundle's Cordis context.
 *
 * ``createHostServices`` is shared by the disposable probe and the persistent
 * runner so both exercise the same surface. Methods the adapter cannot honour
 * are recorded in ``state.unsupported`` (and surface in ``/status``) instead of
 * crashing the mount; methods that do real work go through ``rpc`` to Python.
 */

const noop = () => {};

/**
 * Services the host half can resolve but cannot honour. The runner reports one
 * ``service:<name>:<code>`` entry per declared gap so ``/status`` explains *why*
 * a capability is missing instead of the plugin silently doing nothing.
 */
export const SERVICE_GAPS = {
  "webServer.tapIndex": {
    code: "HOST_SERVER_HOOK_UNSUPPORTED",
    reason: "宿主不向插件开放服务端 index.html 注入；浏览器半边用等价注入覆盖可见效果",
  },
};

/** Attachment failures are per-call; the service itself is real. */
const ATTACHMENT_FALLBACK = {
  code: "HOST_ATTACHMENT_NOT_FOUND",
  reason: "附件写入了插件数据目录，但宿主 RPC 没有返回可读引用",
};

/** Structured refusal: callers see a stable code instead of ``undefined``. */
function refusal(serviceName, code, reason) {
  return { ok: false, service: serviceName, code, reason };
}

/** JSON-safe projection of a job result; never throws on cycles. */
function toJson(value, depth = 0) {
  if (value === undefined) return null;
  if (value === null || typeof value === "number" || typeof value === "string" || typeof value === "boolean") {
    return value;
  }
  if (depth > 3) return String(value);
  if (Array.isArray(value)) return value.slice(0, 50).map((item) => toJson(item, depth + 1));
  if (typeof value === "object") {
    const out = {};
    for (const key of Object.keys(value).slice(0, 50)) {
      try {
        out[key] = toJson(value[key], depth + 1);
      } catch {
        out[key] = null;
      }
    }
    return out;
  }
  return String(value);
}

function unknownRecorder(name, unsupported) {
  return new Proxy(
    {},
    {
      get(_target, property) {
        if (typeof property === "symbol") return undefined;
        unsupported.add(`${name}.${String(property)}`);
        return () => undefined;
      },
      has() {
        return true;
      },
    },
  );
}

function service(name, methods, unsupported) {
  const proxy = new Proxy(methods, {
    get(target, property) {
      if (property in target) return target[property];
      if (typeof property === "symbol") return undefined;
      unsupported.add(`${name}.${String(property)}`);
      return () => undefined;
    },
  });
  return proxy;
}

/** Service names the host owns; filled from the real service map below. */
export const hostServiceNames = new Set();

/**
 * Authoritative DSH host service catalog (DeepSeek Harness 0.3.0-rc.2,
 * extracted from the `inject` / `ctx.get` / `ctx.provide` declarations of all
 * 391 `@deepseek-ai` packages). Registering a refusal facade for every name
 * keeps a plugin's Cordis fiber active even when it declares services the
 * adapter does not implement, so ``apply()`` actually runs instead of being
 * silently skipped as INACTIVE by Cordis's inject gate.
 */
export const DSH_SERVICE_CATALOG = [
  "actionCards", "agentDefaultModel", "agentPresets", "agentTeams", "agents",
  "appExit", "appReady", "approval", "attachments", "authorization",
  "clientModules", "cmdlineArgs", "commands", "compaction", "computerUse",
  "configEditor", "connection", "connectorAccounts", "cordisInspect",
  "credentials", "cuaAnimationPreference", "cuaCompanionLauncher",
  "cuaInputPreference", "cuaPreviewPreference", "cuaPrograms",
  "deepseekAccount", "deepseekAuth", "deepseekLlmApiExtensions",
  "desktopFiles", "desktopFrameReceiver", "deviceHub", "directoryPicker",
  "dshHomePath", "dshPath", "execHosts", "fileUploads", "forge",
  "forgeSession", "frameForwarding", "fs", "goals", "headlessStartup",
  "inspector", "jobs", "launchEnvironment", "llm", "loader", "mcpManager",
  "officeKit", "otel", "permissionPresets", "piAiProviders", "pluginManager",
  "pluginPackages", "productTelemetry", "profileContext", "ptcRuntime",
  "remoteAccess", "sandbox", "sandboxPolicy", "sdkSessionActivation",
  "sessionController", "sessionData", "sessionPersistence",
  "sessionProjectionCache", "sessionProjections", "sessionQuery",
  "sessionTitle", "sessions", "settings", "sharedTexture", "shell",
  "shellEnv", "skills", "speechToText", "spillStore", "storage",
  "storageDomain", "subagentModelSelection", "subagents", "subprocess",
  "systemPrompt", "terminalController", "terminals", "textToSpeech",
  "tokenMeter", "toolExecHosts", "toolResultPruner", "tools", "translator",
  "typert", "typertGateway", "userQuestions", "web", "webApp", "webServer",
  "workflowEngine", "workingDirectory", "workspaceChanges", "workspaceFiles",
  "workspaceRegistry", "worktrees",
];

/** Refusal facade for a declared service the adapter does not implement. */
export function refusalService(name, unsupported) {
  return new Proxy(
    {},
    {
      get(_target, property) {
        if (typeof property === "symbol") return undefined;
        const member = String(property);
        const code = "HOST_SERVICE_UNAVAILABLE";
        unsupported.add(`service:${name}.${member}:${code}`);
        return () => refusal(name, code, `宿主尚未实现 DSH 服务 ${name}.${member}`);
      },
      has() {
        return true;
      },
    },
  );
}

/**
 * Provide refusal facades for all known DSH services plus any extra name a
 * bundle declares in ``inject``. Returns the set of fallback names so callers
 * can exclude them from plugin-published service summaries.
 */
export function ensureDeclaredServices(ctx, declared, unsupported) {
  const fallback = new Set();
  const names = new Set(DSH_SERVICE_CATALOG);
  // Cordis treats dotted names (``remote.pluginManager``) as exact service
  // keys, so register the full declared name, not just its first segment.
  for (const raw of declared) names.add(String(raw).trim());
  for (const name of names) {
    if (!name || hostServiceNames.has(name)) continue;
    if (name in ctx.reflect.props) continue;
    try {
      ctx.provide(name, refusalService(name, unsupported));
      fallback.add(name);
    } catch {
      /* already provided by another mount or a Cordis builtin */
    }
  }
  return fallback;
}

/**
 * @param {{pluginId: string, rpc: (method: string, params?: object) => Promise<any>, mode?: string}} options
 */
export function createHostServices({ pluginId, rpc, mode = "runner" }) {
  const routes = [];
  const tools = [];
  const prompts = [];
  const unsupported = new Set();

  const webServerTapIndex = () => {
    unsupported.add("webServer.tapIndex:HOST_SERVER_HOOK_UNSUPPORTED");
    return refusal(
      "webServer",
      SERVICE_GAPS["webServer.tapIndex"].code,
      SERVICE_GAPS["webServer.tapIndex"].reason,
    );
  };

  const webServer = service(
    "webServer",
    {
      register: (route) => {
        if (!route) return noop;
        routes.push({
          kind: String(route.kind || route.method || "get").toLowerCase(),
          path: String(route.path || "/"),
          handler: route.handler || route.handle || route.fn,
        });
        return () => {
          const index = routes.indexOf(route);
          if (index >= 0) routes.splice(index, 1);
        };
      },
      routes: () => routes.map(({ kind, path }) => ({ kind, path })),
      tapIndex: webServerTapIndex,
      tap: webServerTapIndex,
      addMiddleware: webServerTapIndex,
    },
    unsupported,
  );

  const toolsService = service(
    "tools",
    {
      register: (definition) => {
        if (!definition) return noop;
        const name = String(definition.name || definition.id || "");
        const handler = definition.handler || definition.execute || definition.run || definition.call;
        const parameters =
          definition.parameters || definition.schema || definition.inputSchema || {
            type: "object",
            properties: {},
          };
        tools.push({
          name,
          description: String(definition.description || ""),
          parameters,
          handler,
          definition,
        });
        void rpc("tools.register", {
          name,
          description: String(definition.description || ""),
          parameters,
        });
        return () => {
          const index = tools.findIndex((item) => item.name === name);
          if (index >= 0) tools.splice(index, 1);
        };
      },
      get: (name) => tools.find((item) => item.name === name),
      list: () => tools.map((item) => item.name),
    },
    unsupported,
  );

  const promptDefs = (kind) => (definition) => {
    if (!definition) return noop;
    prompts.push({ ...definition, kind, text: definition.text });
    void rpc("prompt.section", {
      kind,
      name: String(definition.name || definition.id || ""),
      order: definition.order ?? 0,
    });
    return () => {
      const index = prompts.indexOf(definition);
      if (index >= 0) prompts.splice(index, 1);
    };
  };

  const systemPrompt = service(
    "systemPrompt",
    {
      section: promptDefs("section"),
      context: promptDefs("context"),
      // Real DSH packages (``@deepseek-ai/dsh-tools``) consult these; the host
      // does not assemble tool guidance itself, so they stay inert.
      tools: () => noop,
      getSectionOrder: () => 100,
    },
    unsupported,
  );

  const sessions = service(
    "sessions",
    {
      list: () => rpc("sessions.list").then((value) => (Array.isArray(value) ? value : [])),
      get: (id) => rpc("sessions.get", { id }),
      current: () => rpc("sessions.current"),
      open: (id) => rpc("sessions.open", { id }),
      on: () => noop,
    },
    unsupported,
  );

  const agents = service(
    "agents",
    {
      list: () => rpc("agents.list").then((value) => (Array.isArray(value) ? value : [])),
      get: (id) => rpc("agents.get", { id }),
      create: (options) => rpc("agents.create", options || {}),
    },
    unsupported,
  );

  const subagents = service(
    "subagents",
    {
      list: () => rpc("subagents.list").then((value) => (Array.isArray(value) ? value : [])),
      start: (options) => rpc("subagents.start", options || {}),
      startActivation: (options) => rpc("subagents.startActivation", options || {}),
    },
    unsupported,
  );

  const remote = service(
    "remote",
    {
      call: (method, params) => rpc("remote.call", { method, params, pluginId }),
      query: (method, params) => rpc("remote.call", { method, params, pluginId }),
      session: (id) => rpc("sessions.get", { id }),
      directoryPicker: () => rpc("directory.pick", { pluginId }),
      $on: () => noop,
    },
    unsupported,
  );

  const locale = service(
    "locale",
    {
      current: () => "zh",
      getLocale: () => "zh",
      register: () => noop,
      t: (key) => String(key),
    },
    unsupported,
  );

  const settings = service(
    "settings",
    {
      get: (key) => rpc("settings.get", { key }),
      set: (key, value) => rpc("settings.set", { key, value }),
      register: () => noop,
    },
    unsupported,
  );

  const policy = service(
    "policy",
    {
      get: () => undefined,
      allows: () => true,
      thresholds: {},
      check: async () => true,
    },
    unsupported,
  );

  const head = service(
    "head",
    {
      cwd: () => process.cwd(),
      values: () => ({}),
      parentSession: () => null,
      get: () => undefined,
    },
    unsupported,
  );

  const tokenMeter = service(
    "tokenMeter",
    { measure: (text) => Math.ceil(String(text || "").length / 4), record: noop },
    unsupported,
  );

  const directoryPicker = service(
    "directoryPicker",
    {
      pick: () => rpc("directory.pick", { pluginId }),
      capability: () => ({ available: false }),
    },
    unsupported,
  );

  const configEditor = service("configEditor", { edit: () => undefined, register: () => noop }, unsupported);
  const authorization = service(
    "authorization",
    { check: async () => true, has: () => true, request: async () => true },
    unsupported,
  );
  const slots = service("slots", { inject: () => noop, register: () => noop, list: () => [] }, unsupported);

  // Services real bundles inject but the adapter cannot honour offline. They are
  // present so a mount does not die on the property access; calling one records
  // ``llm.complete`` / ``workspaceRegistry.*`` as unsupported and returns
  // ``undefined`` instead of fabricating a result.
  const llm = service("llm", { models: () => [], complete: () => undefined, chat: () => undefined }, unsupported);
  const workspaceRegistry = service(
    "workspaceRegistry",
    { list: () => [], get: () => undefined, register: () => noop },
    unsupported,
  );
  const sessionQuery = service(
    "sessionQuery",
    { list: () => [], get: () => undefined, search: () => [] },
    unsupported,
  );

  // -- services that do real work ------------------------------------------
  // Jobs are scheduled by the Python host: ``register`` forwards the interval
  // (or ``*/N`` cron) and the handler stays here so a tick can call it.
  const jobs = [];
  const jobName = (definition) =>
    String(definition?.name || definition?.id || definition?.key || "").trim();

  async function runJob(name) {
    const job = jobs.find((item) => item.name === name);
    if (!job) return { ok: false, code: "HOST_JOB_NOT_FOUND", name };
    if (typeof job.handler !== "function") {
      return { ok: false, code: "HOST_JOB_NOT_CALLABLE", name };
    }
    try {
      const value = await job.handler({
        name,
        scheduledAt: Date.now(),
        pluginId,
      });
      return { ok: true, name, result: toJson(value) };
    } catch (error) {
      return {
        ok: false,
        code: "HOST_JOB_THROW",
        name,
        message: String(error && error.message ? error.message : error),
      };
    }
  }

  const jobsService = service(
    "jobs",
    {
      supported: true,
      available: true,
      reasonCode: "",
      reason: "宿主侧常驻调度器：支持 everyMs 与 */N 分钟 cron",
      register: async (definition) => {
        const name = jobName(definition);
        if (!name) {
          return refusal("jobs", "HOST_JOBS_INVALID", "任务必须提供 name");
        }
        const everyMs =
          Number(definition.everyMs || definition.intervalMs || 0) ||
          (definition.seconds ? Number(definition.seconds) * 1000 : 0);
        const cron = definition.cron ? String(definition.cron) : "";
        const handler =
          definition.handler || definition.run || definition.execute || definition.fn || definition.tick;
        const reply = await rpc("jobs.register", {
          name,
          everyMs,
          cron,
          description: String(definition.description || ""),
        });
        if (reply && reply.ok === false) return reply;
        const existing = jobs.findIndex((item) => item.name === name);
        const record = { name, everyMs, cron, handler };
        if (existing >= 0) jobs[existing] = record;
        else jobs.push(record);
        return { ok: true, name };
      },
      schedule(definition) {
        return jobsService.register(definition);
      },
      add(definition) {
        return jobsService.register(definition);
      },
      remove: async (name) => {
        const index = jobs.findIndex((item) => item.name === String(name));
        if (index >= 0) jobs.splice(index, 1);
        return rpc("jobs.remove", { name: String(name) });
      },
      start: () => ({ ok: true }),
      stop: () => ({ ok: true }),
      runNow: (name) => runJob(String(name)),
      list: () =>
        jobs.map(({ name, everyMs, cron }) => ({ name, everyMs, cron })),
      events: { subscribe: () => noop, on: () => noop },
    },
    unsupported,
  );

  /** Attachments are written into the plugin data dir by the Python host. */
  async function attachmentCall(method, params) {
    const value = await rpc(`attachments.${method}`, { ...(params || {}), pluginId });
    if (value === undefined || value === null) {
      return refusal("attachments", ATTACHMENT_FALLBACK.code, ATTACHMENT_FALLBACK.reason);
    }
    return value;
  }
  const attachments = service(
    "attachments",
    {
      supported: true,
      reasonCode: "",
      reason: "附件写入插件数据目录，经 /api/dsh-compat/plugin-data 只读回读",
      saveImage: (input) => attachmentCall("saveImage", input || {}),
      readImage: (ref) => attachmentCall("readImage", { ref }),
      add: (input) => attachmentCall("add", { input }),
      upload: (input) => attachmentCall("upload", { input }),
      pathOf: (value) =>
        typeof value === "string" ? value : String(value?.path ?? value?.url ?? ""),
    },
    unsupported,
  );

  let defaultModelCache;
  const agentDefaultModel = service(
    "agentDefaultModel",
    {
      supported: true,
      reasonCode: "",
      get: () => defaultModelCache ?? null,
      current: () => defaultModelCache ?? null,
      currentSelection: () => defaultModelCache ?? null,
      async resolve() {
        if (defaultModelCache === undefined) {
          const value = await rpc("agents.defaultModel", { pluginId });
          defaultModelCache = typeof value === "string" ? value : (value?.id ?? null);
        }
        return defaultModelCache;
      },
      set: () =>
        refusal(
          "agentDefaultModel",
          "HOST_AGENT_DEFAULT_MODEL_READONLY",
          "默认模型由宿主设置页管理，插件只读",
        ),
      subscribe: () => noop,
    },
    unsupported,
  );

  const services = {
    cmdlineArgs: { get: () => [] },
    appExit: () => noop,
    appReady: () => ({ onReady: (fn) => { fn(); return noop; } }),
    webServer,
    tools: toolsService,
    systemPrompt,
    sessions,
    agents,
    subagents,
    remote,
    locale,
    settings,
    policy,
    head,
    tokenMeter,
    directoryPicker,
    configEditor,
    authorization,
    slots,
    llm,
    workspaceRegistry,
    sessionQuery,
    jobs,
    attachments,
    agentDefaultModel,
  };

  for (const name of Object.keys(services)) hostServiceNames.add(name);

  const state = {
    pluginId,
    mode,
    routes,
    tools,
    prompts,
    jobs,
    runJob,
    unsupported,
    unknownRecorder: () => unknownRecorder("ctx", unsupported),
  };

  return { services, state };
}

export async function renderPromptEntries(prompts, context) {
  const out = [];
  for (const definition of prompts) {
    let text = "";
    try {
      text =
        typeof definition.text === "function"
          ? await definition.text(context)
          : typeof definition.text === "string"
            ? definition.text
            : "";
    } catch (error) {
      out.push({
        name: String(definition.name || ""),
        kind: definition.kind,
        order: definition.order ?? 0,
        text: "",
        error: String(error && error.message ? error.message : error),
      });
      continue;
    }
    if (!text) continue;
    out.push({
      name: String(definition.name || ""),
      kind: definition.kind,
      order: definition.order ?? 0,
      text: String(text),
    });
  }
  return out;
}
