import { useCallback, useEffect, useMemo, useState } from "react";
import { Segmented, Space, Tag, Tooltip, message } from "antd";
import { useTranslation } from "react-i18next";
import { pluginsApi } from "../api/modules/plugins";
import type {
  PluginBackendMode,
  PluginBackendResolution,
  PluginBackendScope,
} from "../api/modules/plugins";

const KEY_ROOT = "plugins.backend";

function overrideKey(scope: PluginBackendScope, scopeId?: string | null): string {
  if (scope === "global") return `${KEY_ROOT}.global`;
  return `${KEY_ROOT}.${scope}.${scopeId ?? ""}`;
}

export interface PluginBackendSelectProps {
  scope: PluginBackendScope;
  scopeId?: string | null;
  /** Context used to resolve the inherited value, not to write the override. */
  agentId?: string | null;
  threadId?: string | null;
  projectId?: string | null;
  size?: "small" | "middle";
  disabled?: boolean;
  onChange?: (mode: PluginBackendMode | null) => void;
}

/**
 * One backend selector for every scope: global, project, agent or thread.
 *
 * The control shows the *effective* mode when the scope has no override, and
 * writes (or clears) only this scope's key. Clearing falls back to the next
 * scope up, so "inherit" is never a silent no-op.
 */
export function PluginBackendSelect({
  scope,
  scopeId,
  agentId,
  threadId,
  projectId,
  size = "middle",
  disabled,
  onChange,
}: PluginBackendSelectProps) {
  const { t } = useTranslation();
  const [resolution, setResolution] = useState<PluginBackendResolution | null>(null);
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    try {
      const next = await pluginsApi.getBackend({
        agent_id: agentId ?? undefined,
        thread_id: threadId ?? undefined,
        project_id: projectId ?? undefined,
      });
      setResolution(next);
    } catch {
      setResolution(null);
    }
  }, [agentId, threadId, projectId]);

  useEffect(() => {
    void load();
  }, [load]);

  const hasOverride = useMemo(() => {
    if (!resolution) return false;
    return Object.prototype.hasOwnProperty.call(
      resolution.overrides,
      overrideKey(scope, scopeId),
    );
  }, [resolution, scope, scopeId]);

  const value =
    scope === "global"
      ? resolution?.mode ?? "octop"
      : hasOverride
        ? resolution?.overrides[overrideKey(scope, scopeId)] ?? "octop"
        : "inherit";

  const options = useMemo(() => {
    const dshOff = resolution?.dsh_runtime.enabled === false;
    const modes: { value: string; label: string; disabled?: boolean; title?: string }[] = [];
    if (scope !== "global") {
      modes.push({ value: "inherit", label: t("plugins.backend.inherit") });
    }
    modes.push(
      { value: "octop", label: t("plugins.backend.mode.octop") },
      {
        value: "dsh",
        label: t("plugins.backend.mode.dsh"),
        disabled: dshOff,
        title: dshOff ? t("plugins.backend.dshOff") : undefined,
      },
      {
        value: "fusion",
        label: t("plugins.backend.mode.fusion"),
        disabled: dshOff,
        title: dshOff ? t("plugins.backend.dshOff") : undefined,
      },
    );
    return modes;
  }, [resolution, scope, t]);

  const apply = async (next: string) => {
    setSaving(true);
    try {
      const mode = next === "inherit" ? null : (next as PluginBackendMode);
      const result = await pluginsApi.setBackend({
        scope,
        scope_id: scope === "global" ? undefined : scopeId,
        mode,
      });
      setResolution(result);
      onChange?.(mode);
    } catch {
      message.error(t("plugins.saveFailed"));
    } finally {
      setSaving(false);
    }
  };

  const sourceLabel = resolution
    ? t(`plugins.backend.source.${resolution.source}`)
    : "";
  const modeLabel = resolution
    ? t(`plugins.backend.mode.${resolution.mode}`)
    : "";

  return (
    <Space size={8} wrap>
      <Segmented
        size={size}
        value={value}
        disabled={disabled || saving}
        options={options}
        onChange={(next) => void apply(String(next))}
      />
      {resolution ? (
        <Tooltip
          title={t("plugins.backend.hint", {
            mode: modeLabel,
            source: sourceLabel,
          })}
        >
          <Tag bordered={false}>
            {hasOverride || scope === "global"
              ? t("plugins.backend.explicit")
              : t("plugins.backend.inherited")}
          </Tag>
        </Tooltip>
      ) : null}
    </Space>
  );
}

export default PluginBackendSelect;