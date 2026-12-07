/**
 * Accessibility guard.
 *
 * Static checks only — they exist so a new component cannot quietly regress the
 * patterns the refactor established. Runtime coverage (axe, keyboard walks) is a
 * manual checklist item; these catch the mechanical mistakes.
 */

import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { describe, expect, it } from "vitest";

/**
 * Vitest rewrites `import.meta.url` to a non-file URL, so resolve from the
 * project root instead: these tests always run with cwd = `dashboard/`.
 */
const SRC = resolve(process.cwd(), "src");

function sourceFiles(dir = SRC): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      if (entry === "node_modules") continue;
      out.push(...sourceFiles(full));
      continue;
    }
    if (!/\.tsx$/.test(entry)) continue;
    if (/\.(test|spec)\.tsx$/.test(entry)) continue;
    out.push(full);
  }
  return out;
}

function read(file: string): string {
  return readFileSync(file, "utf8");
}

/** Opening tag starting at `start`, brace- and quote-aware. */
function openTagAt(text: string, start: number): { tag: string; end: number } {
  let i = start;
  let brace = 0;
  let quote = "";
  for (; i < text.length; i += 1) {
    const ch = text[i];
    if (quote) {
      if (ch === "\\") i += 1;
      else if (ch === quote) quote = "";
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") {
      quote = ch;
      continue;
    }
    if (ch === "{") brace += 1;
    else if (ch === "}") brace -= 1;
    else if (ch === ">" && brace === 0)
      return { tag: text.slice(start, i + 1), end: i };
  }
  return { tag: text.slice(start), end: text.length };
}

function lineOf(text: string, index: number): number {
  return text.slice(0, index).split("\n").length;
}

/**
 * Interactive elements that only respond to Enter. A div acting as a button must
 * accept Space as well — that is the platform convention users rely on.
 */
function enterOnlyHandlers(): string[] {
  const offenders: string[] = [];
  // `\1` back-reference: the handler ignores the event and hardcodes the key.
  const ENTER_ONLY = /onKeyDown=\{\((\w+)\) => \1\.key === "Enter"(?! \|\|)/;
  for (const file of sourceFiles()) {
    if (ENTER_ONLY.test(read(file))) {
      offenders.push(relative(SRC, file).replace(/\\/g, "/"));
    }
  }
  return [...new Set(offenders)];
}

/**
 * Clickable non-interactive elements with no keyboard equivalent.
 *
 * Excluded: backdrops (role=presentation/none), aria-hidden decoration,
 * containers whose role is a landmark/dialog (keyboard handling lives on the
 * focusable children), and pure `stopPropagation` event blockers.
 */
function mouseOnlyControls(): string[] {
  const offenders: string[] = [];
  /** Roles that describe a container, not a control — no key handler needed. */
  const CONTAINER_ROLE =
    /role="(presentation|none|dialog|alertdialog|menu|menubar|listbox|tablist|toolbar|group|separator|region|article|status|alert|log)"/;
  for (const file of sourceFiles()) {
    const text = read(file);
    for (const match of text.matchAll(/<(div|span|li|tr|td|section)\b/g)) {
      const { tag } = openTagAt(text, match.index);
      if (!/\bonClick=/.test(tag)) continue;
      if (/aria-hidden/.test(tag)) continue;
      if (CONTAINER_ROLE.test(tag)) continue;
      if (/onClick=\{[^}]*stopPropagation\(\)[^}]*\}\s*\/?>/.test(tag))
        continue;
      // A named helper that only stops the event (e.g. `stopRowEvent`).
      if (/onClick=\{\w*[Ss]top\w*\}\s/.test(tag)) continue;
      const hasRole =
        /role="(button|tab|link|option|menuitem|switch|checkbox)"/.test(tag) ||
        // Conditional role: `role={x ? "button" : undefined}`.
        /role=\{/.test(tag);
      const hasKey = /\bonKeyDown=/.test(tag);
      // A role without a key handler is just as broken as no role at all.
      if (hasRole && hasKey) continue;
      offenders.push(
        `${relative(SRC, file).replace(/\\/g, "/")}:${lineOf(
          text,
          match.index,
        )}`,
      );
    }
  }
  return offenders;
}

/**
 * Icon-only antd Buttons must carry an accessible name. Reading the visible
 * label out of JSX is not reliable here, so the rule is: `icon=` and no
 * children means `aria-label` is required.
 */
