"""Generate THIRD_PARTY_LICENSES.txt from Cargo workspace metadata."""

from __future__ import annotations

import glob
import json
import os
import subprocess
from pathlib import Path


def main() -> None:
    repo_root = Path(__file__).resolve().parent.parent
    raw = subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1"],
        cwd=repo_root,
    )
    data = json.loads(raw)
    third_party = sorted(
        (pkg for pkg in data["packages"] if pkg.get("source")),
        key=lambda pkg: (pkg["name"].lower(), pkg["version"]),
    )

    lines = [
        "THIRD-PARTY SOFTWARE NOTICES AND INFORMATION",
        "============================================",
        "",
        "Orbit incorporates components from the open-source projects listed below.",
        "The original copyright notices and licenses under which Orbit received",
        "these components are set forth below for informational purposes.",
        "",
        "SUMMARY OF THIRD-PARTY CRATES",
        "-----------------------------",
    ]

    notices: list[tuple[str, str]] = []
    apache_text: str | None = None

    for pkg in third_party:
        license_expr = pkg.get("license") or "See package repository"
        repo = pkg.get("repository") or pkg.get("homepage") or ""
        authors = ", ".join(pkg.get("authors") or [])
        entry = f"- {pkg['name']} {pkg['version']} ({license_expr})"
        if repo:
            entry += f" - {repo}"
        if authors:
            entry += f" | Authors: {authors}"
        lines.append(entry)

        pkg_dir = os.path.dirname(pkg["manifest_path"])
        for notice_path in sorted(glob.glob(os.path.join(pkg_dir, "*NOTICE*"))):
            if os.path.isfile(notice_path):
                content = Path(notice_path).read_text(encoding="utf-8", errors="replace").strip()
                notices.append((f"{pkg['name']} {pkg['version']} ({os.path.basename(notice_path)})", content))

        if apache_text is None and pkg["name"] in ("gpui-kit", "kube", "k8s-openapi"):
            for license_path in sorted(glob.glob(os.path.join(pkg_dir, "LICENSE*"))):
                if os.path.isfile(license_path):
                    content = Path(license_path).read_text(encoding="utf-8", errors="replace").strip()
                    if "Apache License" in content:
                        apache_text = content
                        break

    if notices:
        lines.extend([
            "",
            "============================================",
            "DEPENDENCY NOTICE FILES",
            "============================================",
        ])
        for title, content in notices:
            lines.extend(["", f"--- {title} ---", content])

    if apache_text:
        lines.extend([
            "",
            "============================================",
            "APACHE LICENSE, VERSION 2.0",
            "============================================",
            "",
            apache_text,
        ])

    out_path = repo_root / "THIRD_PARTY_LICENSES.txt"
    out_path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(
        f"Generated {out_path} ({len(third_party)} crates, "
        f"{len(notices)} notice files, apache_text={apache_text is not None})"
    )


if __name__ == "__main__":
    main()
