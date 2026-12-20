"""Self-evolution: proposals, deterministic gate, snapshots and code sandbox."""

from __future__ import annotations

from happyclaw.infra.evolution.flags import (
    code_lab_enabled,
    code_lab_root,
    evolution_enabled,
)
from happyclaw.infra.evolution.models import (
    CodeJob,
    GateIssue,
    GateReport,
    Proposal,
    ProposalVersion,
    UpgradeAttempt,
)
from happyclaw.infra.evolution.service import EvolutionService

__all__ = [
    "CodeJob",
    "EvolutionService",
    "GateIssue",
    "GateReport",
    "Proposal",
    "ProposalVersion",
    "UpgradeAttempt",
    "code_lab_enabled",
    "code_lab_root",
    "evolution_enabled",
]
