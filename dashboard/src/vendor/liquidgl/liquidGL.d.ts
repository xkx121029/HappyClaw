/**
 * liquidGL v3.0.0 类型声明（仅覆盖 HappyClaw 实际用到的 API）。
 * 库本体是同目录下的 liquidGL.js（MIT，NaughtyDuk），以副作用模块方式导入，
 * 执行后挂载到 `window.liquidGL`。
 */

export interface LiquidGLDragInfo {
  x: number;
  y: number;
  clientX: number;
  clientY: number;
}

export interface LiquidGLOptions {
  engine?: "auto" | "webgpu" | "webgl2" | "webgl";
  snapshot?: string;
  target: string;
  resolution?: number;
  zIndex?: number;
  content?: string | false;
  refraction?: number;
  aberration?: number;
  bevelDepth?: number;
  bevelWidth?: number;
  frost?: number;
  shadow?: boolean;
  specular?: boolean;
  reveal?: "none" | "fade";
  tilt?: boolean;
  tiltFactor?: number;
  tiltEase?: number;
  draggable?: boolean;
  interaction?: "none" | "fluid";
  interactionStrength?: number;
  interactionRadius?: number;
  interactionViscosity?: number;
  magnify?: number;
  tint?: string | null;
  helper?: boolean;
  on?: {
    init?: (lens: LiquidGLLens) => void;
    dragstart?: (lens: LiquidGLLens, info: LiquidGLDragInfo) => void;
    drag?: (lens: LiquidGLLens, info: LiquidGLDragInfo) => void;
    dragend?: (lens: LiquidGLLens, info: LiquidGLDragInfo) => void;
  };
}

export interface LiquidGLLens {
  el: HTMLElement;
  options: LiquidGLOptions;
  /** 降级到 CSS backdrop-filter 时为 null。 */
  readonly renderer: unknown;
  setTint(value: string | null): unknown;
  setDraggable(enabled: boolean): void;
  destroy(): void;
}

export interface LiquidGLFactory {
  (options: LiquidGLOptions): LiquidGLLens | LiquidGLLens[] | undefined;
  registerDynamic(elements: string | Element[]): void;
  syncWith(config?: { gsap?: unknown }): {
    lenis?: unknown;
    locomotiveScroll?: unknown;
  };
}

declare global {
  interface Window {
    liquidGL?: LiquidGLFactory;
    /** 置为 true 可强制使用 CSS 降级路径。 */
    __liquidGLNoWebGL__?: boolean;
    __liquidGLRenderer__?: unknown;
  }
}

export {};
