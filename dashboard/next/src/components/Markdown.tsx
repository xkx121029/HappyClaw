import { isValidElement, lazy, Suspense, useEffect, type ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";
import rehypeKatex from "rehype-katex";
import i18n from "@/i18n";
import "./markdown.css";

const LazyCodeBlock = lazy(() => import("./LazyCodeBlock"));
const MermaidBlock = lazy(() => import("./MermaidBlock"));

function textOf(node: ReactNode): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textOf).join("");
  if (isValidElement<{ children?: ReactNode }>(node)) return textOf(node.props.children);
  return "";
}

/**
 * Shared Markdown renderer for chat and plugin UI.
 *
 * Code highlighting and Mermaid live in async chunks; KaTeX styles are loaded
 * on first mount so formula-heavy replies do not bloat the initial CSS.
 */
export function Markdown({ text }: { text: string }) {
  useEffect(() => {
    void import("katex/dist/katex.min.css");
  }, []);

  return (
    <div className="hc-md">
      <ReactMarkdown
        remarkPlugins={[remarkGfm, remarkMath]}
        rehypePlugins={[rehypeKatex]}
        components={{
          a: ({ href, children }) => (
            <a href={href} target="_blank" rel="noreferrer noopener">
              {children}
            </a>
          ),
          pre: ({ children }) => {
            const child = Array.isArray(children) ? children[0] : children;
            const code = isValidElement<{ className?: string; children?: ReactNode }>(child)
              ? child
              : null;
            const className = code?.props.className ?? "";
            const language = /language-([\w+-]+)/.exec(className)?.[1] ?? "";
            const source = textOf(code?.props.children ?? children).replace(/\n$/, "");
            if (language === "mermaid") {
              return (
                <Suspense fallback={<span className="hc-md__meta">{i18n.t("preview.loading")}</span>}>
                  <MermaidBlock text={source} />
                </Suspense>
              );
            }
            return (
              <Suspense fallback={<pre className="hc-md__code"><code>{source}</code></pre>}>
                <LazyCodeBlock language={language} text={source} />
              </Suspense>
            );
          },
        }}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}
