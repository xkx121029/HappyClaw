import { useState } from "react";
import { useTranslation } from "react-i18next";
import { cx } from "@/lib/cx";
import type { AskQuestion } from "@/api/types";

/** Sentinel choice that reveals the free-text input for a question. */
const OTHER = "__other__";

const OPTION_KEYS = ["A", "B", "C", "D", "E", "F"] as const;

export interface AskQuestionCardProps {
  questions: AskQuestion[];
  status: "pending" | "approved" | "rejected";
  onSubmit?: (message: string) => void;
}

/** What the user picked for one question. */
type Answer = { picked: string[]; other: string };

/** Resolve one question's answer to display text, or `null` when unanswered. */
function answerText(question: AskQuestion, answer: Answer): string | null {
  const labels = answer.picked.filter((v) => v !== OTHER);
  const wantsOther = answer.picked.includes(OTHER) || !question.options?.length;
  const other = answer.other.trim();
  if (wantsOther && other) labels.push(other);
  if (!labels.length) return null;
  return labels.join("; ");
}

function QuestionBlock({
  question,
  index,
  state,
  answer,
  onAnswer,
}: {
  question: AskQuestion;
  index: number;
  state: "done" | "current";
  answer: Answer;
  onAnswer: (answer: Answer, changed: string) => void;
}) {
  const { t } = useTranslation();
  const options = question.options ?? [];
  const done = state === "done";
  const interactive = state === "current";
  const openEnded = options.length === 0;
  const hasOther = openEnded || answer.picked.includes(OTHER);

  const toggle = (label: string) => {
    if (!interactive) return;
    if (question.multi_select) {
      const picked = answer.picked.includes(label)
        ? answer.picked.filter((v) => v !== label)
        : [...answer.picked, label];
      onAnswer({ ...answer, picked }, label);
    } else {
      onAnswer({ ...answer, picked: [label] }, label);
    }
  };

  const confirmed = answerText(question, answer);

  return (
    <div className="hc-ask__block">
      <div className="hc-ask__question-row">
        <span className="hc-ask__index">{index + 1}.</span>
        <span className="hc-ask__qtext">
          {question.header ? (
            <span className="hc-ask__header">{question.header} · </span>
          ) : null}
          {question.question}
        </span>
      </div>

      {done && confirmed !== null ? (
        <div className="hc-ask__done">{confirmed}</div>
      ) : (
        <div className={cx("hc-ask__options", !interactive && "is-locked")}>
          {options.map((option, optionIndex) => {
            const key = OPTION_KEYS[optionIndex] ?? String(optionIndex + 1);
            const selected = answer.picked.includes(option.label);
            return (
              <button
                key={option.label}
                type="button"
                className={cx("hc-ask__option", selected && "is-selected")}
                disabled={!interactive}
                onClick={() => toggle(option.label)}
              >
                <span className="hc-ask__key">{key}</span>
                <span className="hc-ask__option-body">
                  <span className="hc-ask__option-label">{option.label}</span>
                  {option.description ? (
                    <span className="hc-ask__option-desc">
                      {option.description}
                    </span>
                  ) : null}
                </span>
              </button>
            );
          })}
          {!openEnded ? (
            <button
              type="button"
              className={cx("hc-ask__option", hasOther && "is-selected")}
              disabled={!interactive}
              onClick={() => toggle(OTHER)}
            >
              <span className="hc-ask__key">
                {options.length < OPTION_KEYS.length
                  ? OPTION_KEYS[options.length]
                  : ""}
              </span>
              <span className="hc-ask__option-body">
                <span className="hc-ask__option-label">
                  {t("chat.ask.other")}
                </span>
              </span>
            </button>
          ) : null}
          {interactive && hasOther ? (
            <textarea
              className="hc-ask__free"
              rows={2}
              value={answer.other}
              placeholder={t("chat.ask.freeTextPlaceholder")}
              onChange={(e) =>
                onAnswer({ ...answer, other: e.target.value }, OTHER)
              }
            />
          ) : null}
        </div>
      )}
    </div>
  );
}

