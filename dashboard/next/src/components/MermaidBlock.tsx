import { useEffect, useId, useState } from "react";
import i18n from "@/i18n";

/** Async chunk: mermaid is ~2 MB and only loads when a reply has a diagram. */
export default function MermaidBlock({ text }: { text: string }) {
  const rawId = useId().replace(/[^a-zA-Z0-9-]/g, "");
  const [svg, setSvg] = useState("");
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let alive = true;
    setSvg("");
    setFailed(false);
    void (async () => {
      try {
        const { default: mermaid } = await import("mermaid");
        mermaid.initialize({ startOnLoad: false, securityLevel: "strict" });
        const rendered = await mermaid.render(`hc-mermaid-${rawId}`, text);
        // Strict mode blocks scripts, but keep a defence-in-depth check before
        // injecting generated markup.
        if (/<script|javascript:|on(?:click|load|error)\s*=/i.test(rendered.svg)) {
          throw new Error("unsafe mermaid output");
        }
        if (alive) setSvg(rendered.svg);
      } catch (error) {
        console.warn("[markdown] mermaid render failed:", error);
        if (alive) setFailed(true);
      }
    })();
    return () => { alive = false; };
  }, [rawId, text]);

  if (failed) return <pre className="hc-md__code"><code>{text}</code></pre>;
  if (!svg) return <span className="hc-md__meta">{i18n.t("preview.loading")}</span>;
  return <div className="hc-md__mermaid" dangerouslySetInnerHTML={{ __html: svg }} />;
}
