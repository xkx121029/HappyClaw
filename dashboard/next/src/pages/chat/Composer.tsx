import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { ArrowUp, Paperclip, Square, Wand2, X } from "lucide-react";
import { chatApi } from "@/api/agents";
import { slashApi, textAssistApi, type SlashCommand } from "@/api/composer";
import type { ChatAttachment } from "@/api/types";
import { IconButton, toast } from "@/ui";
import { filterSlashCommands } from "./slash";
import { PluginSurfaceSlot } from "@/plugins/surfaces";

export function Composer({
  agentId,
  disabled,
  streaming,
  quick = false,
  onSend,
  onStop,
}: {
  agentId: string | null;
  disabled?: boolean;
  streaming: boolean;
  /** Quick chats have no workspace, so file tools stay hidden. */
  quick?: boolean;
  onSend: (text: string, attachments: ChatAttachment[]) => void;
  onStop: () => void;
}) {
  const { t, i18n } = useTranslation();
  const [text, setText] = useState("");
  const [attachments, setAttachments] = useState<ChatAttachment[]>([]);
  const [uploading, setUploading] = useState(false);
  const [polishing, setPolishing] = useState(false);
  const [commands, setCommands] = useState<SlashCommand[]>([]);
  const [menuIndex, setMenuIndex] = useState(0);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    slashApi
      .list()
      .then(setCommands)
      .catch(() => setCommands([]));
  }, []);

  const matches = useMemo(
    () => filterSlashCommands(commands, text) ?? [],
    [commands, text],
  );

  const menuOpen = matches.length > 0;

  const resize = () => {
    const node = textareaRef.current;
    if (!node) return;
    node.style.height = "auto";
    node.style.height = `${Math.min(node.scrollHeight, 200)}px`;
  };

  const submit = () => {
    if (disabled || uploading) return;
    if (!text.trim() && attachments.length === 0) return;
    onSend(text, attachments);
    setText("");
    setAttachments([]);
    if (textareaRef.current) textareaRef.current.style.height = "auto";
  };

  const pickCommand = (command: SlashCommand) => {
    setText(`/${command.name} `);
    setMenuIndex(0);
    textareaRef.current?.focus();
  };

  const polish = async () => {
    if (!text.trim() || !agentId) return;
    setPolishing(true);
    try {
      const result = await textAssistApi.run({
        kind: "chat.prompt",
        text,
        agent_id: agentId,
      });
      if (result.text) {
        setText(result.text);
        window.requestAnimationFrame(resize);
      }
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setPolishing(false);
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (menuOpen) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setMenuIndex((prev) => (prev + 1) % matches.length);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setMenuIndex((prev) => (prev - 1 + matches.length) % matches.length);
        return;
      }
      if (event.key === "Enter" && !event.nativeEvent.isComposing) {
        event.preventDefault();
        pickCommand(matches[menuIndex]);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setText("");
        return;
      }
    }
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      submit();
    }
  };

  const pickFile = async (file: File | undefined) => {
    if (!file || !agentId) return;
    setUploading(true);
    try {
      const attachment = await chatApi.upload(agentId, file);
      setAttachments((prev) => [...prev, attachment]);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
    } finally {
      setUploading(false);
      if (fileRef.current) fileRef.current.value = "";
    }
  };

  const label = (command: SlashCommand) =>
    (i18n.language.startsWith("en") ? command.label_en : command.label_zh) || command.name;
  const description = (command: SlashCommand) =>
    (i18n.language.startsWith("en") ? command.description_en : command.description_zh) || "";

  const placeholder = quick ? t("chat.quickPlaceholder") : t("chat.placeholder");

  return (
    <div className="hc-composer">
      <div className="hc-composer__inner">
        {attachments.length > 0 ? (
          <div className="hc-row" style={{ flexWrap: "wrap", marginBottom: 6 }}>
            {attachments.map((attachment, index) => (
              <span className="hc-attachment" key={`${attachment.url}-${index}`}>
                {attachment.filename || t("chat.attachment")}
                <IconButton
                  label={t("common.remove")}
                  size="sm"
                  icon={<X size={12} />}
                  onClick={() => setAttachments((prev) => prev.filter((_, i) => i !== index))}
                />
              </span>
            ))}
          </div>
        ) : null}

        {menuOpen ? (
          <div className="hc-slash-menu" role="listbox" aria-label={t("chat.slashCommands")}>
            {matches.map((command, index) => (
              <button
                key={command.name}
                type="button"
                role="option"
                aria-selected={index === menuIndex}
                className="hc-slash-menu__item"
                onMouseEnter={() => setMenuIndex(index)}
                onMouseDown={(event) => {
                  event.preventDefault();
                  pickCommand(command);
                }}
              >
                <span className="hc-slash-menu__name">{command.command}</span>
                <span className="hc-slash-menu__label">{label(command)}</span>
                <span className="hc-slash-menu__desc">{description(command)}</span>
              </button>
            ))}
          </div>
        ) : null}

        <div className="hc-composer__box">
          <PluginSurfaceSlot slot="conversation.input.left" context={{ agentId }} />
          {quick ? null : (
            <>
              <input
                ref={fileRef}
                type="file"
                hidden
                onChange={(event) => void pickFile(event.target.files?.[0])}
              />
              <IconButton
                label={t("chat.attach")}
                icon={<Paperclip size={16} />}
                disabled={!agentId || uploading}
                onClick={() => fileRef.current?.click()}
              />
            </>
          )}
          <textarea
            ref={textareaRef}
            className="hc-composer__input"
            value={text}
            rows={1}
            placeholder={placeholder}
            aria-label={placeholder}
            aria-expanded={menuOpen}
            aria-autocomplete="list"
            disabled={disabled}
            onChange={(event) => {
              setText(event.target.value);
              setMenuIndex(0);
              resize();
            }}
            onKeyDown={onKeyDown}
          />
          <IconButton
            label={t("chat.polish")}
            icon={<Wand2 size={15} />}
            disabled={!agentId || !text.trim() || polishing || streaming}
            onClick={() => void polish()}
          />
          {streaming ? (
            <IconButton label={t("chat.stop")} icon={<Square size={14} />} onClick={onStop} />
          ) : (
            <IconButton
              label={t("chat.send")}
              icon={<ArrowUp size={16} />}
              disabled={disabled || uploading || (!text.trim() && attachments.length === 0)}
              onClick={submit}
            />
          )}
        </div>
        <PluginSurfaceSlot slot="conversation.input.overlay" context={{ agentId }} />
        <div className="hc-composer__hint">
          {quick ? t("chat.quickHint") : t("chat.placeholder")}
        </div>
      </div>
    </div>
  );
}
