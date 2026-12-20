"""Knowledge: unsupervised induction and versioned ledger updates."""

from __future__ import annotations

from happyclaw.infra.cognition.knowledge import (
    KnowledgeAtom,
    KnowledgeInductor,
    KnowledgeLedger,
)
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid


def _ledger(tmp_path) -> KnowledgeLedger:
    return KnowledgeLedger(PathLayout(tmp_path / "home"), clock=lambda: 1000)


def _atom(statement: str, *, confidence: float, support: int) -> KnowledgeAtom:
    return KnowledgeAtom(
        id=new_ulid(),
        statement=statement,
        kind="derived",
        support=support,
        confidence=confidence,
    )


def test_conflicts_are_detected_and_arbitrated_by_confidence(tmp_path) -> None:
    ledger = _ledger(tmp_path)
    ledger.assert_atoms(
        [
            _atom("需要 扩容", confidence=0.9, support=3),
            _atom("不需要 扩容", confidence=0.6, support=1),
        ]
    )
    conflicts = ledger.conflicts()
    assert len(conflicts) == 1
    assert conflicts[0].winner.statement == "需要 扩容"
    assert "互相否定" in conflicts[0].explain()

    kept = ledger.resolve(conflicts[0])
    assert kept is not None and kept.statement == "需要 扩容"
    active = {atom.statement for atom in ledger.list_atoms()}
    assert active == {"需要 扩容"}
    # The loser is deprecated, not deleted: the decision stays auditable.
    assert ledger.stats()["deprecated"] == 1


def test_support_breaks_a_confidence_tie(tmp_path) -> None:
    ledger = _ledger(tmp_path)
    ledger.assert_atoms(
        [
            _atom("需要 扩容", confidence=0.8, support=1),
            _atom("不需要 扩容", confidence=0.8, support=5),
        ]
    )
    conflict = ledger.conflicts()[0]
    assert conflict.winner.statement == "不需要 扩容"


def test_unrelated_atoms_do_not_conflict(tmp_path) -> None:
    ledger = _ledger(tmp_path)
    ledger.assert_atoms(
        [
            _atom("需要 扩容", confidence=0.9, support=3),
            _atom("磁盘 满", confidence=0.8, support=2),
        ]
    )
    assert ledger.conflicts() == []
    assert ledger.stats()["conflicts"] == 0


def test_proofs_roundtrip(tmp_path) -> None:
    ledger = _ledger(tmp_path)
    atom = _atom("磁盘 异常", confidence=0.9, support=1)
    ledger.assert_atoms([atom])
    ledger.save_proof(
        atom.id, {"goal": "磁盘 异常", "premises": ["磁盘 满"], "steps": []}
    )
    assert ledger.proof(atom.id)["goal"] == "磁盘 异常"
    assert ledger.proof("nope") is None


def test_a_rejected_statement_returns_weaker(tmp_path) -> None:
    ledger = _ledger(tmp_path)
    ledger.assert_atoms(
        [
            _atom("需要 扩容", confidence=0.9, support=3),
            _atom("不需要 扩容", confidence=0.6, support=1),
        ]
    )
    ledger.resolve(ledger.conflicts()[0])
    assert ledger.stats()["rejected"] == 1
    assert ledger.rejections()["不需要 扩容"]["winner"] == "需要 扩容"

    # The same statement is induced again: it comes back at half strength.
    ledger.assert_atoms([_atom("不需要 扩容", confidence=0.6, support=1)])
    revived = next(
        atom for atom in ledger.list_atoms() if atom.statement == "不需要 扩容"
    )
    assert revived.confidence == 0.3


def test_stronger_evidence_lifts_the_penalty(tmp_path) -> None:
    ledger = _ledger(tmp_path)
    ledger.assert_atoms(
        [
            _atom("需要 扩容", confidence=0.9, support=3),
            _atom("不需要 扩容", confidence=0.6, support=1),
        ]
    )
    ledger.resolve(ledger.conflicts()[0])
    # Support above the original winner's is new evidence, not a repeat.
    ledger.assert_atoms([_atom("不需要 扩容", confidence=0.6, support=10)])
    revived = next(
        atom for atom in ledger.list_atoms() if atom.statement == "不需要 扩容"
    )
    assert revived.confidence == 0.6


