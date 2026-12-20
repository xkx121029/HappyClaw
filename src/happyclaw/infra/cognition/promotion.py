"""Promote lessons that keep working into knowledge atoms.

Experience is unlabeled data too: a lesson that shows up in several successful
episodes is no longer an anecdote, so it enters the ledger and can then be
retrieved as a premise instead of only as advice. The statement is task-scoped
(``「部署 服务 失败 排查」类任务：先检查端口占用``) so retrieval for a similar
task still finds it.
"""

from __future__ import annotations

from collections import Counter

from happyclaw.infra.cognition.knowledge import KnowledgeAtom, KnowledgeLedger
from happyclaw.infra.cognition.memory import CognitiveMemory, Episode

#: A lesson must succeed at least this many times before it becomes knowledge.
MIN_SUPPORT = 2


def promote_lessons(
    memory: CognitiveMemory,
    ledger: KnowledgeLedger,
    episode: Episode,
    *,
    min_support: int = MIN_SUPPORT,
) -> list[KnowledgeAtom]:
    """Write task-scoped lesson atoms for lessons seen in enough successes."""
    if not episode.success or not episode.lessons:
        return []
    counts: Counter[str] = Counter()
    evidence: dict[str, list[str]] = {}
    for item in memory.list_episodes(limit=200):
        if not item.success:
            continue
        for lesson in set(item.lessons):
            counts[lesson] += 1
            evidence.setdefault(lesson, []).append(item.id)
    threshold = max(int(min_support), 2)
    atoms = [
        KnowledgeAtom(
            id="",
            statement=f"「{episode.task}」类任务：{lesson}",
            kind="lesson",
            support=counts[lesson],
            confidence=min(0.95, 0.5 + 0.1 * (counts[lesson] - 1)),
            evidence=tuple(evidence[lesson][-5:]),
        )
        for lesson in episode.lessons
        if counts.get(lesson, 0) >= threshold
    ]
    if not atoms:
        return []
    ledger.assert_atoms(atoms)
    return atoms


__all__ = ["MIN_SUPPORT", "promote_lessons"]
