import { afterEach, describe, expect, it, vi } from "vitest";
import { copyText } from "./copyText";

const originalClipboard = Object.getOwnPropertyDescriptor(navigator, "clipboard");
const originalSecure = Object.getOwnPropertyDescriptor(window, "isSecureContext");
const originalExec = document.execCommand;

function setClipboard(value: unknown): void {
  Object.defineProperty(navigator, "clipboard", { configurable: true, value });
}
function setSecure(value: boolean): void {
  Object.defineProperty(window, "isSecureContext", { configurable: true, value });
}

afterEach(() => {
  vi.restoreAllMocks();
  document.execCommand = originalExec;
  if (originalClipboard) Object.defineProperty(navigator, "clipboard", originalClipboard);
  else Reflect.deleteProperty(navigator, "clipboard");
  if (originalSecure) Object.defineProperty(window, "isSecureContext", originalSecure);
  else Reflect.deleteProperty(window, "isSecureContext");
  document.body.innerHTML = "";
});

describe("copyText", () => {
  it("returns false for empty text without touching the clipboard", async () => {
    const writeText = vi.fn();
    setSecure(true);
    setClipboard({ writeText });
    expect(await copyText("")).toBe(false);
    expect(writeText).not.toHaveBeenCalled();
  });

  it("uses the async clipboard API in secure contexts", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    setSecure(true);
    setClipboard({ writeText });
    expect(await copyText("hello")).toBe(true);
    expect(writeText).toHaveBeenCalledWith("hello");
  });

  it("falls back to execCommand when the async API is unavailable", async () => {
    setSecure(false);
    setClipboard(undefined);
    const exec = vi.fn().mockReturnValue(true);
    document.execCommand = exec;
    expect(await copyText("fallback")).toBe(true);
    expect(exec).toHaveBeenCalledWith("copy");
    expect(document.querySelector("textarea")).toBeNull();
  });

  it("falls back when the async API rejects", async () => {
    const writeText = vi.fn().mockRejectedValue(new Error("denied"));
    setSecure(true);
    setClipboard({ writeText });
    const exec = vi.fn().mockReturnValue(true);
    document.execCommand = exec;
    expect(await copyText("still copied")).toBe(true);
    expect(exec).toHaveBeenCalledWith("copy");
  });

  it("returns false when the fallback reports failure", async () => {
    setSecure(false);
    setClipboard(undefined);
    document.execCommand = vi.fn().mockReturnValue(false);
    expect(await copyText("nope")).toBe(false);
  });

  it("returns false when execCommand throws", async () => {
    setSecure(false);
    setClipboard(undefined);
    document.execCommand = vi.fn().mockImplementation(() => {
      throw new Error("not supported");
    });
    expect(await copyText("nope")).toBe(false);
  });
});
