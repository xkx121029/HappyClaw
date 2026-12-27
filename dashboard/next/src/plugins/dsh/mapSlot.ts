import type { SurfaceSlot } from "../surfaces/types";
import { isSurfaceSlot } from "../surfaces/types";

/**
 * Map a DSH client slot name onto an HappyClaw Dashboard surface slot.
 *
 * Mirrors ``happyclaw.infra.dsh.compat.probe.map_slot`` on the Python side so
 * static inventory and runtime registration agree on where a bundle renders.
 * ``null`` means the Dashboard has no honest place for it; the caller records
 * it as unsupported instead of dropping the component silently.
 */
export function mapDshSlot(dshSlot: string): SurfaceSlot | null {
  const slot = String(dshSlot || "").trim();
  if (!slot) return null;
  const pick = (candidate: string): SurfaceSlot | null =>
    isSurfaceSlot(candidate) ? candidate : null;

  if (slot === "main.conversation" || slot.startsWith("main.conversation.")) {
    return pick("main.conversation");
  }
  if (slot === "main" || slot.startsWith("main.")) return pick("main");
  if (slot === "settings.plugins.tab" || slot.startsWith("settings.plugins.")) {
    return pick("settings.plugins.tab");
  }
  if (slot === "plugins.detail.section" || slot.startsWith("plugins.detail.")) {
    return pick("plugins.detail.section");
  }
  if (slot.startsWith("conversation.input.overlay") || slot.startsWith("conversation.input.float")) {
    return pick("conversation.input.overlay");
  }
  if (slot === "conversation.input" || slot.startsWith("conversation.input.left")) {
    return pick("conversation.input.left");
  }
  if (slot === "conversation.view" || slot.startsWith("conversation.view.")) {
    return pick("conversation.view");
  }
  if (
    slot === "settings.section" ||
    slot.startsWith("settings.section.") ||
    slot === "plugins.bundle.config" ||
    slot.startsWith("plugins.bundle.config.")
  ) {
    return pick("settings.section");
  }
  if (slot === "shell.overlay" || slot.startsWith("overlay.") || slot.startsWith("modal.") || slot.startsWith("toast.")) {
    return pick("chat.messages.top");
  }
  if (slot.startsWith("sidebar.") || slot.startsWith("home.")) return pick("home.sidebar");
  if (slot.startsWith("conversation.header") || slot.startsWith("chat.")) {
    return pick("chat.messages.top");
  }
  return null;
}
