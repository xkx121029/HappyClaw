import { useMemo, useRef, useState, type ReactNode } from "react";
import {
  AlertTriangle,
  ArrowUpRight,
  CheckCircle2,
  ChevronDown,
  CircleHelp,
  Inbox,
  RefreshCw,
  Send,
  ShieldQuestion,
  Smartphone,
  X,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button, Input, Tag } from "@/ui";
import { AskQuestionCard } from "./AskQuestionCard";
import { isOpen, type InboxCounts, type InboxItem } from "./homeInboxModel";

type FilterKey = "all" | "pairing" | "question" | "task";

interface InboxPanelProps {
  items: InboxItem[];
  counts: InboxCounts;
  loading: boolean;
  error: string | null;
  now: number;
  relativeTime: (at: number, now: number) => string;
  onRefresh: () => void;
  onApprove: (item: InboxItem) => Promise<void>;
  onReject: (item: InboxItem) => Promise<void>;
  onAnswer: (item: InboxItem, message: string) => Promise<void>;
  onAck: (item: InboxItem) => Promise<void>;
  onFollowUp: (item: InboxItem, text: string) => Promise<void>;
  onOpenThread: (item: InboxItem) => void;
}

/** Ids that appeared after the first render (new arrivals animate in). */
function useNewKeys(keys: readonly string[]): ReadonlySet<string> {
  const stateRef = useRef<{ initialized: boolean; known: Set<string> }>({
    initialized: false,
    known: new Set(),
  });
  const state = stateRef.current;
  const fresh = new Set<string>();
  if (state.initialized) {
    for (const key of keys) {
      if (!state.known.has(key)) fresh.add(key);
    }
  }
  for (const key of keys) state.known.add(key);
  state.initialized = true;
  return fresh.size > 1 ? new Set<string>() : fresh;
}

function stateLabelKey(item: InboxItem): string {
  if (item.state === "expired" && item.source === "task") {
    return "home.inbox.state.acknowledged";
  }
  return `home.inbox.state.${item.state}`;
}

function StateTag({ item }: { item: InboxItem }) {
  const { t } = useTranslation();
  return (
    <Tag tone={isOpen(item) ? "brand" : "neutral"} className="hc-home-inbox__state-tag">
      {t(stateLabelKey(item))}
    </Tag>
  );
}

