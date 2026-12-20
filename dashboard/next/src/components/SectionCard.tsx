import type { ReactNode } from "react";

export function SectionCard({
  title,
  description,
  actions,
  children,
  padded = true,
}: {
  title?: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  padded?: boolean;
}) {
  return (
    <section className="hc-card">
      {title || actions ? (
        <div className="hc-card__head">
          <div>
            <div className="hc-card__title">{title}</div>
            {description ? (
              <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}>
                {description}
              </div>
            ) : null}
          </div>
          {actions ? <div className="hc-row">{actions}</div> : null}
        </div>
      ) : null}
      <div style={padded ? { padding: "var(--hc-sp-md)" } : undefined}>{children}</div>
    </section>
  );
}
