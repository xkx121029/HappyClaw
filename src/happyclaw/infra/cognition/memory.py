"""Long-term episodic memory with cross-task transfer.

Each finished task is stored as an :class:`Episode` — task, outcome, the
lessons that were learned and an embedding. Recall is a hybrid of embedding
similarity and token overlap, so a new task can reuse lessons from earlier,
superficially different tasks. A small recency term breaks ties between equally
similar episodes, so a long-term memory prefers what worked recently instead of
treating a year-old episode like yesterday's. The store is global on purpose:
transfer across tasks is the point, and ``agent_id`` is kept as a filter rather
than a namespace.
"""

from __future__ import annotations

import contextlib
import json
import os
import threading
import time
from collections.abc import Callable, Sequence
from dataclasses import dataclass, field, replace
from typing import Any

from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.vectors import (
    DEFAULT_DIM,
    cosine,
    hash_embed,
    jaccard,
    tokenize,
)
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid

#: Recall weights: similarity dominates, recency only breaks ties, and
#: reinforcement (an episode that was recalled and led to success) breaks the
#: remaining ties without ever outranking freshness.
_SEMANTIC_WEIGHT = 0.65
_LEXICAL_WEIGHT = 0.2
_RECENCY_WEIGHT = 0.1
_SALIENCE_WEIGHT = 0.05
#: Recency halves every 30 days.
_RECENCY_HALF_LIFE = 30 * 24 * 3600.0
#: This many successful reuses saturate the salience term.
SALIENCE_SATURATION = 10
#: Two tasks this similar describe the same family, so their episodes merge.
DEFAULT_SCHEMA_THRESHOLD = 0.75
#: A probe this similar to a schema is answered from the schema. Looser than
#: the merge threshold: a probe is a paraphrase, not a duplicate.
DEFAULT_SCHEMA_MATCH = 0.45
#: One episode is an anecdote, not a pattern.
DEFAULT_SCHEMA_MIN_SAMPLES = 2

Embedder = Callable[[str], Sequence[float]]

# One append-only line per episode. Recall runs on every turn once the
# middleware injects context, so listing must not open one file per episode.
_INDEX_LOCK = threading.RLock()


@dataclass(frozen=True)
class Episode:
    id: str
    task: str
    outcome: str
    lessons: tuple[str, ...] = ()
    tags: tuple[str, ...] = ()
    success: bool = True
    agent_id: str = ""
    embedding: tuple[float, ...] = ()
    created_at: int = 0
    #: How many times this episode was recalled and its task then succeeded.
    uses: int = 0
    last_used_at: int = 0

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "task": self.task,
            "outcome": self.outcome,
            "lessons": list(self.lessons),
            "tags": list(self.tags),
            "success": self.success,
            "agent_id": self.agent_id,
            "embedding": list(self.embedding),
            "created_at": self.created_at,
            "uses": self.uses,
            "last_used_at": self.last_used_at,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> Episode | None:
        if not isinstance(payload, dict):
            return None
        task = str(payload.get("task") or "").strip()
        if not task:
            return None
        lessons = payload.get("lessons")
        tags = payload.get("tags")
        embedding = payload.get("embedding")
        return cls(
            id=str(payload.get("id") or ""),
            task=task,
            outcome=str(payload.get("outcome") or ""),
            lessons=tuple(str(item) for item in lessons) if isinstance(lessons, list) else (),
            tags=tuple(str(item) for item in tags) if isinstance(tags, list) else (),
            success=bool(payload.get("success", True)),
            agent_id=str(payload.get("agent_id") or ""),
            embedding=(
                tuple(float(value) for value in embedding)
                if isinstance(embedding, list)
                else ()
            ),
            created_at=int(payload.get("created_at") or 0),
            uses=max(int(payload.get("uses") or 0), 0),
            last_used_at=int(payload.get("last_used_at") or 0),
        )


