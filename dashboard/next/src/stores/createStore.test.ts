import { describe, expect, it, vi } from "vitest";
import { createStore, readStorage, writeStorage } from "./createStore";

describe("createStore", () => {
  it("notifies subscribers on change", () => {
    const store = createStore({ count: 0 });
    const listener = vi.fn();
    const unsubscribe = store.subscribe(listener);

    store.set({ count: 1 });
    expect(store.get().count).toBe(1);
    expect(listener).toHaveBeenCalledTimes(1);

    unsubscribe();
    store.set({ count: 2 });
    expect(listener).toHaveBeenCalledTimes(1);
  });

  it("supports functional updates", () => {
    const store = createStore(1);
    store.set((prev) => prev + 1);
    expect(store.get()).toBe(2);
  });

  it("skips notification when the value is identical", () => {
    const store = createStore({ a: 1 });
    const listener = vi.fn();
    store.subscribe(listener);
    const same = store.get();
    store.set(same);
    expect(listener).not.toHaveBeenCalled();
  });
});

describe("storage helpers", () => {
  it("round-trips JSON", () => {
    writeStorage("k", { a: 1 });
    expect(readStorage("k", { a: 0 })).toEqual({ a: 1 });
  });

  it("falls back on missing or corrupt values", () => {
    expect(readStorage("missing", "fallback")).toBe("fallback");
    localStorage.setItem("broken", "{not json");
    expect(readStorage("broken", "fallback")).toBe("fallback");
  });
});