export function InboxPanel({
  items,
  counts,
  loading,
  error,
  now,
  relativeTime,
  onRefresh,
  onApprove,
  onReject,
  onAnswer,
  onAck,
  onFollowUp,
  onOpenThread,
}: InboxPanelProps) {
  const { t } = useTranslation();
  const [filter, setFilter] = useState<FilterKey>("all");
  // Handled rows stay visible by default: acting on a card must update it in
  // place, not make the context disappear from the inbox.
  const [showHandled, setShowHandled] = useState(true);
  const [busyKey, setBusyKey] = useState<string | null>(null);

  const run = async (key: string, action: () => Promise<void>) => {
    setBusyKey(key);
    try {
      await action();
    } finally {
      setBusyKey(null);
    }
  };

  const visible = useMemo(
    () =>
      items.filter((item) => {
        if (!showHandled && !isOpen(item)) return false;
        if (filter === "all") return true;
        if (filter === "question") {
          return item.source === "question" || item.source === "approval";
        }
        return item.source === filter;
      }),
    [filter, items, showHandled],
  );

  // Newly arrived question cards sweep in; the initial history does not.
  const questionKeys = useMemo(
    () =>
      items
        .filter((item) => item.source === "question")
        .map((item) => item.key),
    [items],
  );
  const freshQuestions = useNewKeys(questionKeys);

  const filters: Array<{ key: FilterKey; label: string; count: number }> = [
    { key: "all", label: t("home.inbox.filter.all"), count: counts.total },
    { key: "pairing", label: t("home.inbox.filter.pairing"), count: counts.pairing },
    {
      key: "question",
      label: t("home.inbox.filter.question"),
      count: counts.question + counts.approval,
    },
    { key: "task", label: t("home.inbox.filter.task"), count: counts.task },
  ];

  return (
    <section className="hc-home-inbox">
      <header className="hc-home-inbox__head">
        <div className="hc-home-inbox__title-row">
          <span className="hc-home-inbox__mark">
            <Inbox size={17} strokeWidth={1.9} />
          </span>
          <div>
            <h2 className="hc-home-inbox__title">{t("home.inbox.title")}</h2>
            <p className="hc-home-inbox__subtitle">
              {counts.total > 0
                ? t("home.inbox.subtitle", { count: counts.total })
                : t("home.inbox.subtitleClear")}
            </p>
          </div>
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={14} strokeWidth={1.8} />}
            loading={loading}
            onClick={onRefresh}
            aria-label={t("home.inbox.refresh")}
          />
        </div>
        <div className="hc-home-inbox__filters">
          <div className="hc-home-inbox__filter-group">
            {filters.map((entry) => (
              <button
                key={entry.key}
                type="button"
                className="hc-home-inbox__filter"
                data-active={filter === entry.key}
                onClick={() => setFilter(entry.key)}
              >
                {entry.label}
                <span className="hc-home-inbox__filter-count">{entry.count}</span>
              </button>
            ))}
          </div>
          <label className="hc-home-inbox__handled">
            <input
              type="checkbox"
              checked={showHandled}
              onChange={(event) => setShowHandled(event.target.checked)}
            />
            <span>{t("home.inbox.filter.showHandled")}</span>
          </label>
        </div>
      </header>

      {error && (
        <div className="hc-home-inbox__banner">
          <AlertTriangle size={14} strokeWidth={1.9} />
          <span>{error}</span>
        </div>
      )}

      <div className="hc-home-inbox__list">
        {visible.length === 0 && !loading && (
          <div className="hc-home-inbox__empty">
            <CheckCircle2 size={22} strokeWidth={1.6} />
            <p>{t("home.inbox.empty")}</p>
            <span>{t("home.inbox.emptyHint")}</span>
          </div>
        )}

        {visible.map((item) => {
          if (item.source === "pairing") {
            return (
              <PairingCard
                key={item.key}
                item={item}
                busy={busyKey === item.key}
                now={now}
                relativeTime={relativeTime}
                onApprove={() => run(item.key, () => onApprove(item))}
                onReject={() => run(item.key, () => onReject(item))}
              />
            );
          }
          if (item.source === "task") {
            return (
              <TaskCard
                key={item.key}
                item={item}
                busy={busyKey === item.key}
                relativeTime={relativeTime}
                onAck={() => run(item.key, () => onAck(item))}
                onFollowUp={(text) => run(item.key, () => onFollowUp(item, text))}
                onOpen={() => onOpenThread(item)}
              />
            );
          }
          if (item.source === "approval") {
            return (
              <ApprovalCard
                key={item.key}
                item={item}
                relativeTime={relativeTime}
                onOpen={() => onOpenThread(item)}
              />
            );
          }
          const questionCard = (
            <QuestionCard
              key={item.key}
              item={item}
              busy={busyKey === item.key}
              relativeTime={relativeTime}
              onAnswer={(message) => run(item.key, () => onAnswer(item, message))}
            />
          );
          // A freshly arrived question sweeps in from the core like a beam.
          return freshQuestions.has(item.key) ? (
            <div key={item.key} className="hc-home-card-beam">
              {questionCard}
            </div>
          ) : (
            questionCard
          );
        })}
      </div>
    </section>
  );
}

function CardHead({
  item,
  icon,
  label,
}: {
  item: InboxItem;
  icon: ReactNode;
  label: string;
}) {
  const { t } = useTranslation();
  return (
    <div className="hc-home-card__head">
      <span className="hc-home-card__icon" data-source={item.source}>
        {icon}
      </span>
      <div className="hc-home-card__head-text">
        <span className="hc-home-card__kind">{label}</span>
        <span className="hc-home-card__context">
          {item.agentName || item.agentId || t("home.inbox.system")}
          {item.sessionTitle ? ` · ${item.sessionTitle}` : ""}
        </span>
      </div>
      <StateTag item={item} />
    </div>
  );
}

