"""Build the bilibili-tool plugin package.

Steps:
1. ``cargo build --release -p bili-cli`` (skip with ``--skip-build``);
2. copy the binary into ``plugins/bilibili-tool/bin/``;
3. zip the plugin (manifest, adapter, UI, icon, skills and the binary);
4. write the ``.sha256`` sidecar next to the archive.

Run with the repo venv:
    E:/HAPPYclaw/HappyClaw/.venv/Scripts/python.exe scripts/packaging/build_bilibili_plugin.py
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
PLUGIN_DIR = REPO_ROOT / "plugins" / "bilibili-tool"
RUST_DIR = PLUGIN_DIR / "rust"
DEFAULT_OUT = REPO_ROOT / "dist" / "plugins"
SKIP_NAMES = {".DS_Store", "__pycache__", "rust", "target"}


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def run(cmd: list[str], cwd: Path, timeout: float = 1800.0) -> None:
    print(f"[bilibili] $ {' '.join(cmd)}", flush=True)
    try:
        proc = subprocess.run(cmd, cwd=str(cwd), check=False, timeout=timeout)
    except subprocess.TimeoutExpired:
        raise SystemExit(f"[bilibili] 命令超时（>{timeout:.0f}s）：{' '.join(cmd)}") from None
    if proc.returncode != 0:
        raise SystemExit(f"[bilibili] 命令失败（exit={proc.returncode}）：{' '.join(cmd)}")


def build_binary() -> Path:
    cargo = "cargo"
    run([cargo, "build", "--release", "-p", "bili-cli"], RUST_DIR)
    name = "bili.exe" if os.name == "nt" else "bili"
    produced = RUST_DIR / "target" / "release" / name
    if not produced.is_file():
        raise SystemExit(f"[bilibili] 未找到编译产物：{produced}")
    target_dir = PLUGIN_DIR / "bin"
    target_dir.mkdir(parents=True, exist_ok=True)
    target = target_dir / name
    shutil.copy2(produced, target)
    if os.name != "nt":
        target.chmod(0o755)
    # A stale binary from another platform only confuses the resolver.
    other = target_dir / ("bili" if name == "bili.exe" else "bili.exe")
    if other.exists():
        other.unlink()
    print(f"[bilibili] binary -> {target} ({target.stat().st_size} bytes)", flush=True)
    return target


def iter_plugin_files() -> list[Path]:
    files: list[Path] = []
    for path in sorted(PLUGIN_DIR.rglob("*")):
        if not path.is_file():
            continue
        rel = path.relative_to(PLUGIN_DIR)
        if any(part in SKIP_NAMES for part in rel.parts):
            continue
        if path.suffix == ".pyc":
            continue
        files.append(path)
    return files


def package(out_dir: Path) -> dict:
    manifest = yaml.safe_load((PLUGIN_DIR / "plugin.yaml").read_text(encoding="utf-8"))
    plugin_id = manifest["id"]
    version = str(manifest["version"])
    out_dir.mkdir(parents=True, exist_ok=True)
    archive = out_dir / f"{plugin_id}-{version}.zip"
    files = iter_plugin_files()
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zip_file:
        for path in files:
            zip_file.write(path, arcname=path.relative_to(PLUGIN_DIR).as_posix())
    digest = sha256_file(archive)
    (archive.with_suffix(".zip.sha256")).write_text(
        f"{digest}  {archive.name}\n", encoding="utf-8"
    )
    summary = {
        "id": plugin_id,
        "version": version,
        "archive": str(archive),
        "sha256": digest,
        "files": len(files),
        "bytes": archive.stat().st_size,
    }
    print(json.dumps(summary, ensure_ascii=False, indent=2), flush=True)
    return summary


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Build the bilibili-tool plugin zip")
    parser.add_argument("--skip-build", action="store_true", help="reuse the existing release binary")
    parser.add_argument("--out-dir", default=str(DEFAULT_OUT), help="output directory for the zip")
    args = parser.parse_args(argv)
    if not args.skip_build:
        build_binary()
    else:
        name = "bili.exe" if os.name == "nt" else "bili"
        if not (PLUGIN_DIR / "bin" / name).is_file():
            raise SystemExit("[bilibili] --skip-build 但 bin/ 中没有二进制")
    package(Path(args.out_dir))
    return 0


if __name__ == "__main__":
    sys.exit(main())
