/**
 * liquidGL 运行时入口。
 *
 * 库本体是 IIFE，导入即执行并挂到 `window.liquidGL`；这里只做一次性副作用
 * 导入和能力探测，方便上层决定是否降级到 CSS 玻璃。
 */
import "../../vendor/liquidgl/liquidGL.js";

export type GlassEngine = "webgpu" | "webgl2" | "webgl" | "css";

/**
 * 探测渲染后端。判断顺序与 liquidGL 内置链一致：
 * WebGPU → WebGL2 → WebGL1 → CSS backdrop-filter。
 * 只探测「是否具备」，实际建上下文失败时库会自行降级。
 */
export function detectGlassEngine(): GlassEngine {
  if (typeof navigator !== "undefined" && "gpu" in navigator) return "webgpu";
  if (typeof document === "undefined") return "css";
  const probe = document.createElement("canvas");
  if (probe.getContext("webgl2")) return "webgl2";
  if (probe.getContext("webgl")) return "webgl";
  return "css";
}

/** 当前主题（与 ThemeContext 写在同一处，便于脱离 App 的独立页面复用）。 */
export function readGlassTheme(): "light" | "dark" {
  if (typeof document === "undefined") return "light";
  return document.documentElement.getAttribute("data-theme") === "dark"
    ? "dark"
    : "light";
}
