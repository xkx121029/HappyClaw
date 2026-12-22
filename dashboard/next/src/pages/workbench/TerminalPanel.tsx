import { useEffect, useRef } from "react";
import i18n from "@/i18n";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { openTerminal } from "@/api/workspace";

/** xterm bound to the agent's shell over the terminal WebSocket. */
export function TerminalPanel({ agentId }: { agentId: string }) {
  const hostRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const styles = getComputedStyle(document.documentElement);
    const term = new Terminal({
      fontFamily: styles.getPropertyValue("--hc-font-mono") || "monospace",
      fontSize: 13,
      cursorBlink: true,
      convertEol: true,
      theme: {
        background: styles.getPropertyValue("--hc-bg-surface").trim() || "#ffffff",
        foreground: styles.getPropertyValue("--hc-text-1").trim() || "#14161a",
        cursor: styles.getPropertyValue("--hc-brand").trim() || "#e85d75",
        selectionBackground: "rgba(120,120,140,0.28)",
      },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host);

    const connection = openTerminal(agentId, {
      onData: (data) => term.write(data),
      onExit: () => term.write(`\r\n${i18n.t("errors.terminalExited")}\r\n`),
    });
    const disposable = term.onData((data) => connection.send(data));

    // `fit()` throws when the container has no layout yet (first paint, hidden
    // tab). Only fit once the host actually has a size.
    const safeFit = () => {
      if (!host.clientWidth || !host.clientHeight) return;
      try {
        fit.fit();
        connection.resize(term.cols, term.rows);
      } catch {
        /* container not measurable yet — the next resize retries */
      }
    };
    const raf = window.requestAnimationFrame(safeFit);
    window.addEventListener("resize", safeFit);

    return () => {
      window.cancelAnimationFrame(raf);
      window.removeEventListener("resize", safeFit);
      disposable.dispose();
      connection.close();
      term.dispose();
    };
  }, [agentId]);

  return (
    <div
      style={{
        borderRadius: "var(--hc-r-md)",
        overflow: "hidden",
        border: "1px solid var(--hc-border-1)",
        background: "var(--hc-bg-surface)",
        padding: 8,
      }}
    >
      <div ref={hostRef} style={{ height: 460, width: "100%" }} />
    </div>
  );
}
