import { beforeEach, describe, expect, it, vi } from "vitest";
import { uiActions, uiStore } from "./ui";

beforeEach(() => {
  localStorage.clear();
  uiActions.setMobileNav(false);
  uiActions.setCommandOpen(false);
  uiActions.setShortcutsOpen(false);
  if (uiStore.get().sidebarCollapsed) uiActions.toggleSidebar();
});

describe("uiStore", () => {
  it("starts with a collapsed-off sidebar and closed overlays", () => {
    expect(uiStore.get()).toMatchObject({
      sidebarCollapsed: false,
      mobileNavOpen: false,
      commandOpen: false,
      shortcutsOpen: false,
    });
  });

  it("toggles the sidebar and persists the preference", () => {
    uiActions.toggleSidebar();
    expect(uiStore.get().sidebarCollapsed).toBe(true);
    expect(localStorage.getItem("hc.sidebarCollapsed")).toBe("true");
    uiActions.toggleSidebar();
    expect(uiStore.get().sidebarCollapsed).toBe(false);
    expect(localStorage.getItem("hc.sidebarCollapsed")).toBe("false");
  });

  it("opens and closes the mobile nav independently from the command palette", () => {
    uiActions.setMobileNav(true);
    expect(uiStore.get().mobileNavOpen).toBe(true);
    expect(uiStore.get().commandOpen).toBe(false);
    uiActions.setCommandOpen(true);
    expect(uiStore.get()).toMatchObject({ mobileNavOpen: true, commandOpen: true });
    uiActions.setMobileNav(false);
    expect(uiStore.get().mobileNavOpen).toBe(false);
    expect(uiStore.get().commandOpen).toBe(true);
  });

  it("tracks the shortcuts overlay", () => {
    uiActions.setShortcutsOpen(true);
    expect(uiStore.get().shortcutsOpen).toBe(true);
    uiActions.setShortcutsOpen(false);
    expect(uiStore.get().shortcutsOpen).toBe(false);
  });

  it("notifies subscribers on changes", () => {
    const listener = vi.fn();
    const unsubscribe = uiStore.subscribe(listener);
    uiActions.setCommandOpen(true);
    expect(listener).toHaveBeenCalledTimes(1);
    unsubscribe();
    uiActions.setCommandOpen(false);
    expect(listener).toHaveBeenCalledTimes(1);
  });
});