function unlabelledIconButtons(): string[] {
  const offenders: string[] = [];
  for (const file of sourceFiles()) {
    const text = read(file);
    for (const match of text.matchAll(/<Button\b/g)) {
      const { tag, end } = openTagAt(text, match.index);
      if (!/\bicon=/.test(tag)) continue;
      if (/aria-label|aria-labelledby|title=/.test(tag)) continue;
      if (!/\/>\s*$/.test(tag)) {
        const rest = text.slice(end + 1, end + 600);
        const closeIdx = rest.indexOf("</Button>");
        if (closeIdx === -1) continue;
        const visible = rest
          .slice(0, closeIdx)
          .replace(/\{\/\*[\s\S]*?\*\/\}/g, "")
          .replace(/<[^>]*>/g, "")
          .replace(/\s+/g, "");
        if (visible.length > 0) continue;
      }
      offenders.push(
        `${relative(SRC, file).replace(/\\/g, "/")}:${lineOf(
          text,
          match.index,
        )}`,
      );
    }
  }
  return offenders;
}

/**
 * Stylesheets that may suppress the native outline even though their elements
 * never take keyboard focus: the remote-control canvases are painted pixels
 * driven by pointer events, so there is no focused state to indicate.
 */
const FOCUS_OUTLINE_SKIP = [
  "pages/Control/RemoteBrowser/index.module.less",
  "pages/Control/RemoteDesktop/DesktopPanel.module.less",
];

/** Directories with their own work stream (same set the token guards skip). */
const STYLE_SKIP_PREFIXES = [
  "pages/Home/",
  "pages/Admin/Plugins/",
  "pages/Settings/SearchConfig/",
  "mobile/",
];

function styleFiles(dir = SRC): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      if (entry === "node_modules") continue;
      out.push(...styleFiles(full));
      continue;
    }
    if (!/\.(less|css)$/.test(entry)) continue;
    out.push(full);
  }
  return out;
}

/** Both `.ts` and `.tsx` sources, excluding tests — placeholders live in `.ts` schema files too. */
function codeFiles(dir = SRC): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      if (entry === "node_modules") continue;
      out.push(...codeFiles(full));
      continue;
    }
    if (!/\.(ts|tsx)$/.test(entry)) continue;
    if (/\.(test|spec)\.tsx?$/.test(entry)) continue;
    out.push(full);
  }
  return out;
}

/**
 * Input placeholders must come from locale keys. One documented escape hatch:
 * literal FORMAT EXAMPLES (credential shapes, sample URLs / hosts / topics /
 * enum values) that read better verbatim than translated. Every exempt value
 * is listed below with its file's reason — a new value must either go through
 * `t()` or join this ledger with a reason (assertion: found ⊆ documented).
 */
const PLACEHOLDER_EXAMPLE_LEDGER: Record<
  string,
  { reason: string; values: string[] }
