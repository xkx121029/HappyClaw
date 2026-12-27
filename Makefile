# Makefile for HappyClaw
# Usage:
#   make              - Show this help
#   make all          - format (BE+FE) + backend lint + typecheck + test (ship bar)
#   make build        - Build frontend + Python wheel
#   make publish      - Build + upload to PyPI
#
# Prerequisites:
#   - Node.js + npm   (frontend)
#   - Python 3.12+    (backend)
#   - uv              (recommended) or pip
#   - twine           (publish: pip install twine / make install-tools)

SHELL := /bin/bash
.DEFAULT_GOAL := help

REPO_ROOT     := $(shell pwd)
DASHBOARD_DIR := $(REPO_ROOT)/dashboard
DASHBOARD_DEST := $(REPO_ROOT)/src/happyclaw/dashboard
DIST_DIR      := $(REPO_ROOT)/dist
# Rust host lives in-tree (merged from the standalone happyclaw-rs repo).
RUST_HOST_DIR := $(REPO_ROOT)/rust-host
# Override on hosts without a default toolchain: make build-rust CARGO="/path/to/cargo"
CARGO         ?= cargo
# ─── Fused backend (single final form) ───────────────────────────────────────
# `hc` (Rust host) owns HTTP/WS and supervises the Python sidecar
# (`python -m happyclaw.infra.sidecar`) as the turn brain. The launcher
# health-gates startup and falls back to the Python host on exit code 3.
EXE           := $(if $(filter Windows_NT,$(OS)),.exe,)
# Native-style root (E:/...) so paths handed to the Windows launcher/hc stay valid.
NATIVE_ROOT   := $(subst \,/,$(CURDIR))
LAUNCHER_DIR  := $(NATIVE_ROOT)/tools/happyclaw-launcher
LAUNCHER_BIN  := $(LAUNCHER_DIR)/target/release/happyclaw-launcher$(EXE)
FUSED_HC      := $(NATIVE_ROOT)/rust-host/target/release/hc$(EXE)
VENV_PY       := $(firstword $(wildcard $(NATIVE_ROOT)/.venv/Scripts/python.exe $(NATIVE_ROOT)/.venv/bin/python))
FUSED_PORT    ?= 8088
# Interpreter that runs the Python sidecar (the turn brain). Prefer the repo
# venv; fall back to uv / system Python on machines without one.
SIDECAR_PY    ?= $(if $(VENV_PY),$(VENV_PY),$(if $(UV),uv run python,$(if $(filter Windows_NT,$(OS)),python,python3)))
FUSED_CMD      = HAPPYCLAW_SIDECAR_CMD="$(SIDECAR_PY) -m happyclaw.infra.sidecar" "$(LAUNCHER_BIN)" --liveness-only --backend "$(FUSED_HC)" --port $(FUSED_PORT) run --port $(FUSED_PORT)
# Backend bundle: build outputs stay outside src/ (both dirs are gitignored).
# `make` on Windows may run under a POSIX shell, so the native CURDIR is used
# for the paths handed to Python/PyInstaller.
PACKAGE_ROOT        := $(subst \,/,$(CURDIR))
PACKAGE_BACKEND_DIR := $(PACKAGE_ROOT)/dist/backend
PACKAGE_WORK_DIR    := $(PACKAGE_ROOT)/build/pyinstaller
PACKAGE_VENV_PY     := $(firstword $(wildcard $(PACKAGE_ROOT)/.venv/Scripts/python.exe $(PACKAGE_ROOT)/.venv/bin/python))
PACKAGE_PYTHON      ?= $(if $(PACKAGE_VENV_PY),$(PACKAGE_VENV_PY),$(PYTHON))

# PyPI repository (override: make publish PYPI_REPO=testpypi)
PYPI_REPO  ?= pypi
PYPI_TOKEN ?=

# Prefer uv when available; fall back to plain commands (CI / pip install -e ".[dev]")
UV   := $(shell command -v uv 2>/dev/null)
RUN  := $(if $(UV),uv run,)
PYTHON := $(if $(UV),uv run python,python3)
PIP  := $(if $(UV),uv pip,python3 -m pip)
# Parallel workers for make test / make test-fast (override: make test PYTEST_JOBS=4)
PYTEST_JOBS ?= auto

# ─── Help ────────────────────────────────────────────────────────────────────

