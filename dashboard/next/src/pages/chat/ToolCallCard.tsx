import { useMemo } from "react";
import type { ToolCallView } from "@/api/types";
import {
  BuiltinHappyClawUiFallback,
  ToolUiErrorBoundary,
  createPluginUiHost,
  builtinPluginHost,
  parseHappyClawToolOutput,
  remotePluginUiUnavailable,
  resolvePluginUiData,
  resolveToolRenderer,
  useToolRendererVersion,
} from "@/plugins/toolRenderers";
import { lookupPluginIdForTool } from "@/plugins/toolRenderers/toolPluginIndex";
import { DefaultToolRenderer } from "@/plugins/toolRenderers/builtin/DefaultToolRenderer";
import type { ToolRenderProps } from "@/plugins/toolRenderers/types";

function parseArgs(args: string | undefined): unknown {
  if (!args) return {};
  try {
    return JSON.parse(args);
  } catch {
    return args;
  }
}

/**
 * One tool call in a chat bubble.
 *
 * Resolution order: plugin renderer (by ``happyclaw_ui.renderer`` hint or by
 * tool name) → first-party default card. Broken plugin renderers fall back to
 * the builtin structured card via an error boundary.
 */
export function ToolCallCard({
  call,
  agentId,
}: {
  call: ToolCallView;
  agentId?: string | null;
}) {
  useToolRendererVersion();

  const parsed = useMemo(() => parseHappyClawToolOutput(call.result), [call.result]);
  const pluginId = lookupPluginIdForTool(call.name);
  const registration = resolveToolRenderer({
    toolName: call.name,
    pluginId,
    parsed,
  });

  const data = resolvePluginUiData(parsed, call.artifact, call.result);
  const host = useMemo(
    () =>
      registration && registration.pluginId !== "builtin"
        ? createPluginUiHost(registration.pluginId)
        : builtinPluginHost,
    [registration],
  );

  const props: ToolRenderProps = {
    pluginId: registration?.pluginId ?? pluginId ?? "builtin",
    toolName: call.name,
    displayName: call.displayName,
    callId: call.id,
    status: call.status,
    args: parseArgs(call.args),
    data,
    textFallback: parsed.text,
    host,
    output: call.result,
    isStreaming: call.status === "running",
    agentId: agentId ?? null,
  };

  if (registration && registration.id !== "default") {
    const Component = registration.component;
    return (
      <ToolUiErrorBoundary propsForFallback={props}>
        <Component {...props} />
      </ToolUiErrorBoundary>
    );
  }

  const annotateMissingPlugin = remotePluginUiUnavailable({
    agentId,
    toolName: call.name,
    hasHappyClawUi: Boolean(parsed.happyclawUi),
  });
  if (annotateMissingPlugin) {
    return <BuiltinHappyClawUiFallback {...props} annotateMissingPlugin />;
  }
  return <DefaultToolRenderer {...props} />;
}
