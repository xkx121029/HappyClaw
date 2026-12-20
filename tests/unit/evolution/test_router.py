"""Route wiring for the self-evolution API."""

from __future__ import annotations

from happyclaw.api.routers import evolution


def test_evolution_routes_are_registered() -> None:
    paths = {route.path for route in evolution.router.routes}
    expected = {
        "/evolution/status",
        "/evolution/targets",
        "/evolution/targets/content",
        "/evolution/signals",
        "/evolution/proposals",
        "/evolution/proposals/{proposal_id}",
        "/evolution/proposals/{proposal_id}/evaluate",
        "/evolution/proposals/{proposal_id}/apply",
        "/evolution/proposals/{proposal_id}/revert",
        "/evolution/proposals/{proposal_id}/reject",
        "/evolution/code/jobs",
        "/evolution/code/jobs/{job_id}",
        "/evolution/code/jobs/{job_id}/file",
        "/evolution/code/jobs/{job_id}/checks",
        "/evolution/code/jobs/{job_id}/diff",
        "/evolution/code/jobs/{job_id}/approve",
        "/evolution/code/jobs/{job_id}/discard",
    }
    assert expected <= paths


def test_upgrade_guard_routes_are_registered() -> None:
    from happyclaw.api.routers import update

    paths = {route.path for route in update.router.routes}
    assert {
        "/update/attempts",
        "/update/rollback",
        "/update/policy",
    } <= paths
