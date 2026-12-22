import { useState } from "react";
import { Document, Page, pdfjs } from "react-pdf";
import i18n from "@/i18n";

pdfjs.GlobalWorkerOptions.workerSrc = new URL(
  "pdfjs-dist/build/pdf.worker.min.mjs",
  import.meta.url,
).toString();

/**
 * Heavy PDF.js viewer. Loaded only through DocumentPreview's dynamic import,
 * never from the initial chat bundle.
 */
export default function PdfPreview({ url }: { url: string }) {
  const [numPages, setNumPages] = useState<number>(0);
  const [width, setWidth] = useState<number>(720);
  const [failed, setFailed] = useState(false);

  return (
    <div className="hc-doc__pdf" ref={(node) => {
      if (node) setWidth((prev) => (Math.abs(prev - node.clientWidth) > 4 ? node.clientWidth : prev));
    }}>
      <Document
        file={url}
        onLoadSuccess={({ numPages: total }) => setNumPages(total)}
        onLoadError={() => setFailed(true)}
        loading={<span className="hc-doc__meta">{i18n.t("preview.loading")}</span>}
        error={<span className="hc-doc__meta">{i18n.t("preview.error")}</span>}
      >
        {failed || numPages === 0 ? (
          <span className="hc-doc__meta">{i18n.t("preview.noPages")}</span>
        ) : (
          Array.from({ length: numPages }, (_, index) => (
            <Page
              key={index}
              pageNumber={index + 1}
              width={Math.min(width, 900)}
              renderAnnotationLayer={false}
              renderTextLayer={false}
              className="hc-doc__page"
            />
          ))
        )}
      </Document>
    </div>
  );
}