export function AskQuestionCard({
  questions,
  status,
  onSubmit,
}: AskQuestionCardProps) {
  const { t } = useTranslation();
  const interactive = status === "pending" && Boolean(onSubmit);
  const [answers, setAnswers] = useState<Answer[]>(() =>
    questions.map(() => ({ picked: [], other: "" })),
  );
  const [current, setCurrent] = useState(0);
  const [reviewing, setReviewing] = useState(false);

  const total = questions.length;
  const resolved = questions.map((q, i) => answerText(q, answers[i]));
  const currentAnswer = resolved[current];
  const isLast = current === total - 1;

  if (total === 0) return null;

  if (!interactive) {
    return (
      <details className="hc-ask hc-ask--completed">
        <summary className="hc-ask__summary">
          <span className="hc-ask__status">
            {status === "approved"
              ? t("chat.ask.answeredSummary", { count: questions.length })
              : t("chat.ask.dismissedSummary", { count: questions.length })}
          </span>
          <span className="hc-ask__expand">{t("chat.ask.expand")}</span>
        </summary>
        <div className="hc-ask__completed">
          {questions.map((question, index) => (
            <div key={index} className="hc-ask__block">
              <div className="hc-ask__question-row">
                <span className="hc-ask__index">{index + 1}.</span>
                <span className="hc-ask__qtext">{question.question}</span>
              </div>
            </div>
          ))}
        </div>
      </details>
    );
  }

  const advance = () => {
    if (isLast) setReviewing(true);
    else setCurrent((c) => c + 1);
  };

  const submit = () => {
    if (!onSubmit || resolved.some((text) => text === null)) return;
    const body = questions
      .map((q, i) => {
        const head = q.header?.trim() || q.question;
        return `${head}: ${resolved[i]}`;
      })
      .join("\n");
    onSubmit(body);
  };

  const setAnswerAt = (index: number, answer: Answer, changed: string) => {
    setAnswers((prev) => prev.map((a, i) => (i === index ? answer : a)));
    // Single-select: picking a preset option is a commitment, so advance
    // straight to the next question. Multi-select needs explicit confirmation.
    const question = questions[index];
    if (!question.multi_select && changed !== OTHER) {
      if (index === total - 1) setReviewing(true);
      else setCurrent((c) => c + 1);
    }
  };

  return (
    <div className="hc-ask">
      <div className="hc-ask__title-row">
        <span className="hc-ask__title">{t("chat.ask.title")}</span>
        <span className="hc-ask__progress">
          {reviewing ? t("chat.ask.reviewTag") : `${current + 1} / ${total}`}
        </span>
      </div>

      <div className="hc-ask__steps">
        {reviewing ? (
          questions.map((question, index) => (
            <QuestionBlock
              key={index}
              question={question}
              index={index}
              state="done"
              answer={answers[index]}
              onAnswer={(answer, changed) => setAnswerAt(index, answer, changed)}
            />
          ))
        ) : (
          <QuestionBlock
            key={current}
            question={questions[current]}
            index={current}
            state="current"
            answer={answers[current]}
            onAnswer={(answer, changed) => setAnswerAt(current, answer, changed)}
          />
        )}
      </div>

      <div className="hc-ask__actions">
        {reviewing ? (
          <>
            <button
              type="button"
              className="hc-home-menu__button hc-home-menu__button--primary"
              onClick={submit}
            >
              {t("chat.ask.submit")}
            </button>
            <button
              type="button"
              className="hc-home-menu__button"
              onClick={() => setReviewing(false)}
            >
              {t("chat.ask.back")}
            </button>
          </>
        ) : (
          <>
            <button
              type="button"
              className="hc-home-menu__button hc-home-menu__button--primary"
              disabled={currentAnswer === null}
              onClick={advance}
            >
              {isLast ? t("chat.ask.review") : t("chat.ask.next")}
            </button>
            {current > 0 ? (
              <button
                type="button"
                className="hc-home-menu__button"
                onClick={() => setCurrent((value) => value - 1)}
              >
                {t("chat.ask.back")}
              </button>
            ) : null}
            <button
              type="button"
              className="hc-home-menu__button"
              onClick={() => onSubmit?.(t("chat.ask.skipMessage"))}
            >
              {t("chat.ask.skip")}
            </button>
          </>
        )}
      </div>
    </div>
  );
}
