#!/usr/bin/env python3
"""Write THIRD_PARTY_NOTICES.md and copy license texts for the Windows zip."""
from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT_NOTICES = ROOT / "THIRD_PARTY_NOTICES.md"
OUT_LICENSES = ROOT / "licenses"
LICENSE_NAMES = (
    "LICENSE",
    "LICENSE.txt",
    "LICENSE.md",
    "LICENSE-MIT",
    "LICENSE-APACHE",
    "LICENSE-APACHE-2.0",
    "LICENCE",
    "LICENCE.txt",
    "license-mit",
    "license-apache-2.0",
    "COPYING",
    "NOTICE",
    "NOTICE.txt",
    "UNLICENSE",
)


def run(args: list[str], cwd: Path | None = None) -> str:
    return subprocess.check_output(args, cwd=cwd or ROOT, text=True)


def copy_license_files(src: Path, dest: Path) -> list[str]:
    dest.mkdir(parents=True, exist_ok=True)
    copied: list[str] = []
    if not src.is_dir():
        return copied
    for name in LICENSE_NAMES:
        path = src / name
        if path.is_file():
            shutil.copy2(path, dest / name)
            copied.append(name)
    for pattern in ("LICENSE*", "LICENCE*", "license-*", "COPYING*", "NOTICE*"):
        for path in src.glob(pattern):
            if path.is_file() and path.name not in copied:
                shutil.copy2(path, dest / path.name)
                copied.append(path.name)
    return copied


def cargo_packages() -> list[dict]:
    raw = run(
        [
            "cargo",
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            "x86_64-pc-windows-msvc",
        ]
    )
    meta = json.loads(raw)
    packages = {pkg["id"]: pkg for pkg in meta["packages"]}
    wanted: set[str] = set()
    resolve = meta.get("resolve") or {}
    nodes = {node["id"]: node for node in resolve.get("nodes") or []}
    roots = [
        pkg["id"]
        for pkg in meta["packages"]
        if pkg["name"] in {"desksignal", "desksignal-core"}
    ]
    stack = list(roots)
    while stack:
        current = stack.pop()
        if current in wanted:
            continue
        wanted.add(current)
        node = nodes.get(current)
        if not node:
            continue
        for dep in node.get("deps") or []:
            stack.append(dep["pkg"])
    rows = []
    for pkg_id in sorted(wanted, key=lambda item: packages[item]["name"].lower()):
        pkg = packages[pkg_id]
        if pkg["name"] in {"desksignal", "desksignal-core"}:
            continue
        rows.append(pkg)
    return rows


def npm_packages(lock_path: Path, include_dev: bool) -> list[dict]:
    lock = json.loads(lock_path.read_text())
    rows = []
    for key, info in (lock.get("packages") or {}).items():
        if not key.startswith("node_modules/"):
            continue
        if info.get("dev") and not include_dev:
            continue
        name = key.split("node_modules/")[-1]
        rows.append(
            {
                "name": name,
                "version": info.get("version", ""),
                "license": info.get("license", "see package"),
                "path": ROOT / key if lock_path.parent == ROOT else lock_path.parent / key,
            }
        )
    rows.sort(key=lambda row: row["name"].lower())
    return rows


def ui_runtime_packages() -> list[dict]:
    lock = json.loads((ROOT / "ui" / "package-lock.json").read_text())
    packages = lock.get("packages") or {}
    wanted = {"@tauri-apps/api", "react", "react-dom", "scheduler"}
    # Follow runtime dependencies of the UI packages that ship in the desktop window.
    changed = True
    while changed:
        changed = False
        for name in list(wanted):
            info = packages.get(f"node_modules/{name}") or {}
            for dep in (info.get("dependencies") or {}):
                if dep not in wanted:
                    wanted.add(dep)
                    changed = True
    rows = []
    for name in sorted(wanted, key=str.lower):
        info = packages.get(f"node_modules/{name}") or {}
        rows.append(
            {
                "name": name,
                "version": info.get("version", ""),
                "license": info.get("license", "see package"),
                "path": ROOT / "ui" / "node_modules" / name,
            }
        )
    return rows