.PHONY: help
help:
	@echo "HappyClaw Build System"
	@echo ""
	@echo "Usage: make <target>"
	@echo ""
	@echo "Build targets:"
	@echo "  build            Build frontend + Python wheel (full package)"
	@echo "  build-frontend   Build React dashboard only → $(DASHBOARD_DEST)"
	@echo "  build-wheel      Build Python wheel only (assumes frontend built)"
	@echo "  build-rust       Build Rust host in-tree -> rust-host/target/release/hc(.exe)"
	@echo "  build-launcher   Build the fused-backend launcher -> tools/happyclaw-launcher/target/release"
	@echo "  build-fused      Build Rust host + launcher (fused backend prerequisites)"
	@echo "  run-fused        Run fused backend (Rust host + Python sidecar) on $(FUSED_PORT)"
	@echo "  test-rust        Run Rust host test suite (cargo test)"
	@echo "  run-rust         Run Rust host in echo pipeline on $(HC_PORT)"
	@echo "  precompile       Byte-compile src/happyclaw into __pycache__ (ship with the app)"
	@echo "  package-backend  Standalone backend (PyInstaller onedir) → dist/backend/happyclaw"
	@echo ""
	@echo "Publish targets:"
	@echo "  publish          Build + upload to PyPI (PYPI_TOKEN or prompt)"
	@echo "  publish-test     Build + upload to TestPyPI"
	@echo ""
	@echo "Development targets:"
	@echo "  dev              Start frontend + fused backend dev servers"
	@echo "  dev-frontend     Start Vite dev server only"
	@echo "  dev-backend      Start fused backend only (Rust host + Python sidecar)"
	@echo ""
	@echo "Online-deps targets (local HappyClaw source + PyPI harness components):"
	@echo "  install-online   Create .venv-online: HappyClaw editable + harness-* from PyPI"
	@echo "  test-online      pytest against .venv-online (not live)"
	@echo "  run-online       Start happyclaw run from .venv-online"
	@echo ""
	@echo "Quality targets (ship bar):"
	@echo "  all              format-all + lint + typecheck + test (backend lint/typecheck/test)"
	@echo "  precommit        fast change-aware gate for the git pre-commit hook (testmon-scoped tests)"
	@echo "  lint             Ruff check + format check (src, tests)"
	@echo "  format           Ruff auto-fix + format (src, tests)"
	@echo "  typecheck        mypy --strict src/happyclaw"
	@echo "  test             pytest -m \"not live\""
	@echo "  test-live        pytest -m live"
	@echo ""
	@echo "Quality targets (frontend):"
	@echo "  lint-frontend    ESLint + Prettier check"
	@echo "  format-frontend  Prettier write"
	@echo "  typecheck-frontend  tsc -b (project references)"
	@echo ""
	@echo "Quality targets (full stack):"
	@echo "  lint-all         lint + lint-frontend"
	@echo "  format-all       format + format-frontend (also first step of make all)"
	@echo "  typecheck-all    typecheck + typecheck-frontend"
	@echo "  check-all        lint-all + typecheck-all + test"
	@echo ""
	@echo "Agentic workflow targets (OpenHands / Orca shared contract):"
	@echo "  agent-gate       Full-stack verification gate (SCOPE=all|backend|frontend|i18n|quick)"
	@echo "  agent-gate-json  Same gate, machine-readable JSON output"
	@echo "  agent-wt-list    List parallel-agent git worktrees"
	@echo "  agent-wt-create  Create isolated worktree: make agent-wt-create NAME=foo [BASE=HEAD]"
	@echo "  agent-wt-remove  Remove worktree: make agent-wt-remove NAME=foo [FORCE=1]"
	@echo "  agent-bootstrap  Install isolated upstream runtimes (OpenHands CLI)"
	@echo "  agent-launch     Show launch command for integrated tools (TOOL=openhands|orca)"
	@echo ""
	@echo "Utility targets:"
	@echo "  install-hooks    Point git to .githooks (pre-commit: make all + dashboard build)"
	@echo "  install          Install Python dev dependencies (alias: install-dev)"
	@echo "  install-dev      uv sync / pip install -e \".[dev]\""
	@echo "  install-tools    Install build + twine for publishing"
	@echo "  clean            Remove build artifacts and caches"
	@echo "  clean-online     Remove the .venv-online environment"
	@echo "  version          Show current project version"

# ─── Build ───────────────────────────────────────────────────────────────────

.PHONY: build
build: build-frontend build-wheel

