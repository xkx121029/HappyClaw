import { createStore, readStorage, writeStorage } from "./createStore";

const SIDEBAR_KEY = "hc.sidebarCollapsed";

export interface UiState {
  sidebarCollapsed: boolean;
  mobileNavOpen: boolean;
  commandOpen: boolean;
  shortcutsOpen: boolean;
}

export const uiStore = createStore<UiState>({
  sidebarCollapsed: readStorage<boolean>(SIDEBAR_KEY, false),
  mobileNavOpen: false,
  commandOpen: false,
  shortcutsOpen: false,
});

export const uiActions = {
  toggleSidebar() {
    uiStore.set((prev) => {
      const next = !prev.sidebarCollapsed;
      writeStorage(SIDEBAR_KEY, next);
      return { ...prev, sidebarCollapsed: next };
    });
  },
  setMobileNav(open: boolean) {
    uiStore.set((prev) => ({ ...prev, mobileNavOpen: open }));
  },
  setCommandOpen(open: boolean) {
    uiStore.set((prev) => ({ ...prev, commandOpen: open }));
  },
  setShortcutsOpen(open: boolean) {
    uiStore.set((prev) => ({ ...prev, shortcutsOpen: open }));
  },
};
