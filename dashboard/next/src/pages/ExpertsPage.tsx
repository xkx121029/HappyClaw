import { useCallback, useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  MessageSquare,
  MoreHorizontal,
  Play,
  Plus,
  RefreshCw,
  Square,
  Trash2,
  Users,
} from "lucide-react";
import { agentsApi } from "@/api/agents";
import type { Agent } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import {
  Avatar,
  Button,
  ConfirmDialog,
  Empty,
  Field,
  IconButton,
  Input,
  Modal,
  Popover,
  Skeleton,
  Tag,
  Textarea,
  toast,
} from "@/ui";
import { refreshAgents, useAgents } from "@/stores/agents";

function stateTone(state: string): "success" | "warning" | "danger" | "neutral" {
  if (state === "running") return "success";
  if (state === "starting" || state === "stopping") return "warning";
  if (state === "failed") return "danger";
  return "neutral";
}

export default function ExpertsPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { agents, loading } = useAgents();
  const [createOpen, setCreateOpen] = useState(false);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<Agent | null>(null);
  const [menuFor, setMenuFor] = useState<string | null>(null);
  const [menuAnchor, setMenuAnchor] = useState<HTMLElement | null>(null);

  useEffect(() => {
    void refreshAgents({ silent: true });
  }, []);

  const create = async () => {
    if (!name.trim()) return;
    setBusy(true);
    try {
      const created = await agentsApi.create({
        name: name.trim(),
        description: description.trim() || null,
      });
      setCreateOpen(false);
      setName("");
      setDescription("");
      await refreshAgents({ silent: true });
      toast.success(t("experts.saved"));
      navigate(`/experts/${created.agent_id}`);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const toggle = useCallback(
    async (agent: Agent) => {
      try {
        if (agent.state === "running") await agentsApi.stop(agent.agent_id);
        else await agentsApi.start(agent.agent_id);
        await refreshAgents({ silent: true });
      } catch (error) {
        toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
      }
    },
    [t],
  );

  const reload = useCallback(
    async (agent: Agent) => {
      try {
        await agentsApi.reload(agent.agent_id);
        toast.success(t("common.done"));
      } catch (error) {
        toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
      }
    },
    [t],
  );

  const remove = async () => {
    if (!deleteTarget) return;
    setBusy(true);
    try {
      await agentsApi.remove(deleteTarget.agent_id);
      setDeleteTarget(null);
      await refreshAgents({ silent: true });
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="hc-page">
      <PageHeader
        title={t("experts.title")}
        description={t("experts.subtitle")}
        actions={
          <Button
            variant="primary"
            icon={<Plus size={15} />}
            onClick={() => setCreateOpen(true)}
          >
            {t("experts.create")}
          </Button>
        }
      />

      {loading && agents.length === 0 ? (
        <div className="hc-grid hc-grid--auto">
          {[0, 1, 2].map((index) => (
            <div className="hc-card hc-card--pad" key={index}>
              <Skeleton height={44} width={44} radius={12} />
              <div style={{ marginTop: 12 }}>
                <Skeleton height={16} width="60%" />
              </div>
              <div style={{ marginTop: 8 }}>
                <Skeleton height={12} />
              </div>
            </div>
          ))}
        </div>
      ) : agents.length === 0 ? (
        <Empty
          icon={<Users size={20} />}
          title={t("experts.empty")}
          description={t("experts.emptyDesc")}
          action={
            <Button variant="primary" onClick={() => setCreateOpen(true)}>
              {t("experts.create")}
            </Button>
          }
        />
      ) : (
        <div className="hc-grid hc-grid--auto">
          {agents.map((agent) => (
            <article className="hc-card hc-card--pad hc-card--hover" key={agent.agent_id}>
              <div className="hc-row" style={{ alignItems: "flex-start" }}>
                <Avatar name={agent.name} src={agent.icon_url} size="lg" />
                <div className="hc-grow" style={{ minWidth: 0 }}>
                  <div className="hc-truncate" style={{ fontWeight: "var(--hc-fw-semibold)" }}>
                    {agent.name}
                  </div>
                  <div
                    className="hc-truncate"
                    style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}
                  >
                    {agent.description || agent.capability_summary || "—"}
                  </div>
                </div>
                <IconButton
                  label={t("common.more")}
                  size="sm"
                  icon={<MoreHorizontal size={16} />}
                  onClick={(event) => {
                    setMenuAnchor(event.currentTarget);
                    setMenuFor(agent.agent_id);
                  }}
                />
              </div>

              <div className="hc-row" style={{ marginTop: 12, flexWrap: "wrap" }}>
                <Tag tone={stateTone(agent.state)}>
                  {agent.state === "running"
                    ? t("common.running")
                    : agent.state === "failed"
                      ? t("common.failed")
                      : t("common.stopped")}
                </Tag>
                {agent.default_model ? (
                  <Tag outline>{agent.default_model}</Tag>
                ) : (
                  <Tag tone="warning">{t("experts.notConfigured")}</Tag>
                )}
                {agent.unread_count ? <Tag tone="brand">{agent.unread_count}</Tag> : null}
              </div>

              <div className="hc-row" style={{ marginTop: 14 }}>
                <Button
                  size="sm"
                  variant={agent.state === "running" ? "secondary" : "primary"}
                  icon={agent.state === "running" ? <Square size={12} /> : <Play size={12} />}
                  onClick={() => void toggle(agent)}
                >
                  {agent.state === "running" ? t("experts.stop") : t("experts.start")}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  icon={<MessageSquare size={12} />}
                  onClick={() => navigate(`/chat/${agent.agent_id}`)}
                >
                  {t("experts.openChat")}
                </Button>
              </div>
            </article>
          ))}
        </div>
      )}

      <Popover
        open={Boolean(menuFor)}
        onClose={() => setMenuFor(null)}
        anchorRef={{ current: menuAnchor }}
        placement="bottom-end"
        width={180}
      >
        {(() => {
          const agent = agents.find((row) => row.agent_id === menuFor);
          if (!agent) return null;
          return (
            <>
              <button
                type="button"
                className="hc-menu-item"
                onClick={() => {
                  setMenuFor(null);
                  navigate(`/experts/${agent.agent_id}`);
                }}
              >
                {t("experts.detail")}
              </button>
              <button
                type="button"
                className="hc-menu-item"
                onClick={() => {
                  setMenuFor(null);
                  void reload(agent);
                }}
              >
                <RefreshCw size={13} /> {t("experts.reload")}
              </button>
              <div className="hc-menu-sep" />
              <button
                type="button"
                className="hc-menu-item hc-menu-item--danger"
                onClick={() => {
                  setMenuFor(null);
                  setDeleteTarget(agent);
                }}
              >
                <Trash2 size={13} /> {t("experts.deleteExpert")}
              </button>
            </>
          );
        })()}
      </Popover>

      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title={t("experts.createTitle")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setCreateOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button variant="primary" loading={busy} onClick={() => void create()}>
              {t("common.create")}
            </Button>
          </>
        }
      >
        <div className="hc-stack">
          <Field label={t("experts.name")} required htmlFor="expert-name">
            <Input
              id="expert-name"
              value={name}
              onChange={(event) => setName(event.target.value)}
              placeholder={t("experts.namePlaceholder")}
              autoFocus
            />
          </Field>
          <Field label={t("common.description")} htmlFor="expert-desc">
            <Textarea
              id="expert-desc"
              value={description}
              onChange={(event) => setDescription(event.target.value)}
              placeholder={t("experts.descriptionPlaceholder")}
              rows={3}
            />
          </Field>
        </div>
      </Modal>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={t("experts.deleteExpert")}
        description={t("experts.deleteConfirm")}
        danger
        busy={busy}
        confirmText={t("common.delete")}
        cancelText={t("common.cancel")}
        onConfirm={() => void remove()}
        onCancel={() => setDeleteTarget(null)}
      />
    </div>
  );
}