# ─── Rust host (in-tree, merged from standalone happyclaw-rs) ────────────────
# `make build` still produces the Python wheel; the fused backend entry is
# `make run-fused` / `make dev-backend` (launcher -> hc -> Python sidecar).
# Override CARGO if rustup has no default toolchain (see launcher README).
HC_PORT ?= 8097

.PHONY: build-rust
build-rust:
	@echo "[build-rust] Building Rust host in $(RUST_HOST_DIR)..."
	cd $(RUST_HOST_DIR) && $(CARGO) build --release
	@echo "[build-rust] Done. Binary: $(RUST_HOST_DIR)/target/release/hc"

.PHONY: build-launcher
build-launcher:
	@echo "[build-launcher] Building launcher in $(LAUNCHER_DIR)..."
	cd $(LAUNCHER_DIR) && $(CARGO) build --release
	@echo "[build-launcher] Done. Binary: $(LAUNCHER_BIN)"

.PHONY: build-fused
build-fused: build-rust build-launcher

.PHONY: run-fused
run-fused:
	@if [ ! -f "$(FUSED_HC)" ]; then (cd $(RUST_HOST_DIR) && $(CARGO) build --release); fi
	@if [ ! -f "$(LAUNCHER_BIN)" ]; then (cd $(LAUNCHER_DIR) && $(CARGO) build --release); fi
	@echo "[run-fused] Rust host + Python sidecar on http://127.0.0.1:$(FUSED_PORT)"
	@$(FUSED_CMD)

.PHONY: test-rust
test-rust:
	@echo "[test-rust] Testing Rust host..."
	cd $(RUST_HOST_DIR) && $(CARGO) test

.PHONY: run-rust
run-rust:
	@echo "[run-rust] Starting Rust host (echo pipeline) on $(HC_PORT)..."
	cd $(RUST_HOST_DIR) && $(CARGO) run --release --bin hc -- run --port $(HC_PORT) --pipeline echo

.PHONY: build-frontend
build-frontend:
	@echo "[build-frontend] Installing npm dependencies..."
	cd $(DASHBOARD_DIR) && npm ci
	@echo "[build-frontend] Building dashboard (output: $(DASHBOARD_DEST))..."
	# Render peaks above 2GB (Full GC, then OOM at 2048 on GitHub runners).
	cd $(DASHBOARD_DIR) && NODE_ENV=production NODE_OPTIONS="--max-old-space-size=4096" npm run build:next:prod
	@echo "[build-frontend] Done."

# Byte-compile the backend so a directory-copy deployment (desktop shell, installer
# that copies src/ into place) starts without compiling ~2400 modules on first boot.
# pip already byte-compiles on `pip install`; this covers the copy/zip paths.
# Timestamp-based pyc are used: copying preserves mtime only when the packager says
# so, therefore run this AFTER the copy lands (or use --invalidation-mode
# unchecked-hash when the archive is built before the copy).
.PHONY: precompile
precompile:
	@echo "[precompile] Compiling src/happyclaw (-q -j 0)..."
	$(PYTHON) -m compileall -q -j 0 $(REPO_ROOT)/src/happyclaw
	@echo "[precompile] Done."

# Standalone backend: one directory you can copy to a machine without Python.
# onedir (not onefile) on purpose — onefile re-extracts ~183 MB into %TEMP% on
# every launch (+73 s cold start on the test box). Numbers and caveats:
# docs/perf/backend-cold-start-baseline.md
.PHONY: package-backend
.PHONY: package-dashboard
package-backend: package-dashboard
	@echo "[package-backend] Checking PyInstaller..."
	@$(PACKAGE_PYTHON) -c "import PyInstaller" 2>/dev/null || $(PACKAGE_PYTHON) -m pip install "pyinstaller>=6.11"
	@echo "[package-backend] Building onedir bundle → $(PACKAGE_BACKEND_DIR)/happyclaw ..."
	$(PACKAGE_PYTHON) -m PyInstaller --noconfirm --log-level WARN \
		--distpath "$(PACKAGE_BACKEND_DIR)" \
		--workpath "$(PACKAGE_WORK_DIR)" \
		"$(PACKAGE_ROOT)/scripts/packaging/happyclaw.spec"
	@echo "[package-backend] Verifying the bundle starts and serves ..."
	$(PACKAGE_PYTHON) "$(PACKAGE_ROOT)/scripts/packaging/verify_backend.py" \
		--exe "$(PACKAGE_BACKEND_DIR)/happyclaw/happyclaw.exe" \
		--dashboard-dir "$(PACKAGE_ROOT)/src/happyclaw/dashboard"
	@echo "[package-backend] Done: $(PACKAGE_BACKEND_DIR)/happyclaw"

