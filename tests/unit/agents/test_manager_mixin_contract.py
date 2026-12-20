"""Guard: the ``AgentManager`` mixin split stays a pure extraction.

``AgentManager`` is assembled from ~23 concern mixins on top of the shared
``AgentManagerBase`` stub contract. Every extraction round moved method bodies
verbatim and relied on three properties that nothing enforced afterwards:

1. each base stub is implemented exactly once in the MRO;
2. no method is implemented by two classes (which would silently hide one);
3. ``manager.py`` stays a thin shell and ``infra/agents/`` keeps its import
   boundary (domain code never imports ``api`` / ``cli`` / ``launch``).

These assertions turn that ad-hoc audit into a regression gate.
"""

from __future__ import annotations

import ast
import inspect
from pathlib import Path
from typing import Any

from happyclaw.infra.agents.manager import AgentManager
from happyclaw.infra.agents.manager_base import AgentManagerBase

# 529 lines after the last extraction round; the budget leaves room for small
# additions but catches a method block being moved back in.
MANAGER_LINE_BUDGET = 560
_BANNED_IMPORT_PREFIXES = ("happyclaw.api", "happyclaw.cli", "happyclaw.launch")

_AGENTS_DIR = Path(inspect.getsourcefile(AgentManager)).parent


def _defined_callables(cls: type) -> dict[str, Any]:
    """Callables the class itself defines (not inherited), dunders excluded."""
    defined: dict[str, Any] = {}
    for name, value in vars(cls).items():
        if name.startswith("__"):
            continue
        if isinstance(value, (staticmethod, classmethod)) or inspect.isfunction(value):
            defined[name] = value
    return defined


def _providers() -> dict[str, list[str]]:
    """Method name -> classes in the MRO that define it (base/object skipped)."""
    providers: dict[str, list[str]] = {}
    for cls in AgentManager.__mro__:
        if cls in (object, AgentManagerBase):
            continue
        for name in _defined_callables(cls):
            providers.setdefault(name, []).append(cls.__name__)
    return providers


def test_probe_sees_the_real_hierarchy() -> None:
    """Self-check: a broken introspection must not turn the guards above green."""
    assert len(_defined_callables(AgentManagerBase)) >= 50
    assert len(AgentManager.__mro__) >= 20


def test_every_base_stub_is_implemented() -> None:
    providers = _providers()
    unimplemented = sorted(
        name for name in _defined_callables(AgentManagerBase) if name not in providers
    )
    assert unimplemented == [], f"base stubs without an implementation: {unimplemented}"


def test_no_method_is_provided_by_two_classes() -> None:
    duplicated = {name: owners for name, owners in _providers().items() if len(owners) > 1}
    assert duplicated == {}, f"methods defined twice in the MRO: {duplicated}"


def test_manager_module_stays_thin() -> None:
    source = Path(inspect.getsourcefile(AgentManager)).read_text(encoding="utf-8")
    line_count = len(source.splitlines())
    assert line_count <= MANAGER_LINE_BUDGET, (
        f"manager.py grew to {line_count} lines (budget {MANAGER_LINE_BUDGET}); "
        "extract the new block into a mixin instead"
    )


def test_agents_package_respects_inward_imports() -> None:
    violations: list[str] = []
    for path in sorted(_AGENTS_DIR.rglob("*.py")):
        for node in ast.walk(ast.parse(path.read_text(encoding="utf-8"))):
            modules: list[str] = []
            if isinstance(node, ast.Import):
                modules = [alias.name for alias in node.names]
            elif isinstance(node, ast.ImportFrom) and node.level == 0 and node.module:
                modules = [node.module]
            for module in modules:
                if module.startswith(_BANNED_IMPORT_PREFIXES):
                    violations.append(f"{path.relative_to(_AGENTS_DIR)}:{node.lineno} {module}")
    assert violations == [], f"infra/agents must not import transport layers: {violations}"
