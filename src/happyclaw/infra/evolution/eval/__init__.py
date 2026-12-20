"""Behavioural evaluation for self-evolution."""

from __future__ import annotations

from happyclaw.infra.evolution.eval.compare import THRESHOLDS, Regression, compare
from happyclaw.infra.evolution.eval.golden import DEFAULT_TASKS, GoldenTask, load_suite
from happyclaw.infra.evolution.eval.metrics import EvalSnapshot, EvalStore, TaskResult
from happyclaw.infra.evolution.eval.runner import EvalRunner

__all__ = [
    "DEFAULT_TASKS",
    "THRESHOLDS",
    "EvalRunner",
    "EvalSnapshot",
    "EvalStore",
    "GoldenTask",
    "Regression",
    "TaskResult",
    "compare",
    "load_suite",
]