> = {
  "pages/Agent/Channels/components/constants.ts": {
    reason: "通道表单 schema：凭证/端点格式样例（cli_xxx、wss://…、MQTT 主题、tcp），回显示例比译文更可读",
    values: [
      "cli_xxx",
      "dingxxxxxx",
      "wss://openws.work.weixin.qq.com",
      "http://127.0.0.1:18118",
      "user:password",
      "bot.yuanbao.tencent.com",
      "wss://bot-wss.yuanbao.tencent.com/wss/connection",
      "devices/+/in",
      "devices/{client_id}/out",
      "tcp",
    ],
  },
  "pages/Admin/Storage/useStorageBackends.tsx": {
    reason: "存储后端表单 schema：密钥/桶/区域/端点格式样例（AKIDxxx、us-east-1、cos.ap-…、python:3.12-slim 等）",
    values: [
      "AKIDxxx",
      "SKEYxxx",
      "my-bucket-1250000000",
      "ap-guangzhou",
      "cos.ap-guangzhou.myqcloud.com",
      "AKIAxxx",
      "xxxxxxxx",
      "my-bucket",
      "us-east-1",
      "s3.us-east-1.amazonaws.com",
      "LTAIxxx",
      "oss-cn-hangzhou",
      "oss-cn-hangzhou.aliyuncs.com",
      "AKxxx",
      "cn-north-4",
      "obs.cn-north-4.myhuaweicloud.com",
      "cn-beijing",
      "tos-cn-beijing.volces.com",
      "/data/agent-workspace",
      "/workspace",
      "python:3.12-slim",
      "python:3.12",
      "localhost:8080",
      "sk-…",
      "http",
      "localhost:5432",
      "postgres",
      "mydb",
      "public",
      "https://...",
      "SKxxx",
    ],
  },
  "components/BackendBuilder.tsx": {
    reason: "桶名与 PG 连接串样例",
    values: ["my-bucket", "postgresql://user:pw@host:5432/db"],
  },
  "pages/Admin/Storage/StorageBackendModal.tsx": {
    reason: "沙箱前缀/共享目录/账号示例值",
    values: ["octop_sandbox", "my_shared_box", "alice"],
  },
  "pages/Settings/Embedding/index.tsx": {
    reason: "嵌入服务密钥/URL/模型名样例",
    values: ["sk-xxx...", "https://api.example.com/v1", "text-embedding-3-small"],
  },
  "pages/Settings/Voice/index.tsx": {
    reason: "云厂商字段名与密钥格式样例（SecretId/SecretKey/sk-…）",
    values: ["SecretId", "SecretKey", "API Key", "API Key (sk-... / tp-...)"],
  },
  "pages/Setup/steps/ModelStep.tsx": {
    reason: "首启引导页 API 地址与密钥样例",
    values: ["https://api.openai.com/v1", "sk-..."],
  },
  "pages/Setup/steps/DatabaseStep.tsx": {
    reason: "数据库文件名样例",
    values: ["happyclaw.db"],
  },
  "pages/Agent/Memory/VectorSearchConfig.tsx": {
    reason: "向量库密钥/URL/模型名样例",
    values: ["sk-...", "https://api.openai.com/v1", "text-embedding-3-small"],
  },
  "pages/Settings/Observability/index.tsx": {
    reason: "Langfuse 地址与密钥样例",
    values: ["https://cloud.langfuse.com", "pk-lf-...", "sk-lf-..."],
  },
  "pages/Settings/happyclaw/Providers.tsx": {
    reason: "供应商名称/URL/密钥/模型名样例",
    values: ["my-openai", "https://api.openai.com/v1", "sk-…", "gpt-4o-mini"],
  },
  "pages/Agent/ACP/components/ACPDrawer.tsx": {
    reason: "运行器名称示例值",
    values: ["my_custom_runner", "opencode"],
  },
  "pages/Agent/Connectors/CustomMcpServerCard.tsx": {
    reason: "MCP 端点 URL 与启动命令样例（npx / uvx / python）",
    values: [
      "https://mcp.example.com/mcp",
      "https://auth.example.com/authorize",
      "https://auth.example.com/token",
      "npx / uvx / python",
    ],
  },
  "pages/Agent/Connectors/index.tsx": {
    reason: "IMAP/SMTP 主机名样例",
    values: ["imap.example.com", "smtp.example.com"],
  },
  "pages/Settings/Models/components/modals/CustomProviderModal.tsx": {
    reason: "API 地址与密钥样例",
    values: ["https://api.openai.com/v1", "sk-..."],
  },
  "pages/Settings/Models/components/modals/ModelListEditor.tsx": {
    reason: "reasoning 强度枚举值样例（用户需照原样输入）",
    values: ["low, medium, high, max, xhigh", "high"],
  },
  "pages/Settings/Models/components/modals/ProviderConfigModal.tsx": {
    reason: "API 地址样例",
    values: ["https://api.openai.com/v1"],
  },
};

/**
 * Form labels must come from locale keys. One documented escape hatch:
 * credential / protocol proper nouns (API Key, Base URL, AppID …) that read
 * worse translated and are spelled the same in both locales. Same contract as
 * the placeholder ledger — a new English label either goes through `t()` or
 * joins this list with a reason (assertion: found ⊆ documented).
 */
const ENGLISH_LABEL_LEDGER: Record<
  string,
  { reason: string; values: string[] }
> = {
  "components/BrandLoading/index.tsx": {
    reason: "产品名，不翻译",
    values: ["HappyClaw"],
  },
  "components/MotionCurveEditor.tsx": {
    reason: "CSS 缓动函数名，用户需照原样识别",
    values: ["cubic-bezier"],
  },
  "pages/Control/CloudHosts/components/NodeOverview.tsx": {
    reason: "指标缩写（CPU），中英文写法一致",
    values: ["CPU"],
  },
  "pages/Setup/steps/ModelStep.tsx": {
    reason: "模型服务凭证/端点专有名词",
    values: ["API Key", "Base URL"],
  },
  "pages/Settings/Voice/index.tsx": {
    reason: "云厂商语音凭证字段名（腾讯云/阿里云控制台同名）",
    values: ["SecretId", "SecretKey", "AppID", "API Key"],
  },
  "pages/Agent/Connectors/index.tsx": {
    reason: "OAuth/连接器协议字段名，与厂商控制台保持一致",
    values: ["Client ID", "AppId", "SdkId", "Secret"],
  },
  "pages/Settings/Models/components/modals/CustomProviderModal.tsx": {
    reason: "模型服务凭证/端点专有名词",
    values: ["Base URL", "API Key"],
  },
  "pages/Settings/Models/components/modals/PresetProviderModal.tsx": {
    reason: "模型服务凭证/端点专有名词",
    values: ["Base URL", "API Key"],
  },
  "pages/Settings/Models/components/modals/ProviderConfigModal.tsx": {
    reason: "模型服务凭证/端点专有名词",
    values: ["Base URL", "API Key"],
  },
};

