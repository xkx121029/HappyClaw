"""Docker entrypoint: password policy + setup-wizard fallback (no silent admin swap)."""

from __future__ import annotations

import os
import platform
import re
import shutil
import subprocess
from pathlib import Path

import pytest

from happyclaw.infra.errors import HappyClawError
from happyclaw.infra.setup.password_file import read_password
from happyclaw.infra.users.password import _COMMON_PASSWORDS, validate_password_policy

posix_only = pytest.mark.skipif(os.name != "posix", reason="bash entrypoint helpers")
# Same tests, but runnable anywhere a *working* bash is on PATH (e.g. Git Bash on Windows).


def _bash_works(path: str) -> bool:
    # System32\bash.exe is the WSL launcher: it sits on PATH even when WSL has
    # no usable distro (missing VHDX, no install), so probe before trusting it.
    try:
        return subprocess.run([path, "-c", "true"], capture_output=True, timeout=15).returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def _find_working_bash() -> str | None:
    candidates = [shutil.which("bash")]
    if os.name == "nt":
        try:
            listed = subprocess.run(
                ["where", "bash"], capture_output=True, text=True, timeout=15
            ).stdout.split()
            candidates.extend(listed)
        except (OSError, subprocess.TimeoutExpired):
            pass
    for exe in candidates:
        if exe and _bash_works(exe):
            return exe
    return None


bash_exe = _find_working_bash()
bash_only = pytest.mark.skipif(bash_exe is None, reason="requires a working bash shell")

REPO = Path(__file__).resolve().parents[2]
ENTRYPOINT = REPO / "docker" / "docker-entrypoint.sh"


def _bash_path(path: Path) -> str:
    """Path bash can open. Git Bash does not treat ``C:\\...`` as a filesystem path."""
    posix = path.resolve().as_posix()
    if os.name == "nt" and len(posix) >= 3 and posix[1] == ":":
        return f"/{posix[0].lower()}{posix[2:]}"
    return posix


def _source_helpers() -> str:
    return f'HAPPYCLAW_ENTRYPOINT_LIB=1; source "{_bash_path(ENTRYPOINT)}"'


