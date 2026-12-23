import { useTranslation } from "react-i18next";

import type { BaoPlan } from "@/api/bao";
import { Button, Tag } from "@/ui";

export interface BaoPlanCardProps {
  plan: BaoPlan;
  executing?: boolean;
  onExecute: () => void;
  onCancel: () => void;
}

/** Read-only plan preview: members, reasons, confidence, execute/cancel. */
export function BaoPlanCard({
  plan,
  executing = false,
  onExecute,
  onCancel,
}: BaoPlanCardProps) {
  const { t } = useTranslation();
  return (
    <section className="hc-bao-askCard hc-bao-plan-card" data-testid="bao-plan-card">
      <div className="hc-bao-askTitle">{t("bao.plan.title")}</div>
      <p className="hc-bao-reason">{plan.reason}</p>
      <p className="hc-bao-reason">
        {t("bao.plan.confidence", { value: Math.round(plan.confidence * 100) })}
      </p>
      <div className="hc-bao-plan-meta">
        <Tag tone={plan.mode === "team" ? "brand" : "neutral"}>
          {t(plan.mode === "team" ? "bao.plan.teamMode" : "bao.plan.singleMode")}
        </Tag>
      </div>
      <ul className="hc-bao-welcomeList">
        {plan.members.map((member) => (
          <li key={member.agent_id}>
            <strong>{member.name}</strong> · {member.role} — {member.reason}
          </li>
        ))}
      </ul>
      {plan.generated ? (
        <p className="hc-bao-reason">
          {t("bao.plan.generated", { name: plan.generated.name })}
        </p>
      ) : null}
      <div className="hc-bao-askActions">
        <Button
          variant="primary"
          loading={executing}
          disabled={!plan.members.length && !plan.generated}
          onClick={onExecute}
        >
          {t("bao.plan.execute")}
        </Button>
        <Button onClick={onCancel}>{t("bao.plan.cancel")}</Button>
      </div>
    </section>
  );
}
