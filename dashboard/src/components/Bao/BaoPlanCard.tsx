import { Button } from "antd";
import { useTranslation } from "react-i18next";

import type { BaoPlan } from "../../api/modules/bao";
import styles from "./Bao.module.less";

export interface BaoPlanCardProps {
  plan: BaoPlan;
  executing?: boolean;
  onExecute: () => void;
  onCancel: () => void;
}

/** Read-only plan preview: members, reasons, confidence, and execute/cancel. */
export function BaoPlanCard({
  plan,
  executing = false,
  onExecute,
  onCancel,
}: BaoPlanCardProps) {
  const { t } = useTranslation();
  return (
    <section className={styles.askCard} data-testid="bao-plan-card">
      <div className={styles.askTitle}>{t("bao.plan.title", "执行计划")}</div>
      <p className={styles.reason}>{plan.reason}</p>
      <p className={styles.reason}>
        {t("bao.plan.confidence", {
          value: Math.round(plan.confidence * 100),
          defaultValue: "置信度 {{value}}%",
        })}
      </p>
      <ul className={styles.welcomeList}>
        {plan.members.map((member) => (
          <li key={member.agent_id}>
            <strong>{member.name}</strong> · {member.role} — {member.reason}
          </li>
        ))}
      </ul>
      {plan.generated ? (
        <p className={styles.reason}>
          {t("bao.plan.generated", {
            name: plan.generated.name,
            defaultValue: "将按需求生成临时专家「{{name}}」",
          })}
        </p>
      ) : null}
      <div className={styles.askActions}>
        <Button
          type="primary"
          loading={executing}
          disabled={!plan.members.length && !plan.generated}
          onClick={onExecute}
        >
          {t("bao.plan.execute", "执行")}
        </Button>
        <Button onClick={onCancel}>{t("bao.plan.cancel", "取消")}</Button>
      </div>
    </section>
  );
}