def test_a_statement_that_never_lost_is_not_penalised(tmp_path) -> None:
    ledger = _ledger(tmp_path)
    ledger.assert_atoms(
        [
            _atom("需要 扩容", confidence=0.9, support=3),
            _atom("不需要 扩容", confidence=0.6, support=1),
        ]
    )
    ledger.resolve(ledger.conflicts()[0])
    ledger.assert_atoms([_atom("磁盘 满", confidence=0.8, support=2)])
    stored = next(atom for atom in ledger.list_atoms() if atom.statement == "磁盘 满")
    assert stored.confidence == 0.8


def test_induce_cooccurring_patterns() -> None:
    documents = [
        "部署 失败 重试 日志",
        "部署 失败 回滚 日志",
        "部署 失败 排查 日志",
        "预算 审批 超时",
    ]
    atoms = KnowledgeInductor(min_support=3).induce(documents)

    pattern = next(atom for atom in atoms if atom.statement.startswith("「部署 失败」"))
    assert pattern.kind == "cooccurrence"
    assert pattern.support == 3
    assert len(pattern.evidence) == 3
    assert 0.0 < pattern.confidence <= 1.0

    # ``预算 审批`` repeats twice, below the support threshold.
    assert all("预算" not in atom.statement for atom in atoms if atom.support < 3)


def test_induction_is_empty_without_repetition() -> None:
    assert KnowledgeInductor(min_support=2).induce(["只有 一句 话"]) == []
    assert KnowledgeInductor(min_support=2).induce([]) == []


def test_ledger_accumulates_versions_and_decays(tmp_path) -> None:
    ledger = KnowledgeLedger(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    first = ledger.iterate(["部署 失败 重试 日志", "部署 失败 回滚 日志"], max_unseen=1)
    assert first.added
    assert not first.updated
    stored = ledger.list_atoms()
    assert stored
    version_one = next(item for item in stored if "部署 失败" in item.statement)
    assert version_one.version == 1

    second = ledger.iterate(["部署 失败 重试 日志", "部署 失败 回滚 日志"], max_unseen=1)
    assert not second.added
    assert second.updated
    version_two = next(item for item in ledger.list_atoms() if "部署 失败" in item.statement)
    assert version_two.version == 2
    assert version_two.confidence >= version_one.confidence

    # One iteration without this pattern decays it.
    third = ledger.iterate(["完全不同 的 材料 内容", "另一种 材料"], max_unseen=1)
    assert third.deprecated
    active = [item.statement for item in ledger.list_atoms()]
    assert all("部署 失败" not in statement for statement in active)
    stats = ledger.stats()
    assert stats["deprecated"] >= 1


def test_ledger_deprecate_roundtrip(tmp_path) -> None:
    ledger = KnowledgeLedger(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    delta = ledger.iterate(["预算 审批 超时", "预算 审批 驳回"], max_unseen=5)
    atom = next(item for item in ledger.list_atoms() if "预算 审批" in item.statement)
    assert atom.id in delta.added

    deprecated = ledger.deprecate(atom.id)
    assert deprecated is not None
    assert deprecated.status == "deprecated"
    assert all(item.id != atom.id for item in ledger.list_atoms())
    assert ledger.deprecate("missing") is None


def test_index_is_appended_and_used_for_listing(tmp_path) -> None:
    ledger = KnowledgeLedger(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    ledger.iterate(["部署 失败 重试 日志", "部署 失败 回滚 日志"], max_unseen=5)
    index = tmp_path / "home" / "cognition" / "knowledge" / "index.jsonl"
    assert index.is_file()

    # Listing must come from the index, not from re-reading every atom file.
    for path in (tmp_path / "home" / "cognition" / "knowledge" / "atoms").glob("*.json"):
        path.unlink()
    assert ledger.list_atoms()


def test_index_rebuilds_from_legacy_atom_files(tmp_path) -> None:
    ledger = KnowledgeLedger(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    ledger.iterate(["部署 失败 重试 日志", "部署 失败 回滚 日志"], max_unseen=5)
    index = tmp_path / "home" / "cognition" / "knowledge" / "index.jsonl"
    index.unlink()

    assert ledger.list_atoms()
    assert index.is_file()


def test_index_keeps_the_newest_version_of_an_atom(tmp_path) -> None:
    ledger = KnowledgeLedger(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    ledger.iterate(["部署 失败 重试 日志", "部署 失败 回滚 日志"], max_unseen=5)
    ledger.iterate(["部署 失败 重试 日志", "部署 失败 回滚 日志"], max_unseen=5)

    atom = next(item for item in ledger.list_atoms() if "部署 失败" in item.statement)
    assert atom.version == 2
