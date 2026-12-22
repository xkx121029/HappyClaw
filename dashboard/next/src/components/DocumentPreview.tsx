import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Download } from "lucide-react";
import type { DocKind } from "@/lib/docKind";
import { Button, Skeleton, Tabs, Tag } from "@/ui";
import "./documentPreview.css";

/** PDF.js + react-pdf are heavy; only this chunk loads them. */
const PdfPreview = lazy(() => import("./PdfPreview"));

export type PreviewKind = DocKind | "image" | "other";

export interface DocumentPreviewProps {
  kind: PreviewKind;
  filename: string;
  fetchBlob: (
    onProgress?: (loaded: number, total: number) => void,
    signal?: AbortSignal,
  ) => Promise<Blob>;
  onDownload?: () => void | Promise<void>;
}

/** Guard before xlsx.read(): xlsx@0.18.5 has unsafe paths on crafted workbooks. */
export const EXCEL_MAX_BYTES = 20 * 1024 * 1024;
export const EXCEL_MAX_ROWS = 500;
export const EXCEL_MAX_COLS = 40;

const DOCX_MAX_LENGTH_PT = 2000;
const DOCX_ABSURD_LENGTH_RE = /(-?\d+(?:\.\d+)?(?:e[+-]?\d+)?)(pt|px|in|cm|mm)\b/gi;

function cssLengthToPt(value: number, unit: string): number | null {
  switch (unit.toLowerCase()) {
    case "pt": return value;
    case "px": return value * 0.75;
    case "in": return value * 72;
    case "cm": return value * 28.3465;
    case "mm": return value * 2.83465;
    default: return null;
  }
}

/** DOCX files with absurd absolute metrics would otherwise paint millions of px. */
export function clampAbsurdDocxCssLengths(style: string): string {
  if (!/(?:min-height|line-height|height|width|margin|padding|top|left|font-size)/i.test(style)) {
    return style;
  }
  return style.replace(DOCX_ABSURD_LENGTH_RE, (match, num: string, unit: string) => {
    const n = Number(num);
    if (!Number.isFinite(n)) return match;
    const pt = cssLengthToPt(n, unit);
    if (pt == null || Math.abs(pt) <= DOCX_MAX_LENGTH_PT) return match;
    return `0${unit}`;
  });
}

function sanitizeDocx(root: HTMLElement): void {
  for (const el of root.querySelectorAll<HTMLElement>("[style]")) {
    const style = el.getAttribute("style");
    if (!style) continue;
    const next = clampAbsurdDocxCssLengths(style);
    if (next !== style) el.setAttribute("style", next);
  }
  for (const node of root.querySelectorAll("style")) {
    const text = node.textContent;
    if (!text || !/background:\s*gray/i.test(text)) continue;
    node.textContent = text
      .replace(/background:\s*gray/gi, "background: var(--hc-bg-surface)")
      .replace(/box-shadow:\s*0 0 10px rgba\(0,\s*0,\s*0,\s*0\.5\)/gi, "box-shadow: none");
  }
}

interface Sheet {
  name: string;
  rows: string[][];
  truncated: boolean;
}

interface Media {
  name: string;
  dataUrl: string;
}

