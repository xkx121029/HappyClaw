import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n, { currentLocale, initI18n, resolveLocale, setLocale } from "./index";

beforeEach(() => {
  localStorage.clear();
});

afterEach(() => {
  localStorage.clear();
});

describe("resolveLocale", () => {
  it("uses the stored locale when valid", () => {
    localStorage.setItem("hc.locale", "en");
    expect(resolveLocale()).toBe("en");
  });

  it("falls back to the browser language for English", () => {
    vi.stubGlobal("navigator", { ...navigator, language: "en-US" });
    expect(resolveLocale()).toBe("en");
    vi.unstubAllGlobals();
  });

  it("falls back to Chinese for non-English browsers", () => {
    vi.stubGlobal("navigator", { ...navigator, language: "zh-CN" });
    expect(resolveLocale()).toBe("zh");
    vi.unstubAllGlobals();
  });
});

describe("initI18n", () => {
  it("initializes with Chinese and sets the document language", async () => {
    localStorage.setItem("hc.locale", "zh");
    await initI18n();
    expect(i18n.language).toBe("zh");
    expect(document.documentElement.lang).toBe("zh-CN");
    expect(currentLocale()).toBe("zh");
  });

  it("translates a known key", async () => {
    await initI18n();
    expect(i18n.t("common.retry")).toBeTruthy();
    expect(i18n.t("common.retry")).not.toBe("common.retry");
  });
});

describe("setLocale", () => {
  it("switches language, persists it and updates the document", async () => {
    localStorage.setItem("hc.locale", "zh");
    await initI18n();
    setLocale("en");
    await vi.waitFor(() => expect(currentLocale()).toBe("en"));
    expect(document.documentElement.lang).toBe("en");
    expect(localStorage.getItem("hc.locale")).toBe("en");
    setLocale("zh");
    await vi.waitFor(() => expect(currentLocale()).toBe("zh"));
  });
});
