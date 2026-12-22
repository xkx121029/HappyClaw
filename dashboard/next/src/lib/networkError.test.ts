import { afterEach, describe, expect, it } from "vitest";
import { isCatalogNetworkError, isNetworkFetchError } from "./networkError";

function setOnline(value: boolean): void {
  Object.defineProperty(navigator, "onLine", { configurable: true, value });
}

afterEach(() => {
  setOnline(true);
});

describe("isNetworkFetchError", () => {
  it("is true when the browser reports offline", () => {
    setOnline(false);
    expect(isNetworkFetchError(new Error("anything"))).toBe(true);
  });

  it("recognizes the classic fetch failure messages", () => {
    expect(isNetworkFetchError(new TypeError("Failed to fetch"))).toBe(true);
    expect(isNetworkFetchError(new Error("NetworkError when attempting to fetch resource"))).toBe(
      true,
    );
    expect(isNetworkFetchError(new Error("Network request failed"))).toBe(true);
    expect(isNetworkFetchError(new Error("Load failed"))).toBe(true);
  });

  it("recognizes Chromium net error codes", () => {
    expect(isNetworkFetchError(new Error("net::ERR_CONNECTION_REFUSED"))).toBe(true);
    expect(isNetworkFetchError(new Error("net::ERR_INTERNET_DISCONNECTED"))).toBe(true);
  });

  it("recognizes Node-style connection errors", () => {
    expect(isNetworkFetchError(new Error("connect ECONNREFUSED 127.0.0.1:8088"))).toBe(true);
    expect(isNetworkFetchError(new Error("getaddrinfo ENOTFOUND example.invalid"))).toBe(true);
  });

  it("accepts plain string errors", () => {
    expect(isNetworkFetchError("Failed to fetch")).toBe(true);
  });

  it("reads the name from a TypeError instance", () => {
    expect(isNetworkFetchError(new TypeError("Fetch failed"))).toBe(true);
  });

  it("does not treat HTTP status errors as offline", () => {
    expect(isNetworkFetchError(new Error("HTTP 500 - Internal Server Error"))).toBe(false);
    expect(isNetworkFetchError(new Error("HTTP 404 - Not Found"))).toBe(false);
  });

  it("does not treat generic errors as offline", () => {
    expect(isNetworkFetchError(new Error("validation failed"))).toBe(false);
    expect(isNetworkFetchError(null)).toBe(false);
    expect(isNetworkFetchError(undefined)).toBe(false);
  });
});

describe("isCatalogNetworkError", () => {
  it("is true for a browser fetch failure", () => {
    expect(isCatalogNetworkError(new TypeError("Failed to fetch"), "CATALOG_UNREACHABLE")).toBe(true);
  });

  it("is true when the API reports the matching catalog code", () => {
    const error = Object.assign(new Error("catalog down"), { code: "CATALOG_UNREACHABLE" });
    expect(isCatalogNetworkError(error, "CATALOG_UNREACHABLE")).toBe(true);
  });

  it("is false for unrelated codes", () => {
    const error = Object.assign(new Error("nope"), { code: "FORBIDDEN" });
    expect(isCatalogNetworkError(error, "CATALOG_UNREACHABLE")).toBe(false);
  });

  it("is false for an ordinary error", () => {
    expect(isCatalogNetworkError(new Error("bad input"), "CATALOG_UNREACHABLE")).toBe(false);
  });
});
