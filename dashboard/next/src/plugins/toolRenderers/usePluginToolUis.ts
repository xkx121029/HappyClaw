import { useEffect, useRef } from "react";
import { pluginsApi } from "@/api/resources";
// Import the concrete modules, not the barrel: the barrel re-exports this hook,
// and a cycle between them makes Rollup split them into different chunks.
import { ensureBuiltinToolRenderers } from "./ensureBuiltins";
import { loadInstalledPluginUis } from "./loader";
import { setPluginUiToolContext } from "./host";
import { updateToolPluginIndex } from "./toolPluginIndex";

/**
 * Load builtin + installed plugin UI modules once per app session, and keep
 * the tool→plugin index fresh for chat renderer resolution.
 */
export function usePluginToolUis(opts: {
  agentId?: string | null;
  threadId?: string | null;
  enabled?: boolean;
}): void {
  const { agentId = null, threadId = null, enabled = true } = opts;
  const loading = useRef(false);

  useEffect(() => {
    ensureBuiltinToolRenderers();
  }, []);

  useEffect(() => {
    setPluginUiToolContext({ agentId, threadId });
  }, [agentId, threadId]);

  useEffect(() => {
    if (!enabled || loading.current) return;
    let cancelled = false;
    loading.current = true;
    (async () => {
      try {
        // ``list()`` covers HappyClaw plugins; ``unified()`` adds DSH bundles,
        // whose browser half is served as a ``__ModuleLoader__`` client bundle.
        const [plugins, unified] = await Promise.all([
          pluginsApi.list(),
          pluginsApi.unified(agentId ?? undefined).catch(() => null),
        ]);
        if (cancelled) return;
        const dshRows = (unified?.plugins ?? []).filter(
          (row) => row.source === "dsh" && row.client_url,
        );
        updateToolPluginIndex(plugins);
        await loadInstalledPluginUis([...plugins, ...dshRows]);
      } catch (err) {
        console.warn("[plugin-ui] list/load failed:", err);
      } finally {
        loading.current = false;
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [enabled]);
}
