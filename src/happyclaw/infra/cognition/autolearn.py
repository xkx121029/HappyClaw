"""Autonomous learning from finished turns.

The rest of the cognitive layer is deterministic but *tool-driven*: an agent
only remembers or learns when it decides to call ``cognition_remember`` /
``cognition_learn``. This module closes that loop without the model's
cooperation — every finished turn is digested into an episode, and its text is
buffered until enough documents accumulate to run one knowledge-induction pass.

Two properties matter:

* **Cheap per turn.** One small JSON write for the episode plus one for the
  buffer. Induction (which reads the whole ledger) only runs once the buffer
  holds ``batch_size`` documents, so a chatty session cannot thrash the ledger.
* **Never breaks a turn.** Every failure is swallowed by the caller; this is
  best-effort bookkeeping, not part of the reply path.

Set ``HAPPYCLAW_COGNITION_AUTOLEARN=0`` to disable the hook entirely.
"""

from __future__ import annotations

import json
import os
import time
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass
from typing import Any

from happyclaw.infra.cognition.calibration import CalibrationJournal
from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation
from happyclaw.infra.cognition.feedback import LessonFeedback
from happyclaw.infra.cognition.knowledge import KnowledgeLedger
from happyclaw.infra.cognition.memory import CognitiveMemory, Episode
from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.promotion import promote_lessons
from happyclaw.infra.cognition.rules import RuleBook
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.gateway.process.message_keys import STREAM_ERROR_FLAG
from happyclaw.infra.utils.paths import PathLayout

_USER_ROLES = frozenset({"human", "user"})
_ASSISTANT_ROLES = frozenset({"ai", "assistant"})
_SWITCH = "HAPPYCLAW_COGNITION_AUTOLEARN"
_FALSY = frozenset({"0", "false", "off", "no"})


def autolearn_enabled() -> bool:
    """Whether finished turns feed the cognitive layer automatically."""
    return os.environ.get(_SWITCH, "").strip().lower() not in _FALSY


def _content_text(content: Any) -> str:
    if isinstance(content, str):
        return content
    if not isinstance(content, list):
        return ""
    parts: list[str] = []
    for block in content:
        if isinstance(block, str):
            parts.append(block)
        elif isinstance(block, dict) and block.get("type") in (None, "text"):
            parts.append(str(block.get("text") or ""))
    return "".join(parts)


def _wire(message_json: str) -> tuple[str, dict[str, Any], list[str]]:
    """Return ``(text, additional_kwargs, tool_names)`` for one stored message."""
    try:
        payload = json.loads(message_json)
    except (TypeError, ValueError):
        return "", {}, []
    if not isinstance(payload, dict):
        return "", {}, []
    data = payload.get("data")
    if not isinstance(data, dict):
        data = payload
    text = _content_text(data.get("content"))
    kwargs = data.get("additional_kwargs")
    kwargs = kwargs if isinstance(kwargs, dict) else {}
    names: list[str] = []
    calls = data.get("tool_calls")
    if isinstance(calls, list):
        for call in calls:
            if not isinstance(call, dict):
                continue
            name = call.get("name")
            if isinstance(name, str) and name.strip():
                names.append(name.strip())
    return text, kwargs, names


