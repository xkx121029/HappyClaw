"""Shared pytest fixtures."""

from __future__ import annotations

from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest

_REPO_ROOT = Path(__file__).resolve().parents[1]

# Modules whose tests boot HappyClawServer, real harness, browser tooling, or bwrap.
# Tagged ``slow`` so ``make test-fast`` can skip them during local iteration.
_SLOW_TEST_MODULES = frozenset(
    {
        "tests/unit/browser/test_browser_setup.py",
        "tests/unit/infra/utils/test_bwrap.py",
        "tests/unit/agents/test_skills_hub_raw.py",
        "tests/unit/agents/test_skillhub_market.py",
        "tests/unit/gateway/test_attachment_hints.py",
        "tests/unit/agents/test_agent_manager.py",
        "tests/unit/agents/test_agent_registry.py",
        "tests/unit/api/test_jwt_auth_middleware.py",
        "tests/unit/api/test_openapi_meta.py",
        "tests/unit/api/test_exception_handlers.py",
    },
)


def _module_path(nodeid: str) -> str:
    return nodeid.split("::", 1)[0]


@pytest.fixture(autouse=True)
def _suspend_background_update_loop(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Keep the upgrade auto-check loop from sleeping through test teardown."""
    from happyclaw.infra.setup.auto_update import AutoUpdateLoop

    async def _noop_run(self: Any) -> None:  # noqa: ARG001
        return None

    monkeypatch.setattr(AutoUpdateLoop, "run", _noop_run)


def pytest_collection_modifyitems(items: list[pytest.Item]) -> None:
    for item in items:
        module = _module_path(item.nodeid)
        if module in _SLOW_TEST_MODULES or module.startswith("tests/integration/"):
            item.add_marker(pytest.mark.slow)


@pytest.fixture(scope="session")
def repo_root() -> Path:
    return _REPO_ROOT


# Creating an agent now starts a multi-hour asyncio.sleep (proactive care
# defaults to on). pytest-asyncio waits for leftover tasks before fixture
# teardown, so any test that boots HappyClawServer without going through
# ``happyclaw_client`` would hang the suite. Scheduler unit tests opt out.
_PROACTIVE_SCHEDULER_TESTS = "tests/unit/proactive/test_scheduler.py"


@pytest.fixture(autouse=True)
def _suspend_proactive_care_loops(
    request: pytest.FixtureRequest,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    if _module_path(request.node.nodeid) == _PROACTIVE_SCHEDULER_TESTS:
        return
    from happyclaw.infra.proactive.scheduler import ProactiveCareScheduler

    monkeypatch.setattr(ProactiveCareScheduler, "ensure_scheduled", lambda self, _id: None)

    async def _start_all(self: Any) -> None:
        return None

    monkeypatch.setattr(ProactiveCareScheduler, "start_all", _start_all)
    monkeypatch.setattr(ProactiveCareScheduler, "_schedule", lambda self, _id: None)


@pytest.fixture(autouse=True)
def _isolated_user_home(
    tmp_path_factory: pytest.TempPathFactory,
    monkeypatch: pytest.MonkeyPatch,
) -> Path:
    """Per-test HOME outside the test's ``tmp_path``.

    Keeping HOME off ``tmp_path`` avoids polluting directory listings and
    colliding with tests that create ``tmp_path / \"home\"`` themselves.
    Required for xdist so workers never share ``~/.happyclaw`` / CLI state.
    """
    home = tmp_path_factory.mktemp("user-home")
    monkeypatch.setenv("HOME", str(home))
    monkeypatch.setenv("USERPROFILE", str(home))
    # Single-user boot schedules an async default-agent creation. Keep tests
    # deterministic (and fast): tests that need ``main`` call
    # ``tests.support.auth.bootstrap_admin`` explicitly.
    monkeypatch.setenv("HAPPYCLAW_DISABLE_DEFAULT_AGENT", "1")
    for key in (
        "HAPPYCLAW_CAPTCHA_PROVIDER",
        "HAPPYCLAW_CAPTCHA_SITE_KEY",
        "HAPPYCLAW_CAPTCHA_SECRET",
        "HAPPYCLAW_CAPTCHA_V3_MIN_SCORE",
    ):
        monkeypatch.delenv(key, raising=False)
    return home


@pytest.fixture
def tmp_happyclaw_home(_isolated_user_home: Path) -> Iterator[Path]:
    """Redirect ``~/.happyclaw`` under the autouse isolated HOME."""
    happyclaw = _isolated_user_home / ".happyclaw"
    happyclaw.mkdir(exist_ok=True)
    yield happyclaw
