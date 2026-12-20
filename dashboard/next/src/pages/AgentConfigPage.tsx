import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { agentsApi } from "@/api/agents";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import { Button, Empty, Field, Input, Skeleton, toast } from "@/ui";
import { useActiveAgent, useAgents } from "@/stores/agents";

interface RuntimeForm {
  max_iters: string;
  max_input_length: string;
  temperature: string;
  top_p: string;
  max_tokens: string;
}

const EMPTY: RuntimeForm = {
  max_iters: "",
  max_input_length: "",
  temperature: "",
  top_p: "",
  max_tokens: "",
};

function readForm(agent: Record<string, unknown> | null): RuntimeForm {
  const pick = (key: string) => {
    const value = agent?.[key];
    return typeof value === "number" ? String(value) : "";
  };
  return {
    max_iters: pick("max_iters"),
    max_input_length: pick("max_input_length"),
    temperature: pick("temperature"),
    top_p: pick("top_p"),
    max_tokens: pick("max_tokens"),
  };
}

export default function AgentConfigPage() {
  const { t } = useTranslation();
  const { activeId } = useAgents();
  const activeAgent = useActiveAgent();
  const [form, setForm] = useState<RuntimeForm>(EMPTY);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setForm(readForm((activeAgent ?? null) as Record<string, unknown> | null));
    setLoading(false);
  }, [activeAgent]);

  const save = async () => {
    if (!activeId) return;
    setSaving(true);
    try {
      const payload: Record<string, number | null> = {};
      for (const key of Object.keys(EMPTY) as Array<keyof RuntimeForm>) {
        const raw = form[key].trim();
        payload[key] = raw === "" ? null : Number(raw);
      }
      await agentsApi.update(activeId, payload);
      toast.success(t("common.saved"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setSaving(false);
    }
  };

  if (!activeId) {
    return (
      <div className="hc-page">
        <PageHeader title={t("agentConfig.title")} description={t("agentConfig.desc")} />
        <Empty title={t("shell.noAgents")} />
      </div>
    );
  }

  return (
    <div className="hc-page" style={{ maxWidth: 720 }}>
      <PageHeader
        title={t("agentConfig.title")}
        description={
          activeAgent ? `${t("agentConfig.desc")} · ${activeAgent.name}` : t("agentConfig.desc")
        }
      />

      <SectionCard title={t("agentConfig.runtime")}>
        {loading ? (
          <Skeleton height={200} />
        ) : (
          <div className="hc-stack">
            <Field label="max_iters" htmlFor="cfg-iters" hint={t("agentConfig.maxItersHint")}>
              <Input
                id="cfg-iters"
                type="number"
                value={form.max_iters}
                onChange={(event) => setForm((prev) => ({ ...prev, max_iters: event.target.value }))}
              />
            </Field>
            <Field
              label="max_input_length"
              htmlFor="cfg-input"
              hint={t("agentConfig.maxInputHint")}
            >
              <Input
                id="cfg-input"
                type="number"
                value={form.max_input_length}
                onChange={(event) =>
                  setForm((prev) => ({ ...prev, max_input_length: event.target.value }))
                }
              />
            </Field>
            <Field label="temperature" htmlFor="cfg-temp" hint="0 – 2">
              <Input
                id="cfg-temp"
                type="number"
                step="0.1"
                value={form.temperature}
                onChange={(event) =>
                  setForm((prev) => ({ ...prev, temperature: event.target.value }))
                }
              />
            </Field>
            <Field label="top_p" htmlFor="cfg-topp" hint="0 – 1">
              <Input
                id="cfg-topp"
                type="number"
                step="0.05"
                value={form.top_p}
                onChange={(event) => setForm((prev) => ({ ...prev, top_p: event.target.value }))}
              />
            </Field>
            <Field label="max_tokens" htmlFor="cfg-tokens">
              <Input
                id="cfg-tokens"
                type="number"
                value={form.max_tokens}
                onChange={(event) => setForm((prev) => ({ ...prev, max_tokens: event.target.value }))}
              />
            </Field>
            <div className="hc-row" style={{ justifyContent: "flex-end" }}>
              <Button
                variant="ghost"
                onClick={() => setForm(readForm((activeAgent ?? null) as Record<string, unknown> | null))}
              >
                {t("common.reset")}
              </Button>
              <Button variant="primary" loading={saving} onClick={() => void save()}>
                {t("common.save")}
              </Button>
            </div>
          </div>
        )}
      </SectionCard>
    </div>
  );
}
