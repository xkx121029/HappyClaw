import { Component, type ErrorInfo, type ReactNode } from "react";
import { AlertTriangle } from "lucide-react";
import { Button } from "@/ui";
import i18n from "@/i18n";

interface Props {
  children: ReactNode;
}

interface State {
  error: Error | null;
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error("[hc] render error", error, info.componentStack);
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 12,
          height: "100%",
          padding: 24,
          textAlign: "center",
        }}
      >
        <AlertTriangle size={28} style={{ color: "var(--hc-danger)" }} />
        <h1 style={{ fontSize: "var(--hc-fs-lg)" }}>{i18n.t("errors.boundaryTitle")}</h1>
        <p style={{ color: "var(--hc-text-3)", maxWidth: 460, fontSize: "var(--hc-fs-xs)" }}>
          {error.message}
        </p>
        <div className="hc-row">
          <Button variant="secondary" onClick={() => this.setState({ error: null })}>
            {i18n.t("common.retry")}
          </Button>
          <Button variant="primary" onClick={() => window.location.reload()}>
            {i18n.t("common.reload")}
          </Button>
        </div>
      </div>
    );
  }
}
