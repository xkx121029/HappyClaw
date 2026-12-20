import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Check, Sparkles } from "lucide-react";
import { agentsApi } from "@/api/agents";
import { modelsApi } from "@/api/models";
import { Button, Field, Input, Progress, Select, toast } from "@/ui";
import { refreshAgents } from "@/stores/agents";

const STEPS = ["welcome", "model", "expert", "done"] as const;
type Step = (typeof STEPS)[number];

export default function SetupPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [step, setStep] = useState<Step>("welcome");
  const [providerName, setProviderName] = useState("");
  const [baseUrl, setBaseUrl] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [model, setModel] = useState("");
  const [expertName, setExpertName] = useState("");
  const [busy, setBusy] = useState(false);

  const index = STEPS.indexOf(step);

  const saveProvider = async () => {
    if (!providerName.trim()) {
      setStep("expert");
      return;
    }
    setBusy(true);
    try {
      await modelsApi.create({
        name: providerName.trim(),
        kind: "openai",
        base_url: baseUrl.trim() || null,
        api_key: apiKey || null,
        models: model.trim() ? [model.trim()] : [],
      });
      setStep("expert");
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const saveExpert = async () => {
    if (!expertName.trim()) {
      setStep("done");
      return;
    }
    setBusy(true);
    try {
      await agentsApi.create({
        name: expertName.trim(),
        default_model: model.trim() || null,
      });
      await refreshAgents({ silent: true });
      setStep("done");
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="hc-page" style={{ maxWidth: 620 }}>
      <div className="hc-stack" style={{ gap: 20 }}>
        <div>
          <h1 className="hc-page__title">{t("setup.title")}</h1>
          <p className="hc-page__desc">{t("setup.subtitle")}</p>
        </div>

        <Progress value={((index + 1) / STEPS.length) * 100} />

        <div className="hc-card hc-card--pad" style={{ minHeight: 220 }}>
          {step === "welcome" ? (
            <div className="hc-stack">
              <Sparkles size={22} style={{ color: "var(--hc-brand)" }} />
              <h2 style={{ fontSize: "var(--hc-fs-lg)" }}>{t("setup.stepWelcome")}</h2>
              <p style={{ color: "var(--hc-text-2)", fontSize: "var(--hc-fs-sm)" }}>
                {t("setup.welcomeDesc")}
              </p>
            </div>
          ) : step === "model" ? (
            <div className="hc-stack">
              <h2 style={{ fontSize: "var(--hc-fs-lg)" }}>{t("setup.stepModel")}</h2>
              <p style={{ color: "var(--hc-text-3)", fontSize: "var(--hc-fs-xs)" }}>
                {t("setup.modelDesc")}
              </p>
              <Field label={t("common.name")} htmlFor="setup-provider">
                <Input
                  id="setup-provider"
                  value={providerName}
                  onChange={(event) => setProviderName(event.target.value)}
                  placeholder="OpenAI"
                />
              </Field>
              <Field label={t("models.baseUrl")} htmlFor="setup-base">
                <Input
                  id="setup-base"
                  value={baseUrl}
                  onChange={(event) => setBaseUrl(event.target.value)}
                  placeholder="https://api.openai.com/v1"
                />
              </Field>
              <Field label={t("models.apiKey")} htmlFor="setup-key">
                <Input
                  id="setup-key"
                  type="password"
                  value={apiKey}
                  onChange={(event) => setApiKey(event.target.value)}
                />
              </Field>
              <Field label={t("models.models")} htmlFor="setup-model">
                <Input
                  id="setup-model"
                  value={model}
                  onChange={(event) => setModel(event.target.value)}
                  placeholder="gpt-4o-mini"
                />
              </Field>
            </div>
          ) : step === "expert" ? (
            <div className="hc-stack">
              <h2 style={{ fontSize: "var(--hc-fs-lg)" }}>{t("setup.stepExpert")}</h2>
              <p style={{ color: "var(--hc-text-3)", fontSize: "var(--hc-fs-xs)" }}>
                {t("setup.expertDesc")}
              </p>
              <Field label={t("experts.name")} htmlFor="setup-expert">
                <Input
                  id="setup-expert"
                  value={expertName}
                  onChange={(event) => setExpertName(event.target.value)}
                  placeholder={t("experts.namePlaceholder")}
                />
              </Field>
              <Field label={t("experts.model")} htmlFor="setup-expert-model">
                <Select
                  id="setup-expert-model"
                  value={model}
                  placeholder={t("models.activeModel")}
                  onChange={(event) => setModel(event.target.value)}
                  options={model ? [{ value: model, label: model }] : []}
                />
              </Field>
            </div>
          ) : (
            <div className="hc-stack" style={{ alignItems: "center", textAlign: "center" }}>
              <span
                className="hc-empty__icon"
                style={{ background: "var(--hc-success-soft)", color: "var(--hc-success)" }}
              >
                <Check size={20} />
              </span>
              <h2 style={{ fontSize: "var(--hc-fs-lg)" }}>{t("setup.stepDone")}</h2>
              <p style={{ color: "var(--hc-text-2)", fontSize: "var(--hc-fs-sm)" }}>
                {t("setup.doneDesc")}
              </p>
            </div>
          )}
        </div>

        <div className="hc-row" style={{ justifyContent: "space-between" }}>
          <Button
            variant="ghost"
            onClick={() => {
              if (index === 0) navigate("/home");
              else setStep(STEPS[index - 1] ?? "welcome");
            }}
          >
            {index === 0 ? t("setup.skip") : t("setup.back")}
          </Button>
          <Button
            variant="primary"
            loading={busy}
            onClick={() => {
              if (step === "welcome") setStep("model");
              else if (step === "model") void saveProvider();
              else if (step === "expert") void saveExpert();
              else navigate("/home");
            }}
          >
            {step === "done" ? t("setup.finish") : t("setup.next")}
          </Button>
        </div>
      </div>
    </div>
  );
}