function PairingCard({
  item,
  busy,
  now,
  relativeTime,
  onApprove,
  onReject,
}: {
  item: InboxItem;
  busy: boolean;
  now: number;
  relativeTime: (at: number, now: number) => string;
  onApprove: () => void;
  onReject: () => void;
}) {
  const { t } = useTranslation();
  const request = item.pairing;
  if (!request) return null;
  const remaining = request.expiresAtMs ? request.expiresAtMs - now : 0;
  const expired = remaining <= 0;
  const minutes = Math.max(0, Math.ceil(remaining / 60_000));

  return (
    <article
      className="hc-home-card"
      data-state={item.state}
      data-source="pairing"
    >
      <CardHead
        item={item}
        icon={<Smartphone size={16} strokeWidth={1.8} />}
        label={t("home.inbox.pairing.label")}
      />
      <div className="hc-home-card__body">
        <div className="hc-home-card__title-row">
          <h3 className="hc-home-card__title">
            {request.deviceName || t("home.inbox.pairing.unknownDevice")}
          </h3>
          <code className="hc-home-card__pair-code">{request.code}</code>
        </div>
        <p className="hc-home-card__meta">
          {request.platform || "—"}
          {request.appVersion ? ` · v${request.appVersion}` : ""}
          <span className="hc-home-meta-divider">·</span>
          {relativeTime(request.createdAtMs, now)}
          <span className="hc-home-meta-divider">·</span>
          <span data-danger={expired}>
            {expired
              ? t("home.inbox.pairing.expired")
              : t("home.inbox.pairing.expiresIn", { count: minutes })}
          </span>
        </p>
        {item.error && <p className="hc-home-card__error">{item.error}</p>}
        {isOpen(item) ? (
          <div className="hc-home-card__actions">
            <Button
              variant="primary"
              size="sm"
              loading={busy}
              disabled={expired}
              onClick={onApprove}
            >
              {t("home.inbox.pairing.approve")}
            </Button>
            <Button size="sm" disabled={busy} onClick={onReject}>
              {t("home.inbox.pairing.reject")}
            </Button>
          </div>
        ) : (
          <p className="hc-home-card__resolution">
            {t("home.inbox.pairing.resolvedHint")}
          </p>
        )}
      </div>
    </article>
  );
}

function QuestionCard({
  item,
  busy,
  relativeTime,
  onAnswer,
}: {
  item: InboxItem;
  busy: boolean;
  relativeTime: (at: number, now: number) => string;
  onAnswer: (message: string) => void;
}) {
  const { t } = useTranslation();
  const questions = item.questions ?? [];
  const pending = isOpen(item);

  return (
    <article
      className="hc-home-card"
      data-state={item.state}
      data-source="question"
    >
      <CardHead
        item={item}
        icon={<CircleHelp size={16} strokeWidth={1.8} />}
        label={t("home.inbox.question.label")}
      />
      <div className="hc-home-card__body">
        <div className="hc-home-card__title-row">
          <h3 className="hc-home-card__title">
            {questions[0]?.question || t("home.inbox.question.fallback")}
          </h3>
          <span className="hc-home-card__time">
            {relativeTime(item.createdAt, Date.now())}
          </span>
        </div>
        {pending ? (
          <div className="hc-home-card__ask" data-busy={busy}>
            <AskQuestionCard
              key={`${item.key}:${item.error ?? "ok"}`}
              questions={questions}
              status="pending"
              onSubmit={onAnswer}
            />
          </div>
        ) : (
          <div className="hc-home-card__answer-box">
            {questions.map((question, index) => (
              <p key={`${item.key}:q:${index}`} className="hc-home-card__answer-q">
                {question.question}
              </p>
            ))}
            <p className="hc-home-card__answer-text">
              <span>{t("home.inbox.question.answerLabel")}</span>
              {item.answer || t("home.inbox.question.answeredShort")}
            </p>
            {item.error && <p className="hc-home-card__error">{item.error}</p>}
          </div>
        )}
      </div>
    </article>
  );
}

