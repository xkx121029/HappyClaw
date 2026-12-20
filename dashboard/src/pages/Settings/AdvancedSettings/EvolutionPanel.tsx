import { useCallback, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { App, Button, Empty, Input, Modal, Select, Switch, Tag } from "antd";
import {
  AlertTriangle,
  CheckCircle,
  GitBranch,
  RefreshCw,
  RotateCcw,
  Settings2,
  ShieldCheck,
  Sparkles,
  XCircle,
} from "lucide-react";
import cx from "classnames";
import {
  CodeEntry,
  CodeJob,
  EvolutionIssue,
  EvolutionPolicy,
  EvolutionProposal,
  EvolutionSignal,
  EvolutionStatus,
  EvolutionTarget,
  EvolutionVersion,
  GateIssue,
  UpdatePolicy,
  UpgradeAttempts,
  evolutionApi,
} from "../../../api/modules/evolution";
import { ApiHttpError } from "../../../api/request";
import { TabPanelHeader } from "./TabPanelHeader";
import styles from "./EvolutionPanel.module.less";

type SectionKey = "proposals" | "upgrade" | "code" | "policy";

const FALLBACK_TARGETS = ["SOUL.md", "AGENTS.md", "MEMORY.md", "USER.md"];

const CHECK_OPTIONS = ["pytest", "ruff", "tsc", "vitest"];

function statusColor(status: string): string {
  switch (status) {
    case "applied":
    case "confirmed":
    case "approved":
      return "green";
    case "ready":
    case "checked":
      return "blue";
    case "rejected":
    case "failed":
      return "red";
    case "reverted":
    case "discarded":
    case "rolled_back":
      return "orange";
    default:
      return "default";
  }
}

export default function EvolutionPanel() {
  const { t } = useTranslation();
  const [status, setStatus] = useState<EvolutionStatus | null>(null);
  const [section, setSection] = useState<SectionKey>("proposals");

  const refreshStatus = useCallback(() => {
    evolutionApi
      .getStatus()
      .then(setStatus)
      .catch(() => setStatus(null));
  }, []);

  useEffect(() => {
    refreshStatus();
  }, [refreshStatus]);

  const tabs: { key: SectionKey; labelKey: string; icon: ReactNode }[] = [
    { key: "proposals", labelKey: "advancedSettings.evolution.tabs.proposals", icon: <Sparkles size={14} /> },
    { key: "upgrade", labelKey: "advancedSettings.evolution.tabs.upgrade", icon: <ShieldCheck size={14} /> },
    { key: "code", labelKey: "advancedSettings.evolution.tabs.code", icon: <GitBranch size={14} /> },
    { key: "policy", labelKey: "advancedSettings.evolution.tabs.policy", icon: <Settings2 size={14} /> },
  ];

  return (
    <div className={styles.container}>
      <TabPanelHeader
        icon={<Sparkles size={22} />}
        title={t("advancedSettings.evolution.title")}
        description={t("advancedSettings.evolution.description")}
      />

      {status && !status.enabled ? (
        <div className={cx(styles.alert, styles.alertWarn)}>
          <AlertTriangle size={15} />
          <span>{t("advancedSettings.evolution.disabled")}</span>
        </div>
      ) : null}

      <div className={styles.sectionBar} role="tablist">
        {tabs.map((item) => (
          <button
            key={item.key}
            type="button"
            role="tab"
            aria-selected={section === item.key}
            className={cx(styles.sectionTab, section === item.key && styles.sectionTabActive)}
            onClick={() => setSection(item.key)}
          >
            {item.icon}
            <span>{t(item.labelKey)}</span>
          </button>
        ))}
      </div>

      {section === "proposals" ? <ProposalsSection onChanged={refreshStatus} /> : null}
      {section === "upgrade" ? <UpgradeSection /> : null}
      {section === "code" ? <CodeSection status={status} /> : null}
      {section === "policy" ? <PolicySection /> : null}
    </div>
  );
}

function ProposalsSection({ onChanged }: { onChanged: () => void }) {
  const { t } = useTranslation();
  const { message } = App.useApp();
  const [agentId, setAgentId] = useState("main");
  const [targets, setTargets] = useState<EvolutionTarget[]>([]);
  const [targetPath, setTargetPath] = useState("SOUL.md");
  const [title, setTitle] = useState("");
  const [rationale, setRationale] = useState("");
  const [content, setContent] = useState("");
  const [signals, setSignals] = useState<EvolutionSignal[]>([]);
  const [proposals, setProposals] = useState<EvolutionProposal[]>([]);
  const [busy, setBusy] = useState(false);
  const [detail, setDetail] = useState<EvolutionProposal | null>(null);

  const kind = useMemo(() => {
    if (targetPath.startsWith("skills/")) return "skill";
    if (targetPath === "AGENTS.md") return "agents";
    if (targetPath.startsWith("MEMORY") || targetPath.startsWith("USER"))
      return "memory";
    return "soul";
  }, [targetPath]);

  const loadProposals = useCallback(() => {
    evolutionApi
      .listProposals({ agentId })
      .then((result) => setProposals(result.proposals))
      .catch(() => setProposals([]));
  }, [agentId]);

  const loadTargets = useCallback(() => {
    evolutionApi
      .listTargets(agentId)
      .then((result) => {
        setTargets(result.targets);
        if (result.targets.length > 0 && !result.targets.some((item) => item.path === targetPath)) {
          setTargetPath(result.targets[0].path);
        }
      })
      .catch(() => setTargets([]));
  }, [agentId, targetPath]);

  useEffect(() => {
    loadProposals();
    loadTargets();
    evolutionApi
      .listSignals(agentId)
      .then((result) => setSignals(result.signals))
      .catch(() => setSignals([]));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [agentId]);

  const loadCurrent = useCallback(async () => {
    try {
      const result = await evolutionApi.readTarget(agentId, kind, targetPath);
      setContent(result.content);
    } catch {
      message.error(t("advancedSettings.evolution.loadFailed"));
    }
  }, [agentId, kind, message, targetPath, t]);

  const handleCreate = useCallback(async () => {
    if (!content.trim()) return;
    setBusy(true);
    try {
      const created = await evolutionApi.createProposal({
        agent_id: agentId,
        kind,
        target_path: targetPath,
        title,
        rationale,
        content,
      });
      message.success(
        t("advancedSettings.evolution.created", {
          status: t(`advancedSettings.evolution.gate.${created.gate.status}`),
        }),
      );
      setProposals((prev) => [created, ...prev]);
      onChanged();
    } catch (error) {
      message.error(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [agentId, content, kind, message, onChanged, rationale, t, targetPath, title]);

  const commitProposal = useCallback(
    (updated: EvolutionProposal, action: "apply" | "revert" | "reject" | "evaluate") => {
      setProposals((prev) => prev.map((item) => (item.id === updated.id ? updated : item)));
      message.success(t(`advancedSettings.evolution.actions.${action}Done`));
      onChanged();
    },
    [message, onChanged, t],
  );

  const applyWithGate = useCallback(
    async (proposal: EvolutionProposal) => {
      try {
        commitProposal(await evolutionApi.applyProposal(proposal.id, false), "apply");
      } catch (error) {
        // A warning-only gate returns 409 with the issue list. Ask once, then
        // retry with force so the user sees exactly what they are accepting.
        const issues =
          error instanceof ApiHttpError && error.code === "EVOLUTION_GATE_FAILED"
            ? (error.details?.issues as GateIssue[] | undefined)
            : undefined;
        if (!issues || !issues.some((issue) => issue.level === "warn")) {
          message.error(error instanceof Error ? error.message : String(error));
          return;
        }
        Modal.confirm({
          title: t("advancedSettings.evolution.actions.warnConfirmTitle"),
          content: (
            <div>
              <p>{t("advancedSettings.evolution.actions.warnConfirmBody")}</p>
              <ul className={styles.issueList}>
                {issues.map((issue) => (
                  <li key={issue.code} className={styles.issueItem}>
                    <AlertTriangle size={13} />
                    <span>{issue.message}</span>
                  </li>
                ))}
              </ul>
            </div>
          ),
          okText: t("advancedSettings.evolution.actions.applyAnyway"),
          cancelText: t("advancedSettings.evolution.cancel"),
          onOk: async () => {
            try {
              commitProposal(await evolutionApi.applyProposal(proposal.id, true), "apply");
            } catch (retryError) {
              message.error(
                retryError instanceof Error ? retryError.message : String(retryError),
              );
            }
          },
        });
      }
    },
    [commitProposal, message, t],
  );

  const runAction = useCallback(
    async (action: "evaluate" | "apply" | "revert" | "reject", proposal: EvolutionProposal) => {
      if (action === "apply") {
        await applyWithGate(proposal);
        return;
      }
      try {
        const updated =
          action === "evaluate"
            ? await evolutionApi.evaluateProposal(proposal.id)
            : action === "revert"
              ? await evolutionApi.revertProposal(proposal.id)
              : await evolutionApi.rejectProposal(
                  proposal.id,
                  t("advancedSettings.evolution.rejectedReason"),
                );
        commitProposal(updated, action);
      } catch (error) {
        message.error(error instanceof Error ? error.message : String(error));
      }
    },
    [applyWithGate, commitProposal, message, t],
  );

  const confirmAction = useCallback(
    (action: "apply" | "revert" | "reject", proposal: EvolutionProposal) => {
      Modal.confirm({
        title: t(`advancedSettings.evolution.actions.${action}ConfirmTitle`),
        content:
          action === "apply"
            ? t("advancedSettings.evolution.actions.applyConfirmBody", {
                path: proposal.target_path,
              })
            : t(`advancedSettings.evolution.actions.${action}ConfirmBody`),
        okText: t(`advancedSettings.evolution.actions.${action}`),
        cancelText: t("advancedSettings.evolution.cancel"),
        onOk: () => runAction(action, proposal),
      });
    },
    [runAction, t],
  );

  const viewDetail = useCallback(async (proposal: EvolutionProposal) => {
    try {
      setDetail(await evolutionApi.getProposal(proposal.id));
    } catch {
      setDetail(proposal);
    }
  }, []);

  const signalText = useCallback(
    (signal: EvolutionSignal) =>
      signal.source === "bao_failed"
        ? t("advancedSettings.evolution.signalBaoFailed", {
            count: signal.count,
            sample: signal.sample,
          })
        : t("advancedSettings.evolution.signalRejected", {
            count: signal.count,
            sample: signal.sample,
          }),
    [t],
  );

  return (
    <div className={styles.grid}>
      <section className={styles.panel}>
        <h3 className={styles.panelTitle}>{t("advancedSettings.evolution.newTitle")}</h3>
        <p className={styles.panelDesc}>{t("advancedSettings.evolution.newDesc")}</p>

        <div className={styles.signalBox}>
          <p className={styles.fieldLabel}>{t("advancedSettings.evolution.signalsTitle")}</p>
          {signals.length === 0 ? (
            <p className={styles.signalHint}>{t("advancedSettings.evolution.signalsEmpty")}</p>
          ) : (
            <ul className={styles.issueList}>
              {signals.map((signal) => (
                <li key={`${signal.source}-${signal.sample}`} className={styles.signalItem}>
                  <span>{signalText(signal)}</span>
                  <Button size="small" type="link" onClick={() => setRationale(signalText(signal))}>
                    {t("advancedSettings.evolution.useAsReason")}
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div className={styles.fieldRow}>
          <label className={styles.field}>
            <span className={styles.fieldLabel}>{t("advancedSettings.evolution.agentLabel")}</span>
            <Input value={agentId} onChange={(event) => setAgentId(event.target.value)} />
          </label>
          <label className={styles.field}>
            <span className={styles.fieldLabel}>{t("advancedSettings.evolution.targetLabel")}</span>
            <Select
              value={targetPath}
              onChange={setTargetPath}
              options={
                targets.length > 0
                  ? targets.map((item) => ({
                      value: item.path,
                      label: `${item.path}${item.exists ? "" : t("advancedSettings.evolution.missingSuffix")}`,
                    }))
                  : FALLBACK_TARGETS.map((path) => ({ value: path, label: path }))
              }
            />
          </label>
        </div>

        <label className={styles.field}>
          <span className={styles.fieldLabel}>{t("advancedSettings.evolution.fieldTitle")}</span>
          <Input
            value={title}
            onChange={(event) => setTitle(event.target.value)}
            placeholder={t("advancedSettings.evolution.fieldTitlePlaceholder")}
          />
        </label>

        <label className={styles.field}>
          <span className={styles.fieldLabel}>{t("advancedSettings.evolution.rationaleLabel")}</span>
          <Input.TextArea
            value={rationale}
            onChange={(event) => setRationale(event.target.value)}
            autoSize={{ minRows: 2, maxRows: 4 }}
            placeholder={t("advancedSettings.evolution.rationalePlaceholder")}
          />
        </label>

        <label className={styles.field}>
          <span className={styles.fieldLabel}>{t("advancedSettings.evolution.contentLabel")}</span>
          <Input.TextArea
            value={content}
            onChange={(event) => setContent(event.target.value)}
            autoSize={{ minRows: 8, maxRows: 18 }}
            className={styles.mono}
            placeholder={t("advancedSettings.evolution.contentPlaceholder")}
          />
        </label>

        <div className={styles.actions}>
          <Button size="small" onClick={loadCurrent}>
            {t("advancedSettings.evolution.loadCurrent")}
          </Button>
          <Button
            type="primary"
            size="small"
            loading={busy}
            disabled={!content.trim()}
            onClick={handleCreate}
          >
            {t("advancedSettings.evolution.create")}
          </Button>
        </div>
      </section>

      <section className={styles.panel}>
        <h3 className={styles.panelTitle}>{t("advancedSettings.evolution.listTitle")}</h3>
        {proposals.length === 0 ? (
          <Empty description={t("advancedSettings.evolution.empty")} />
        ) : (
          <ul className={styles.list}>
            {proposals.map((proposal) => (
              <li key={proposal.id} className={styles.listItem}>
                <div className={styles.listHead}>
                  <span className={styles.listTitle}>{proposal.title}</span>
                  <Tag color={statusColor(proposal.status)}>
                    {t(`advancedSettings.evolution.status.${proposal.status}`)}
                  </Tag>
                  <Tag color={proposal.gate.status === "fail" ? "red" : proposal.gate.status === "warn" ? "gold" : "green"}>
                    {t(`advancedSettings.evolution.gate.${proposal.gate.status}`)}
                  </Tag>
                </div>
                <p className={styles.listMeta}>
                  {proposal.agent_id} · {proposal.target_path}
                </p>
                {proposal.gate.issues.length > 0 ? (
                  <ul className={styles.issueList}>
                    {proposal.gate.issues.map((issue) => (
                      <li key={`${issue.code}-${issue.message}`} className={styles.issueItem}>
                        {issue.level === "fail" ? <XCircle size={13} /> : <AlertTriangle size={13} />}
                        <span>{issue.message}</span>
                      </li>
                    ))}
                  </ul>
                ) : null}
                <div className={styles.actions}>
                  <Button size="small" onClick={() => viewDetail(proposal)}>
                    {t("advancedSettings.evolution.actions.view")}
                  </Button>
                  <Button size="small" onClick={() => runAction("evaluate", proposal)}>
                    <RefreshCw size={13} /> {t("advancedSettings.evolution.actions.evaluate")}
                  </Button>
                  {proposal.status !== "rejected" ? (
                    <Button size="small" type="primary" onClick={() => confirmAction("apply", proposal)}>
                      <CheckCircle size={13} /> {t("advancedSettings.evolution.actions.apply")}
                    </Button>
                  ) : null}
                  {proposal.versions.length > 0 ? (
                    <Button size="small" onClick={() => confirmAction("revert", proposal)}>
                      <RotateCcw size={13} /> {t("advancedSettings.evolution.actions.revert")}
                    </Button>
                  ) : null}
                  {proposal.status !== "rejected" ? (
                    <Button size="small" danger onClick={() => confirmAction("reject", proposal)}>
                      <XCircle size={13} /> {t("advancedSettings.evolution.actions.reject")}
                    </Button>
                  ) : null}
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <Modal
        open={detail !== null}
        title={detail?.title}
        footer={null}
        width={860}
        onCancel={() => setDetail(null)}
      >
        <p className={styles.listMeta}>
          {detail?.agent_id} · {detail?.target_path}
        </p>
        <pre className={styles.diff}>{detail?.diff || t("advancedSettings.evolution.noDiff")}</pre>
      </Modal>
    </div>
  );
}

function UpgradeSection() {
  const { t } = useTranslation();
  const { message } = App.useApp();
  const [attempts, setAttempts] = useState<UpgradeAttempts | null>(null);
  const [policy, setPolicy] = useState<UpdatePolicy | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(() => {
    evolutionApi
      .listUpgradeAttempts()
      .then(setAttempts)
      .catch(() => setAttempts(null));
    evolutionApi
      .getUpdatePolicy()
      .then(setPolicy)
      .catch(() => setPolicy(null));
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const patchPolicy = useCallback(
    async (patch: Partial<UpdatePolicy>) => {
      try {
        setPolicy(await evolutionApi.patchUpdatePolicy(patch));
      } catch (error) {
        message.error(error instanceof Error ? error.message : String(error));
      }
    },
    [message],
  );

  const rollback = useCallback(async () => {
    setBusy(true);
    try {
      const result = await evolutionApi.rollbackUpgrade();
      if (result.success) {
        message.success(t("advancedSettings.evolution.upgrade.rollbackDone", { version: result.version }));
      } else {
        message.error(result.error || t("advancedSettings.evolution.upgrade.rollbackFailed"));
      }
      load();
    } catch (error) {
      message.error(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [load, message, t]);

  return (
    <div className={styles.grid}>
      <section className={styles.panel}>
        <h3 className={styles.panelTitle}>{t("advancedSettings.evolution.upgrade.policyTitle")}</h3>
        <p className={styles.panelDesc}>{t("advancedSettings.evolution.upgrade.policyDesc")}</p>
        <div className={styles.switchRow}>
          <Switch
            checked={policy?.auto_check !== false}
            onChange={(checked) => patchPolicy({ auto_check: checked })}
          />
          <div>
            <p className={styles.switchLabel}>{t("advancedSettings.evolution.upgrade.autoCheck")}</p>
            <p className={styles.switchHint}>{t("advancedSettings.evolution.upgrade.autoCheckHint")}</p>
          </div>
        </div>
        <div className={styles.switchRow}>
          <Switch
            checked={policy?.auto_install === true}
            onChange={(checked) => patchPolicy({ auto_install: checked })}
          />
          <div>
            <p className={styles.switchLabel}>{t("advancedSettings.evolution.upgrade.autoInstall")}</p>
            <p className={styles.switchHint}>{t("advancedSettings.evolution.upgrade.autoInstallHint")}</p>
          </div>
        </div>
        <div className={styles.switchRow}>
          <Switch
            checked={policy?.rollback_on_failure !== false}
            onChange={(checked) => patchPolicy({ rollback_on_failure: checked })}
          />
          <div>
            <p className={styles.switchLabel}>{t("advancedSettings.evolution.upgrade.rollbackOnFailure")}</p>
            <p className={styles.switchHint}>{t("advancedSettings.evolution.upgrade.rollbackOnFailureHint")}</p>
          </div>
        </div>
      </section>

      <section className={styles.panel}>
        <h3 className={styles.panelTitle}>{t("advancedSettings.evolution.upgrade.attemptsTitle")}</h3>
        <p className={styles.panelDesc}>
          {t("advancedSettings.evolution.upgrade.lastGood")}: {attempts?.last_good_version || "—"}
        </p>
        {attempts?.rollback_target ? (
          <div className={styles.actions}>
            <Button type="primary" size="small" loading={busy} onClick={rollback}>
              <RotateCcw size={13} />{" "}
              {t("advancedSettings.evolution.upgrade.rollbackTo", {
                version: attempts.rollback_target.from_version,
              })}
            </Button>
          </div>
        ) : (
          <div className={cx(styles.alert, styles.alertInfo)}>
            <AlertTriangle size={15} />
            <span>{t("advancedSettings.evolution.upgrade.rollbackNone")}</span>
          </div>
        )}
        {!attempts || attempts.attempts.length === 0 ? (
          <Empty description={t("advancedSettings.evolution.upgrade.empty")} />
        ) : (
          <ul className={styles.list}>
            {attempts.attempts.map((item) => (
              <li key={item.id} className={styles.listItem}>
                <div className={styles.listHead}>
                  <span className={styles.listTitle}>
                    {item.from_version} → {item.to_version || "—"}
                  </span>
                  <Tag color={statusColor(item.status)}>
                    {t(`advancedSettings.evolution.upgrade.status.${item.status}`)}
                  </Tag>
                  {item.auto ? <Tag>{t("advancedSettings.evolution.upgrade.autoTag")}</Tag> : null}
                </div>
                {item.error ? <p className={styles.listMeta}>{item.error}</p> : null}
                {item.rollback_recommended ? (
                  <p className={styles.warnText}>
                    <AlertTriangle size={13} /> {t("advancedSettings.evolution.upgrade.rollbackRecommended")}
                  </p>
                ) : null}
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function CodeSection({ status }: { status: EvolutionStatus | null }) {
  const { t } = useTranslation();
  const { message } = App.useApp();
  const [goal, setGoal] = useState("");
  const [jobs, setJobs] = useState<CodeJob[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [checks, setChecks] = useState<string[]>(["pytest", "ruff"]);
  const [diff, setDiff] = useState("");
  const [busy, setBusy] = useState(false);
  const [entries, setEntries] = useState<CodeEntry[]>([]);
  const [dir, setDir] = useState("");
  const [openFile, setOpenFile] = useState<{ path: string; content: string } | null>(null);

  useEffect(() => {
    setEntries([]);
    setDir("");
    setOpenFile(null);
    setDiff("");
  }, [selected]);

  const load = useCallback(() => {
    evolutionApi
      .listCodeJobs()
      .then((result) => setJobs(result.jobs))
      .catch(() => setJobs([]));
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const create = useCallback(async () => {
    setBusy(true);
    try {
      const job = await evolutionApi.createCodeJob(goal);
      setJobs((prev) => [job, ...prev]);
      setSelected(job.id);
      setGoal("");
      message.success(t("advancedSettings.evolution.code.created"));
    } catch (error) {
      message.error(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [goal, message, t]);

  const replaceJob = useCallback((job: CodeJob) => {
    setJobs((prev) => prev.map((item) => (item.id === job.id ? job : item)));
  }, []);

  const runChecks = useCallback(async () => {
    if (!selected) return;
    setBusy(true);
    try {
      replaceJob(await evolutionApi.runCodeChecks(selected, checks));
      message.success(t("advancedSettings.evolution.code.checksDone"));
    } catch (error) {
      message.error(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [checks, message, replaceJob, selected, t]);

  const showDiff = useCallback(async () => {
    if (!selected) return;
    try {
      setDiff((await evolutionApi.codeJobDiff(selected)).diff);
    } catch (error) {
      message.error(error instanceof Error ? error.message : String(error));
    }
  }, [message, selected]);

  const approve = useCallback(async () => {
    if (!selected) return;
    setBusy(true);
    try {
      replaceJob(await evolutionApi.approveCodeJob(selected));
      message.success(t("advancedSettings.evolution.code.approved"));
    } catch (error) {
      message.error(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [message, replaceJob, selected, t]);

  const discard = useCallback(async () => {
    if (!selected) return;
    setBusy(true);
    try {
      replaceJob(await evolutionApi.discardCodeJob(selected));
      message.success(t("advancedSettings.evolution.code.discarded"));
    } catch (error) {
      message.error(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [message, replaceJob, selected, t]);

  const merge = useCallback(async () => {
    if (!selected) return;
    setBusy(true);
    try {
      const result = await evolutionApi.mergeCodeJob(selected);
      message.success(
        t("advancedSettings.evolution.code.merged", { branch: result.branch }),
      );
    } catch (error) {
      message.error(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [message, selected, t]);

  const current = jobs.find((job) => job.id === selected) || null;

  const browse = useCallback(
    async (path: string) => {
      if (!selected) return;
      try {
        const result = await evolutionApi.listCodeFiles(selected, path);
        setEntries(result.entries);
        setDir(result.path);
        setOpenFile(null);
      } catch (error) {
        message.error(error instanceof Error ? error.message : String(error));
      }
    },
    [message, selected],
  );

  const openEntry = useCallback(
    async (entry: CodeEntry) => {
      if (!selected) return;
      if (entry.is_dir) {
        await browse(entry.path);
        return;
      }
      try {
        const result = await evolutionApi.readCodeFile(selected, entry.path);
        setOpenFile({ path: result.path, content: result.content });
      } catch (error) {
        message.error(error instanceof Error ? error.message : String(error));
      }
    },
    [browse, message, selected],
  );

  const saveFile = useCallback(async () => {
    if (!selected || !openFile) return;
    setBusy(true);
    try {
      replaceJob(await evolutionApi.writeCodeFile(selected, openFile.path, openFile.content));
      message.success(t("advancedSettings.evolution.code.saved"));
      setOpenFile(null);
    } catch (error) {
      message.error(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [message, openFile, replaceJob, selected, t]);

  if (status && !status.code_lab.enabled) {
    return (
      <div className={cx(styles.alert, styles.alertWarn)}>
        <AlertTriangle size={15} />
        <span>{t("advancedSettings.evolution.code.disabledHint")}</span>
      </div>
    );
  }

  return (
    <div className={styles.grid}>
      <section className={styles.panel}>
        <h3 className={styles.panelTitle}>{t("advancedSettings.evolution.code.newTitle")}</h3>
        <p className={styles.panelDesc}>{t("advancedSettings.evolution.code.newDesc")}</p>
        <label className={styles.field}>
          <span className={styles.fieldLabel}>{t("advancedSettings.evolution.code.goalLabel")}</span>
          <Input.TextArea
            value={goal}
            onChange={(event) => setGoal(event.target.value)}
            autoSize={{ minRows: 2, maxRows: 4 }}
            placeholder={t("advancedSettings.evolution.code.goalPlaceholder")}
          />
        </label>
        <div className={styles.actions}>
          <Button type="primary" size="small" loading={busy} onClick={create}>
            {t("advancedSettings.evolution.code.create")}
          </Button>
        </div>

        {jobs.length === 0 ? (
          <Empty description={t("advancedSettings.evolution.code.empty")} />
        ) : (
          <ul className={styles.list}>
            {jobs.map((job) => (
              <li key={job.id} className={styles.listItem}>
                <button
                  type="button"
                  className={cx(styles.jobRow, job.id === selected && styles.jobRowActive)}
                  onClick={() => setSelected(job.id)}
                >
                  <span className={styles.listTitle}>{job.goal || job.id}</span>
                  <Tag color={statusColor(job.status)}>
                    {t(`advancedSettings.evolution.code.status.${job.status}`)}
                  </Tag>
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className={styles.panel}>
        <h3 className={styles.panelTitle}>{t("advancedSettings.evolution.code.detailTitle")}</h3>
        {!current ? (
          <Empty description={t("advancedSettings.evolution.code.selectHint")} />
        ) : (
          <>
            <p className={styles.listMeta}>{current.work_dir}</p>
            <div className={styles.actions}>
              <Select
                mode="multiple"
                size="small"
                value={checks}
                onChange={setChecks}
                options={CHECK_OPTIONS.map((name) => ({ value: name, label: name }))}
                className={styles.checkSelect}
              />
              <Button size="small" loading={busy} onClick={runChecks}>
                {t("advancedSettings.evolution.code.runChecks")}
              </Button>
              <Button size="small" onClick={showDiff}>
                {t("advancedSettings.evolution.code.diff")}
              </Button>
              <Button size="small" type="primary" onClick={approve}>
                {t("advancedSettings.evolution.code.approve")}
              </Button>
              {current.status === "approved" ? (
                <Button size="small" onClick={merge}>
                  {t("advancedSettings.evolution.code.merge")}
                </Button>
              ) : null}
              <Button size="small" danger onClick={discard}>
                {t("advancedSettings.evolution.code.discard")}
              </Button>
            </div>
            {current.checks.length > 0 ? (
              <ul className={styles.issueList}>
                {current.checks.map((check) => (
                  <li key={check.name} className={styles.issueItem}>
                    {check.ok ? <CheckCircle size={13} /> : <XCircle size={13} />}
                    <span>
                      {check.name} · exit {check.exit_code ?? "—"} · {check.duration_ms}ms
                    </span>
                  </li>
                ))}
              </ul>
            ) : null}

            <div className={styles.browserBox}>
              <div className={styles.actions}>
                <Button size="small" onClick={() => browse(dir)}>
                  {t("advancedSettings.evolution.code.browse")}
                </Button>
                {dir ? (
                  <Button
                    size="small"
                    onClick={() =>
                      browse(dir.includes("/") ? dir.slice(0, dir.lastIndexOf("/")) : "")
                    }
                  >
                    {t("advancedSettings.evolution.code.up")}
                  </Button>
                ) : null}
                <span className={styles.listMeta}>{dir || "/"}</span>
              </div>
              {entries.length > 0 ? (
                <ul className={styles.fileList}>
                  {entries.map((entry) => (
                    <li key={entry.path}>
                      <button
                        type="button"
                        className={styles.fileRow}
                        onClick={() => openEntry(entry)}
                      >
                        <span className={styles.listTitle}>
                          {entry.name}
                          {entry.is_dir ? "/" : ""}
                        </span>
                        <span className={styles.listMeta}>
                          {entry.is_dir ? "" : `${entry.size} B`}
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className={styles.signalHint}>{t("advancedSettings.evolution.code.filesHint")}</p>
              )}
              {openFile ? (
                <>
                  <p className={styles.listMeta}>{openFile.path}</p>
                  <Input.TextArea
                    value={openFile.content}
                    onChange={(event) =>
                      setOpenFile({ path: openFile.path, content: event.target.value })
                    }
                    autoSize={{ minRows: 6, maxRows: 16 }}
                    className={styles.mono}
                  />
                  <div className={styles.actions}>
                    <Button size="small" type="primary" loading={busy} onClick={saveFile}>
                      {t("advancedSettings.evolution.code.saveFile")}
                    </Button>
                    <Button size="small" onClick={() => setOpenFile(null)}>
                      {t("advancedSettings.evolution.cancel")}
                    </Button>
                  </div>
                </>
              ) : null}
            </div>

            <pre className={styles.diff}>{diff || t("advancedSettings.evolution.noDiff")}</pre>
          </>
        )}
      </section>
    </div>
  );
}

function PolicySection() {
  const { t } = useTranslation();
  const { message } = App.useApp();
  const [policy, setPolicy] = useState<EvolutionPolicy | null>(null);
  const [issues, setIssues] = useState<EvolutionIssue[]>([]);
  const [versions, setVersions] = useState<EvolutionVersion[]>([]);
  const [busy, setBusy] = useState(false);

  const load = useCallback(() => {
    evolutionApi
      .getPolicy()
      .then(setPolicy)
      .catch(() => setPolicy(null));
    evolutionApi
      .listIssues({ limit: 20 })
      .then((result) => setIssues(result.issues))
      .catch(() => setIssues([]));
    evolutionApi
      .listVersions()
      .then((result) => setVersions(result.versions))
      .catch(() => setVersions([]));
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const save = useCallback(
    async (patch: Partial<EvolutionPolicy>) => {
      setBusy(true);
      try {
        setPolicy(await evolutionApi.patchPolicy(patch));
        message.success(t("advancedSettings.evolution.policy.saved"));
      } catch (error) {
        message.error(error instanceof ApiHttpError ? error.message : String(error));
      } finally {
        setBusy(false);
      }
    },
    [message, t],
  );

  const act = useCallback(
    async (run: () => Promise<unknown>) => {
      setBusy(true);
      try {
        await run();
        load();
      } catch (error) {
        message.error(error instanceof ApiHttpError ? error.message : String(error));
      } finally {
        setBusy(false);
      }
    },
    [load, message],
  );

  const levels = ["L0", "L1", "L2", "L3", "L4"] as const;

  return (
    <div className={styles.grid}>
      <section className={styles.panel}>
        <h3 className={styles.panelTitle}>{t("advancedSettings.evolution.policy.title")}</h3>
        <p className={styles.panelDesc}>{t("advancedSettings.evolution.policy.desc")}</p>
        {policy ? (
          <>
            <label className={styles.field}>
              <span className={styles.fieldLabel}>
                {t("advancedSettings.evolution.policy.trustLevel")}
              </span>
              <Select
                value={policy.trust_level}
                disabled={busy}
                onChange={(value) => save({ trust_level: value })}
                options={levels.map((level) => ({
                  value: level,
                  label: t(`advancedSettings.evolution.policy.levels.${level}`),
                }))}
              />
            </label>
            <p className={styles.listMeta}>
              {t("advancedSettings.evolution.policy.effective", {
                level: policy.effective_level,
              })}
              {policy.downgrade_reason
                ? ` · ${t(
                    `advancedSettings.evolution.policy.reasons.${policy.downgrade_reason}`,
                  )}`
                : ""}
            </p>
            {!policy.trust_root_ok ? (
              <div className={cx(styles.alert, styles.alertWarn)}>
                <AlertTriangle size={15} />
                <span>{t("advancedSettings.evolution.policy.trustRootMismatch")}</span>
              </div>
            ) : null}
            <div className={styles.switchRow}>
              <Switch
                checked={policy.paused}
                disabled={busy}
                onChange={(checked) => save({ paused: checked })}
              />
              <div>
                <p className={styles.switchLabel}>
                  {t("advancedSettings.evolution.policy.paused")}
                </p>
                <p className={styles.switchHint}>
                  {t("advancedSettings.evolution.policy.pausedHint")}
                </p>
              </div>
            </div>
            <div className={styles.switchRow}>
              <Switch
                checked={policy.eval_on_apply}
                disabled={busy}
                onChange={(checked) => save({ eval_on_apply: checked })}
              />
              <div>
                <p className={styles.switchLabel}>
                  {t("advancedSettings.evolution.policy.evalOnApply")}
                </p>
                <p className={styles.switchHint}>
                  {t("advancedSettings.evolution.policy.evalHint")}
                </p>
              </div>
            </div>
            <div className={styles.actions}>
              <Button
                size="small"
                icon={<RefreshCw size={14} />}
                loading={busy}
                onClick={() => act(() => evolutionApi.runOnce())}
              >
                {t("advancedSettings.evolution.policy.runOnce")}
              </Button>
            </div>
          </>
        ) : (
          <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} />
        )}
      </section>

      <section className={styles.panel}>
        <h3 className={styles.panelTitle}>{t("advancedSettings.evolution.policy.issues")}</h3>
        {issues.length === 0 ? (
          <p className={styles.panelDesc}>
            {t("advancedSettings.evolution.policy.issuesEmpty")}
          </p>
        ) : (
          <ul className={styles.list}>
            {issues.map((issue) => (
              <li key={issue.id} className={styles.listItem}>
                <div className={styles.listHead}>
                  <span className={styles.listTitle}>{issue.title}</span>
                  <Tag>{issue.status}</Tag>
                  <Tag color="blue">{issue.score.toFixed(1)}</Tag>
                </div>
                <p className={styles.listMeta}>
                  {issue.target_path} · {String(issue.evidence.source ?? "")}
                </p>
                <div className={styles.actions}>
                  <Button
                    size="small"
                    disabled={busy || issue.status !== "open"}
                    onClick={() => act(() => evolutionApi.claimIssue(issue.id))}
                  >
                    {t("advancedSettings.evolution.policy.claim")}
                  </Button>
                  <Button
                    size="small"
                    disabled={busy || issue.status === "dismissed"}
                    onClick={() => act(() => evolutionApi.dismissIssue(issue.id))}
                  >
                    {t("advancedSettings.evolution.policy.dismiss")}
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        )}

        <h3 className={styles.panelTitle} style={{ marginTop: 18 }}>
          {t("advancedSettings.evolution.policy.versions")}
        </h3>
        {versions.length === 0 ? (
          <p className={styles.panelDesc}>
            {t("advancedSettings.evolution.policy.versionsEmpty")}
          </p>
        ) : (
          <ul className={styles.list}>
            {versions.map((item) => (
              <li key={item.version} className={styles.listItem}>
                <div className={styles.listHead}>
                  <span className={styles.listTitle}>{item.version}</span>
                  {item.current ? (
                    <Tag color="green">
                      {t("advancedSettings.evolution.policy.current")}
                    </Tag>
                  ) : null}
                </div>
                <p className={styles.listMeta}>
                  {item.name} · {item.size} B
                </p>
                <div className={styles.actions}>
                  <Button
                    size="small"
                    disabled={busy || item.current}
                    onClick={() => act(() => evolutionApi.rollbackVersion(item.version))}
                  >
                    {t("advancedSettings.evolution.policy.rollback")}
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}