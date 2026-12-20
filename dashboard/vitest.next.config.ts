/// <reference types="vitest" />
import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import path from "path";

/**
 * Vitest config for the rebuilt console (`dashboard/next`).
 *
 * Kept separate from `vitest.config.ts` so the legacy suite and the new one
 * can run independently while the rewrite is still opt-in.
 */
export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./next/src"),
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./next/src/test/setup.ts"],
    css: false,
    include: ["next/src/**/*.test.ts", "next/src/**/*.test.tsx"],
    pool: "threads",
    testTimeout: 20000,
  },
});