@dataclass(frozen=True)
class RecallHit:
    episode: Episode
    score: float
    #: How fresh the episode is (1.0 = just now, 0.5 = one half-life old).
    recency: float = 0.0

    def to_dict(self) -> dict[str, Any]:
        return {
            "episode": self.episode.to_dict(),
            "score": round(self.score, 4),
            "recency": round(self.recency, 4),
        }


@dataclass(frozen=True)
class Schema:
    """A generalised episode: what a family of similar tasks taught.

    Episodes are evidence; a schema is the abstraction over them. It keeps the
    union of lessons ordered by how often they recurred, the aggregate success
    rate and the ids it was built from, so transfer can cite one stable pattern
    instead of re-deriving it from whichever top-k episodes recall happened to
    return.
    """

    id: str
    task: str
    outcome: str = ""
    lessons: tuple[str, ...] = ()
    tags: tuple[str, ...] = ()
    success_rate: float = 0.0
    samples: int = 0
    episode_ids: tuple[str, ...] = ()
    created_at: int = 0
    updated_at: int = 0

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "task": self.task,
            "outcome": self.outcome,
            "lessons": list(self.lessons),
            "tags": list(self.tags),
            "success_rate": round(self.success_rate, 4),
            "samples": self.samples,
            "episode_ids": list(self.episode_ids),
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> Schema | None:
        if not isinstance(payload, dict):
            return None
        task = str(payload.get("task") or "").strip()
        if not task:
            return None
        lessons = payload.get("lessons")
        tags = payload.get("tags")
        ids = payload.get("episode_ids")
        try:
            success_rate = float(payload.get("success_rate") or 0.0)
        except (TypeError, ValueError):
            success_rate = 0.0
        return cls(
            id=str(payload.get("id") or ""),
            task=task,
            outcome=str(payload.get("outcome") or ""),
            lessons=tuple(str(item) for item in lessons) if isinstance(lessons, list) else (),
            tags=tuple(str(item) for item in tags) if isinstance(tags, list) else (),
            success_rate=max(0.0, min(1.0, success_rate)),
            samples=int(payload.get("samples") or 0),
            episode_ids=tuple(str(item) for item in ids) if isinstance(ids, list) else (),
            created_at=int(payload.get("created_at") or 0),
            updated_at=int(payload.get("updated_at") or 0),
        )


@dataclass(frozen=True)
class ConsolidationResult:
    """What one consolidation pass produced."""

    schemas: tuple[Schema, ...] = ()
    #: Episodes folded into a schema (singletons are left as episodes).
    merged: int = 0

    def to_dict(self) -> dict[str, Any]:
        return {
            "schemas": [schema.to_dict() for schema in self.schemas],
            "count": len(self.schemas),
            "merged": self.merged,
        }


@dataclass(frozen=True)
class TransferPlan:
    """Lessons carried from similar past tasks into a new one."""

    task: str
    lessons: tuple[str, ...] = ()
    sources: tuple[str, ...] = ()
    confidence: float = 0.0
    #: Similarity-weighted share of the matched episodes that succeeded.
    success_rate: float = 0.0
    #: How many matched episodes the rate is based on.
    samples: int = 0
    details: tuple[RecallHit, ...] = field(default_factory=tuple)

    def to_dict(self) -> dict[str, Any]:
        return {
            "task": self.task,
            "lessons": list(self.lessons),
            "sources": list(self.sources),
            "confidence": round(self.confidence, 4),
            "success_rate": round(self.success_rate, 4),
            "samples": self.samples,
            "details": [hit.to_dict() for hit in self.details],
        }


