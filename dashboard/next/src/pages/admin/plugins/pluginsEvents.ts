/** Broadcast plugin install/uninstall/reload so open panels refresh together. */
export const PLUGINS_CHANGED_EVENT = "hc:plugins-changed";

export function notifyPluginsChanged(): void {
  if (typeof window !== "undefined") {
    window.dispatchEvent(new Event(PLUGINS_CHANGED_EVENT));
  }
}