@dataclass(frozen=True)
class TurnDigest:
    """What one finished turn contributes to memory and knowledge."""

    task: str
    outcome: str
    success: bool
    error: str
    tools: tuple[str, ...]
    documents: tuple[str, ...]
    started_at: int = 0
    ended_at: int = 0

    def lessons(self) -> tuple[str, ...]:
        """Concrete, transferable takeaways — never generic filler."""
        out: list[str] = []
        if self.error:
            out.append(f"同类任务先排查：{self.error[:80]}")
        if self.tools:
            out.append("该任务需要工具：" + "、".join(self.tools[:5]))
        if not self.success and not self.error:
            out.append(f"任务「{self.task[:40]}」未成功，换一种做法")
        return tuple(dict.fromkeys(item for item in out if item.strip()))

    def tags(self) -> tuple[str, ...]:
        tags = ["auto"]
        if not self.success:
            tags.append("failed")
        if self.tools:
            tags.append("tool-use")
        return tuple(tags)

    def causal_observations(self) -> tuple[CausalObservation, ...]:
        """Associations this turn actually exhibited, ordered in time."""
        effect = "任务成功" if self.success else "任务失败"
        cause_ts = float(self.started_at)
        effect_ts = float(self.ended_at)
        out = [
            CausalObservation(
                cause=f"工具 {name}",
                effect=effect,
                cause_ts=cause_ts,
                effect_ts=effect_ts,
            )
            for name in self.tools
        ]
        if self.error:
            out.append(
                CausalObservation(
                    cause=self.error[:80],
                    effect="任务失败",
                    cause_ts=cause_ts,
                    effect_ts=effect_ts,
                )
            )
        return tuple(out)


def digest_turn(items: Iterable[Any], *, failed: bool = False) -> TurnDigest | None:
    """Reduce a turn's stored messages to a task/outcome pair.

    Returns ``None`` when the turn has no user text — nothing worth remembering.
    """
    task = ""
    outcome = ""
    error = ""
    tools: list[str] = []
    started_at = 0
    ended_at = 0
    for item in items:
        role = str(getattr(item, "role", "") or "")
        text, kwargs, names = _wire(str(getattr(item, "message_json", "") or ""))
        stamp = int(getattr(item, "created_at", 0) or 0)
        if stamp:
            started_at = stamp if not started_at else min(started_at, stamp)
            ended_at = max(ended_at, stamp)
        if role in _USER_ROLES:
            # The *last* user message is this turn's request. Resumed turns can
            # carry earlier history, so the first one would be a stale task.
            if text.strip():
                task = text.strip()
                outcome = ""
                error = ""
            continue
        if role not in _ASSISTANT_ROLES:
            continue
        if kwargs.get(STREAM_ERROR_FLAG):
            if text.strip():
                error = text.strip()
            continue
        if text.strip():
            outcome = text.strip()
        for name in names:
            if name not in tools:
                tools.append(name)
    if not task:
        return None
    documents = tuple(part for part in (task, outcome) if part)
    return TurnDigest(
        task=task,
        outcome=outcome,
        success=not (failed or error),
        error=error,
        tools=tuple(tools),
        documents=documents,
        started_at=started_at,
        ended_at=ended_at,
    )


@dataclass(frozen=True)
class AutoLearnResult:
    """Outcome of one :meth:`AutoLearner.observe` call."""

    episode_id: str
    task: str
    success: bool
    buffered: int
    delta: dict[str, Any] | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "episode_id": self.episode_id,
            "task": self.task,
            "success": self.success,
            "buffered": self.buffered,
            "delta": self.delta,
        }


