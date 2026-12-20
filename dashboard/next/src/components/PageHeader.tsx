import type { ReactNode } from "react";

export function PageHeader({
  title,
  description,
  actions,
}: {
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <div className="hc-page__head">
      <div>
        <h1 className="hc-page__title">{title}</h1>
        {description ? <p className="hc-page__desc">{description}</p> : null}
      </div>
      {actions ? <div className="hc-page__actions">{actions}</div> : null}
    </div>
  );
}
