import { memo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, Copy, FileText, Wrench } from "lucide-react";
import type { ChatMessage } from "@/api/types";
import { Avatar, IconButton, Tag } from "@/ui";
import { Markdown } from "@/components/Markdown";
import { formatDuration, formatTime } from "@/lib/format";

export const MessageBubble = memo(function MessageBubble({
  message,
  agentName,
  agentIcon,
  timeZone,
}: {
  message: ChatMessage;
  agentName: string;
  agentIcon?: string | null;
  timeZone?: string;
}) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  const isUser = message.role === "user";

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(message.content);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      /* clipboard blocked — no feedback needed */
    }
  };

  return (
    <div
      className={`hc-msg${isUser ? " hc-msg--user" : ""}${message.status === "error" ? " hc-msg--error" : ""}`}
    >
      <Avatar
        name={isUser ? t("chat.you") : agentName}
        src={isUser ? null : agentIcon}
        size="sm"
        round
      />
      <div className="hc-msg__body">
        {message.reasoning ? (
          <details className="hc-reasoning">
            <summary>
              <ChevronDown size={12} style={{ display: "inline", marginRight: 4 }} />
              {t("chat.reasoning")}
            </summary>
            <div className="hc-reasoning__body">{message.reasoning}</div>
          </details>
        ) : null}

        {message.toolCalls?.length ? (
          <div className="hc-stack" style={{ gap: 4 }}>
            {message.toolCalls.map((call) => (
              <div className="hc-tool" key={call.id}>
                <Wrench size={12} />
                <span className="hc-tool__name">{call.name}</span>
                <span className="hc-grow hc-truncate" style={{ color: "var(--hc-text-4)" }}>
                  {call.args}
                </span>
                <Tag tone={call.status === "running" ? "warning" : "success"}>
                  {call.status === "running" ? t("common.running") : t("common.done")}
                </Tag>
              </div>
            ))}
          </div>
        ) : null}

        {message.content ? (
          <div className="hc-msg__bubble">
            {isUser ? <div style={{ whiteSpace: "pre-wrap" }}>{message.content}</div> : <Markdown text={message.content} />}
          </div>
        ) : message.status === "streaming" ? (
          <div className="hc-msg__bubble" aria-live="polite">
            <span className="hc-muted">{t("chat.thinking")}</span>
          </div>
        ) : null}

        {message.attachments?.length ? (
          <div className="hc-row" style={{ flexWrap: "wrap" }}>
            {message.attachments.map((attachment, index) =>
              attachment.kind === "image" ? (
                <a
                  key={`${attachment.url}-${index}`}
                  href={attachment.url}
                  target="_blank"
                  rel="noreferrer noopener"
                >
                  <img
                    src={attachment.url}
                    alt={attachment.filename || t("chat.attachment")}
                    style={{ maxWidth: 220, borderRadius: "var(--hc-r-md)" }}
                  />
                </a>
              ) : (
                <a
                  key={`${attachment.url}-${index}`}
                  className="hc-attachment"
                  href={attachment.url}
                  target="_blank"
                  rel="noreferrer noopener"
                >
                  <FileText size={12} />
                  {attachment.filename || t("chat.attachment")}
                </a>
              ),
            )}
          </div>
        ) : null}

        <div className="hc-msg__meta">
          {message.timestamp ? <span>{formatTime(message.timestamp, timeZone)}</span> : null}
          {message.durationMs ? <span>{formatDuration(message.durationMs)}</span> : null}
          {message.content ? (
            <IconButton
              label={t("chat.copyMessage")}
              size="sm"
              icon={copied ? <Check size={12} /> : <Copy size={12} />}
              onClick={() => void copy()}
            />
          ) : null}
        </div>
      </div>
    </div>
  );
});
