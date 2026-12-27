"""Build pipeline for DSH bundles: Node, npm deps, TypeScript, native modules.

The DSH market installs a tarball; many bundles still need a package-manager
install, a TypeScript build, or a native addon rebuild before Node can import
them. This module owns that pipeline and reports every failure as a stable code
so the UI can explain *why* a plugin is not ready instead of showing a broken
mount.

Order (each stage can stop the pipeline):

    resolve-node -> dependencies -> native -> build -> probe

``ensure_plugin_ready`` is idempotent: a successful ``build.json`` whose
fingerprint still matches short-circuits the whole pipeline. A per-bundle lock
file prevents two installs/startups from building the same directory at once.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from happyclaw.infra.agents.plugins.constants import DSH_DEP_INSTALL_TIMEOUT_SECONDS
from happyclaw.infra.agents.plugins.node_deps import (
    _install_dsh_dependencies,
    _node_declared_gaps,
    _node_range_satisfied,
    _node_version_tuple,
    _probe_dsh_entry,
)
from happyclaw.infra.utils.json_file import JsonFileCorruptError, read_json_object

BUILD_LOCK_NAME = ".happyclaw-build.lock"
BUILD_RECORD_NAME = "build.json"
BUILD_LOCK_WAIT_SECONDS = 300.0
BUILD_LOCK_STALE_SECONDS = 1800.0
BUILD_TIMEOUT_SECONDS = 600.0

NODE_MISSING = "TOOL_RUNTIME_NODE_MISSING"
ENGINE_UNSATISFIED = "TOOL_RUNTIME_ENGINE_UNSATISFIED"
PACKAGE_MISSING = "DSH_BUILD_PACKAGE_MISSING"
BUILD_LOCKED = "DSH_BUILD_LOCKED"
BUILD_FAILED = "DSH_BUILD_FAILED"
BUILD_TIMEOUT = "DSH_BUILD_TIMEOUT"
BUILD_TOOL_MISSING = "DSH_BUILD_TOOL_MISSING"
BUILD_ENTRY_MISSING = "DSH_BUILD_ENTRY_MISSING"
NATIVE_BUILD_FAILED = "NATIVE_BUILD_FAILED"
NATIVE_TOOLCHAIN_MISSING = "NATIVE_TOOLCHAIN_MISSING"
PROBE_FAILED = "DSH_PROBE_FAILED"

_NATIVE_HINTS = (
    "bindings",
    "ffi-napi",
    "node-gyp-build",
    "sharp",
    "canvas",
    "better-sqlite3",
    "lmdb",
    "node-pty",
    "usb",
    "serialport",
)
_NATIVE_TOOLCHAIN_RE = (
    "gyp ERR!",
    "node-gyp",
    "MSBuild",
    "Could not find any Visual Studio",
    "Python is not set",
)


class BuildLockError(RuntimeError):
    """Another process is building this bundle."""


def _happyclaw_home() -> Path:
    raw = os.environ.get("HAPPYCLAW_HOME", "").strip()
    return Path(raw).expanduser() if raw else Path.home() / ".happyclaw"


def _run(
    argv: list[str],
    *,
    cwd: Path,
    timeout: float,
    env: dict[str, str] | None = None,
    on_output: Any = None,
) -> tuple[int, str, bool]:
    environment = os.environ.copy()
    environment.update({"NO_COLOR": "1", "npm_config_audit": "false", "CI": "1"})
    registry = os.environ.get("HAPPYCLAW_DSH_NPM_REGISTRY", "").strip()
    if registry:
        environment["npm_config_registry"] = registry
    if env:
        environment.update(env)
    if os.name == "nt":
        executable = argv[0].lower()
        if executable.endswith((".cmd", ".bat")):
            argv = ["cmd.exe", "/c", *argv]
    try:
        process = subprocess.Popen(  # noqa: S603 - fixed argv, user-initiated build
            argv,
            cwd=str(cwd),
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            encoding="utf-8",
            errors="replace",
            env=environment,
        )
    except OSError as exc:
        return 127, f"cannot start {argv[0]}: {exc}", False
    output: list[str] = []

    def pump() -> None:
        assert process.stdout is not None
        for line in process.stdout:
            text = line.strip()
            if not text:
                continue
            output.append(text[-400:])
            del output[:-60]
            if on_output is not None:
                on_output(text)

    reader = threading.Thread(target=pump, daemon=True, name="dsh-build-output")
    reader.start()
    try:
        code = process.wait(timeout=timeout)
        timed_out = False
    except subprocess.TimeoutExpired:
        process.kill()
        code = -1
        timed_out = True
    reader.join(timeout=5)
    tail = "\n".join(output[-20:])
    if timed_out:
        return -1, tail, True
    return code, tail, False


def _node_version(path: str) -> str | None:
    try:
        completed = subprocess.run(  # noqa: S603 - fixed argv
            [path, "--version"],
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    text = (completed.stdout or completed.stderr or "").strip()
    return text.lstrip("v") if _node_version_tuple(text) else None


def resolve_node() -> dict[str, Any]:
    """Pick a Node executable: managed dir, explicit env, then ``PATH``."""

    candidates: list[tuple[str, str]] = []
    explicit = os.environ.get("HAPPYCLAW_NODE_BINARY", "").strip()
    if explicit:
        candidates.append((explicit, "env"))
    managed_root = _happyclaw_home() / "tools" / "node"
    if managed_root.is_dir():
        for version_dir in sorted(managed_root.iterdir(), reverse=True):
            if not version_dir.is_dir():
                continue
            for name in ("bin/node", "bin/node.exe", "node.exe", "node"):
                candidate = version_dir / name
                if candidate.is_file():
                    candidates.append((str(candidate), "managed"))
                    break
    found = shutil.which("node") or shutil.which("node.exe")
    if found:
        candidates.append((found, "path"))
    for path, source in candidates:
        version = _node_version(path)
        if version:
            return {"path": path, "version": version, "source": source}
    return {"path": None, "version": None, "source": None}


def _manager() -> tuple[str, str] | None:
    pnpm = shutil.which("pnpm")
    if pnpm:
        return "pnpm", pnpm
    npm = shutil.which("npm")
    if npm:
        return "npm", npm
    return None


def _manager_argv(manager: str, path: str, args: list[str]) -> list[str]:
    if manager == "pnpm":
        return [path, *args]
    return [path, *args, "--no-audit", "--no-fund", "--loglevel=error"]


def _native_packages(slot: Path, package: dict[str, Any]) -> list[str]:
    names: set[str] = set()
    for section in ("dependencies", "optionalDependencies"):
        block = package.get(section)
        if isinstance(block, dict):
            for name in block:
                if any(hint in str(name) for hint in _NATIVE_HINTS):
                    names.add(str(name))
    node_modules = slot / "node_modules"
    if node_modules.is_dir():
        for name in list(names):
            package_dir = node_modules / name
            if package_dir.is_dir() and any(package_dir.rglob("*.node")):
                names.discard(name)
    return sorted(names)


def _entry_rel(package: dict[str, Any]) -> str:
    main = package.get("main")
    if isinstance(main, str) and main.strip():
        return main.strip().lstrip("./")
    return "index.js"


def _needs_build(slot: Path, package: dict[str, Any], entry: str) -> bool:
    scripts = package.get("scripts")
    if isinstance(scripts, dict) and str(scripts.get("build") or "").strip():
        return True
    if entry.endswith((".ts", ".tsx", ".mts", ".cts")):
        return True
    return (slot / "tsconfig.json").is_file() and (slot / entry).suffix in ("", ".js") and not (
        slot / entry
    ).is_file()


def _fingerprint(slot: Path, package: dict[str, Any], node_version: str | None) -> str:
    parts: list[str] = [str(node_version or ""), json.dumps(package, sort_keys=True, default=str)]
    for name in ("package-lock.json", "pnpm-lock.yaml", "yarn.lock", "tsconfig.json"):
        path = slot / name
        if path.is_file():
            stat = path.stat()
            parts.append(f"{name}:{stat.st_size}:{int(stat.st_mtime)}")
    entry = slot / _entry_rel(package)
    if entry.is_file():
        stat = entry.stat()
        parts.append(f"entry:{stat.st_size}:{int(stat.st_mtime)}")
    for directory in ("src", "lib"):
        target = slot / directory
        if not target.is_dir():
            continue
        newest = max((item.stat().st_mtime for item in target.rglob("*") if item.is_file()), default=0)
        parts.append(f"{directory}:{int(newest)}")
    return hashlib.sha1("|".join(parts).encode("utf-8")).hexdigest()  # noqa: S324


@dataclass
class PluginBuildResult:
    ok: bool
    code: str | None = None
    stage: str = ""
    message: str = ""
    node: dict[str, Any] = field(default_factory=dict)
    dependency: dict[str, Any] | None = None
    native: dict[str, Any] | None = None
    build: dict[str, Any] | None = None
    probe: dict[str, Any] | None = None
    duration_ms: float = 0.0
    cached: bool = False

    def to_dict(self) -> dict[str, Any]:
        return {
            "ok": self.ok,
            "code": self.code,
            "stage": self.stage,
            "message": self.message,
            "node": self.node,
            "dependency": self.dependency,
            "native": self.native,
            "build": self.build,
            "probe": self.probe,
            "duration_ms": self.duration_ms,
            "cached": self.cached,
        }


@contextmanager
def _build_lock(slot: Path) -> Iterator[None]:
    path = slot / BUILD_LOCK_NAME
    deadline = time.monotonic() + BUILD_LOCK_WAIT_SECONDS
    while True:
        try:
            handle = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
            os.write(handle, str(os.getpid()).encode("ascii"))
            os.close(handle)
            break
        except FileExistsError:
            try:
                stale = time.time() - path.stat().st_mtime > BUILD_LOCK_STALE_SECONDS
            except OSError:
                stale = True
            if stale:
                path.unlink(missing_ok=True)
                continue
            if time.monotonic() >= deadline:
                raise BuildLockError(str(path)) from None
            time.sleep(0.5)
    try:
        yield
    finally:
        path.unlink(missing_ok=True)


def _read_record(slot: Path) -> dict[str, Any] | None:
    try:
        value = read_json_object(slot / BUILD_RECORD_NAME)
    except JsonFileCorruptError:
        return None
    return value if isinstance(value, dict) else None


def _write_record(slot: Path, payload: dict[str, Any]) -> None:
    try:
        temp = (slot / BUILD_RECORD_NAME).with_suffix(".json.tmp")
        temp.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
        temp.replace(slot / BUILD_RECORD_NAME)
    except OSError:
        pass


def ensure_plugin_ready(
    plugin_dir: Path | str,
    *,
    force: bool = False,
    skip_install: bool = False,
    on_output: Any = None,
) -> PluginBuildResult:
    """Make one bundle importable; never raises for build failures."""

    slot = Path(plugin_dir)
    started = time.monotonic()
    try:
        package = read_json_object(slot / "package.json") or {}
    except JsonFileCorruptError as exc:
        return PluginBuildResult(False, PACKAGE_MISSING, "package", f"package.json 无法解析：{exc.detail}")
    if not package:
        return PluginBuildResult(False, PACKAGE_MISSING, "package", "缺少 package.json")

    node = resolve_node()
    node_path = node.get("path")
    node_version = node.get("version")
    if not node_path:
        return PluginBuildResult(False, NODE_MISSING, "node", "找不到 Node 可执行文件", node=node)

    engines = package.get("engines")
    if isinstance(engines, dict):
        constraint = engines.get("node")
        if isinstance(constraint, str) and constraint.strip():
            satisfied = _node_range_satisfied(str(node_version or ""), constraint)
            if satisfied is False:
                return PluginBuildResult(
                    False,
                    ENGINE_UNSATISFIED,
                    "engine",
                    f"宿主 Node {node_version} 不满足 engines.node {constraint.strip()}",
                    node=node,
                )

    entry = _entry_rel(package)
    build_needed = _needs_build(slot, package, entry)
    native_names = _native_packages(slot, package)
    fingerprint = _fingerprint(slot, package, str(node_version or ""))

    def save(result: PluginBuildResult) -> PluginBuildResult:
        """Write the record with a fingerprint computed *after* the pipeline.

        The install step may create a lockfile and the build step creates
        ``dist``; fingerprinting before them would guarantee a cache miss on the
        next start.
        """

        try:
            final_package = read_json_object(slot / "package.json") or package
        except JsonFileCorruptError:
            final_package = package
        _write_record(
            slot,
            {
                **result.to_dict(),
                "fingerprint": _fingerprint(slot, final_package, str(node_version or "")),
            },
        )
        return result

    if not force:
        record = _read_record(slot)
        if (
            record
            and record.get("ok") is True
            and record.get("fingerprint") == fingerprint
            and (slot / entry).is_file()
            and not _node_declared_gaps(slot, package)
        ):
            return PluginBuildResult(
                True,
                None,
                "cache",
                "构建记录命中缓存",
                node=node,
                cached=True,
                duration_ms=round((time.monotonic() - started) * 1000, 1),
            )

    try:
        with _build_lock(slot):
            dependency: dict[str, Any] | None = None
            if not skip_install:
                dependency = _install_dsh_dependencies(
                    slot,
                    package,
                    on_output=on_output,
                    include_dev=bool(build_needed or native_names),
                )
                if dependency.get("status") == "failed":
                    result = PluginBuildResult(
                        False,
                        str(dependency.get("code") or "DSH_DEP_INSTALL_FAILED"),
                        "dependencies",
                        str(dependency.get("message") or "依赖安装失败"),
                        node=node,
                        dependency=dependency,
                        duration_ms=round((time.monotonic() - started) * 1000, 1),
                    )
                    save(result)
                    return result

            native: dict[str, Any] | None = None
            if native_names:
                native = _prepare_native(slot, native_names, on_output=on_output)
                if not native["ok"]:
                    result = PluginBuildResult(
                        False,
                        str(native["code"]),
                        "native",
                        str(native["message"]),
                        node=node,
                        dependency=dependency,
                        native=native,
                        duration_ms=round((time.monotonic() - started) * 1000, 1),
                    )
                    save(result)
                    return result

            build: dict[str, Any] | None = None
            if build_needed or not (slot / entry).is_file():
                build = _build_bundle(slot, package, entry, on_output=on_output)
                if not build["ok"]:
                    result = PluginBuildResult(
                        False,
                        str(build["code"]),
                        "build",
                        str(build["message"]),
                        node=node,
                        dependency=dependency,
                        native=native,
                        build=build,
                        duration_ms=round((time.monotonic() - started) * 1000, 1),
                    )
                    save(result)
                    return result

            if not (slot / entry).is_file():
                result = PluginBuildResult(
                    False,
                    BUILD_ENTRY_MISSING,
                    "build",
                    f"构建完成但入口不存在：{entry}",
                    node=node,
                    dependency=dependency,
                    native=native,
                    build=build,
                    duration_ms=round((time.monotonic() - started) * 1000, 1),
                )
                save(result)
                return result

            probe = _probe_dsh_entry(slot, entry, node=str(node_path))
            probe_ok = bool(probe.get("ok"))
            result = PluginBuildResult(
                probe_ok,
                None if probe_ok else str(probe.get("code") or PROBE_FAILED),
                "probe" if probe_ok else "probe",
                "运行时加载成功" if probe_ok else str(probe.get("message") or "入口加载失败"),
                node=node,
                dependency=dependency,
                native=native,
                build=build,
                probe=probe,
                duration_ms=round((time.monotonic() - started) * 1000, 1),
            )
            save(result)
            return result
    except BuildLockError:
        return PluginBuildResult(
            False,
            BUILD_LOCKED,
            "lock",
            "另一个进程正在构建这个插件",
            node=node,
            duration_ms=round((time.monotonic() - started) * 1000, 1),
        )


def _prepare_native(slot: Path, names: list[str], *, on_output: Any = None) -> dict[str, Any]:
    """Rebuild native addons; prebuilt downloads are allowed."""

    manager = _manager()
    if manager is None:
        return {
            "ok": False,
            "code": NATIVE_TOOLCHAIN_MISSING,
            "message": "需要重建原生模块，但找不到 pnpm/npm",
            "packages": names,
        }
    name, path = manager
    argv = _manager_argv(name, path, ["rebuild"])
    code, output, timed_out = _run(
        argv,
        cwd=slot,
        timeout=DSH_DEP_INSTALL_TIMEOUT_SECONDS,
        on_output=on_output,
    )
    if timed_out:
        return {"ok": False, "code": NATIVE_BUILD_FAILED, "message": "原生模块重建超时", "packages": names}
    if code != 0:
        toolchain = any(marker in output for marker in _NATIVE_TOOLCHAIN_RE)
        return {
            "ok": False,
            "code": NATIVE_TOOLCHAIN_MISSING if toolchain else NATIVE_BUILD_FAILED,
            "message": "原生模块重建失败；缺少编译工具链" if toolchain else "原生模块重建失败",
            "packages": names,
            "output_tail": output,
        }
    still = _native_packages(slot, {"dependencies": dict.fromkeys(names, "*")})
    return {
        "ok": not still,
        "code": None if not still else NATIVE_BUILD_FAILED,
        "message": "原生模块已就绪" if not still else "重建后仍缺少 .node 产物",
        "packages": names,
    }


def _build_bundle(
    slot: Path,
    package: dict[str, Any],
    entry: str,
    *,
    on_output: Any = None,
) -> dict[str, Any]:
    scripts = package.get("scripts")
    build_script = str(scripts.get("build") or "").strip() if isinstance(scripts, dict) else ""
    manager = _manager()
    if build_script:
        if manager is None:
            return {
                "ok": False,
                "code": BUILD_TOOL_MISSING,
                "message": "package.json 声明了 build 脚本，但找不到 pnpm/npm",
            }
        name, path = manager
        argv = _manager_argv(name, path, ["run", "build"])
        started = time.monotonic()
        code, output, timed_out = _run(argv, cwd=slot, timeout=BUILD_TIMEOUT_SECONDS, on_output=on_output)
        if timed_out:
            return {"ok": False, "code": BUILD_TIMEOUT, "message": "构建超时", "output_tail": output}
        if code != 0:
            return {
                "ok": False,
                "code": BUILD_FAILED,
                "message": f"{name} run build 失败（退出码 {code}）",
                "output_tail": output,
                "duration_ms": round((time.monotonic() - started) * 1000, 1),
            }
        return {
            "ok": True,
            "code": None,
            "message": "构建完成",
            "command": f"{name} run build",
            "duration_ms": round((time.monotonic() - started) * 1000, 1),
        }

    tsc = slot / "node_modules" / ".bin" / ("tsc.cmd" if os.name == "nt" else "tsc")
    if not tsc.is_file():
        return {
            "ok": False,
            "code": BUILD_TOOL_MISSING,
            "message": f"入口 {entry} 需要 TypeScript 构建，但没有 build 脚本或本地 tsc",
        }
    started = time.monotonic()
    code, output, timed_out = _run([str(tsc)], cwd=slot, timeout=BUILD_TIMEOUT_SECONDS, on_output=on_output)
    if timed_out:
        return {"ok": False, "code": BUILD_TIMEOUT, "message": "tsc 构建超时", "output_tail": output}
    if code != 0:
        return {
            "ok": False,
            "code": BUILD_FAILED,
            "message": f"tsc 构建失败（退出码 {code}）",
            "output_tail": output,
            "duration_ms": round((time.monotonic() - started) * 1000, 1),
        }
    return {
        "ok": True,
        "code": None,
        "message": "tsc 构建完成",
        "command": "tsc",
        "duration_ms": round((time.monotonic() - started) * 1000, 1),
    }


def declared_dependency_gaps(plugin_dir: Path | str, *, include_dev: bool = False) -> list[str]:
    """Declared packages missing from ``node_modules``; empty on read errors."""

    slot = Path(plugin_dir)
    try:
        package = read_json_object(slot / "package.json") or {}
    except JsonFileCorruptError:
        return []
    return _node_declared_gaps(slot, package, include_dev=include_dev)


def toolchain_summary(plugin_dir: Path | str) -> dict[str, Any]:
    """Cheap, read-only summary for status endpoints."""

    slot = Path(plugin_dir)
    record = _read_record(slot)
    if not record:
        return {"recorded": False}
    return {
        "recorded": True,
        "ok": bool(record.get("ok")),
        "code": record.get("code"),
        "stage": record.get("stage"),
        "message": record.get("message"),
        "node": record.get("node"),
        "build": record.get("build"),
        "native": record.get("native"),
        "duration_ms": record.get("duration_ms"),
    }


__all__ = [
    "BUILD_LOCK_NAME",
    "BUILD_RECORD_NAME",
    "BuildLockError",
    "PluginBuildResult",
    "declared_dependency_gaps",
    "ensure_plugin_ready",
    "resolve_node",
    "toolchain_summary",
]
