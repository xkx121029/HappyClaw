import { memo, useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, Copy, FileText } from "lucide-react";
import type { ChatAttachment, ChatMessage } from "@/api/types";
import { getAuthToken } from "@/api/client";
import { Avatar, Button, IconButton, Modal } from "@/ui";
import { Markdown } from "@/components/Markdown";
import DocumentPreview, { type PreviewKind } from "@/components/DocumentPreview";
import { getDocKind } from "@/lib/docKind";
import { ToolCallCard } from "./ToolCallCard";
import { PluginSurfaceSlot } from "@/plugins/surfaces";
import { formatDuration, formatTime } from "@/lib/format";

export const MessageBubble = memo(function MessageBubble({
  message,
  agentName,
  agentIcon,
  timeZone,
  agentId,
  threadId,
}: {
  message: ChatMessage;
  agentName: string;
  agentIcon?: string | null;
  timeZone?: string;
  agentId?: string | null;
  threadId?: string | null;
}) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  const [preview, setPreview] = useState<ChatAttachment | null>(null);
  const isUser = message.role === "user";

  const previewKind = (attachment: ChatAttachment | null): PreviewKind => {
    if (!attachment) return "other";
    if (attachment.kind === "image") return "image";
    return getDocKind(attachment.filename ?? "") ?? "other";
  };

  const fetchPreviewBlob = useCallback(
    async (
      _onProgress?: (loaded: number, total: number) => void,
      signal?: AbortSignal,
    ) => {
      if (!preview) throw new Error("No attachment selected");
      const token = getAuthToken();
      const response = await fetch(preview.url, {
        headers: token ? { Authorization: `Bearer ${token}` } : undefined,
        signal,
      });
      if (!response.ok) throw new Error(`Attachment fetch failed: ${response.status}`);
      return response.blob();
    },
    [preview],
  );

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
              <ToolCallCard key={call.id} call={call} agentId={agentId} />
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
                  onClick={(event) => { event.preventDefault(); setPreview(attachment); }}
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
                  onClick={(event) => { event.preventDefault(); setPreview(attachment); }}
                >
                  <FileText size={12} />
                  {attachment.filename || t("chat.attachment")}
                </a>
              ),
            )}
          </div>
        ) : null}

        <PluginSurfaceSlot
          slot="conversation.view"
          context={{
            agentId,
            threadId,
            message: {
              id: message.id,
              role: message.role,
              content: message.content,
              createdAt: message.timestamp,
            },
          }}
        />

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

      <Modal
        open={Boolean(preview)}
        onClose={() => setPreview(null)}
        title={preview?.filename || t("chat.attachment")}
        size="lg"
        footer={
          preview ? (
            <Button
              variant="secondary"
              onClick={() => window.open(preview.url, "_blank", "noopener,noreferrer")}
            >
              {t("preview.download")}
            </Button>
          ) : null
        }
      >
        {preview ? (
          <DocumentPreview
            kind={previewKind(preview)}
            filename={preview.filename || t("chat.attachment")}
            fetchBlob={fetchPreviewBlob}
          />
        ) : null}
      </Modal>
    </div>
  );
});
