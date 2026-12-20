import { useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { CornerDownLeft, Search } from "lucide-react";
import { NAV_GROUPS } from "@/app/nav";
import { useAgents, setActiveAgent } from "@/stores/agents";
import { uiActions, uiStore } from "@/stores/ui";
import { themeActions } from "@/stores/theme";

interface Command {
  id: string;
  label: string;
  hint?: string;
  run: () => void;
}

export function CommandPalette() {
  const { t } = useTranslation();
  const { commandOpen } = uiStore.use();
  const { agents } = useAgents();
  const navigate = useNavigate();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  const commands = useMemo<Command[]>(() => {
    const list: Command[] = [];
    for (const group of NAV_GROUPS) {
      for (const item of group.items) {
        list.push({
          id: `nav:${item.key}`,
          label: t(item.labelKey),
          hint: group.labelKey ? t(group.labelKey) : undefined,
          run: () => navigate(item.path),
        });
      }
    }
    list.push({
      id: "nav:solo",
      label: t("solo.title"),
      hint: t("nav.control"),
      run: () => navigate("/solo"),
    });
    list.push({
      id: "nav:bao",
      label: t("bao.title"),
      hint: t("nav.control"),
      run: () => navigate("/bao"),
    });
    for (const agent of agents) {
      list.push({
        id: `agent:${agent.agent_id}`,
        label: agent.name,
        hint: t("nav.experts"),
        run: () => {
          setActiveAgent(agent.agent_id);
          navigate(`/chat/${agent.agent_id}`);
        },
      });
    }
    list.push({
      id: "action:theme",
      label: t("shell.toggleTheme"),
      run: () => themeActions.toggle(),
    });
    return list;
  }, [agents, navigate, t]);

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return commands.slice(0, 40);
    return commands
      .filter((command) => command.label.toLowerCase().includes(needle))
      .slice(0, 40);
  }, [commands, query]);

  useEffect(() => {
    if (!commandOpen) return;
    setQuery("");
    setActive(0);
    const timer = window.setTimeout(() => inputRef.current?.focus(), 20);
    return () => window.clearTimeout(timer);
  }, [commandOpen]);

  useEffect(() => {
    setActive(0);
  }, [query]);

  if (!commandOpen) return null;

  const close = () => uiActions.setCommandOpen(false);
  const runAt = (index: number) => {
    const command = filtered[index];
    if (!command) return;
    close();
    command.run();
  };

  return (
    <div
      className="hc-command-overlay"
      onPointerDown={(event) => {
        if (event.target === event.currentTarget) close();
      }}
    >
      <div
        className="hc-command"
        role="dialog"
        aria-modal="true"
        aria-label={t("shell.commandPalette")}
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            event.preventDefault();
            close();
          } else if (event.key === "ArrowDown") {
            event.preventDefault();
            setActive((index) => Math.min(index + 1, filtered.length - 1));
          } else if (event.key === "ArrowUp") {
            event.preventDefault();
            setActive((index) => Math.max(index - 1, 0));
          } else if (event.key === "Enter") {
            event.preventDefault();
            runAt(active);
          }
        }}
      >
        <div className="hc-command__input">
          <Search size={16} style={{ color: "var(--hc-text-3)" }} />
          <input
            ref={inputRef}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("shell.search")}
            aria-label={t("shell.search")}
          />
          <span className="hc-kbd">Esc</span>
        </div>
        <div className="hc-command__list" role="listbox" aria-label={t("shell.commandPalette")}>
          {filtered.length === 0 ? (
            <div className="hc-command__empty">{t("common.noResult")}</div>
          ) : (
            filtered.map((command, index) => (
              <button
                key={command.id}
                type="button"
                role="option"
                aria-selected={index === active}
                data-active={index === active}
                className="hc-command__item"
                onMouseEnter={() => setActive(index)}
                onClick={() => runAt(index)}
              >
                <span className="hc-truncate">{command.label}</span>
                {command.hint ? <small>{command.hint}</small> : null}
                {index === active ? <CornerDownLeft size={13} /> : null}
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