def reset_generated_licenses() -> None:
    OUT_LICENSES.mkdir(parents=True, exist_ok=True)
    for required in (
        OUT_LICENSES / "webview2" / "LICENSE.txt",
        OUT_LICENSES / "dotnet" / "LICENSE.TXT",
    ):
        if not required.is_file():
            raise SystemExit(f"Missing required license text: {required}")
    mpl = OUT_LICENSES / "mpl-2.0.txt"
    if not mpl.is_file():
        raise SystemExit(f"Missing required license text: {mpl}")
    for name in ("crates", "ui"):
        path = OUT_LICENSES / name
        if path.exists():
            shutil.rmtree(path)
        path.mkdir(parents=True)


def main() -> None:
    reset_generated_licenses()

    lines = [
        "# Third-party notices",
        "",
        "DeskSignal itself is under the MIT License. See [`LICENSE`](LICENSE).",
        "The Windows zip ships `DeskSignal.exe` and `desksignal-messages.exe`.",
        "Those programs include the libraries listed here. Full license texts,",
        "when the package provides them, are under [`licenses/`](licenses/).",
        "",
        "This list is for the bundled desktop app and Messages helper.",
        "Build tools such as the Tauri CLI and test runners are not included.",
        "",
        "## Microsoft WebView2 SDK",
        "",
        "The Messages helper uses `Microsoft.Web.WebView2` 1.0.4402.50.",
        "Copyright (C) Microsoft Corporation. Redistribution of the SDK follows",
        "the BSD-style license in [`licenses/webview2/LICENSE.txt`](licenses/webview2/LICENSE.txt).",
        "The WebView2 Runtime itself is a Windows component. Windows 11 includes it.",
        "On Windows 10, install the Evergreen Runtime from Microsoft if DeskSignal asks.",
        "",
        "## .NET runtime",
        "",
        "`desksignal-messages.exe` is a self-contained .NET publish. It includes the",
        ".NET runtime and Windows Desktop runtime, which Microsoft licenses under MIT.",
        "See [`licenses/dotnet/LICENSE.TXT`](licenses/dotnet/LICENSE.TXT).",
        "",
        "## SQLite",
        "",
        "DeskSignal stores local data with SQLite, bundled through `rusqlite`.",
        "SQLite is in the public domain. See https://www.sqlite.org/copyright.html.",
        "",
        "## Mozilla Public License crates",
        "",
        "Some UI layout crates used by the desktop window are MPL-2.0, including",
        "`cssparser`, `cssparser-macros`, `dtoa-short`, `option-ext`, and `selectors`.",
        "The MPL-2.0 text is in [`licenses/mpl-2.0.txt`](licenses/mpl-2.0.txt).",
        "Source for those crates is available from crates.io.",
        "",
        "## Desktop UI",
        "",
        "| Package | Version | License |",
        "| --- | --- | --- |",
    ]

    ui_dir = OUT_LICENSES / "ui"
    for pkg in ui_runtime_packages():
        lines.append(f"| `{pkg['name']}` | {pkg['version']} | {pkg['license']} |")
        copy_license_files(pkg["path"], ui_dir / pkg["name"].replace("/", "__"))
    lines += ["", "## Rust crates in DeskSignal.exe", "", "| Crate | Version | License |", "| --- | --- | --- |"]

    crate_dir = OUT_LICENSES / "crates"
    for pkg in cargo_packages():
        license_id = pkg.get("license") or "see crate"
        lines.append(f"| `{pkg['name']}` | {pkg['version']} | {license_id} |")
        manifest = Path(pkg["manifest_path"]).parent
        dest = crate_dir / f"{pkg['name']}-{pkg['version']}"
        copied = copy_license_files(manifest, dest)
        if not copied:
            dest.mkdir(parents=True, exist_ok=True)
            body = (
                f"{pkg['name']} {pkg['version']}\n"
                f"License: {license_id}\n"
                "The crate package did not include a license file. "
                "See the SPDX identifier above and the crate source.\n"
            )
            if "MPL-2.0" in str(license_id):
                body += "\n" + (OUT_LICENSES / "mpl-2.0.txt").read_text()
            (dest / "LICENSE.txt").write_text(body)

    lines += [
        "",
        "## What this zip does not include",
        "",
        "- Google account passwords, OAuth client secrets, Gateway keys, or chat API keys.",
        "- Your Gmail, Calendar, or Messages session. Those stay on the PC after you sign in.",
        "",
    ]
    OUT_NOTICES.write_text("\n".join(lines) + "\n")
    print(f"wrote {OUT_NOTICES}")


if __name__ == "__main__":
    main()