def _bash(script: str, *, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    # A bare "bash" on Windows is CreateProcess's System32\bash.exe (the WSL
    # launcher), which is found before Git Bash on PATH. which() searches PATH.
    if bash_exe is None:
        raise RuntimeError("bash is not on PATH")
    merged = os.environ.copy()
    if env:
        merged.update(env)
    return subprocess.run(
        [bash_exe, "-c", script],
        check=False,
        capture_output=True,
        encoding="utf-8",
        errors="replace",
        env=merged,
        timeout=15,
    )


@posix_only
def test_entrypoint_common_passwords_match_python() -> None:
    text = ENTRYPOINT.read_text(encoding="utf-8")
    match = re.search(r'^_HAPPYCLAW_COMMON_PASSWORDS="([^"]+)"$', text, re.MULTILINE)
    assert match, "entrypoint must declare _HAPPYCLAW_COMMON_PASSWORDS"
    shell_set = set(match.group(1).split())
    assert shell_set == set(_COMMON_PASSWORDS)


_VALID_PASSWORDS = (
    "Str0ngPass!",
    "WizardPass1",
    "GoodPass1",
    "abcdefgh1",
    "A1b2c3d4",
    "MyHappyClaw2026",
)

_INVALID_PASSWORDS = (
    "",
    "Ab1",
    "short1A",
    "abcdefgh",
    "ABCDEFGH",
    "12345678",
    "87654321",
    "password",
    "password1",
    "password12",
    "password123",
    "123456789",
    "qwerty123",
    "admin123",
    "welcome1",
    "letmein1",
    "changeme1",
    "happyclaw123",
    "abc12345",
    "iloveyou1",
    "HappyClaw123",
    "ADMIN123",
    "PASSWORD1",
    "Welcome1",
)


@posix_only
@pytest.mark.parametrize("password", _VALID_PASSWORDS)
def test_entrypoint_accepts_passwords_that_meet_policy(password: str) -> None:
    validate_password_policy(password)
    result = _bash(_source_helpers() + f"\nhappyclaw_validate_password {password!r}\n")
    assert result.returncode == 0, result.stderr


@posix_only
@pytest.mark.parametrize("password", _INVALID_PASSWORDS)
def test_entrypoint_rejects_passwords_that_miss_policy(password: str) -> None:
    if password:
        with pytest.raises(HappyClawError):
            validate_password_policy(password)
    result = _bash(_source_helpers() + f"\nhappyclaw_validate_password {password!r}\n")
    assert result.returncode != 0
    assert result.stderr.strip()


@posix_only
def test_seed_wizard_password_writes_volume_and_home_link(tmp_path: Path) -> None:
    home = tmp_path / "data"
    happyclaw_home = home / ".happyclaw"
    home.mkdir()
    script = _source_helpers() + "\nhappyclaw_seed_wizard_password\nhappyclaw_write_setup_hint\n"
    result = _bash(
        script,
        env={
            "HOME": str(home),
            "HAPPYCLAW_HOME": str(happyclaw_home),
            "PORT": "8088",
        },
    )
    assert result.returncode == 0, result.stderr
    wizard = happyclaw_home / "happyclaw-login.txt"
    assert wizard.is_file()
    pw = wizard.read_text(encoding="utf-8").strip()
    assert pw
    assert read_password(home) == pw
    hint = (happyclaw_home / "credential.txt").read_text(encoding="utf-8")
    assert "Setup Required" in hint
    assert pw in hint
    assert "Username:" not in hint


@posix_only
def test_entrypoint_does_not_retry_init_with_random_admin() -> None:
    text = ENTRYPOINT.read_text(encoding="utf-8")
    assert "改用随机密码重试" not in text
    assert "happyclaw_start_setup_wizard" in text
    assert "不自动创建管理员" in text


def _run_first_boot(
    tmp_path: Path,
    *,
    password: str | None,
    run_init: str = "",
    args: str = "true",
) -> tuple[subprocess.CompletedProcess[str], Path]:
    home = tmp_path / "data"
    happyclaw_home = home / ".happyclaw"
    home.mkdir(exist_ok=True)
    stub = (
        run_init
        or """
happyclaw_run_init() {
  printf '%s' "$1" > "$HAPPYCLAW_HOME/init-password.txt"
  : > "$2"
  return 0
}
"""
    )
    env = {
        "HOME": str(home),
        "HAPPYCLAW_HOME": str(happyclaw_home),
        "PORT": "8088",
        "HAPPYCLAW_ADMIN_USERNAME": "admin",
        "HAPPYCLAW_DEFAULT_PASSWORD": "" if password is None else password,
    }
    script = _source_helpers() + "\n" + stub + f"\nhappyclaw_entrypoint_main {args}\n"
    return _bash(script, env=env), happyclaw_home


@posix_only
@pytest.mark.parametrize("password", _VALID_PASSWORDS)
def test_first_boot_valid_password_creates_admin(tmp_path: Path, password: str) -> None:
    result, happyclaw_home = _run_first_boot(tmp_path, password=password)
    assert result.returncode == 0, result.stderr + result.stdout
    assert (happyclaw_home / "init-password.txt").read_text(encoding="utf-8") == password
    cred = (happyclaw_home / "credential.txt").read_text(encoding="utf-8")
    assert "HappyClaw Login Credential" in cred
    assert f"Password: {password}" in cred
    assert "Username: admin" in cred
    assert not (happyclaw_home / "happyclaw-login.txt").exists()


@posix_only
@pytest.mark.parametrize(
    "password",
    [
        None,
        "",
        "Ab1",
        "abcdefgh",
        "12345678",
        "password1",
        "HappyClaw123",
        "ADMIN123",
    ],
)
def test_first_boot_invalid_or_missing_password_starts_wizard(
    tmp_path: Path, password: str | None
) -> None:
    result, happyclaw_home = _run_first_boot(tmp_path, password=password)
    assert result.returncode == 0, result.stderr + result.stdout
    assert not (happyclaw_home / "init-password.txt").exists()
    wizard = happyclaw_home / "happyclaw-login.txt"
    assert wizard.is_file()
    hint = (happyclaw_home / "credential.txt").read_text(encoding="utf-8")
    assert "Setup Required" in hint
    assert "Username:" not in hint
    if password:
        assert "未通过密码策略" in result.stdout
    else:
        assert "未设置 HAPPYCLAW_DEFAULT_PASSWORD" in result.stdout


@posix_only
def test_first_boot_init_policy_rejection_falls_back_to_wizard(tmp_path: Path) -> None:
    result, happyclaw_home = _run_first_boot(
        tmp_path,
        password="GoodPass1",
        run_init="""
happyclaw_run_init() {
  printf '%s\\n' "Error: password is too common" > "$2"
  return 1
}
""",
    )
    assert result.returncode == 0, result.stderr + result.stdout
    assert "改为启动设置向导" in result.stdout
    assert (happyclaw_home / "happyclaw-login.txt").is_file()
    assert "Setup Required" in (happyclaw_home / "credential.txt").read_text(encoding="utf-8")


@posix_only
def test_first_boot_non_policy_init_failure_exits(tmp_path: Path) -> None:
    result, happyclaw_home = _run_first_boot(
        tmp_path,
        password="GoodPass1",
        run_init="""
happyclaw_run_init() {
  printf '%s\\n' "database is locked" > "$2"
  return 1
}
""",
    )
    assert result.returncode != 0
    assert "不是密码策略问题" in result.stderr
    assert not (happyclaw_home / "happyclaw-login.txt").exists()


@posix_only
def test_existing_db_skips_password_init(tmp_path: Path) -> None:
    home = tmp_path / "data"
    happyclaw_home = home / ".happyclaw"
    happyclaw_home.mkdir(parents=True)
    (happyclaw_home / "happyclaw.db").write_text("stub", encoding="utf-8")
    result, _ = _run_first_boot(tmp_path, password="GoodPass1")
    assert result.returncode == 0, result.stderr + result.stdout
    assert not (happyclaw_home / "init-password.txt").exists()


@posix_only
def test_random_wizard_password_meets_policy() -> None:
    script = (
        _source_helpers()
        + """
pw="$(happyclaw_random_password)"
printf '%s\\n' "$pw"
happyclaw_validate_password "$pw"
"""
    )
    result = _bash(script)
    assert result.returncode == 0, result.stderr
    pw = result.stdout.strip()
    assert pw
    validate_password_policy(pw)


# ---------------------------------------------------------------------------
# Init guard across restarts (issue #1866). PostgreSQL / external backends
# never create ``happyclaw.db`` in the data volume, so "already bootstrapped"
# must be tracked with a backend-agnostic marker written by the entrypoint
# after a successful ``happyclaw init``.
# ---------------------------------------------------------------------------

_STUB_HAPPYCLAW = r"""#!/bin/sh
# POSIX sh, not `#!/usr/bin/env bash`: on Windows the latter resolves `bash`
# through PATH and can pick System32\bash.exe (the WSL launcher) before a
# msys/Git Bash, which fails with a WSL MountDisk error. The stub body is
# POSIX-sh compatible on Linux CI, Git Bash, and msys64 alike.
printf '%s\n' "$*" >> "$HAPPYCLAW_STUB_LOG"
if [ "$1" = "init" ]; then
    if [ "${HAPPYCLAW_STUB_INIT_FAIL:-0}" = "1" ]; then
        echo "unexpected database error" >&2
        exit 1
    fi
    if [ "${HAPPYCLAW_STUB_INIT_ALREADY_EXISTS:-0}" = "1" ]; then
        printf "  admin user 'happyclaw' already exists, skipping.\n"
    fi
fi
exit 0
"""


def _init_marker(tmp_path: Path) -> Path:
    return tmp_path / "data" / ".happyclaw" / ".initialized"


def _run_entrypoint(
    tmp_path: Path,
    *,
    extra_env: dict[str, str] | None = None,
    args: tuple[str, ...] = (),
) -> tuple[subprocess.CompletedProcess[str], list[str]]:
    """Run the real entrypoint with a stub ``happyclaw`` on PATH; return (result, happyclaw argv lines)."""
    assert bash_exe is not None
    home = tmp_path / "data"
    stub_dir = tmp_path / "stub-bin"
    stub_dir.mkdir(exist_ok=True)
    stub = stub_dir / "happyclaw"
    if not stub.exists():
        stub.write_text(_STUB_HAPPYCLAW, encoding="utf-8", newline="\n")
        stub.chmod(0o755)
    log = tmp_path / "happyclaw-calls.log"
    log.write_text("", encoding="utf-8")
    env = os.environ.copy()
    env.update(
        {
            "HOME": str(home),
            "HAPPYCLAW_HOME": str(home / ".happyclaw"),
            "PATH": str(stub_dir) + os.pathsep + env.get("PATH", ""),
            "HAPPYCLAW_STUB_LOG": str(log),
            "HAPPYCLAW_DEFAULT_PASSWORD": "Str0ngPass1",
            "HAPPYCLAW_PORT": "8088",
        }
    )
    if extra_env:
        env.update(extra_env)
    result = subprocess.run(
        [bash_exe, str(ENTRYPOINT), *args],
        check=False,
        capture_output=True,
        encoding="utf-8",
        errors="replace",
        env=env,
        timeout=60,
    )
    calls = [line for line in log.read_text(encoding="utf-8").splitlines() if line.strip()]
    return result, calls


@bash_only
def test_entrypoint_restart_skips_init_for_external_db(tmp_path: Path) -> None:
    """Issue #1866: with PostgreSQL there is no happyclaw.db; a restart must not re-run init."""
    pg_env = {
        "HAPPYCLAW_DATABASE_DRIVER": "postgresql",
        "HAPPYCLAW_DATABASE_URL": "postgresql://happyclaw:happyclaw@postgres:5432/happyclaw",
    }
    first, calls = _run_entrypoint(tmp_path, extra_env=pg_env)
    assert first.returncode == 0, first.stderr
    assert any(call.startswith("init ") for call in calls), calls
    assert any(call.startswith("run --host") for call in calls), calls
    assert not (tmp_path / "data" / ".happyclaw" / "happyclaw.db").exists()
    assert _init_marker(tmp_path).is_file(), first.stdout

    second, calls = _run_entrypoint(tmp_path, extra_env=pg_env)
    assert second.returncode == 0, second.stderr
    assert not any(call.startswith("init") for call in calls), calls
    assert any(call.startswith("run --host") for call in calls), calls


@bash_only
def test_entrypoint_sqlite_install_skips_init_without_marker(tmp_path: Path) -> None:
    """Backward compat: an existing happyclaw.db still short-circuits the guard."""
    happyclaw_home = tmp_path / "data" / ".happyclaw"
    happyclaw_home.mkdir(parents=True)
    (happyclaw_home / "happyclaw.db").write_text("", encoding="utf-8")

    result, calls = _run_entrypoint(tmp_path)
    assert result.returncode == 0, result.stderr
    assert not any(call.startswith("init") for call in calls), calls
    assert any(call.startswith("run --host") for call in calls), calls


@bash_only
def test_entrypoint_adopts_existing_admin_without_rewriting_credentials(tmp_path: Path) -> None:
    """Upgrade path: init now no-ops on an already-bootstrapped DB; the credential card must survive."""
    happyclaw_home = tmp_path / "data" / ".happyclaw"
    happyclaw_home.mkdir(parents=True)
    credential = happyclaw_home / "credential.txt"
    credential.write_text("ORIGINAL CREDENTIALS\n", encoding="utf-8")

    result, _ = _run_entrypoint(tmp_path, extra_env={"HAPPYCLAW_STUB_INIT_ALREADY_EXISTS": "1"})
    assert result.returncode == 0, result.stderr
    assert credential.read_text(encoding="utf-8") == "ORIGINAL CREDENTIALS\n"
    assert _init_marker(tmp_path).is_file()

    second, calls = _run_entrypoint(tmp_path)
    assert second.returncode == 0, second.stderr
    assert not any(call.startswith("init") for call in calls), calls


@bash_only
def test_entrypoint_init_failure_leaves_no_marker_and_retries_next_boot(tmp_path: Path) -> None:
    first, _ = _run_entrypoint(tmp_path, extra_env={"HAPPYCLAW_STUB_INIT_FAIL": "1"})
    assert first.returncode == 1, first.stdout
    assert not _init_marker(tmp_path).exists()

    second, calls = _run_entrypoint(tmp_path)
    assert second.returncode == 0, second.stderr
    assert any(call.startswith("init ") for call in calls), calls


def _df_stub(size: int) -> str:
    """Shell function so the warning logic does not depend on an executable ``df`` on PATH."""
    return f"df() {{ printf '%s\\n' size {size}; }}\n"


@bash_only
def test_entrypoint_warns_when_desktop_shm_is_default(tmp_path: Path) -> None:
    conf = tmp_path / "happyclaw-desktop"
    conf.mkdir()
    script = (
        _source_helpers()
        + "\n"
        + _df_stub(67108864)
        + f'happyclaw_warn_small_shm "{_bash_path(conf)}"\n'
    )
    result = _bash(script)
    assert result.returncode == 0, result.stderr
    assert "--shm-size=1g" in result.stderr
    assert "64MB" in result.stderr


@bash_only
def test_entrypoint_stays_quiet_when_shm_is_enough(tmp_path: Path) -> None:
    conf = tmp_path / "happyclaw-desktop"
    conf.mkdir()
    missing = tmp_path / "missing"
    script = (
        _source_helpers()
        + "\n"
        + _df_stub(1073741824)
        + f'happyclaw_warn_small_shm "{_bash_path(conf)}"\n'
        + f'happyclaw_warn_small_shm "{_bash_path(missing)}"\n'
    )
    result = _bash(script)
    assert result.returncode == 0, result.stderr
    assert "shm" not in result.stderr


@bash_only
def test_entrypoint_arm_prepare_skips_non_arm() -> None:
    script = (
        _source_helpers()
        + "\nunset OPENBLAS_CORETYPE\n"
        + 'happyclaw_prepare_arm_runtime\nprintf "%s" "${OPENBLAS_CORETYPE:-}"\n'
    )
    result = _bash(script)
    if platform.machine().lower() in {"aarch64", "arm64"}:
        assert result.returncode == 0, result.stderr
        assert result.stdout == "ARMV8"
        return
    assert result.returncode == 0, result.stderr
    assert result.stdout == ""


def test_init_skip_message_couples_entrypoint_and_init_command() -> None:
    """The entrypoint greps init output for this message — keep both sides in sync."""
    marker_text = "already exists, skipping"
    assert marker_text in ENTRYPOINT.read_text(encoding="utf-8")
    init_cmd = REPO / "src" / "happyclaw" / "cli" / "commands" / "init.py"
    assert marker_text in init_cmd.read_text(encoding="utf-8")