function placeholderOffenders(): string[] {
  const offenders: string[] = [];
  for (const file of codeFiles()) {
    const rel = relative(SRC, file).replace(/\\/g, "/");
    const text = read(file);
    const found = new Set<string>();
    for (const match of text.matchAll(/placeholder:\s*"([A-Za-z][^"]*)"/g))
      found.add(match[1]);
    for (const match of text.matchAll(/\bplaceholder="([A-Za-z][^"]*)"/g))
      found.add(match[1]);
    if (found.size === 0) continue;
    const entry = PLACEHOLDER_EXAMPLE_LEDGER[rel];
    const documented = new Set(entry?.values ?? []);
    const unknown = [...found].filter((value) => !documented.has(value));
    if (unknown.length > 0) {
      offenders.push(`${rel}: unmapped placeholders: ${unknown.join(" | ")}`);
    }
  }
  return offenders;
}

function englishLabelOffenders(): string[] {
  const offenders: string[] = [];
  for (const file of sourceFiles()) {
    const rel = relative(SRC, file).replace(/\\/g, "/");
    const text = read(file);
    const found = new Set<string>();
    // `label=` also catches `aria-label=` (the hyphen is a word boundary).
    for (const match of text.matchAll(/\blabel="([A-Za-z][^"]*)"/g))
      found.add(match[1]);
    if (found.size === 0) continue;
    const documented = new Set(ENGLISH_LABEL_LEDGER[rel]?.values ?? []);
    const unknown = [...found].filter((value) => !documented.has(value));
    if (unknown.length > 0) {
      offenders.push(`${rel}: unmapped labels: ${unknown.join(" | ")}`);
    }
  }
  return offenders;
}

/**
 * Same contract as the `label=` ledger, for labels written as JSX children:
 * `<label>Transport</label>`. The attribute scan above cannot see these, so the
 * MCP 卡片里的 "Transport" 一直是中文界面里的硬编码英文。
 * OAuth / 协议字段名（URL、Client ID…）与厂商控制台一致，按文件登记豁免。
 */
const JSX_LABEL_LEDGER: Record<string, { reason: string; values: string[] }> = {
  "pages/Agent/Connectors/CustomMcpServerCard.tsx": {
    reason:
      "OAuth / MCP 协议字段名（URL、Client ID、Client Secret、Scope），与厂商控制台命名保持一致",
    values: ["URL", "Client ID", "Client Secret", "Scope"],
  },
};

function jsxLabelOffenders(): string[] {
  const offenders: string[] = [];
  for (const file of sourceFiles()) {
    const rel = relative(SRC, file).replace(/\\/g, "/");
    const text = read(file);
    const found = new Set<string>();
    for (const match of text.matchAll(/<label\b[^>]*>([\s\S]*?)<\/label>/g)) {
      const visible = match[1]
        .replace(/\{\/\*[\s\S]*?\*\/\}/g, "")
        .replace(/<[^>]*>/g, "")
        .replace(/\{[^{}]*\}/g, "")
        .replace(/\*/g, "")
        .replace(/\s+/g, " ")
        .trim();
      // 含表达式残留（嵌套花括号）时保守跳过，只拦「肉眼可见的纯英文」。
      if (!/^[A-Za-z][A-Za-z0-9 .·()/_-]*$/.test(visible)) continue;
      found.add(visible);
    }
    if (found.size === 0) continue;
    const documented = new Set(JSX_LABEL_LEDGER[rel]?.values ?? []);
    const unknown = [...found].filter((value) => !documented.has(value));
    if (unknown.length > 0) {
      offenders.push(`${rel}: unmapped <label> text: ${unknown.join(" | ")}`);
    }
  }
  return offenders;
}

