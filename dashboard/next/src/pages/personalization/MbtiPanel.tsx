import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Brain } from "lucide-react";
import { mbtiApi, type MbtiType } from "@/api/insights";
import { Button, Empty, Modal, Skeleton, Tag, toast } from "@/ui";

interface Question {
  id: string;
  question_zh?: string;
  question_en?: string;
  option_a_zh?: string;
  option_a_en?: string;
  option_b_zh?: string;
  option_b_en?: string;
}

export function MbtiPanel({ agentId }: { agentId: string }) {
  const { t } = useTranslation();
  const [types, setTypes] = useState<MbtiType[]>([]);
  const [current, setCurrent] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [testOpen, setTestOpen] = useState(false);
  const [questions, setQuestions] = useState<Question[]>([]);
  const [answers, setAnswers] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [list, me] = await Promise.all([
        mbtiApi.types().catch(() => []),
        mbtiApi.current(agentId).catch(() => ({ code: null })),
      ]);
      setTypes(list);
      setCurrent(me.code ?? null);
    } finally {
      setLoading(false);
    }
  }, [agentId]);

  useEffect(() => {
    void load();
  }, [load]);

  const startTest = async () => {
    try {
      const list = await mbtiApi.questions();
      setQuestions(list);
      setAnswers({});
      setTestOpen(true);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
    }
  };

  const submitTest = async () => {
    setBusy(true);
    try {
      const result = await mbtiApi.submit(answers, true);
      setTestOpen(false);
      setCurrent(result.code);
      toast.success(t("personalization.mbtiResult", { code: result.code }));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  if (loading) return <Skeleton height={200} />;
  if (types.length === 0) return <Empty icon={<Brain size={18} />} title={t("common.empty")} />;

  return (
    <div className="hc-stack">
      <div className="hc-row-between">
        <span className="hc-muted" style={{ fontSize: "var(--hc-fs-xs)" }}>
          {t("personalization.mbtiDesc")}
        </span>
        <Button size="sm" variant="secondary" onClick={() => void startTest()}>
          {t("personalization.mbtiTest")}
        </Button>
      </div>

      <div className="hc-grid hc-grid--auto">
        {types.map((type) => (
          <div
            key={type.code}
            className="hc-card hc-card--pad"
            style={{ borderColor: current === type.code ? "var(--hc-brand)" : undefined }}
          >
            <div className="hc-row-between">
              <strong>{type.code}</strong>
              {current === type.code ? <Tag tone="brand">{t("common.active")}</Tag> : null}
            </div>
            <div style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-2)", marginTop: 4 }}>
              {type.name}
            </div>
            <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)", marginTop: 4 }}>
              {type.description}
            </div>
            <Button
              size="sm"
              variant="soft"
              style={{ marginTop: 10 }}
              onClick={() => {
                void mbtiApi
                  .apply(agentId, type.code)
                  .then(() => {
                    setCurrent(type.code);
                    toast.success(t("common.success"));
                  })
                  .catch((error: unknown) =>
                    toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                  );
              }}
            >
              {t("personalization.mbtiApply")}
            </Button>
          </div>
        ))}
      </div>

      <Modal
        open={testOpen}
        onClose={() => setTestOpen(false)}
        title={t("personalization.mbtiTest")}
        size="lg"
        footer={
          <>
            <Button variant="ghost" onClick={() => setTestOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button
              variant="primary"
              loading={busy}
              disabled={Object.keys(answers).length < questions.length}
              onClick={() => void submitTest()}
            >
              {t("common.submit")}
            </Button>
          </>
        }
      >
        <div className="hc-stack">
          {questions.map((question, index) => (
            <div key={question.id}>
              <div style={{ fontSize: "var(--hc-fs-sm)", marginBottom: 6 }}>
                {index + 1}. {question.question_zh || question.question_en}
              </div>
              <div className="hc-row" style={{ gap: 8 }}>
                {(["A", "B"] as const).map((option) => {
                  const label =
                    option === "A"
                      ? question.option_a_zh || question.option_a_en
                      : question.option_b_zh || question.option_b_en;
                  const selected = answers[question.id] === option;
                  return (
                    <button
                      key={option}
                      type="button"
                      className="hc-btn hc-btn--sm"
                      aria-pressed={selected}
                      style={{
                        flex: 1,
                        justifyContent: "flex-start",
                        borderColor: selected ? "var(--hc-brand)" : undefined,
                        background: selected ? "var(--hc-brand-soft)" : undefined,
                      }}
                      onClick={() =>
                        setAnswers((prev) => ({ ...prev, [question.id]: option }))
                      }
                    >
                      {option}. {label}
                    </button>
                  );
                })}
              </div>
            </div>
          ))}
        </div>
      </Modal>
    </div>
  );
}