function ApprovalCard({
  item,
  relativeTime,
  onOpen,
}: {
  item: InboxItem;
  relativeTime: (at: number, now: number) => string;
  onOpen: () => void;
}) {
  const { t } = useTranslation();
  return (
    <article
      className="hc-home-card"
      data-state={item.state}
      data-source="approval"
    >
      <CardHead
        item={item}
        icon={<ShieldQuestion size={16} strokeWidth={1.8} />}
        label={t("home.inbox.question.approvalTitle")}
      />
      <div className="hc-home-card__body">
        <p className="hc-home-card__meta">
          {relativeTime(item.createdAt, Date.now())}
          <span className="hc-home-meta-divider">·</span>
          {t("home.inbox.question.approvalHint")}
        </p>
        <div className="hc-home-card__tool-chips">
          {(item.actionNames ?? []).map((name) => (
            <code key={name} className="hc-home-card__tool-chip">
              {name}
            </code>
          ))}
        </div>
        <div className="hc-home-card__actions">
          <Button
            size="sm"
            icon={<ArrowUpRight size={14} strokeWidth={1.9} />}
            onClick={onOpen}
          >
            {t("home.inbox.question.open")}
          </Button>
        </div>
      </div>
    </article>
  );
}

function TaskCard({
  item,
  busy,
  relativeTime,
  onAck,
  onFollowUp,
  onOpen,
}: {
  item: InboxItem;
  busy: boolean;
  relativeTime: (at: number, now: number) => string;
  onAck: () => void;
  onFollowUp: (text: string) => void;
  onOpen: () => void;
}) {
  const { t } = useTranslation();
  const task = item.task;
  const [replyOpen, setReplyOpen] = useState(false);
  const [text, setText] = useState("");
  if (!task) return null;
  const failed = task.status === "failed";
  const statusKey =
    task.status === "failed"
      ? "failed"
      : task.status === "awaiting"
        ? "awaiting"
        : "done";
  const output = failed ? task.error_text : task.result_text;

  const submitReply = () => {
    if (!text.trim() || busy) return;
    onFollowUp(text);
    setText("");
    setReplyOpen(false);
  };

  return (
    <article className="hc-home-card" data-state={item.state} data-source="task">
      <CardHead
        item={item}
        icon={
          failed ? (
            <AlertTriangle size={16} strokeWidth={1.8} />
          ) : (
            <CheckCircle2 size={16} strokeWidth={1.8} />
          )
        }
        label={t(`home.inbox.task.${statusKey}`)}
      />
      <div className="hc-home-card__body">
        <div className="hc-home-card__title-row">
          <h3 className="hc-home-card__title">{task.task_text}</h3>
          <span className="hc-home-card__time">
            {relativeTime(item.createdAt, Date.now())}
          </span>
        </div>
        {output && (
          <details className="hc-home-card__output">
            <summary>
              <span>
                {t(failed ? "home.inbox.task.error" : "home.inbox.task.result")}
              </span>
              <ChevronDown size={13} strokeWidth={1.9} />
            </summary>
            <pre>{output}</pre>
          </details>
        )}
        {item.reply && (
          <p className="hc-home-card__reply">
            <span>{t("home.inbox.task.replyLabel")}</span>
            {item.reply}
          </p>
        )}
        {item.error && <p className="hc-home-card__error">{item.error}</p>}
        <div className="hc-home-card__actions">
          <Button
            size="sm"
            variant="ghost"
            icon={<ArrowUpRight size={14} strokeWidth={1.9} />}
            onClick={onOpen}
          >
            {t("home.inbox.task.open")}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => setReplyOpen((open) => !open)}
          >
            {t("home.inbox.task.followUp")}
          </Button>
          {isOpen(item) && (
            <Button
              size="sm"
              variant="ghost"
              loading={busy}
              icon={<CheckCircle2 size={14} strokeWidth={1.9} />}
              onClick={onAck}
            >
              {t("home.inbox.task.ack")}
            </Button>
          )}
          {item.state === "acknowledged" && (
            <span className="hc-home-card__resolution">
              {t("home.inbox.task.acknowledged")}
            </span>
          )}
        </div>
        {replyOpen && (
          <div className="hc-home-card__reply-row">
            <Input
              size="sm"
              value={text}
              placeholder={t("home.inbox.task.followUpPlaceholder")}
              onChange={(event) => setText(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  submitReply();
                }
              }}
              autoFocus
            />
            <Button
              size="sm"
              variant="primary"
              loading={busy}
              disabled={!text.trim()}
              icon={<Send size={13} strokeWidth={1.9} />}
              onClick={submitReply}
            >
              {t("home.inbox.task.send")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              icon={<X size={13} strokeWidth={1.9} />}
              aria-label={t("home.inbox.task.cancel")}
              onClick={() => setReplyOpen(false)}
            />
          </div>
        )}
      </div>
    </article>
  );
}