/**
 * A module that turns the native focus outline off must paint its own ring,
 * otherwise keyboard users get no indicator at all. The global fallback in
 * `styles/layout.css` only rescues `a`, `summary`, `[role=button]` and
 * `[tabindex]`, so a plain `<input>` / `<textarea>` needs a local rule.
 */
function outlineWithoutFocusRing(): string[] {
  const offenders: string[] = [];
  const SUPPRESS = /outline:\s*(none|0(?:px)?)\s*;/;
  const RING = /:(focus|focus-visible|focus-within)\b/;
  for (const file of styleFiles()) {
    const rel = relative(SRC, file).replace(/\\/g, "/");
    if (STYLE_SKIP_PREFIXES.some((prefix) => rel.startsWith(prefix))) continue;
    if (FOCUS_OUTLINE_SKIP.includes(rel)) continue;
    const text = read(file);
    if (!SUPPRESS.test(text)) continue;
    if (RING.test(text)) continue;
    offenders.push(rel);
  }
  return offenders;
}

/**
 * Quote-aware balanced-paren spans for every call matching `re` (the regex
 * must end with `\(`). Scopes property scans to a single Modal/notification
 * call so an unrelated `title:` elsewhere cannot cause a false positive.
 */
function callArgSpans(
  text: string,
  re: RegExp,
): Array<{ start: number; end: number }> {
  const spans: Array<{ start: number; end: number }> = [];
  const scanner = new RegExp(re.source, "g");
  let m: RegExpExecArray | null;
  while ((m = scanner.exec(text)) !== null) {
    let i = m.index + m[0].length;
    let depth = 1;
    let quote = "";
    for (; i < text.length; i += 1) {
      const ch = text[i];
      if (quote) {
        if (ch === "\\") i += 1;
        else if (ch === quote) quote = "";
        continue;
      }
      if (ch === '"' || ch === "'" || ch === "`") {
        quote = ch;
        continue;
      }
      if (ch === "(") depth += 1;
      else if (ch === ")") {
        depth -= 1;
        if (depth === 0) {
          spans.push({ start: m.index, end: i + 1 });
          break;
        }
      }
    }
  }
  return spans;
}

/**
 * A literal is "English hard-coded copy" only when it has ASCII letters and
 * no CJK. A Chinese tooltip that embeds an acronym ("CPU", "vCPU") is already
 * localized and must never be flagged.
 */
function looksEnglish(s: string): boolean {
  return /[A-Za-z]/.test(s) && !/[\u4e00-\u9fff]/.test(s);
}

