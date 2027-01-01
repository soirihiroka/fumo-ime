"""Manual Cloudflare Pages publishing. No R2, Git integration, or deployment hooks."""

from __future__ import annotations

import json
from pathlib import Path
import shutil
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]


def publication_identity(metadata: dict) -> dict:
    """Verify every installer/catalog, rather than only the default ABI hash."""
    artifacts = (
        metadata.get("artifacts") if metadata.get("schemaVersion") == 2 else [metadata]
    )
    return {
        "versionCode": metadata["versionCode"],
        "artifacts": [
            {key: item.get(key) for key in ("abi", "file", "sha256", "size")}
            for item in artifacts
        ],
        "languageCatalogSha256": metadata.get("languagePacks", {}).get("catalogSha256"),
    }


def publish(site: Path) -> None:
    if (site / "_worker.js").exists() or (site / "functions").exists():
        raise RuntimeError("This publisher only accepts fully static Pages output")
    config = json.loads((ROOT / "download/cloudflare.json").read_text())
    cli = shutil.which("cf")
    if not cli:
        raise RuntimeError("Install and authenticate the Cloudflare cf CLI first")
    cf_root = Path(cli).resolve().parent.parent
    if not (cf_root / "package.json").exists():
        raise RuntimeError("Cannot locate the cf CLI Node package")
    result = subprocess.run(
        [
            "node",
            str(ROOT / "utils/pages_assets.mjs"),
            str(site),
            str(cf_root),
            config["project"],
        ],
        cwd=ROOT,
        check=True,
        stdout=subprocess.PIPE,
        text=True,
    )
    manifest = json.loads(result.stdout)
    (site.parent / (site.name + "-manifest.json")).write_text(
        json.dumps(manifest, indent=2) + "\n"
    )
    result = subprocess.run(
        [
            "cf",
            "pages",
            "deployments",
            "create",
            config["project"],
            "--manifest",
            json.dumps(manifest),
            "--branch",
            config["production_branch"],
            "--commit-message",
            "Manual static Fumo Keyboard release",
        ],
        cwd=ROOT,
        check=True,
        stdout=subprocess.PIPE,
        text=True,
    )
    deployment = json.loads(result.stdout)
    path = site.parent / (site.name + "-deployment.json")
    path.write_text(json.dumps(deployment, indent=2) + "\n")
    print("Uploaded Pages deployment: " + deployment["url"], flush=True)
    expected = publication_identity(json.loads((site / "release.json").read_text()))
    for attempt in range(24):
        try:
            check = subprocess.run(
                [
                    "node",
                    "-e",
                    "fetch(process.argv[1],{cache:'no-store',signal:AbortSignal.timeout(15000)})"
                    ".then(r=>{if(!r.ok)throw Error('HTTP '+r.status);return r.text()})"
                    ".then(t=>process.stdout.write(t)).catch(e=>{console.error(e.message);process.exitCode=1})",
                    config["url"] + "/release.json",
                ],
                capture_output=True,
                text=True,
                timeout=20,
            )
            if (
                check.returncode == 0
                and publication_identity(json.loads(check.stdout)) == expected
            ):
                state = subprocess.run(
                    ["cf", "pages", "get", config["project"]],
                    cwd=ROOT,
                    check=True,
                    capture_output=True,
                    text=True,
                )
                project = json.loads(state.stdout)
                canonical = project.get("canonical_deployment") or {}
                if canonical.get("id") != deployment["id"]:
                    time.sleep(5)
                    continue
                if (
                    project.get("uses_functions") is not False
                    or canonical.get("uses_functions") is not False
                ):
                    raise RuntimeError(
                        "Production deployment must be fully static, without Pages Functions"
                    )
                if project.get("source") is not None:
                    raise RuntimeError(
                        "Project must use manual Direct Upload, without Git integration"
                    )
                path.write_text(json.dumps(canonical, indent=2) + "\n")
                print(
                    "Published and verified static Pages site: " + config["url"],
                    flush=True,
                )
                return
        except (OSError, ValueError, subprocess.TimeoutExpired):
            pass
        time.sleep(5)
    raise RuntimeError(
        "Deployment uploaded but production URL not verified; inspect " + str(path)
    )
