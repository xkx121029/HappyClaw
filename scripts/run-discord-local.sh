#!/usr/bin/env bash
# Run HappyClaw against the sibling gateway source for local development.
set -euo pipefail
cd "$(dirname "$0")/.."
bridge_dir="$(cd ../happyclaw-gateway && pwd)"
if [[ ! -x .venv/bin/python ]]; then
  echo "Create the HappyClaw development environment first: uv sync --extra dev" >&2
  exit 1
fi
if ! .venv/bin/python - "$bridge_dir" <<'PY'
import sys
from pathlib import Path

try:
    import happyclaw_gateway
    expected = Path(sys.argv[1]) / "src/happyclaw_gateway/__init__.py"
    sys.exit(Path(happyclaw_gateway.__file__).resolve() != expected.resolve())
except ImportError:
    sys.exit(1)
PY
then
  uv pip install --python .venv/bin/python --no-deps --editable "$bridge_dir"
fi
# A normal uv run would replace the editable gateway with the locked PyPI release.
exec uv run --no-sync happyclaw run "$@"
