import { useCallback, useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ArrowLeft, MessageSquare, Play, Save, Square } from "lucide-react";
import { agentsApi } from "@/api/agents";
import { skillsApi } from "@/api/resources";
import { toolsApi } from "@/api/insights";
import type { Agent } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import {
  Avatar,
  Button,
  Checkbox,
  Empty,
  Field,
  Input,
  Skeleton,
  Switch,
  Tabs,
  Tag,
  Textarea,
  toast,
} from "@/ui";
import { refreshAgents } from "@/stores/agents";

type TabKey = "overview" | "prompt" | "skills" | "tools";

export default function ExpertDetailPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { agentId } = useParams<{ agentId: string }>();
  const [agent, setAgent] = useState<Agent | null>(null);
  const [loading, setLoading] = useState(true);
  const [tab, setTab] = useState<TabKey>("overview");
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [prompt, setPrompt] = useState("");
  const [model, setModel] = useState("");
  const [saving, setSaving] = useState(false);
  const [skills, setSkills] = useState<Array<{ slug: string; name: string; enabled?: boolean }>>([]);
  const [tools, setTools] = useState<Array<{ name: string; enabled: boolean; description?: string }>>([]);

  const load = useCallback(async () => {
    if (!agentId) return;
    setLoading(true);
    try {
      const detail = await agentsApi.get(agentId);
      setAgent(detail);
      setName(detail.name);
      setDescription(detail.description ?? "");
      setPrompt(detail.system_prompt ?? "");
      setModel(detail.default_model ?? "");
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
    } finally {
      setLoading(false);
    }
  }, [agentId, t]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (!agentId) return;
    if (tab === "skills") {
      skillsApi
        .agentSkills(agentId)
        .then(setSkills)
        .catch(() => setSkills([]));
    }
    if (tab === "tools") {
      toolsApi
        .list(agentId)
        .then(setTools)
        .catch(() => setTools([]));
    }
  }, [agentId, tab]);

  const save = async () => {
    if (!agentId) return;
    setSaving(true);
    try {
      const updated = await agentsApi.update(agentId, {
        name: name.trim(),
        description: description.trim() || null,
        system_prompt: prompt,
        default_model: model.trim() || null,
      });
      setAgent(updated);
      await refreshAgents({ silent: true });
      toast.success(t("experts.saved"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setSaving(false);
    }
  };

  const toggleState = async () => {
    if (!agent) return;
    try {
      if (agent.state === "running") await agentsApi.stop(agent.agent_id);
      else await agentsApi.start(agent.agent_id);
      await load();
      await refreshAgents({ silent: true });
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    }
  };

  if (loading && !agent) {
    return (
      <div className="hc-page">
        <Skeleton height={28} width={220} />
        <div style={{ marginTop: 16 }}>
          <Skeleton height={120} />
        </div>
      </div>
    );
  }

  if (!agent) {
    return (
      <div className="hc-page">
        <Empty title={t("errors.notFound")} description={t("errors.notFoundDesc")} />
      </div>
    );
  }

  const running = agent.state === "running";

  return (
    <div className="hc-page">
      <PageHeader
        title={
          <span className="hc-row" style={{ gap: 10 }}>
            <Button
              size="sm"
              variant="ghost"
              icon={<ArrowLeft size={14} />}
              onClick={() => navigate("/experts")}
            >
              {t("common.back")}
            </Button>
            <Avatar name={agent.name} src={agent.icon_url} size="lg" />
            {agent.name}
          </span>
        }
        description={agent.description || t("experts.detail")}
        actions={
          <>
            <Button
              variant={running ? "secondary" : "primary"}
              icon={running ? <Square size={13} /> : <Play size={13} />}
              onClick={() => void toggleState()}
            >
              {running ? t("experts.stop") : t("experts.start")}
            </Button>
            <Button
              variant="secondary"
              icon={<MessageSquare size={13} />}
              onClick={() => navigate(`/chat/${agent.agent_id}`)}
            >
              {t("experts.openChat")}
            </Button>
            <Button variant="primary" icon={<Save size={13} />} loading={saving} onClick={() => void save()}>
              {t("common.save")}
            </Button>
          </>
        }
      />

      <Tabs
        ariaLabel={t("experts.detail")}
        value={tab}
        onChange={(value) => setTab(value as TabKey)}
        items={[
          { key: "overview", label: t("experts.overview") },
          { key: "prompt", label: t("experts.prompt") },
          { key: "skills", label: t("experts.skills") },
          { key: "tools", label: t("experts.tools") },
        ]}
      />

      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        {tab === "overview" ? (
          <div className="hc-grid hc-grid--2">
            <SectionCard title={t("experts.basicInfo")}>
              <div className="hc-stack">
                <Field label={t("experts.name")} htmlFor="detail-name">
                  <Input
                    id="detail-name"
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                  />
                </Field>
                <Field label={t("common.description")} htmlFor="detail-desc">
                  <Textarea
                    id="detail-desc"
                    value={description}
                    rows={3}
                    onChange={(event) => setDescription(event.target.value)}
                  />
                </Field>
                <Field label={t("experts.model")} htmlFor="detail-model">
                  <Input
                    id="detail-model"
                    value={model}
                    placeholder="provider/model"
                    onChange={(event) => setModel(event.target.value)}
                  />
                </Field>
              </div>
            </SectionCard>

            <SectionCard title={t("common.status")}>
              <div className="hc-stack">
                <div className="hc-row-between">
                  <span className="hc-muted">{t("common.status")}</span>
                  <Tag tone={running ? "success" : "neutral"}>
                    {running ? t("common.running") : t("common.stopped")}
                  </Tag>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("experts.model")}</span>
                  <span>{agent.default_model || "—"}</span>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("common.createdAt")}</span>
                  <span>{agent.agent_id}</span>
                </div>
                {agent.last_error ? (
                  <div className="hc-row-between">
                    <span className="hc-muted">{t("common.error")}</span>
                    <Tag tone="danger">{agent.last_error}</Tag>
                  </div>
                ) : null}
              </div>
            </SectionCard>
          </div>
        ) : null}

        {tab === "prompt" ? (
          <SectionCard title={t("experts.systemPrompt")} description={t("experts.systemPromptHint")}>
            <Textarea
              value={prompt}
              rows={16}
              onChange={(event) => setPrompt(event.target.value)}
              aria-label={t("experts.systemPrompt")}
              style={{ fontFamily: "var(--hc-font-mono)", fontSize: "var(--hc-fs-xs)" }}
            />
          </SectionCard>
        ) : null}

        {tab === "skills" ? (
          <SectionCard title={t("experts.skills")} padded={false}>
            {skills.length === 0 ? (
              <Empty title={t("personalization.skillsEmpty")} />
            ) : (
              <div className="hc-list">
                {skills.map((skill) => (
                  <div className="hc-list-row" key={skill.slug}>
                    <div className="hc-grow">
                      <div>{skill.name}</div>
                      <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                        {skill.slug}
                      </div>
                    </div>
                    <Switch
                      label={skill.name}
                      checked={Boolean(skill.enabled)}
                      onChange={(checked) => {
                        if (!agentId) return;
                        void skillsApi
                          .toggleAgentSkill(agentId, skill.slug, checked)
                          .then(() =>
                            setSkills((prev) =>
                              prev.map((row) =>
                                row.slug === skill.slug ? { ...row, enabled: checked } : row,
                              ),
                            ),
                          )
                          .catch((error: unknown) =>
                            toast.error(
                              error instanceof Error ? error.message : t("errors.saveFailed"),
                            ),
                          );
                      }}
                    />
                  </div>
                ))}
              </div>
            )}
          </SectionCard>
        ) : null}

        {tab === "tools" ? (
          <SectionCard title={t("experts.tools")} padded={false}>
            {tools.length === 0 ? (
              <Empty title={t("personalization.toolsEmpty")} />
            ) : (
              <div className="hc-list">
                {tools.map((tool) => (
                  <div className="hc-list-row" key={tool.name}>
                    <div className="hc-grow">
                      <div className="hc-mono" style={{ fontSize: "var(--hc-fs-xs)" }}>
                        {tool.name}
                      </div>
                      {tool.description ? (
                        <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                          {tool.description}
                        </div>
                      ) : null}
                    </div>
                    <Checkbox
                      label=""
                      checked={tool.enabled}
                      onChange={(checked) => {
                        if (!agentId) return;
                        void toolsApi
                          .toggle(agentId, tool.name, checked)
                          .then(() =>
                            setTools((prev) =>
                              prev.map((row) =>
                                row.name === tool.name ? { ...row, enabled: checked } : row,
                              ),
                            ),
                          )
                          .catch((error: unknown) =>
                            toast.error(
                              error instanceof Error ? error.message : t("errors.saveFailed"),
                            ),
                          );
                      }}
                    />
                  </div>
                ))}
              </div>
            )}
          </SectionCard>
        ) : null}
      </div>
    </div>
  );
}