class CognitiveMemory:
    """JSON-backed episode store with hybrid recall."""

    def __init__(
        self,
        paths: PathLayout,
        *,
        embedder: Embedder | None = None,
        dim: int = DEFAULT_DIM,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._store = JsonStore(cognition_root(paths) / "memory")
        self._index_path = cognition_root(paths) / "memory" / "index.jsonl"
        self._embedder = embedder
        self._dim = dim
        self._clock = clock

    def embed(self, text: str) -> tuple[float, ...]:
        if self._embedder is not None:
            vector = tuple(float(value) for value in self._embedder(text))
            if vector:
                return vector
        return hash_embed(text, self._dim)

    def remember(
        self,
        *,
        task: str,
        outcome: str,
        lessons: Sequence[str] = (),
        tags: Sequence[str] = (),
        success: bool = True,
        agent_id: str = "",
    ) -> Episode:
        cleaned_task = (task or "").strip()
        if not cleaned_task:
            raise ValueError("task must not be empty")
        episode = Episode(
            id=new_ulid(),
            task=cleaned_task,
            outcome=(outcome or "").strip(),
            lessons=tuple(dict.fromkeys(item.strip() for item in lessons if item.strip())),
            tags=tuple(dict.fromkeys(item.strip() for item in tags if item.strip())),
            success=bool(success),
            agent_id=agent_id,
            embedding=self.embed(cleaned_task),
            created_at=int(self._clock()),
        )
        self._store.write(f"{episode.id}.json", episode.to_dict())
        self._append_index(episode)
        return episode

    def reinforce(self, episode_id: str) -> Episode | None:
        """Credit an episode whose lessons were recalled and then worked.

        Reinforcement is evidence that this episode is worth surfacing again:
        it raises the episode's salience term in recall, so among equally
        similar episodes the one that has actually helped wins the tie. The
        index is append-only, so the updated record is appended as a new line
        and the last line per id wins on read.
        """
        cleaned = (episode_id or "").strip()
        if not cleaned:
            return None
        episode = Episode.from_dict(self._store.read(f"{cleaned}.json", None))
        if episode is None:
            return None
        updated = replace(
            episode,
            uses=episode.uses + 1,
            last_used_at=int(self._clock()),
        )
        self._store.write(f"{updated.id}.json", updated.to_dict())
        self._append_index(updated)
        return updated

    # -- index ------------------------------------------------------------

    def _scan_files(self) -> list[Episode]:
        return [
            episode
            for episode in (Episode.from_dict(item) for item in self._store.list_documents("."))
            if episode is not None
        ]

    def _read_index(self) -> list[Episode] | None:
        """Indexed episodes, or ``None`` when the index has not been built yet."""
        try:
            raw = self._index_path.read_text(encoding="utf-8")
        except (FileNotFoundError, OSError):
            return None
        episodes: dict[str, Episode] = {}
        for line in raw.splitlines():
            text = line.strip()
            if not text:
                continue
            try:
                payload = json.loads(text)
            except (TypeError, ValueError):
                continue
            episode = Episode.from_dict(payload)
            if episode is not None:
                episodes[episode.id] = episode
        return list(episodes.values())

    def _rebuild_index(self, episodes: Sequence[Episode]) -> None:
        try:
            self._index_path.parent.mkdir(parents=True, exist_ok=True)
            text = "".join(
                json.dumps(item.to_dict(), ensure_ascii=False) + "\n" for item in episodes
            )
            tmp = self._index_path.with_name(f".{self._index_path.name}.tmp")
            with _INDEX_LOCK:
                tmp.write_text(text, encoding="utf-8")
                os.replace(tmp, self._index_path)
        except OSError:
            # The per-episode files remain the source of truth; a failed index
            # write only costs one rebuild on the next read.
            pass

    def _append_index(self, episode: Episode) -> None:
        if not self._index_path.exists():
            # First write on a store that may already hold episode files.
            self._rebuild_index(self._scan_files())
            return
        try:
            self._index_path.parent.mkdir(parents=True, exist_ok=True)
            line = json.dumps(episode.to_dict(), ensure_ascii=False)
            with (
                _INDEX_LOCK,
                self._index_path.open("a", encoding="utf-8") as handle,
            ):
                handle.write(line + "\n")
        except OSError:
            pass

    def list_episodes(self, *, limit: int = 50, agent_id: str | None = None) -> list[Episode]:
        episodes = self._read_index()
        if episodes is None:
            episodes = self._scan_files()
            self._rebuild_index(episodes)
        if agent_id:
            episodes = [item for item in episodes if item.agent_id == agent_id]
        episodes.sort(key=lambda item: item.created_at, reverse=True)
        return episodes[: max(int(limit), 1)]

    # -- schemas ----------------------------------------------------------

    def schemas(self, *, limit: int = 50) -> list[Schema]:
        """Consolidated schemas, newest first."""
        found = [
            schema
            for schema in (
                Schema.from_dict(item) for item in self._store.list_documents("schemas")
            )
            if schema is not None
        ]
        return found[: max(int(limit), 1)]

    def consolidate(
        self,
        *,
        threshold: float = DEFAULT_SCHEMA_THRESHOLD,
        min_samples: int = DEFAULT_SCHEMA_MIN_SAMPLES,
    ) -> ConsolidationResult:
        """Fold near-duplicate episodes into one schema per task family.

        Episodes stay untouched — they are the evidence. The schema is the
        abstraction: union of lessons ordered by recurrence, aggregate success
        rate, and the ids it was built from. Singletons are left alone, because
        one episode is an anecdote rather than a pattern.
        """
        episodes = sorted(
            self.list_episodes(limit=10_000), key=lambda item: item.created_at
        )
        clusters: list[list[Episode]] = []
        for episode in episodes:
            tokens = tokenize(episode.task)
            for cluster in clusters:
                if jaccard(tokens, tokenize(cluster[0].task)) >= threshold:
                    cluster.append(episode)
                    break
            else:
                clusters.append([episode])
        now = int(self._clock())
        schemas: list[Schema] = []
        merged = 0
        for cluster in clusters:
            if len(cluster) < max(int(min_samples), 2):
                continue
            merged += len(cluster)
            schemas.append(self._schema_from(cluster, now))
        self._write_schemas(schemas)
        return ConsolidationResult(schemas=tuple(schemas), merged=merged)

    def _schema_from(self, cluster: Sequence[Episode], now: int) -> Schema:
        counts: dict[str, int] = {}
        order: list[str] = []
        for episode in cluster:
            for lesson in episode.lessons:
                if lesson not in counts:
                    order.append(lesson)
                counts[lesson] = counts.get(lesson, 0) + 1
        # Stable sort: recurring lessons first, ties keep first-seen order.
        lessons = tuple(sorted(order, key=lambda item: -counts[item]))
        tags: list[str] = []
        for episode in cluster:
            for tag in episode.tags:
                if tag not in tags:
                    tags.append(tag)
        representative = max(cluster, key=lambda item: (len(item.lessons), item.created_at))
        latest = max(cluster, key=lambda item: item.created_at)
        return Schema(
            id=new_ulid(),
            task=representative.task,
            outcome=latest.outcome,
            lessons=lessons,
            tags=tuple(tags),
            success_rate=sum(1 for item in cluster if item.success) / len(cluster),
            samples=len(cluster),
            episode_ids=tuple(item.id for item in cluster),
            created_at=min(item.created_at for item in cluster),
            updated_at=now,
        )

    def _write_schemas(self, schemas: Sequence[Schema]) -> None:
        directory = self._store.path("schemas")
        if directory.is_dir():
            for entry in directory.glob("*.json"):
                with contextlib.suppress(OSError):
                    entry.unlink()
        for schema in schemas:
            self._store.write(f"schemas/{schema.id}.json", schema.to_dict())

    def _best_schema(
        self, task: str, *, threshold: float = DEFAULT_SCHEMA_MATCH
    ) -> tuple[Schema | None, float]:
        """The schema that best covers *task*, with its lexical match score."""
        tokens = tokenize(task)
        best: Schema | None = None
        best_score = 0.0
        for schema in self.schemas(limit=200):
            score = jaccard(tokens, tokenize(schema.task))
            if score >= threshold and score > best_score:
                best, best_score = schema, score
        return best, best_score

    def recall(
        self,
        query: str,
        *,
        k: int = 5,
        min_score: float = 0.05,
        agent_id: str | None = None,
    ) -> list[RecallHit]:
        cleaned = (query or "").strip()
        if not cleaned:
            return []
        query_vector = self.embed(cleaned)
        query_tokens = tokenize(cleaned)
        now = self._clock()
        hits: list[RecallHit] = []
        for episode in self.list_episodes(limit=500, agent_id=agent_id):
            semantic = cosine(query_vector, episode.embedding)
            lexical = jaccard(query_tokens, tokenize(episode.task))
            # Without a shared token, a hashed-embedding collision is not
            # evidence of similarity; only a strong semantic match counts.
            if lexical <= 0 and semantic < 0.6:
                continue
            recency = self._recency(episode, now)
            score = (
                _SEMANTIC_WEIGHT * semantic
                + _LEXICAL_WEIGHT * lexical
                + _RECENCY_WEIGHT * recency
                + _SALIENCE_WEIGHT * self._salience(episode)
            )
            if score >= min_score:
                hits.append(RecallHit(episode=episode, score=score, recency=recency))
        hits.sort(key=lambda hit: hit.score, reverse=True)
        return hits[: max(int(k), 1)]

    @staticmethod
    def _recency(episode: Episode, now: float) -> float:
        """Exponential decay: 1.0 now, 0.5 after one half-life."""
        age = max(now - float(episode.created_at or 0), 0.0)
        return float(0.5 ** (age / _RECENCY_HALF_LIFE))

    @staticmethod
    def _salience(episode: Episode) -> float:
        """Reinforcement strength: 0 for an unused episode, 1 at saturation."""
        return min(1.0, max(episode.uses, 0) / SALIENCE_SATURATION)

    def transfer(
        self,
        task: str,
        *,
        k: int = 3,
        min_score: float = 0.05,
    ) -> TransferPlan:
        """Collect reusable lessons from the most similar finished tasks.

        A consolidated schema wins over raw episodes: it aggregates every
        episode in the family, so its success rate does not depend on which
        top-k episodes recall happened to return.
        """
        cleaned = (task or "").strip()
        hits = self.recall(cleaned, k=k, min_score=min_score)
        schema, schema_score = self._best_schema(cleaned) if cleaned else (None, 0.0)
        lessons: list[str] = list(schema.lessons) if schema is not None else []
        for hit in hits:
            for lesson in hit.episode.lessons:
                if lesson not in lessons:
                    lessons.append(lesson)
        confidence = sum(hit.score for hit in hits) / len(hits) if hits else 0.0
        if schema is not None:
            return TransferPlan(
                task=cleaned,
                lessons=tuple(lessons),
                sources=schema.episode_ids,
                confidence=max(confidence, schema_score),
                success_rate=schema.success_rate,
                samples=schema.samples,
                details=tuple(hits),
            )
        # Similarity says "this is the same kind of task"; the weighted success
        # rate says "it went well last time". Both matter, so both are reported.
        total = sum(hit.score for hit in hits)
        success_rate = (
            sum(hit.score for hit in hits if hit.episode.success) / total
            if total > 0
            else 0.0
        )
        return TransferPlan(
            task=cleaned,
            lessons=tuple(lessons),
            sources=tuple(hit.episode.id for hit in hits),
            confidence=confidence,
            success_rate=success_rate,
            samples=len(hits),
            details=tuple(hits),
        )

    def stats(self) -> dict[str, Any]:
        episodes = self.list_episodes(limit=10_000)
        return {
            "episodes": len(episodes),
            "with_lessons": sum(1 for item in episodes if item.lessons),
            "success_rate": (
                sum(1 for item in episodes if item.success) / len(episodes)
                if episodes
                else 0.0
            ),
            "schemas": len(self.schemas(limit=10_000)),
            "reinforced": sum(1 for item in episodes if item.uses > 0),
        }


__all__ = [
    "DEFAULT_SCHEMA_MATCH",
    "DEFAULT_SCHEMA_MIN_SAMPLES",
    "DEFAULT_SCHEMA_THRESHOLD",
    "SALIENCE_SATURATION",
    "CognitiveMemory",
    "ConsolidationResult",
    "Episode",
    "RecallHit",
    "Schema",
    "TransferPlan",
]