const MODAL_NOTIFY_CALL =
  /\b(?:Modal|modal|notification|Notification)\.(?:confirm|warning|error|info|success|open)\s*\(/;
const VISIBLE_COPY_PROPS = ["title", "content", "message", "description"];

/** Brand / product names allowed verbatim as a `document.title`. */
const DOCUMENT_TITLE_LEDGER: Record<
  string,
  { reason: string; values: string[] }
> = {
  "pages/Agent/Connectors/index.tsx": {
    reason: "品牌名，显示在 OAuth 弹窗标签页，非引导文案",
    values: ["HappyClaw"],
  },
};

/** Pure-ASCII technical identifiers allowed verbatim as a native `title=` tooltip. */
const NATIVE_TITLE_LEDGER: Record<
  string,
  { reason: string; values: string[] }
> = {};

function englishVisibleCopyOffenders(): string[] {
  const offenders: string[] = [];
  for (const file of codeFiles()) {
    const rel = relative(SRC, file).replace(/\\/g, "/");
    const text = read(file);

    for (const span of callArgSpans(text, MODAL_NOTIFY_CALL)) {
      const slice = text.slice(span.start, span.end);
      for (const prop of VISIBLE_COPY_PROPS) {
        const re = new RegExp(`\\b${prop}\\s*:\\s*"([^"]*[A-Za-z][^"]*)"`, "g");
        let m: RegExpExecArray | null;
        while ((m = re.exec(slice)) !== null) {
          if (looksEnglish(m[1])) offenders.push(`${rel}: ${prop}="${m[1]}"`);
        }
      }
    }

    for (const m of text.matchAll(
      /\.document\.title\s*=\s*"([^"]*[A-Za-z][^"]*)"/g,
    )) {
      const value = m[1];
      if (!looksEnglish(value)) continue;
      const documented = DOCUMENT_TITLE_LEDGER[rel]?.values ?? [];
      if (!documented.includes(value)) {
        offenders.push(`${rel}: document.title="${value}"`);
      }
    }
  }

  for (const file of sourceFiles()) {
    const rel = relative(SRC, file).replace(/\\/g, "/");
    const text = read(file);
    for (const m of text.matchAll(/\btitle="([^"]*[A-Za-z][^"]*)"/g)) {
      const value = m[1];
      if (!looksEnglish(value)) continue;
      const documented = NATIVE_TITLE_LEDGER[rel]?.values ?? [];
      if (!documented.includes(value)) {
        offenders.push(`${rel}: title="${value}"`);
      }
    }
  }
  return offenders;
}

describe("accessibility", () => {
  it("no interactive element handles Enter but not Space", () => {
    expect(enterOnlyHandlers()).toEqual([]);
  });

  it("every clickable surface has role + keyboard activation", () => {
    expect(mouseOnlyControls()).toEqual([]);
  });

  it("icon-only antd buttons have an accessible name", () => {
    expect(unlabelledIconButtons()).toEqual([]);
  });

  it("toast copy comes from locale keys", () => {
    // `message.xxx("...")` is the easiest place to leak an English literal into
    // an otherwise translated screen; interpolated template strings stay exempt.
    const offenders: string[] = [];
    for (const file of sourceFiles()) {
      const text = read(file);
      for (const match of text.matchAll(
        /message\.(?:error|success|warning|info)\(\s*"([^"]*[A-Za-z][^"]*)"/g,
      )) {
        offenders.push(`${relative(SRC, file)}: ${match[1]}`);
      }
    }
    expect(offenders).toEqual([]);
  });

  it("async error fallbacks come from locale keys", () => {
    // A bare English fallback beside `err.message` only shows up when the
    // thrown error carries no message — precisely what happens on a dropped
    // connection — so it must not leak English into an otherwise zh screen.
    const offenders: string[] = [];
    for (const file of sourceFiles()) {
      const text = read(file);
      for (const match of text.matchAll(
        /err\.message\s*:\s*"([^"]*[A-Za-z][^"]*)"/g,
      )) {
        offenders.push(`${relative(SRC, file)}: ${match[1]}`);
      }
    }
    expect(offenders).toEqual([]);
  });

  it("modal / notification / document-title copy is localized", () => {
    // Modal.* / notification.* title|content|message|description, plus
    // document.title assignments and native title= tooltips, must come from
    // locale keys. Brand names and pure-ASCII technical tooltips are exempt
    // via the ledgers above; Chinese copy (even with embedded acronyms) is
    // treated as already localized.
    expect(englishVisibleCopyOffenders()).toEqual([]);
  });

  it("form labels are localized or documented technical terms", () => {
    expect(englishLabelOffenders()).toEqual([]);
  });

  it("JSX form labels are localized or documented technical terms", () => {
    expect(jsxLabelOffenders()).toEqual([]);
  });

  it("the sidebar avatar trigger is reachable and labelled", () => {
    const text = read(join(SRC, "components/AvatarDropdown.tsx"));
    expect(text).toContain("aria-label={displayName}");
    expect(text).toContain("aria-expanded={menuOpen}");
  });

  it("a suppressed outline always comes with a visible focus ring", () => {
    expect(outlineWithoutFocusRing()).toEqual([]);
  });

  it("body text never renders below 12px", () => {
    // The generated scale is the contract; a hard-coded 11px in a module would
    // bypass it, so both are checked.
    const small: string[] = [];
    for (const file of sourceFiles()) {
      const text = read(file);
      for (const match of text.matchAll(/fontSize:\s*(\d+(?:\.\d+)?)[,}]/g)) {
        if (Number(match[1]) < 12) {
          small.push(`${relative(SRC, file)}: ${match[1]}px`);
        }
      }
    }
    expect(small).toEqual([]);
  });

  it("mobile CSS text never renders below 12px", () => {
    // 小数同样要拦：React 侧用 `fontSize: 11`，CSS 侧可能写成 `9.5px`，
    // 只匹配整数会漏掉后者（底部导航标签就曾因此低于 12px 标准）。
    const small: string[] = [];
    for (const file of styleFiles(join(SRC, "mobile"))) {
      const text = read(file);
      for (const match of text.matchAll(/font-size:\s*(\d+(?:\.\d+)?)px/g)) {
        if (Number(match[1]) < 12) {
          small.push(`${relative(SRC, file)}: ${match[1]}px`);
        }
      }
    }
    expect(small).toEqual([]);
  });

  it("input placeholders are localized or documented format examples", () => {
    expect(placeholderOffenders()).toEqual([]);
  });
});
