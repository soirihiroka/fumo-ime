"""Release policy and APK checks shared by the main branch workflows."""

import argparse
import re
import shutil
import subprocess

from release_android import RELEASE_ABIS, ROOT, audit_native_apk, package_release

VERSION_FILE = "android/version.properties"
# SHA-256 of the public certificate on the existing ARM64 and x86-64 releases.
CERTIFICATE = "4d4f04a3c91bdbf3330c714fa30a69871267183339754c484bdbe87f17110293"


def parse_version(text: str) -> tuple[str, int]:
    component = r"(?:0|[1-9][0-9]{0,8})"
    match = re.fullmatch(
        rf"versionName=({component}\.{component}\.{component})\nversionCode=([1-9][0-9]{{0,9}})\n?",
        text,
    )
    if not match or int(match[2]) > 2_100_000_000:
        raise ValueError(
            "Expected versionName=X.Y.Z and a valid positive Android versionCode"
        )
    return match[1], int(match[2])


def require_bump(previous: tuple[str, int], current: tuple[str, int]) -> None:
    def parts(name):
        return tuple(map(int, name.split(".")))

    if parts(current[0]) <= parts(previous[0]) or current[1] <= previous[1]:
        raise ValueError("Increase both versionName and versionCode in " + VERSION_FILE)


def git(*args: str) -> str:
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True)


def check_commits(base: str, head: str) -> None:
    # Use the recorded offsets. Converting the timestamps to UTC would hide violations.
    for sha in (base, head):
        if not re.fullmatch("[0-9a-f]{40}", sha):
            raise ValueError("Expected a full commit SHA")
    commits = git("log", "--format=%H %ai %ci", f"{base}..{head}").splitlines()
    if not commits:
        raise ValueError("No commits to release")
    invalid = []
    for line in commits:
        sha, _, _, author, _, _, committer = line.split()
        if author != "+0000" or committer != "+0000":
            invalid.append(f"{sha[:12]} (author {author}, committer {committer})")
    if invalid:
        raise ValueError("Both commit timestamps must use +0000: " + ", ".join(invalid))
    require_bump(
        parse_version(git("show", f"{base}:{VERSION_FILE}")),
        parse_version(git("show", f"{head}:{VERSION_FILE}")),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="operation", required=True)
    check = sub.add_parser("check")
    check.add_argument("base")
    check.add_argument("head")
    sub.add_parser("version")
    audit = sub.add_parser("audit")
    audit.add_argument("abi", choices=RELEASE_ABIS)
    sub.add_parser("package")
    args = parser.parse_args()
    version, code = parse_version((ROOT / VERSION_FILE).read_text())
    if args.operation == "check":
        check_commits(args.base, args.head)
    elif args.operation == "version":
        print(f"version={version}")
        print(f"code={code}")
        print(f"certificate={CERTIFICATE}")
    elif args.operation == "audit":
        apk = ROOT / "android/app/build/outputs/apk/release/app-release-unsigned.apk"
        output = ROOT / "dist/unsigned"
        output.mkdir(parents=True, exist_ok=True)
        audit_native_apk(apk, args.abi, output)
        shutil.copyfile(apk, output / f"{args.abi}.apk")
    else:
        if git("status", "--porcelain").strip():
            raise RuntimeError("Release requires a clean checkout")
        package_release(
            ROOT / "dist/signed", version, code, expected_certificate=CERTIFICATE
        )


if __name__ == "__main__":
    main()