# Always rebuild the dashboard before packaging: the bundle embeds
# src/happyclaw/dashboard, so a frontend-only change still requires re-packaging.
package-dashboard:
	@echo "[package-dashboard] Building dashboard (no stale reuse) ..."
	$(PACKAGE_PYTHON) "$(PACKAGE_ROOT)/scripts/packaging/build_dashboard.py"

.PHONY: build-wheel
build-wheel:
	@echo "[build-wheel] Generating README.pypi.md (CHANGELOG + README)..."
	@{ cat $(REPO_ROOT)/CHANGELOG.md; echo; cat $(REPO_ROOT)/README.md; } > $(REPO_ROOT)/README.pypi.md
	@cp $(REPO_ROOT)/pyproject.toml $(REPO_ROOT)/pyproject.toml.bak
	@$(PYTHON) -c "from pathlib import Path; p=Path('$(REPO_ROOT)/pyproject.toml'); p.write_text(p.read_text().replace('readme = \"README.md\"', 'readme = \"README.pypi.md\"', 1))"
	@echo "[build-wheel] Cleaning previous build artifacts..."
	rm -rf $(DIST_DIR)/*
	rm -rf $(REPO_ROOT)/build
	@echo "[build-wheel] Building wheel + sdist..."
	@set -e; \
	status=0; \
	if [ -n "$(UV)" ]; then \
		uv build --out-dir $(DIST_DIR) . || status=$$?; \
	else \
		$(PIP) install --quiet build; \
		$(PYTHON) -m build --no-isolation --outdir $(DIST_DIR) . || status=$$?; \
	fi; \
	mv $(REPO_ROOT)/pyproject.toml.bak $(REPO_ROOT)/pyproject.toml; \
	rm -f $(REPO_ROOT)/README.pypi.md; \
	exit $$status
	@echo "[build-wheel] Done. Artifacts in: $(DIST_DIR)/"
	@ls -lh $(DIST_DIR)/

# ─── Publish ─────────────────────────────────────────────────────────────────

.PHONY: publish
publish: build
	@echo "[publish] Uploading to $(PYPI_REPO)..."
	@if ! command -v twine > /dev/null 2>&1; then \
		echo "[publish] twine not found. Installing..."; \
		$(PIP) install --quiet twine; \
	fi
	@_token="$(PYPI_TOKEN)"; \
	if [ -z "$$_token" ]; then \
		echo ""; \
		printf "  PYPI_TOKEN is not set. Enter your PyPI API token (pypi-xxx): "; \
		read -r _token; \
		if [ -z "$$_token" ]; then \
			echo "[publish] No token provided. Aborting."; \
			exit 1; \
		fi; \
	fi; \
	$(if $(UV),uv run,) twine upload \
		$(if $(filter testpypi,$(PYPI_REPO)),--repository testpypi,) \
		--username __token__ --password "$$_token" \
		$(DIST_DIR)/*
	@echo "[publish] Upload complete."

.PHONY: publish-test
publish-test:
	$(MAKE) publish PYPI_REPO=testpypi

# ─── Development ─────────────────────────────────────────────────────────────

.PHONY: dev
dev:
	@echo "[dev] Starting frontend and fused backend dev servers (Ctrl-C to stop both)..."
	@trap 'kill 0' SIGINT; \
	(cd $(DASHBOARD_DIR) && npm run dev:next) & \
	(if [ "$(HAPPYCLAW_HOST)" = "python" ]; then \
		echo "[dev-backend] HAPPYCLAW_HOST=python -> Python host (rollback)"; \
		$(RUN) happyclaw run; \
	else \
		if [ ! -f "$(FUSED_HC)" ]; then (cd $(RUST_HOST_DIR) && $(CARGO) build --release); fi; \
		if [ ! -f "$(LAUNCHER_BIN)" ]; then (cd $(LAUNCHER_DIR) && $(CARGO) build --release); fi; \
		echo "[dev-backend] Rust host + Python sidecar on http://127.0.0.1:$(FUSED_PORT)"; \
		$(FUSED_CMD); \
	fi) & \
	wait

.PHONY: dev-frontend
dev-frontend:
	cd $(DASHBOARD_DIR) && npm run dev:next

.PHONY: dev-backend
dev-backend:
	@if [ "$(HAPPYCLAW_HOST)" = "python" ]; then \
		echo "[dev-backend] HAPPYCLAW_HOST=python -> Python host (rollback)"; \
		$(RUN) happyclaw run; \
	else \
		if [ ! -f "$(FUSED_HC)" ]; then (cd $(RUST_HOST_DIR) && $(CARGO) build --release); fi; \
		if [ ! -f "$(LAUNCHER_BIN)" ]; then (cd $(LAUNCHER_DIR) && $(CARGO) build --release); fi; \
		echo "[dev-backend] Rust host + Python sidecar on http://127.0.0.1:$(FUSED_PORT)"; \
		$(FUSED_CMD); \
	fi

# ─── Online-deps dev (local HappyClaw source + PyPI harness components) ───────────
# Keeps a dedicated .venv-online alongside .venv. HappyClaw itself is installed
# editable (-e) so source edits are live; the harness-* siblings are pulled
# from PyPI (--no-sources ignores the editable local paths in uv.lock).
# Re-run install-online only when a dependency version changes.
VENV_ONLINE := $(REPO_ROOT)/.venv-online
PY_ONLINE   := $(VENV_ONLINE)/bin

.PHONY: install-online
install-online:
	@echo "[install-online] Creating $(VENV_ONLINE) (local HappyClaw + PyPI harness deps)..."
	uv venv $(VENV_ONLINE) --python 3.12
	uv pip install --no-sources --python $(PY_ONLINE)/python -e ".[dev]"
	@echo "[install-online] Done. HappyClaw=editable(local), harness-*=PyPI."

.PHONY: test-online
test-online:
	@echo "[test-online] pytest against $(VENV_ONLINE) (not live)..."
	$(PY_ONLINE)/pytest -m "not live"

.PHONY: run-online
run-online:
	$(PY_ONLINE)/happyclaw run

# ─── Quality (backend) ───────────────────────────────────────────────────────

.PHONY: all
all: format-all lint typecheck test

.PHONY: lint
lint:
	@echo "[lint] Ruff check..."
	$(RUN) ruff check src tests
	@echo "[lint] Ruff format check..."
	$(RUN) ruff format --check src tests

.PHONY: format
format:
	@echo "[format] Ruff fix + format..."
	$(RUN) ruff check --fix src tests
	$(RUN) ruff format src tests

.PHONY: typecheck
typecheck:
	@echo "[typecheck] mypy..."
	$(RUN) mypy src/happyclaw

.PHONY: test
test:
	@echo "[test] pytest (not live, -n $(PYTEST_JOBS))..."
	$(RUN) pytest -n $(PYTEST_JOBS) -m "not live"

.PHONY: test-fast
test-fast:
	@echo "[test-fast] pytest (not live, not slow, -n $(PYTEST_JOBS))..."
	$(RUN) pytest -n $(PYTEST_JOBS) -m "not live and not slow"

.PHONY: test-live
test-live:
	@echo "[test] pytest (live)..."
	$(RUN) pytest -m live

# Fast, change-aware gate for the local pre-commit hook. Runs ruff/mypy (cheap
# and kept full for accuracy) plus only the tests affected by changed files via
# pytest-testmon. The full suite still runs in CI (`make all`); this is local
# feedback only, so a missed cross-module impact is caught there.
.PHONY: precommit
precommit: format-all lint typecheck test-affected

# NOTE: do NOT pass `-m` here — pytest-testmon deactivates its affected-test
# selection whenever a marker expression is present, which would fall back to
# the full suite. Live tests under tests/live/ auto-skip when credentials are
# absent, so running them unscoped is cheap and safe; the CI `make all` gate
# keeps `-m "not live"` for the authoritative full run.
#
# NOTE: testmon detects changes via `git ls-files -m` (worktree vs index), which
# is empty once changes are staged — exactly the pre-commit state — so it would
# silently run zero tests. The patch in conftest.py / tests/support/
# testmon_staged_changes.py redirects detection to `git diff HEAD` (staged +
# unstaged) so the gate actually fires on a commit's changes.
.PHONY: test-affected
test-affected:
	@echo "[test] pytest (testmon: only tests affected by changes)..."
	$(RUN) pytest --testmon

# ─── Quality (frontend) ──────────────────────────────────────────────────────

.PHONY: lint-frontend
lint-frontend:
	@echo "[lint-frontend] ESLint..."
	cd $(DASHBOARD_DIR) && npm run lint
	@echo "[lint-frontend] Prettier check..."
	cd $(DASHBOARD_DIR) && npm run format:check

.PHONY: format-frontend
format-frontend:
	@echo "[format-frontend] Prettier..."
	cd $(DASHBOARD_DIR) && npm run format

.PHONY: typecheck-frontend
typecheck-frontend:
	@echo "[typecheck-frontend] tsc..."
	cd $(DASHBOARD_DIR) && npx tsc -b

# ─── Quality (full stack) ────────────────────────────────────────────────────

.PHONY: lint-all
lint-all: lint lint-frontend

.PHONY: format-all
format-all: format format-frontend

.PHONY: typecheck-all
typecheck-all: typecheck typecheck-frontend

.PHONY: check-all
check-all: lint-all typecheck-all test

# ─── Agentic workflow (OpenHands + Orca shared contract) ─────────────────────
# Single verification + worktree-orchestration layer consumed by autonomous
# agents (OpenHands, Orca-orchestrated CLI agents) and humans alike.
# See docs/agentic-workflow.md and .agents/skills/ for details.

# These scripts use only the Python stdlib; call python directly via PATH to
# avoid uv-run-inside-uv-run overhead and MSYS-path issues with native make.
AGENT_PY   ?= python
AGENT_GATE := $(AGENT_PY) tools/agentic/agent_gate.py
AGENT_ORCH := $(AGENT_PY) tools/agentic/orchestrate.py
SCOPE      ?= all

.PHONY: agent-gate agent-gate-json
agent-gate:
	@echo "[agent-gate] scope=$(SCOPE)"
	$(AGENT_GATE) $(SCOPE)

agent-gate-json:
	$(AGENT_GATE) $(SCOPE) --json

.PHONY: agent-wt-list agent-wt-create agent-wt-remove
agent-wt-list:
	$(AGENT_ORCH) list

agent-wt-create:
	@test -n "$(NAME)" || (echo "NAME is required"; exit 1)
	$(AGENT_ORCH) create $(NAME) $(if $(BASE),--base $(BASE),)

agent-wt-remove:
	@test -n "$(NAME)" || (echo "NAME is required"; exit 1)
	$(AGENT_ORCH) remove $(NAME) $(if $(FORCE),--force,)

.PHONY: agent-bootstrap agent-launch
agent-bootstrap:
	$(AGENT_PY) tools/agentic/bootstrap.py all

agent-launch:
	$(AGENT_PY) tools/agentic/run.py $(if $(TOOL),$(TOOL),openhands)

# ─── Utilities ───────────────────────────────────────────────────────────────

.PHONY: install-hooks
install-hooks:
	@echo "[install-hooks] Setting core.hooksPath=.githooks"
	git config core.hooksPath .githooks
	@chmod +x "$(REPO_ROOT)/.githooks/"* 2>/dev/null || true
	@echo "[install-hooks] Done. Pre-commit will run: make precommit (format-all + lint + typecheck + testmon-scoped tests), dashboard build"
	@echo "[install-hooks] Bypass: SKIP_PRECOMMIT=1 git commit …   or   git commit --no-verify"

.PHONY: install install-dev
install install-dev:
	@echo "[install] Installing Python dev dependencies..."
ifdef UV
	uv sync
else
	$(PIP) install -e ".[dev]"
endif

.PHONY: install-tools
install-tools:
	$(PIP) install --quiet build twine
	@echo "[install-tools] build and twine installed."

.PHONY: clean
clean:
	@echo "[clean] Removing build artifacts..."
	rm -rf $(DIST_DIR)/*
	rm -rf $(DASHBOARD_DIR)/dist
	rm -rf $(REPO_ROOT)/build
	rm -rf $(REPO_ROOT)/*.egg-info
	rm -rf $(REPO_ROOT)/src/*.egg-info
	rm -rf $(REPO_ROOT)/.mypy_cache $(REPO_ROOT)/.ruff_cache $(REPO_ROOT)/.pytest_cache
	rm -rf $(REPO_ROOT)/htmlcov
	find $(REPO_ROOT)/src -type d -name __pycache__ -exec rm -rf {} + 2>/dev/null || true
	@echo "[clean] Done."

.PHONY: clean-online
clean-online:
	@echo "[clean-online] Removing $(VENV_ONLINE)..."
	rm -rf $(VENV_ONLINE)
	@echo "[clean-online] Done."

.PHONY: version
version:
	@$(PYTHON) -c "import pathlib, re; t = pathlib.Path('pyproject.toml').read_text(); m = re.search(r'^version\\s*=\\s*\"([^\"]+)\"', t, re.M); print(m.group(1) if m else 'unknown')"