class AutoLearner:
    """Turn → episode, plus batched knowledge consolidation."""

    def __init__(
        self,
        paths: PathLayout,
        *,
        memory: CognitiveMemory | None = None,
        ledger: KnowledgeLedger | None = None,
        feedback: LessonFeedback | None = None,
        causal: CausalJournal | None = None,
        calibration: CalibrationJournal | None = None,
        rule_book: RuleBook | None = None,
        batch_size: int = 5,
        min_chars: int = 40,
        max_documents: int = 50,
        feedback_k: int = 3,
        consolidate_every: int = 20,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._memory = memory or CognitiveMemory(paths, clock=clock)
        self._ledger = ledger or KnowledgeLedger(paths, clock=clock)
        self._feedback = feedback or LessonFeedback(paths, clock=clock)
        self._causal = causal or CausalJournal(paths, clock=clock)
        self._calibration = calibration or CalibrationJournal(paths, clock=clock)
        self._rule_book = rule_book
        self._store = JsonStore(cognition_root(paths) / "autolearn")
        self._batch_size = max(int(batch_size), 1)
        self._min_chars = max(int(min_chars), 0)
        self._max_documents = max(int(max_documents), 1)
        self._feedback_k = max(int(feedback_k), 0)
        #: Every N finished turns, fold near-duplicate episodes into schemas.
        self._consolidate_every = max(int(consolidate_every), 0)
        self._clock = clock

    # -- buffer -----------------------------------------------------------

    def _documents(self) -> list[str]:
        payload = self._store.read("pending.json", {})
        raw = payload.get("documents") if isinstance(payload, dict) else None
        if not isinstance(raw, list):
            return []
        return [str(item) for item in raw if str(item).strip()]

    def _write_documents(self, documents: Sequence[str], *, turns: int | None = None) -> int:
        kept = list(documents)[-self._max_documents :]
        self._store.write(
            "pending.json",
            {
                "documents": kept,
                "turns": self._turns() if turns is None else int(turns),
                "updated_at": int(self._clock()),
            },
        )
        return len(kept)

    def _turns(self) -> int:
        """How many finished turns this store has digested."""
        payload = self._store.read("pending.json", {})
        return int(payload.get("turns") or 0) if isinstance(payload, dict) else 0

    def pending(self) -> int:
        """How many documents are waiting for the next induction pass."""
        return len(self._documents())

    # -- learning ---------------------------------------------------------

    def observe(
        self,
        items: Iterable[Any],
        *,
        agent_id: str = "",
        failed: bool = False,
    ) -> AutoLearnResult | None:
        """Record one finished turn; consolidate when the buffer is full."""
        digest = digest_turn(items, failed=failed)
        if digest is None:
            return None
        if len(digest.task) + len(digest.outcome) < self._min_chars:
            return None
        # Read the prior lessons *before* writing this episode: the turn's own
        # lesson must not be credited with the outcome that produced it.
        prior = self._memory.transfer(digest.task, k=self._feedback_k)
        episode: Episode = self._memory.remember(
            task=digest.task,
            outcome=digest.outcome,
            lessons=digest.lessons(),
            tags=digest.tags(),
            success=digest.success,
            agent_id=agent_id,
        )
        # A lesson that keeps working becomes knowledge, not just advice.
        promote_lessons(self._memory, self._ledger, episode)
        if prior.lessons:
            self._feedback.record(prior.lessons, success=digest.success)
        if digest.success and prior.sources:
            # The recalled episodes' lessons were followed by success: credit
            # the evidence, so it wins ties against equally similar episodes.
            for source in prior.sources:
                self._memory.reinforce(source)
        # The turn's outcome also judges the confidence stated for its task, so
        # calibration closes without the model having to report anything.
        self._calibration.resolve(digest.task, success=digest.success)
        observations = digest.causal_observations()
        if observations:
            self._causal.record(observations)
        buffered = self._write_documents(
            [*self._documents(), *digest.documents], turns=self._turns() + 1
        )
        if self._consolidate_every and self._turns() % self._consolidate_every == 0:
            # Periodic "sleep": episodes that keep repeating become one schema.
            self._memory.consolidate()
        delta = self.flush() if buffered >= self._batch_size else None
        return AutoLearnResult(
            episode_id=episode.id,
            task=digest.task,
            success=digest.success,
            buffered=buffered,
            delta=delta,
        )

    def flush(self) -> dict[str, Any] | None:
        """Run one induction pass over the buffered documents, then clear it."""
        documents = self._documents()
        if not documents:
            return None
        delta = self._ledger.iterate(documents)
        # Buffered turns state rules too; extraction happens here so the
        # autonomous path learns rules without an explicit ``learn()`` call.
        if self._rule_book is not None:
            self._rule_book.ingest(documents)
        self._write_documents([])
        return delta.to_dict()


__all__ = [
    "AutoLearnResult",
    "AutoLearner",
    "TurnDigest",
    "autolearn_enabled",
    "digest_turn",
]
