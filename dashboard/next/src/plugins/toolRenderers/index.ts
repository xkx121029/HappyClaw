// ``DefaultToolRenderer`` is NOT re-exported here on purpose: this barrel is
// imported by the app shell, and the default card stays in its own lazy chunk.
export {
  builtinPluginHost,
  createPluginUiHost,
  setPluginUiDockHandlers,
  setPluginUiToolContext,
  setPluginUiToolResultPatcher,
} from "./host";
export {
  isPluginUiLoaded,
  loadInstalledPluginUis,
  reloadPluginToolUis,
  resetPluginUiLoader,
} from "./loader";
export {
  mergePatchedToolOutput,
  parseHappyClawToolOutput,
  resolvePluginUiData,
} from "./parseToolOutput";
export {
  clearToolRenderers,
  getToolRendererVersion,
  listRegisteredRenderers,
  registerToolRenderer,
  resolveToolRenderer,
  subscribeToolRenderers,
  unregisterPluginRenderers,
} from "./registry";
export { ensureBuiltinToolRenderers } from "./ensureBuiltins";
export { usePluginToolUis } from "./usePluginToolUis";
export { useToolRendererVersion } from "./useToolRendererVersion";
export { isSilentPluginUiData } from "./isPinnedToolUi";
export { remotePluginUiUnavailable } from "./remotePluginUi";
export { ToolUiErrorBoundary } from "./ToolUiErrorBoundary";
export { BuiltinHappyClawUiFallback } from "./builtin/BuiltinHappyClawUiFallback";
export type {
  HappyClawPluginUIHost,
  ParsedToolOutput,
  PluginUiModule,
  ToolRenderProps,
  ToolRendererRegistration,
  ToolRenderStatus,
} from "./types";
