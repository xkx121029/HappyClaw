export { PluginSurfaceSlot } from "./PluginSurfaceSlot";
export { SurfaceBoundary } from "./SurfaceBoundary";
export {
  clearPluginSurfaces,
  getSurfaceVersion,
  listPluginSurfaceInfo,
  listPluginSurfaces,
  listSurfacePlugins,
  registerPluginSurface,
  subscribeSurfaces,
  unregisterPluginSurfaces,
} from "./registry";
export {
  readPluginData,
  subscribePluginData,
  subscribePluginEvent,
} from "./data";
export type {
  DataDomain,
  HostContextSnapshot,
  InstalledPluginsSnapshot,
  ProductEventName,
  RegisteredSurface,
  RunningSession,
  SessionsSnapshot,
  SurfaceContext,
  SurfaceMessage,
  SurfaceProps,
  SurfaceRegistration,
  SurfaceSlot,
} from "./types";
export { DATA_DOMAINS, PLUGIN_UI_API_VERSION, PRODUCT_EVENTS, SURFACE_SLOTS, isDataDomain, isProductEvent, isSurfaceSlot } from "./types";
