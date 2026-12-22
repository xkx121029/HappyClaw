import { useTranslation } from "react-i18next";
import { Tag } from "@/ui";
import type { ToolRenderProps } from "../types";
import { isSilentPluginUiData } from "../isPinnedToolUi";

/**
 * Fallback when tool output carries a ``happyclaw_ui`` hint but the plugin ESM
 * has not registered (or failed to load). Structured ``data`` stays visible.
 */
export function BuiltinHappyClawUiFallback({
  toolName,
  displayName,
  data,
  textFallback,
  status,
  output,
  annotateMissingPlugin = false,
}: ToolRenderProps & { annotateMissingPlugin?: boolean }) {
  const { t } = useTranslation();
  if (isSilentPluginUiData(data)) return null;
  const obj =
    data && typeof data === "object" && !Array.isArray(data)
      ? (data as Record<string, unknown>)
      : null;
  const showReturnedText = annotateMissingPlugin && Boolean(textFallback);
  const title = showReturnedText
    ? displayName || toolName || "Tool result"
    : (obj && typeof obj.title === "string" && obj.title) ||
      textFallback ||
      displayName ||
      toolName ||
      "Tool result";
  const entries = obj ? Object.entries(obj).filter(([key]) => key !== "title") : [];
  const running = status === "running";

  return (
    <div
      className="hc-toolcard hc-toolcard--fallback"
      data-happyclaw-plugin-ui="builtin-fallback"
      aria-busy={running || undefined}
    >
      <div className="hc-toolcard__title">{title}</div>
      <div className="hc-toolcard__meta">
        <span>{toolName || "tool"}</span>
        <Tag tone={running ? "warning" : status === "error" ? "danger" : "success"}>
          {running
            ? t("toolUi.running")
            : status === "error"
              ? t("toolUi.error")
              : t("toolUi.done")}
        </Tag>
      </div>
      {annotateMissingPlugin ? (
        <div className="hc-toolcard__note" data-happyclaw-plugin-ui-note="">
          {t("chat.pluginUiNotInstalled")}
        </div>
      ) : null}
      {showReturnedText ? (
        <div className="hc-toolcard__text">{textFallback}</div>
      ) : entries.length > 0 ? (
        <dl className="hc-toolcard__kv">
          {entries.map(([key, value]) => (
            <div key={key}>
              <dt>{key}: </dt>
              <dd>
                {typeof value === "string" || typeof value === "number"
                  ? String(value)
                  : JSON.stringify(value)}
              </dd>
            </div>
          ))}
        </dl>
      ) : textFallback ? (
        <div className="hc-toolcard__text">{textFallback}</div>
      ) : output ? (
        <pre className="hc-toolcard__pre">
          {typeof output === "string" ? output : JSON.stringify(output, null, 2)}
        </pre>
      ) : (
        <div className="hc-toolcard__note">{t("toolUi.noData")}</div>
      )}
    </div>
  );
}
