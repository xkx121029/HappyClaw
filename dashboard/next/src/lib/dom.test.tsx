import { afterEach, describe, expect, it, vi } from "vitest";
import { act, render, renderHook } from "@testing-library/react";
import { useRef } from "react";
import { useClickOutside, useEscape, useFocusTrap, useScrollLock } from "./dom";

afterEach(() => {
  vi.useRealTimers();
  document.body.style.overflow = "";
});

describe("useScrollLock", () => {
  it("locks body scroll while active and restores it afterwards", () => {
    document.body.style.overflow = "scroll";
    const { rerender, unmount } = renderHook(({ active }) => useScrollLock(active), {
      initialProps: { active: false },
    });
    expect(document.body.style.overflow).toBe("scroll");

    rerender({ active: true });
    expect(document.body.style.overflow).toBe("hidden");

    rerender({ active: false });
    expect(document.body.style.overflow).toBe("scroll");

    rerender({ active: true });
    unmount();
    expect(document.body.style.overflow).toBe("scroll");
  });
});

describe("useEscape", () => {
  it("calls the callback on Escape while active", () => {
    const onEscape = vi.fn();
    renderHook(({ active }) => useEscape(active, onEscape), {
      initialProps: { active: true },
    });
    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    });
    expect(onEscape).toHaveBeenCalledTimes(1);
  });

  it("ignores Escape while inactive and ignores other keys", () => {
    const onEscape = vi.fn();
    const { rerender } = renderHook(({ active }) => useEscape(active, onEscape), {
      initialProps: { active: false },
    });
    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    });
    expect(onEscape).not.toHaveBeenCalled();

    rerender({ active: true });
    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    });
    expect(onEscape).not.toHaveBeenCalled();
  });
});

describe("useClickOutside", () => {
  it("calls onOutside for clicks outside every referenced node", () => {
    const Harness = ({ active, onOutside }: { active: boolean; onOutside: () => void }) => {
      const ref = useRef<HTMLDivElement>(null);
      useClickOutside([ref], active, onOutside);
      return (
        <div>
          <div ref={ref} data-testid="inside">
            <button type="button">child</button>
          </div>
          <button type="button" data-testid="outside">
            outside
          </button>
        </div>
      );
    };
    const onOutside = vi.fn();
    render(<Harness active onOutside={onOutside} />);

    const inside = document.querySelector<HTMLElement>('[data-testid="inside"] button');
    const outside = document.querySelector<HTMLElement>('[data-testid="outside"]');
    act(() => {
      inside?.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    });
    expect(onOutside).not.toHaveBeenCalled();

    act(() => {
      outside?.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    });
    expect(onOutside).toHaveBeenCalledTimes(1);
  });

  it("does not listen while inactive", () => {
    const onOutside = vi.fn();
    renderHook(() =>
      useClickOutside([{ current: document.createElement("div") }], false, onOutside),
    );
    act(() => {
      document.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    });
    expect(onOutside).not.toHaveBeenCalled();
  });
});

describe("useFocusTrap", () => {
  it("focuses the first focusable element and cycles with Tab", async () => {
    vi.useFakeTimers();
    const Harness = ({ active }: { active: boolean }) => {
      const ref = useRef<HTMLDivElement>(null);
      useFocusTrap(ref, active);
      return (
        <div ref={ref}>
          <button type="button" data-testid="first">
            first
          </button>
          <button type="button" data-testid="last">
            last
          </button>
        </div>
      );
    };
    render(<Harness active />);
    await act(async () => {
      vi.runAllTimers();
    });
    const first = document.querySelector<HTMLElement>('[data-testid="first"]');
    const last = document.querySelector<HTMLElement>('[data-testid="last"]');
    expect(document.activeElement).toBe(first);

    // jsdom never lays out elements, so offsetParent is always null; the
    // focus trap filters by visibility via offsetParent. Give the buttons a
    // fake offsetParent so the Tab cycle can be exercised.
    for (const el of [first, last]) {
      if (el) Object.defineProperty(el, "offsetParent", { configurable: true, value: document.body });
    }

    act(() => {
      first?.focus();
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", shiftKey: true }));
    });
    expect(document.activeElement).toBe(last);

    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab" }));
    });
    expect(document.activeElement).toBe(first);
  });

  it("does nothing while inactive", () => {
    vi.useFakeTimers();
    const Harness = () => {
      const ref = useRef<HTMLDivElement>(null);
      useFocusTrap(ref, false);
      return <div ref={ref}>idle</div>;
    };
    render(<Harness />);
    act(() => {
      vi.runAllTimers();
    });
    expect(document.activeElement).toBe(document.body);
  });
});
