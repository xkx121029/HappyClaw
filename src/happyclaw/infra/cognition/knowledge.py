"""Unsupervised knowledge induction with a versioned ledger.

The inductor reads unlabeled documents and extracts what repeats: entities and
token n-grams that co-occur across documents. The ledger merges each batch into
versioned atoms, so knowledge can be added, reinforced and eventually decayed
without a human labelling anything.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import threading
import time
from collections import Counter
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass, field
from typing import Any

from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.reasoning import _negations
from happyclaw.infra.cognition.vectors import token_sequence
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid

ATOM_STATUSES = frozenset({"active", "deprecated"})

# Append-only mirror of the atom files. Recall runs every turn, so listing must
# not open one file per atom; the last line for an id wins.
_INDEX_LOCK = threading.RLock()


def _doc_id(text: str) -> str:
    return hashlib.sha1(text.encode("utf-8")).hexdigest()[:10]


def _statement_key(statement: str) -> str:
    return " ".join((statement or "").lower().split())


_CJK_CHAR = re.compile(r"[\u4e00-\u9fff]")


def _render(gram: tuple[str, ...]) -> str:
    """Join an n-gram: adjacent CJK single characters collapse into one word."""
    parts: list[str] = []
    for token in gram:
        if (_CJK_CHAR.fullmatch(token) or len(token) == 1) and parts and (
            _CJK_CHAR.fullmatch(parts[-1]) or len(parts[-1]) == 1
        ):
            parts[-1] = parts[-1] + token
            continue
        parts.append(token)
    return " ".join(parts)


@dataclass(frozen=True)
class KnowledgeAtom:
    id: str
    statement: str
    kind: str
    support: int
    confidence: float
    evidence: tuple[str, ...] = ()
    version: int = 1
    status: str = "active"
    created_at: int = 0
    updated_at: int = 0
    last_seen: int = 0

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "statement": self.statement,
            "kind": self.kind,
            "support": self.support,
            "confidence": round(self.confidence, 4),
            "evidence": list(self.evidence),
            "version": self.version,
            "status": self.status,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "last_seen": self.last_seen,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> KnowledgeAtom | None:
        if not isinstance(payload, dict):
            return None
        statement = str(payload.get("statement") or "").strip()
        if not statement:
            return None
        evidence = payload.get("evidence")
        status = str(payload.get("status") or "active")
        return cls(
            id=str(payload.get("id") or ""),
            statement=statement,
            kind=str(payload.get("kind") or "pattern"),
            support=int(payload.get("support") or 0),
            confidence=float(payload.get("confidence") or 0.0),
            evidence=tuple(str(item) for item in evidence) if isinstance(evidence, list) else (),
            version=int(payload.get("version") or 1),
            status=status if status in ATOM_STATUSES else "active",
            created_at=int(payload.get("created_at") or 0),
            updated_at=int(payload.get("updated_at") or 0),
            last_seen=int(payload.get("last_seen") or 0),
        )


@dataclass(frozen=True)
class KnowledgeDelta:
    iteration: int
    added: tuple[str, ...] = ()
    updated: tuple[str, ...] = ()
    deprecated: tuple[str, ...] = ()
    atoms: tuple[KnowledgeAtom, ...] = field(default_factory=tuple)

    def to_dict(self) -> dict[str, Any]:
        return {
            "iteration": self.iteration,
            "added": list(self.added),
            "updated": list(self.updated),
            "deprecated": list(self.deprecated),
            "atoms": [atom.to_dict() for atom in self.atoms],
        }


@dataclass(frozen=True)
class KnowledgeConflict:
    """Two active atoms that assert opposite things.

    The ledger can hold both "需要 扩容" and "不需要 扩容" — one derived before
    the facts changed, one after. Keeping both silently means every later
    retrieval cites a contradiction, so the pair is surfaced with the evidence
    that decides it.
    """

    left: KnowledgeAtom
    right: KnowledgeAtom

    @property
    def winner(self) -> KnowledgeAtom:
        """The atom the evidence favours: confidence, then support, then recency."""
        return max(
            (self.left, self.right),
            key=lambda atom: (atom.confidence, atom.support, atom.updated_at),
        )

    @property
    def loser(self) -> KnowledgeAtom:
        return self.right if self.winner.id == self.left.id else self.left

    def explain(self) -> str:
        winner, loser = self.winner, self.loser
        return (
            f"「{winner.statement}」与「{loser.statement}」互相否定；"
            f"保留前者（置信度 {winner.confidence:.2f} vs {loser.confidence:.2f}，"
            f"支持度 {winner.support} vs {loser.support}）"
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "left": self.left.to_dict(),
            "right": self.right.to_dict(),
            "winner": self.winner.id,
            "loser": self.loser.id,
            "explanation": self.explain(),
        }


def find_conflicts(
    atoms: Iterable[KnowledgeAtom], *, limit: int = 20
) -> list[KnowledgeConflict]:
    """Pairs of atoms whose statements negate each other."""
    items = list(atoms)
    by_key = {_statement_key(atom.statement): atom for atom in items}
    found: list[KnowledgeConflict] = []
    seen: set[tuple[str, str]] = set()
    for atom in items:
        for other_key in _negations(atom.statement):
            other = by_key.get(other_key)
            if other is None or other.id == atom.id:
                continue
            pair = (
                (atom.id, other.id) if atom.id < other.id else (other.id, atom.id)
            )
            if pair in seen:
                continue
            seen.add(pair)
            found.append(KnowledgeConflict(left=atom, right=other))
    found.sort(
        key=lambda item: (item.winner.confidence, item.winner.support), reverse=True
    )
    return found[: max(int(limit), 1)]


def _penalized_confidence(
    atom: KnowledgeAtom, rejections: dict[str, dict[str, Any]]
) -> float:
    """Lower the prior of a statement that already lost an arbitration.

    A statement that lost should not come back at full strength on the next
    induction — otherwise the same contradiction is re-litigated every batch.
    New evidence that out-supports the original winner lifts the penalty, so a
    verdict is a prior, not a permanent ban.
    """
    record = rejections.get(_statement_key(atom.statement))
    if not record:
        return atom.confidence
    if atom.support > int(record.get("winner_support") or 0):
        return atom.confidence
    count = min(int(record.get("count") or 1), 3)
    return atom.confidence * (0.5**count)


class KnowledgeInductor:
    """Extract repeated entities and co-occurring token n-grams."""

    def __init__(
        self,
        *,
        min_support: int = 2,
        max_atoms: int = 40,
        max_entities: int = 10,
        ngrams: tuple[int, ...] = (2, 3),
    ) -> None:
        self._min_support = max(int(min_support), 1)
        self._max_atoms = max(int(max_atoms), 1)
        self._max_entities = max(int(max_entities), 0)
        self._ngrams = tuple(sorted({int(size) for size in ngrams if int(size) >= 2}))

    def induce(self, documents: Iterable[str]) -> list[KnowledgeAtom]:
        docs = [(text or "").strip() for text in documents]
        docs = [text for text in docs if text]
        if not docs:
            return []
        doc_tokens = [token_sequence(text) for text in docs]
        doc_ids = [_doc_id(text) for text in docs]
        total = len(docs)

        entity_docs: Counter[str] = Counter()
        ngram_docs: Counter[tuple[str, ...]] = Counter()
        ngram_evidence: dict[tuple[str, ...], set[str]] = {}
        entity_evidence: dict[str, set[str]] = {}

        for tokens, doc_id in zip(doc_tokens, doc_ids, strict=True):
            for token in set(tokens):
                if len(token) < 2:
                    continue
                entity_docs[token] += 1
                entity_evidence.setdefault(token, set()).add(doc_id)
            for size in self._ngrams:
                seen: set[tuple[str, ...]] = set()
                for index in range(len(tokens) - size + 1):
                    gram = tuple(tokens[index : index + size])
                    if len(set(gram)) < size or gram in seen:
                        continue
                    seen.add(gram)
                    ngram_docs[gram] += 1
                    ngram_evidence.setdefault(gram, set()).add(doc_id)

        atoms: list[KnowledgeAtom] = []
        for gram, support in ngram_docs.most_common():
            if support < self._min_support:
                continue
            atoms.append(
                self._atom(
                    statement=f"「{_render(gram)}」在多篇材料中共同出现",
                    kind="cooccurrence",
                    support=support,
                    total=total,
                    evidence=ngram_evidence.get(gram, set()),
                )
            )
            if len(atoms) >= self._max_atoms:
                break

        entities = [
            (token, support)
            for token, support in entity_docs.most_common()
            if support >= self._min_support and len(token) >= 3
        ][: self._max_entities]
        for token, support in entities:
            atoms.append(
                self._atom(
                    statement=f"「{token}」是反复出现的实体",
                    kind="entity",
                    support=support,
                    total=total,
                    evidence=entity_evidence.get(token, set()),
                )
            )
        return atoms

    @staticmethod
    def _atom(
        *,
        statement: str,
        kind: str,
        support: int,
        total: int,
        evidence: set[str],
    ) -> KnowledgeAtom:
        confidence = min(1.0, support / max(total, 1))
        return KnowledgeAtom(
            id=new_ulid(),
            statement=statement,
            kind=kind,
            support=support,
            confidence=confidence,
            evidence=tuple(sorted(evidence)),
        )


class KnowledgeLedger:
    """Versioned store that merges induced atoms across iterations."""

    def __init__(
        self,
        paths: PathLayout,
        *,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._store = JsonStore(cognition_root(paths) / "knowledge")
        self._index_path = cognition_root(paths) / "knowledge" / "index.jsonl"
        self._clock = clock

    # -- index ------------------------------------------------------------

    def _scan_files(self) -> list[KnowledgeAtom]:
        return [
            atom
            for atom in (KnowledgeAtom.from_dict(item) for item in self._store.list_documents("atoms"))
            if atom is not None
        ]

    def _read_index(self) -> list[KnowledgeAtom] | None:
        try:
            raw = self._index_path.read_text(encoding="utf-8")
        except (FileNotFoundError, OSError):
            return None
        atoms: dict[str, KnowledgeAtom] = {}
        for line in raw.splitlines():
            text = line.strip()
            if not text:
                continue
            try:
                payload = json.loads(text)
            except (TypeError, ValueError):
                continue
            atom = KnowledgeAtom.from_dict(payload)
            if atom is not None:
                atoms[atom.id] = atom
        return list(atoms.values())

    def _rebuild_index(self, atoms: Sequence[KnowledgeAtom]) -> None:
        try:
            self._index_path.parent.mkdir(parents=True, exist_ok=True)
            text = "".join(
                json.dumps(atom.to_dict(), ensure_ascii=False) + "\n" for atom in atoms
            )
            tmp = self._index_path.with_name(f".{self._index_path.name}.tmp")
            with _INDEX_LOCK:
                tmp.write_text(text, encoding="utf-8")
                os.replace(tmp, self._index_path)
        except OSError:
            pass

    def _append_index(self, atom: KnowledgeAtom) -> None:
        if not self._index_path.exists():
            self._rebuild_index(self._scan_files())
            return
        try:
            self._index_path.parent.mkdir(parents=True, exist_ok=True)
            line = json.dumps(atom.to_dict(), ensure_ascii=False)
            with (
                _INDEX_LOCK,
                self._index_path.open("a", encoding="utf-8") as handle,
            ):
                handle.write(line + "\n")
        except OSError:
            pass

    def _iteration(self) -> int:
        payload = self._store.read("meta.json")
        return int(payload.get("iteration") or 0) if isinstance(payload, dict) else 0

    def _rejections(self) -> dict[str, dict[str, Any]]:
        payload = self._store.read("rejections.json")
        return payload if isinstance(payload, dict) else {}

    def rejections(self) -> dict[str, dict[str, Any]]:
        """Statements that lost an arbitration, keyed by normalised statement."""
        return self._rejections()

    def save_proof(self, atom_id: str, proof: dict[str, Any]) -> None:
        """Store the reasoning chain behind a derived atom.

        The atom keeps only rule ids; the chain itself lives here so the hot
        recall path stays small and the proof can be replayed later.
        """
        cleaned = (atom_id or "").strip()
        if not cleaned:
            return
        self._store.write(f"proofs/{cleaned}.json", proof)

    def proof(self, atom_id: str) -> dict[str, Any] | None:
        payload = self._store.read(f"proofs/{atom_id}.json")
        return payload if isinstance(payload, dict) else None

    def _record_rejection(self, loser: KnowledgeAtom, winner: KnowledgeAtom) -> None:
        records = self._rejections()
        key = _statement_key(loser.statement)
        current = records.get(key) or {}
        records[key] = {
            "statement": loser.statement,
            "count": int(current.get("count") or 0) + 1,
            "winner": winner.statement,
            "winner_support": winner.support,
            "at": int(self._clock()),
        }
        self._store.write("rejections.json", records)

    def _bump_iteration(self) -> int:
        iteration = self._iteration() + 1
        self._store.write("meta.json", {"iteration": iteration})
        return iteration

    def list_atoms(self, *, active_only: bool = True, limit: int = 200) -> list[KnowledgeAtom]:
        atoms = self._read_index()
        if atoms is None:
            atoms = self._scan_files()
            self._rebuild_index(atoms)
        if active_only:
            atoms = [atom for atom in atoms if atom.status == "active"]
        atoms.sort(key=lambda atom: (atom.support, atom.confidence), reverse=True)
        return atoms[: max(int(limit), 1)]

    def upsert(self, atoms: Iterable[KnowledgeAtom], *, iteration: int) -> tuple[list[str], list[str]]:
        """Merge atoms by statement; return ``(added, updated)`` ids."""
        existing = {
            _statement_key(atom.statement): atom for atom in self.list_atoms(active_only=False, limit=10_000)
        }
        rejections = self._rejections()
        added: list[str] = []
        updated: list[str] = []
        now = int(self._clock())
        for atom in atoms:
            key = _statement_key(atom.statement)
            current = existing.get(key)
            if current is None:
                stored = KnowledgeAtom(
                    id=atom.id or new_ulid(),
                    statement=atom.statement,
                    kind=atom.kind,
                    support=atom.support,
                    confidence=_penalized_confidence(atom, rejections),
                    evidence=atom.evidence,
                    version=1,
                    status="active",
                    created_at=now,
                    updated_at=now,
                    last_seen=iteration,
                )
                self._store.write(f"atoms/{stored.id}.json", stored.to_dict())
                self._append_index(stored)
                existing[key] = stored
                added.append(stored.id)
                continue
            evidence = tuple(sorted(set(current.evidence) | set(atom.evidence)))
            confidence = max(
                current.confidence,
                min(0.99, 1.0 - (1.0 - current.confidence) * (1.0 - atom.confidence)),
            )
            if current.status == "deprecated" and key in rejections:
                # Reviving a statement that lost an arbitration starts from the
                # penalised prior instead of inheriting the old confidence.
                confidence = _penalized_confidence(atom, rejections)
            merged = KnowledgeAtom(
                id=current.id,
                statement=current.statement,
                kind=current.kind,
                support=max(current.support, atom.support, len(evidence)),
                confidence=confidence,
                evidence=evidence,
                version=current.version + 1,
                status="active",
                created_at=current.created_at,
                updated_at=now,
                last_seen=iteration,
            )
            self._store.write(f"atoms/{merged.id}.json", merged.to_dict())
            self._append_index(merged)
            existing[key] = merged
            updated.append(merged.id)
        return added, updated

    def assert_atoms(self, atoms: Iterable[KnowledgeAtom]) -> tuple[list[str], list[str]]:
        """Merge caller-asserted atoms (e.g. lessons learned from experience).

        Unlike :meth:`iterate` this does not decay anything: asserting a fact
        should not silently retire unrelated knowledge.
        """
        iteration = self._bump_iteration()
        return self.upsert(atoms, iteration=iteration)

    def deprecate(self, atom_id: str) -> KnowledgeAtom | None:
        payload = self._store.read(f"atoms/{atom_id}.json")
        atom = KnowledgeAtom.from_dict(payload)
        if atom is None:
            return None
        deprecated = KnowledgeAtom(
            id=atom.id,
            statement=atom.statement,
            kind=atom.kind,
            support=atom.support,
            confidence=atom.confidence,
            evidence=atom.evidence,
            version=atom.version + 1,
            status="deprecated",
            created_at=atom.created_at,
            updated_at=int(self._clock()),
            last_seen=atom.last_seen,
        )
        self._store.write(f"atoms/{deprecated.id}.json", deprecated.to_dict())
        self._append_index(deprecated)
        return deprecated

    def conflicts(self, *, limit: int = 20) -> list[KnowledgeConflict]:
        """Active atoms that negate each other, strongest evidence first."""
        return find_conflicts(self.list_atoms(active_only=True, limit=10_000), limit=limit)

    def resolve(
        self, conflict: KnowledgeConflict, *, keep: str | None = None
    ) -> KnowledgeAtom | None:
        """Deprecate the losing atom and return the survivor.

        ``keep`` overrides the evidence-based winner when a caller knows better;
        the loser is deprecated rather than deleted, so the decision stays
        auditable.
        """
        winner = conflict.winner
        loser = conflict.loser
        if keep:
            winner = conflict.left if conflict.left.id == keep else conflict.right
            loser = conflict.right if winner.id == conflict.left.id else conflict.left
        if self.deprecate(loser.id) is None:
            return None
        # The verdict becomes a prior: if the same statement is induced again it
        # returns weaker instead of re-opening the same contradiction.
        self._record_rejection(loser, winner)
        return winner

    def decay(self, *, max_unseen: int = 3) -> list[str]:
        """Deprecate atoms that have not been reinforced for several iterations."""
        iteration = self._iteration()
        deprecated: list[str] = []
        for atom in self.list_atoms(active_only=True, limit=10_000):
            if iteration - atom.last_seen < max(int(max_unseen), 1):
                continue
            if self.deprecate(atom.id) is not None:
                deprecated.append(atom.id)
        return deprecated

    def iterate(
        self,
        documents: Iterable[str],
        *,
        inductor: KnowledgeInductor | None = None,
        max_unseen: int = 3,
    ) -> KnowledgeDelta:
        iteration = self._bump_iteration()
        atoms = (inductor or KnowledgeInductor()).induce(documents)
        added, updated = self.upsert(atoms, iteration=iteration)
        deprecated = self.decay(max_unseen=max_unseen)
        return KnowledgeDelta(
            iteration=iteration,
            added=tuple(added),
            updated=tuple(updated),
            deprecated=tuple(deprecated),
            atoms=tuple(atoms),
        )

    def stats(self) -> dict[str, Any]:
        atoms = self.list_atoms(active_only=False, limit=10_000)
        return {
            "iteration": self._iteration(),
            "atoms": len(atoms),
            "active": sum(1 for atom in atoms if atom.status == "active"),
            "deprecated": sum(1 for atom in atoms if atom.status == "deprecated"),
            "avg_confidence": (
                sum(atom.confidence for atom in atoms) / len(atoms) if atoms else 0.0
            ),
            "conflicts": len(self.conflicts(limit=100)),
            "rejected": len(self._rejections()),
        }


__all__ = [
    "ATOM_STATUSES",
    "KnowledgeAtom",
    "KnowledgeConflict",
    "KnowledgeDelta",
    "KnowledgeInductor",
    "KnowledgeLedger",
    "find_conflicts",
]
