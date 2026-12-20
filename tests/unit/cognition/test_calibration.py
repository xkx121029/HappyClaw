"""Confidence calibration: stated confidence is judged by real outcomes."""

from __future__ import annotations

from happyclaw.infra.cognition.calibration import (
    MAX_RECORDS,
    MIN_SAMPLES,
    CalibrationJournal,
)
from happyclaw.infra.utils.paths import PathLayout


def _journal(tmp_path) -> CalibrationJournal:
    return CalibrationJournal(PathLayout(tmp_path / "home"), clock=lambda: 1000)


def test_no_resolved_predictions_means_no_calibration(tmp_path) -> None:
    journal = _journal(tmp_path)
    journal.predict("部署 服务", 0.9)
    stats = journal.stats()
    assert stats["samples"] == 0
    assert stats["brier"] is None
    assert stats["factor"] == 1.0
    assert journal.factor() == 1.0


def test_brier_and_bias_measure_honesty(tmp_path) -> None:
    journal = _journal(tmp_path)
    for _ in range(MIN_SAMPLES):
        journal.predict("部署 服务 失败", 0.9)
        journal.resolve("部署 服务 失败", success=False)

    stats = journal.stats()
    assert stats["samples"] == MIN_SAMPLES
    assert stats["mean_predicted"] == 0.9
    assert stats["observed_rate"] == 0.0
    # (0.9 - 0)^2 per sample.
    assert stats["brier"] == 0.81
    assert stats["bias"] == 0.9
    # observed / mean_predicted = 0, clamped to the floor.
    assert stats["factor"] == 0.5
    assert "过度自信" in stats["reason"]


def test_resolve_matches_by_task_overlap(tmp_path) -> None:
    journal = _journal(tmp_path)
    journal.predict("部署 服务 失败", 0.8)
    resolved = journal.resolve("部署 服务 失败 排查", success=True)
    assert resolved is not None
    assert resolved.outcome is True
    assert journal.stats()["samples"] == 1


def test_resolve_ignores_unrelated_tasks(tmp_path) -> None:
    journal = _journal(tmp_path)
    journal.predict("部署 服务 失败", 0.8)
    assert journal.resolve("整理 文档 大纲", success=True) is None
    assert journal.stats()["samples"] == 0


def test_prediction_resolves_once(tmp_path) -> None:
    journal = _journal(tmp_path)
    journal.predict("部署 服务 失败", 0.8)
    assert journal.resolve("部署 服务 失败", success=True) is not None
    # Replaying the same outcome must not count as fresh evidence.
    assert journal.resolve("部署 服务 失败", success=True) is None
    assert journal.stats()["samples"] == 1


def test_factor_needs_enough_samples(tmp_path) -> None:
    journal = _journal(tmp_path)
    for _ in range(MIN_SAMPLES - 1):
        journal.predict("部署 服务 失败", 0.9)
        journal.resolve("部署 服务 失败", success=False)
    stats = journal.stats()
    assert stats["samples"] == MIN_SAMPLES - 1
    assert stats["factor"] == 1.0
    assert "不足" in stats["reason"]


def test_underconfidence_is_recorded_but_not_inflated(tmp_path) -> None:
    journal = _journal(tmp_path)
    for _ in range(MIN_SAMPLES):
        journal.predict("部署 服务 失败", 0.2)
        journal.resolve("部署 服务 失败", success=True)
    stats = journal.stats()
    assert stats["bias"] < 0
    # Shrinking is a correction; inflating on thin evidence is the same mistake.
    assert stats["factor"] == 1.0
    assert "偏保守" in stats["reason"]


def test_journal_is_bounded(tmp_path) -> None:
    journal = _journal(tmp_path)
    for index in range(MAX_RECORDS + 10):
        journal.predict(f"任务 {index}", 0.5)
    assert len(journal.records(limit=MAX_RECORDS + 50)) == MAX_RECORDS
