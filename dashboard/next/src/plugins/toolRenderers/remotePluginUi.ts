import {
  isToolPluginIndexReady,
  lookupPluginIdForTool,
} from "./toolPluginIndex";

/** ``bridge:<connectionId>:<remoteAgentId>`` ids belong to cloud-collab peers. */
export function isBridgeAgentId(id: string | null | undefined): boolean {
  const raw = (id ?? "").trim();
  if (!raw.startsWith("bridge:")) return false;
  const rest = raw.slice("bridge:".length);
  const colon = rest.indexOf(":");
  if (colon <= 0 || colon >= rest.length - 1) return false;
  return Boolean(rest.slice(0, colon).trim() && rest.slice(colon + 1).trim());
}

/**
 * Cloud expert returned a plugin card, and this machine has no matching plugin.
 * Wait until the local catalog has loaded so a slow list does not flash the note.
 */
export function remotePluginUiUnavailable(opts: {
  agentId?: string | null;
  toolName?: string;
  hasHappyClawUi: boolean;
}): boolean {
  if (!opts.hasHappyClawUi) return false;
  if (!isBridgeAgentId(opts.agentId)) return false;
  if (!isToolPluginIndexReady()) return false;
  return lookupPluginIdForTool(opts.toolName) == null;
}
