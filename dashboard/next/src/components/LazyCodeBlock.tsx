import { Prism as SyntaxHighlighter } from "react-syntax-highlighter";
import { oneDark } from "react-syntax-highlighter/dist/esm/styles/prism";

/** Async chunk: syntax highlighting is never part of the first paint. */
export default function LazyCodeBlock({
  language,
  text,
}: {
  language: string;
  text: string;
}) {
  if (!language) return <pre className="hc-md__code"><code>{text}</code></pre>;
  return (
    <SyntaxHighlighter
      language={language}
      style={oneDark}
      customStyle={{ margin: 0, borderRadius: "var(--hc-r-sm)", fontSize: "var(--hc-fs-2xs)" }}
      codeTagProps={{ className: `language-${language}` }}
    >
      {text}
    </SyntaxHighlighter>
  );
}