async function parseExcel(buf: ArrayBuffer): Promise<{ sheets: Sheet[]; media: Media[] }> {
  const xlsx = await import("xlsx");
  const workbook = xlsx.read(buf, { type: "array", cellDates: true });
  const sheets = workbook.SheetNames.map((name) => {
    const sheet = workbook.Sheets[name];
    const ref = sheet?.["!ref"];
    if (!sheet || !ref) return { name, rows: [] as string[][], truncated: false };
    const range = xlsx.utils.decode_range(ref);
    const truncated =
      range.e.r - range.s.r > EXCEL_MAX_ROWS ||
      range.e.c - range.s.c + 1 > EXCEL_MAX_COLS;
    const rows: string[][] = [];
    for (let r = range.s.r; r <= Math.min(range.e.r, range.s.r + EXCEL_MAX_ROWS - 1); r += 1) {
      const row: string[] = [];
      for (let c = range.s.c; c <= Math.min(range.e.c, range.s.c + EXCEL_MAX_COLS - 1); c += 1) {
        const cell = sheet[xlsx.utils.encode_cell({ r, c })];
        row.push(cell ? String(cell.v ?? "") : "");
      }
      rows.push(row);
    }
    return { name, rows, truncated };
  });

  let media: Media[] = [];
  try {
    const { default: JSZip } = await import("jszip");
    const zip = await JSZip.loadAsync(buf);
    for (const path of Object.keys(zip.files).filter((p) => p.startsWith("xl/media/")).sort()) {
      const entry = zip.files[path];
      if (!entry || entry.dir || !/\.(png|jpe?g|gif|webp|bmp)$/i.test(path)) continue;
      const base64 = await entry.async("base64");
      const ext = path.split(".").pop()?.toLowerCase() ?? "png";
      const mime = ext === "jpg" ? "jpeg" : ext;
      media.push({ name: path.split("/").pop() || path, dataUrl: `data:image/${mime};base64,${base64}` });
    }
  } catch {
    media = [];
  }
  return { sheets, media };
}

function isAbort(error: unknown): boolean {
  return error instanceof DOMException && error.name === "AbortError";
}

