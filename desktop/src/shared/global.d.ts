import type { EarlyShellBridge } from "./preload/early";
import type { HappyClawDesktopBridge } from "./preload/index";

declare global {
  interface Window {
    happyclawDesktop?: HappyClawDesktopBridge;
    /**
     * Bridge for the shell's own pages (splash + fatal error). Those pages are
     * separate documents from the Dashboard and expose one method, not the
     * Dashboard's API.
     */
    happyclawShell?: EarlyShellBridge;
  }
}

export {};
