import { beforeEach, describe, expect, it } from "vitest";
import { initTheme, resolveMode, themeActions, themeStore } from "./theme";

describe("theme store", () => {
  beforeEach(() => {
    themeActions.reset();
    initTheme();
  });

  it("resolves explicit preferences", () => {
    expect(resolveMode("light")).toBe("light");
    expect(resolveMode("dark")).toBe("dark");
  });

  it("toggles between light and dark", () => {
    themeActions.setPreference("light");
    themeActions.toggle();
    expect(themeStore.get().preference).toBe("dark");
    themeActions.toggle();
    expect(themeStore.get().preference).toBe("light");
  });

  it("applies attributes to the document root", () => {
    themeActions.setPreference("dark");
    themeActions.setAccent("teal");
    themeActions.setRadius("round");
    themeActions.setFontScale("large");
    const root = document.documentElement;
    expect(root.getAttribute("data-theme")).toBe("dark");
    expect(root.getAttribute("data-accent")).toBe("teal");
    expect(root.getAttribute("data-radius")).toBe("round");
    expect(root.getAttribute("data-font-scale")).toBe("large");
  });

  it("persists a reduced-motion preference", () => {
    themeActions.setMotion("reduced");
    expect(document.documentElement.getAttribute("data-motion")).toBe("reduced");
    expect(JSON.parse(localStorage.getItem("hc.theme") as string).motion).toBe("reduced");
    themeActions.setMotion("full");
    expect(document.documentElement.hasAttribute("data-motion")).toBe(false);
  });

  it("persists the preference", () => {
    themeActions.setAccent("violet");
    const raw = localStorage.getItem("hc.theme");
    expect(raw).toBeTruthy();
    expect(JSON.parse(raw as string).accent).toBe("violet");
  });

  it("resets to defaults", () => {
    themeActions.setAccent("amber");
    themeActions.reset();
    expect(themeStore.get().accent).toBe("rose");
    expect(themeStore.get().preference).toBe("system");
  });
});
