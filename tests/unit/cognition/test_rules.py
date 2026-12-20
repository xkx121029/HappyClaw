"""Induced rules: statements repeated in text become usable premises."""

from __future__ import annotations

from happyclaw.infra.cognition.rules import (
    MAX_CONFIDENCE,
    MIN_SUPPORT,
    RuleBook,
    extract_rules,
)
from happyclaw.infra.utils.paths import PathLayout


def _book(tmp_path) -> RuleBook:
    return RuleBook(PathLayout(tmp_path / "home"), clock=lambda: 1000)


def test_extraction_uses_explicit_connectives() -> None:
    assert extract_rules("如果 磁盘 满 那么 写入 失败") == [(("磁盘 满",), "写入 失败")]
    assert extract_rules("内存 不足 导致 服务 崩溃") == [(("内存 不足",), "服务 崩溃")]
    assert extract_rules("if disk full then write fails") == [
        (("disk full",), "write fails")
    ]
    # No connective, no rule: extraction must not invent implications.
    assert extract_rules("磁盘 满了，需要清理") == []


def test_conjunction_splits_into_several_premises() -> None:
    assert extract_rules("如果 磁盘 满 并且 服务 停止 那么 写入 失败") == [
        (("磁盘 满", "服务 停止"), "写入 失败")
    ]
    assert extract_rules("内存 高 同时 线程 阻塞 导致 服务 崩溃") == [
        (("内存 高", "线程 阻塞"), "服务 崩溃")
    ]


def test_extraction_ignores_self_implication_and_empty_sides() -> None:
    assert extract_rules("如果 磁盘 满 那么 磁盘 满") == []
    assert extract_rules("如果 那么 写入 失败") == []


def test_single_mention_is_not_usable(tmp_path) -> None:
    book = _book(tmp_path)
    book.ingest(["如果 磁盘 满 那么 写入 失败"])

    assert book.rules() == []
    assert book.stats()["usable"] == 0
    assert book.stats()["total"] == 1


def test_repeated_rule_becomes_usable(tmp_path) -> None:
    book = _book(tmp_path)
    book.ingest(["如果 磁盘 满 那么 写入 失败", "如果 磁盘 满 那么 写入 失败。"])

    rules = book.rules()
    assert len(rules) == 1
    assert rules[0].premises == ("磁盘 满",)
    assert rules[0].conclusion == "写入 失败"
    assert rules[0].confidence == 0.6
    assert "2 篇材料" in rules[0].explanation


def test_conjunction_rule_keeps_both_premises(tmp_path) -> None:
    book = _book(tmp_path)
    book.ingest(
        [
            "如果 磁盘 满 并且 服务 停止 那么 写入 失败",
            "如果 磁盘 满 并且 服务 停止 那么 写入 失败。",
        ]
    )

    rule = book.rules()[0]
    assert rule.premises == ("磁盘 满", "服务 停止")


def test_alternation_yields_one_rule_per_alternative(tmp_path) -> None:
    book = _book(tmp_path)
    book.ingest(
        [
            "如果 磁盘 满 或 服务 停止 那么 写入 失败",
            "如果 磁盘 满 或 服务 停止 那么 写入 失败。",
        ]
    )

    assert {(rule.premises, rule.conclusion) for rule in book.rules()} == {
        (("磁盘 满",), "写入 失败"),
        (("服务 停止",), "写入 失败"),
    }


def test_conjunction_inside_an_alternation(tmp_path) -> None:
    book = _book(tmp_path)
    book.ingest(
        [
            "如果 磁盘 满 并且 服务 停止 或 网络 异常 那么 写入 失败",
            "如果 磁盘 满 并且 服务 停止 或 网络 异常 那么 写入 失败。",
        ]
    )

    assert {(rule.premises, rule.conclusion) for rule in book.rules()} == {
        (("磁盘 满", "服务 停止"), "写入 失败"),
        (("网络 异常",), "写入 失败"),
    }


def test_one_document_counts_once(tmp_path) -> None:
    book = _book(tmp_path)
    # The same rule stated twice in one document is still one document.
    book.ingest(["如果 磁盘 满 那么 写入 失败。如果 磁盘 满 那么 写入 失败。"])

    assert book.rules() == []
    assert book.list_rules()[0].support == 1


def test_confidence_grows_with_support_and_is_capped(tmp_path) -> None:
    book = _book(tmp_path)
    # Unique prefixes keep the documents distinct without changing the rule.
    documents = [f"记录 {index}：如果 磁盘 满 那么 写入 失败。" for index in range(6)]
    book.ingest(documents)

    rule = book.list_rules()[0]
    assert rule.support == 6
    assert rule.confidence == MAX_CONFIDENCE
    assert rule.support >= MIN_SUPPORT


def test_rules_survive_a_new_book(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    RuleBook(paths, clock=lambda: 1000).ingest(
        ["如果 磁盘 满 那么 写入 失败", "如果 磁盘 满 那么 写入 失败。"]
    )

    reopened = RuleBook(paths, clock=lambda: 2000)
    rules = reopened.rules()
    assert len(rules) == 1
    assert reopened.stats()["usable"] == 1
    assert reopened.list_rules()[0].evidence


def test_strongest_rules_come_first(tmp_path) -> None:
    book = _book(tmp_path)
    book.ingest(
        [
            "如果 磁盘 满 那么 写入 失败",
            "如果 磁盘 满 那么 写入 失败。",
            "内存 不足 导致 服务 崩溃",
            "内存 不足 导致 服务 崩溃，需要 排查",
            "内存 不足 导致 服务 崩溃；立即 处理",
        ]
    )

    rules = book.rules()
    assert [rule.conclusion for rule in rules] == ["服务 崩溃", "写入 失败"]
    assert rules[0].confidence > rules[1].confidence
