import { describe, expect, it } from "vitest";
import { isNavActive, titleKeyForPath } from "./nav";

describe("isNavActive", () => {
  it("matches nested routes", () => {
    expect(isNavActive("/chat/main/thread-1", "/chat")).toBe(true);
    expect(isNavActive("/experts/main", "/experts")).toBe(true);
    expect(isNavActive("/workbench/terminal", "/workbench")).toBe(true);
    expect(isNavActive("/remote-desktop/link", "/remote-desktop")).toBe(true);
  });

  it("treats legacy aliases as the same destination", () => {
    expect(isNavActive("/models", "/admin/models")).toBe(true);
    expect(isNavActive("/usage", "/token-usage")).toBe(true);
    expect(isNavActive("/skills", "/skill-packages")).toBe(true);
    expect(isNavActive("/knowledge", "/knowledge-bases")).toBe(true);
    expect(isNavActive("/channels", "/personalization/channels")).toBe(true);
    expect(isNavActive("/admin", "/admin/backend")).toBe(true);
  });

  it("does not cross-match sibling sections", () => {
    expect(isNavActive("/admin/plugins", "/admin/security")).toBe(false);
    expect(isNavActive("/personalization/memory", "/personalization/channels")).toBe(false);
    expect(isNavActive("/home", "/chat")).toBe(false);
  });

  it("splits plain chat from the quick-chat entry by query string", () => {
    expect(isNavActive("/chat/main/t1", "/chat", "")).toBe(true);
    expect(isNavActive("/chat/main/t1", "/chat", "?quick=1")).toBe(false);
    expect(isNavActive("/chat/main/t1", "/chat?quick=1", "")).toBe(false);
    expect(isNavActive("/chat/main/t1", "/chat?quick=1", "?quick=1")).toBe(true);
  });
});

describe("titleKeyForPath", () => {
  it("maps routes to nav labels", () => {
    expect(titleKeyForPath("/home")).toBe("nav.home");
    expect(titleKeyForPath("/chat/main")).toBe("nav.chat");
    expect(titleKeyForPath("/admin/security")).toBe("nav.security");
    expect(titleKeyForPath("/token-usage")).toBe("nav.tokenUsage");
  });

  it("falls back for non-nav routes", () => {
    expect(titleKeyForPath("/solo")).toBe("solo.title");
    expect(titleKeyForPath("/bao")).toBe("bao.title");
    expect(titleKeyForPath("/plugins/demo/page")).toBe("pluginPage.title");
  });
});
