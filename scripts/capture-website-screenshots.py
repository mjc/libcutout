#!/usr/bin/env python3
"""Run the five website screenshot UI cases and export their native PNG attachments."""

from __future__ import annotations

import contextlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "docs/mockups/cutout-site/assets/screenshots/en"
CASES = {
    "euc-main": "testEucMain",
    "rgb": "testRgbControls",
    "tune": "testTune",
    "ride-tracking": "testRideTracking",
    "charging-map": "testChargingMap",
}
DEFAULT_DESTINATION = "platform=iOS Simulator,name=Cutout iPhone 15 iOS 27,OS=latest"


def run(command: list[str], *, capture: bool = False, timeout: float | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(command, cwd=ROOT, text=True, check=True, timeout=timeout,
                          stdout=subprocess.PIPE if capture else None, stderr=subprocess.STDOUT if capture else None)


@contextlib.contextmanager
def simulator_ui(destination: str, settings: dict[str, str]):
    device = next((p.split("=", 1)[1] for pfx in ("id=", "name=") for p in destination.split(",") if p.startswith(pfx)), None)
    if not device:
        raise ValueError(f"Simulator destination needs id= or name=: {destination}")
    subprocess.run(["xcrun", "simctl", "boot", device], cwd=ROOT, check=False)
    run(["xcrun", "simctl", "bootstatus", device, "-b"])
    previous = []
    try:
        for key, value in settings.items():
            previous.append((key, run(["xcrun", "simctl", "ui", device, key], capture=True).stdout.strip()))
            run(["xcrun", "simctl", "ui", device, key, value])
        yield
    finally:
        for key, prev in reversed(previous):
            subprocess.run(["xcrun", "simctl", "ui", device, key, prev], cwd=ROOT, check=False)


def select_attachments(manifest: list[dict]) -> dict[str, str]:
    selected: dict[str, str] = {}
    for test in manifest:
        identifier = test.get("testIdentifier", "")
        if "CutoutWebsiteScreenshotTests" not in identifier:
            continue
        for att in test.get("attachments", []):
            name = att.get("suggestedHumanReadableName", "")
            if not name.startswith("website-"):
                continue
            scene = name.removeprefix("website-")
            if scene not in CASES or att.get("isAssociatedWithFailure"):
                raise ValueError(f"Unexpected or failed screenshot attachment: {name}")
            if CASES[scene] not in identifier or scene in selected:
                raise ValueError(f"Screenshot attachment has an unexpected test owner: {name}")
            filename = att["exportedFileName"]
            if Path(filename).name != filename:
                raise ValueError("xcresult attachment filename was not a simple file name")
            selected[scene] = filename
    if set(selected) != set(CASES):
        raise ValueError(f"Expected five named screenshot attachments; found {sorted(selected)}")
    return selected


def main() -> int:
    if sys.platform != "darwin" or os.uname().machine != "arm64":
        raise SystemExit("Screenshot capture requires the supported Apple Silicon Devenv host.")
    destination = (os.environ.get("CUTOUT_IOS_TEST_DESTINATION")
                   or os.environ.get("CUTOUT_IOS_SIMULATOR_DESTINATION") or DEFAULT_DESTINATION)
    if destination != "platform=iOS Simulator" and not destination.startswith("platform=iOS Simulator,"):
        raise SystemExit("Screenshot capture requires an iOS Simulator destination.")
    if Path(os.environ.get("DEVENV_ROOT", "")).resolve() != ROOT:
        raise SystemExit("Run from the repository Devenv: devenv shell -- python3 scripts/capture-website-screenshots.py")
    derived_data = str(ROOT / (os.environ.get("CUTOUT_IOS_UI_TEST_DERIVED_DATA") or "target/xcode-ui-tests"))
    with tempfile.TemporaryDirectory(prefix="cutout-website-screenshots-") as tmp:
        bundle, exported = Path(tmp) / "Result.xcresult", Path(tmp) / "attachments"
        try:
            with simulator_ui(destination, {"appearance": "dark", "increase_contrast": "disabled", "content_size": "large"}):
                run(["cargo", "cutout", "xcodebuild", "--", "-project", str(ROOT / "swift/CutoutMobile/CutoutApp.xcodeproj"),
                     "-scheme", "CutoutApp", "-destination", destination, "-derivedDataPath", derived_data,
                     "-parallel-testing-enabled", "NO", "-resultBundlePath", str(bundle),
                     "-only-testing:CutoutAppUITests/CutoutWebsiteScreenshotTests", "-quiet", "test"], timeout=1200)
        except subprocess.CalledProcessError as error:
            if error.stdout:
                print(error.stdout, end="", file=sys.stderr)
            raise SystemExit(error.returncode) from error
        run(["xcrun", "xcresulttool", "export", "attachments", "--path", str(bundle), "--output-path", str(exported), "--filter", "*.png"])
        OUTPUT.mkdir(parents=True, exist_ok=True)
        for scene, filename in select_attachments(json.loads((exported / "manifest.json").read_text())).items():
            shutil.copyfile(exported / filename, OUTPUT / f"{scene}.png")
    print(f"Exported five full-screen native PNGs to {OUTPUT}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