/** Rich preview with all heavy parsers behind dynamic imports. */
export default function DocumentPreview({
  kind,
  filename,
  fetchBlob,
  onDownload,
}: DocumentPreviewProps) {
  const { t } = useTranslation();
  const [url, setUrl] = useState("");
  const [loading, setLoading] = useState(true);
  const [problem, setProblem] = useState<"tooLarge" | "empty" | "error" | null>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [sheets, setSheets] = useState<Sheet[]>([]);
  const [sheetIndex, setSheetIndex] = useState(0);
  const [media, setMedia] = useState<Media[]>([]);
  const [nonce, setNonce] = useState(0);
  const wordRef = useRef<HTMLDivElement | null>(null);
  const urlRef = useRef<string | null>(null);

  const releaseUrl = useCallback(() => {
    if (urlRef.current) URL.revokeObjectURL(urlRef.current);
    urlRef.current = null;
  }, []);

  useEffect(() => () => releaseUrl(), [releaseUrl]);

  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();
    setLoading(true);
    setProblem(null);
    setProgress(null);
    setSheets([]);
    setSheetIndex(0);
    setMedia([]);
    setUrl("");
    if (wordRef.current) wordRef.current.innerHTML = "";

    if (kind === "ppt" || kind === "doc" || kind === "other") {
      setLoading(false);
      return;
    }

    void (async () => {
      try {
        const blob = await fetchBlob((loaded, total) => {
          if (!cancelled && total > 0) setProgress(Math.round((loaded / total) * 100));
        }, controller.signal);
        if (cancelled) return;
        setProgress(null);
        if (kind === "pdf" || kind === "image") {
          releaseUrl();
          const next = URL.createObjectURL(
            kind === "pdf" && blob.type !== "application/pdf"
              ? new Blob([blob], { type: "application/pdf" })
              : blob,
          );
          urlRef.current = next;
          setUrl(next);
          setLoading(false);
          return;
        }
        const buf = await blob.arrayBuffer();
        if (cancelled) return;
        if (buf.byteLength === 0) {
          setProblem("empty");
          setLoading(false);
          return;
        }
        if (kind === "word") {
          const { renderAsync } = await import("docx-preview");
          if (wordRef.current && !cancelled) {
            await renderAsync(buf, wordRef.current, undefined, {
              className: "hc-doc__docx",
              inWrapper: true,
              useBase64URL: true,
            });
            if (!cancelled && wordRef.current) sanitizeDocx(wordRef.current);
          }
          setLoading(false);
          return;
        }
        if (kind === "excel") {
          if (buf.byteLength > EXCEL_MAX_BYTES) {
            setProblem("tooLarge");
            setLoading(false);
            return;
          }
          const parsed = await parseExcel(buf);
          if (!cancelled) {
            setSheets(parsed.sheets);
            setMedia(parsed.media);
            setLoading(false);
          }
          return;
        }
        setLoading(false);
      } catch (error) {
        if (cancelled || isAbort(error)) return;
        console.warn("[preview] failed:", error);
        setProblem("error");
        setLoading(false);
      }
    })();
    return () => controller.abort();
  }, [fetchBlob, kind, nonce, releaseUrl]);

  const retry = () => setNonce((value) => value + 1);
  const downloadOnly = kind === "ppt" || kind === "doc" || kind === "other";

  return (
    <div className="hc-doc">
      <div className="hc-doc__head">
        <span className="hc-doc__title">{filename}</span>
        <Tag>{kind}</Tag>
        <span className="hc-doc__head-spacer" />
        {onDownload ? (
          <Button size="sm" variant="soft" icon={<Download size={12} />} onClick={() => void onDownload()}>
            {t("preview.download")}
          </Button>
        ) : null}
        {problem ? (
          <Button size="sm" variant="secondary" onClick={retry}>{t("preview.retry")}</Button>
        ) : null}
      </div>

      {loading ? (
        <div className="hc-doc__body">
          <Skeleton height={18} />
          <Skeleton height={18} />
          <Skeleton height={18} />
          <span className="hc-doc__meta">
            {progress === null ? t("preview.loading") : `${progress}%`}
          </span>
        </div>
      ) : downloadOnly ? (
        <div className="hc-doc__body hc-doc__meta">{t("preview.unsupported")}</div>
      ) : problem === "tooLarge" ? (
        <div className="hc-doc__body hc-doc__meta">{t("preview.tooLarge")}</div>
      ) : problem === "empty" ? (
        <div className="hc-doc__body hc-doc__meta">{t("preview.empty")}</div>
      ) : problem ? (
        <div className="hc-doc__body hc-doc__meta">{t("preview.error")}</div>
      ) : kind === "pdf" ? (
        <div className="hc-doc__body">
          <Suspense fallback={<span className="hc-doc__meta">{t("preview.loading")}</span>}>
            <PdfPreview url={url} />
          </Suspense>
        </div>
      ) : kind === "image" ? (
        <div className="hc-doc__body hc-doc__image"><img src={url} alt={filename} /></div>
      ) : kind === "word" ? (
        <div className="hc-doc__body hc-doc__word" ref={wordRef} />
      ) : kind === "excel" ? (
        <div className="hc-doc__body">
          {sheets.length > 1 ? (
            <Tabs
              ariaLabel={filename}
              value={String(sheetIndex)}
              onChange={(value) => setSheetIndex(Number(value) || 0)}
              items={sheets.map((sheet, index) => ({ key: String(index), label: sheet.name }))}
            />
          ) : null}
          {sheets[sheetIndex]?.truncated ? (
            <span className="hc-doc__meta">{t("preview.truncated")}</span>
          ) : null}
          <div className="hc-doc__table-wrap">
            <table className="hc-doc__table">
              <tbody>
                {(sheets[sheetIndex]?.rows ?? []).map((row, index) => (
                  <tr key={index}>
                    {row.map((cell, cellIndex) =>
                      index === 0 ? (
                        <th key={cellIndex}>{cell}</th>
                      ) : (
                        <td key={cellIndex}>{cell}</td>
                      ),
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {media.length > 0 ? (
            <div className="hc-doc__media">
              {media.map((item) => (
                <figure key={item.name}>
                  <img src={item.dataUrl} alt={item.name} loading="lazy" />
                  <figcaption>{item.name}</figcaption>
                </figure>
              ))}
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
