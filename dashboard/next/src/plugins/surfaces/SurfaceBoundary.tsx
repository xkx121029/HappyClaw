import { Component, type ReactNode } from "react";
import i18n from "@/i18n";

interface SurfaceBoundaryProps {
  pluginId: string;
  surfaceId: string;
  children: ReactNode;
}

interface SurfaceBoundaryState {
  error: Error | null;
}

/**
 * Keep one broken plugin from taking down the host page or another surface.
 * The fallback is intentionally visible: a plugin that cannot render should
 * not look like it silently works.
 */
export class SurfaceBoundary extends Component<
  SurfaceBoundaryProps,
  SurfaceBoundaryState
> {
  state: SurfaceBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): SurfaceBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error): void {
    console.warn(
      `[plugin-ui] surface ${this.props.pluginId}:${this.props.surfaceId} failed:`,
      error,
    );
  }

  render(): ReactNode {
    if (this.state.error) {
      return (
        <div
          role="alert"
          style={{
            border: "1px solid var(--hc-danger)",
            borderRadius: "var(--hc-r-lg)",
            padding: "10px 12px",
            fontSize: "var(--hc-fs-xs)",
            lineHeight: 1.5,
            color: "var(--hc-text-1)",
            background: "var(--hc-danger-soft)",
          }}
        >
          {i18n.t("errors.surfaceRenderFailed", {
            plugin: this.props.pluginId,
            surface: this.props.surfaceId,
          })}
        </div>
      );
    }
    return this.props.children;
  }
}
