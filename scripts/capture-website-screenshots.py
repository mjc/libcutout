#!/usr/bin/env python3
"""Run the five website screenshot UI cases and export their native PNG attachments."""

from __future__ import annotations

import contextlib
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "docs/mockups/cutout-site/assets/screenshots/en"
CASES = {
    "euc-main": ("testEucMain", "fictional music: Dusk on Colfax by Mira Sol"),
    "rgb": ("testRgbControls", "local fake accessory: MELK-OC21 6A"),
    "tune": ("testTune", "EUC fixture with high-beam setting controls"),
    "ride-tracking": (
        "testRideTracking",
        "301 seeded one-second samples; native fixture continuation may add samples before capture",
    ),
    "charging-map": (
        "testChargingMap",
        "three fictional local spots: Juniper Corner Library, Bluebird Coffee Room, Riverglass Charge Stop",
    ),
}
GIT_STATUS_PATHS = ["--", ".", ":(exclude)docs/mockups/cutout-site/assets/screenshots/en"]
DEFAULT_DESTINATION = "platform=iOS Simulator,name=Cutout iPhone 15 iOS 27,OS=latest"


def effective_destination(environment: dict[str, str]) -> str:
    return (
        environment.get("CUTOUT_IOS_TEST_DESTINATION")
        or environment.get("CUTOUT_IOS_SIMULATOR_DESTINATION")
        or DEFAULT_DESTINATION
    )


def require_simulator_destination(destination: str) -> None:
    if destination != "platform=iOS Simulator" and not destination.startswith("platform=iOS Simulator,"):
        raise SystemExit("Screenshot capture requires an iOS Simulator destination; physical-device destinations are refused.")


def run(
    command: list[str], *, capture: bool = False, timeout: float | None = None
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command,
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE if capture else None,
        stderr=subprocess.STDOUT if capture else None,
        timeout=timeout,
        check=True,
    )


def simulator_device(destination: str) -> str:
    for prefix in ("id=", "name="):
        for part in destination.split(","):
            if part.startswith(prefix):
                return part.removeprefix(prefix)
    raise ValueError(f"Simulator destination needs id= or name=: {destination}")


@contextlib.contextmanager
def simulator_ui(destination: str, settings: dict[str, str]):
    device = simulator_device(destination)
    subprocess.run(["xcrun", "simctl", "boot", device], cwd=ROOT, check=False)
    run(["xcrun", "simctl", "bootstatus", device, "-b"])
    previous: list[tuple[str, str]] = []
    try:
        for key, value in settings.items():
            current = run(["xcrun", "simctl", "ui", device, key], capture=True).stdout.strip()
            previous.append((key, current))
            run(["xcrun", "simctl", "ui", device, key, value])
        yield
    finally:
        for key, prev in reversed(previous):
            subprocess.run(["xcrun", "simctl", "ui", device, key, prev], cwd=ROOT, check=False)


def png_dimensions(path: Path) -> tuple[int, int]:
    with path.open("rb") as image:
        header = image.read(24)
    if len(header) != 24 or header[:8] != b"\x89PNG\r\n\x1a\n" or header[12:16] != b"IHDR":
        raise ValueError(f"Not a PNG screenshot: {path.name}")
    return struct.unpack(">II", header[16:24])


def attachment_records(manifest: list[dict]) -> dict[str, dict]:
    selected: dict[str, dict] = {}
    for test in manifest:
        identifier = test.get("testIdentifier", "")
        if "CutoutWebsiteScreenshotTests" not in identifier:
            continue
        for attachment in test.get("attachments", []):
            name = attachment.get("suggestedHumanReadableName", "")
            if name.startswith("website-"):
                scene = name.removeprefix("website-")
                if scene not in CASES or attachment.get("isAssociatedWithFailure"):
                    raise ValueError(f"Unexpected or failed screenshot attachment: {name}")
                if CASES[scene][0] not in identifier or scene in selected:
                    raise ValueError(f"Screenshot attachment has an unexpected test owner: {name}")
                selected[scene] = {"testIdentifier": identifier, **attachment}
    if set(selected) != set(CASES):
        raise ValueError(f"Expected five named screenshot attachments; found {sorted(selected)}")
    return selected


def device_metadata(summary: dict) -> tuple[dict, str | None]:
    configuration = summary.get("devicesAndConfigurations", {})
    device = configuration.get("device")
    if not isinstance(device, dict) or not device:
        raise ValueError("xcresult summary did not include its simulator device metadata")
    return device, summary.get("environmentDescription")


def main() -> int:
    if sys.platform != "darwin" or os.uname().machine != "arm64":
        raise SystemExit("Screenshot capture requires the supported Apple Silicon Devenv host.")
    destination = effective_destination(os.environ)
    require_simulator_destination(destination)
    devenv_root = os.environ.get("DEVENV_ROOT")
    if not devenv_root or Path(devenv_root).resolve() != ROOT:
        raise SystemExit("Run from the repository Devenv: devenv shell -- python3 scripts/capture-website-screenshots.py")
    revision = run(["git", "rev-parse", "HEAD"], capture=True).stdout.strip()
    dirty_source = run(
        ["git", "status", "--porcelain", "--untracked-files=all", *GIT_STATUS_PATHS], capture=True
    ).stdout.strip()
    if dirty_source:
        raise SystemExit("Refusing capture from a dirty source tree; commit the harness and fixtures first.")

    derived_data = str(ROOT / (os.environ.get("CUTOUT_IOS_UI_TEST_DERIVED_DATA") or "target/xcode-ui-tests"))
    with tempfile.TemporaryDirectory(prefix="cutout-website-screenshots-") as temporary:
        temporary_path = Path(temporary)
        result_bundle = temporary_path / "Result.xcresult"
        command = [
            "cargo",
            "cutout",
            "xcodebuild",
            "--",
            "-project",
            str(ROOT / "swift/CutoutMobile/CutoutApp.xcodeproj"),
            "-scheme",
            "CutoutApp",
            "-destination",
            destination,
            "-derivedDataPath",
            derived_data,
            "-parallel-testing-enabled",
            "NO",
            "-resultBundlePath",
            str(result_bundle),
            "-only-testing:CutoutAppUITests/CutoutWebsiteScreenshotTests",
            "-quiet",
            "test",
        ]
        try:
            with simulator_ui(
                destination,
                {
                    "appearance": "dark",
                    "increase_contrast": "disabled",
                    "content_size": "large",
                },
            ):
                run(command, timeout=1200)
        except subprocess.CalledProcessError as error:
            if error.stdout:
                print(error.stdout, end="", file=sys.stderr)
            raise SystemExit(error.returncode) from error

        exported = temporary_path / "attachments"
        run(["xcrun", "xcresulttool", "export", "attachments", "--path", str(result_bundle), "--output-path", str(exported), "--filter", "*.png"])
        records = json.loads((exported / "manifest.json").read_text())
        selected = attachment_records(records)
        summary = json.loads(
            run(["xcrun", "xcresulttool", "get", "test-results", "summary", "--path", str(result_bundle)], capture=True).stdout
        )
        device, environment = device_metadata(summary)
        current_revision = run(["git", "rev-parse", "HEAD"], capture=True).stdout.strip()
        dirty_source = run(
            ["git", "status", "--porcelain", "--untracked-files=all", *GIT_STATUS_PATHS], capture=True
        ).stdout.strip()
        if current_revision != revision or dirty_source:
            raise SystemExit("Source changed during capture; refusing to publish screenshots from mixed revisions.")

        staged = temporary_path / "ready"
        staged.mkdir()
        screenshots = []
        for scene, (_, synthetic_data) in CASES.items():
            record = selected[scene]
            filename = Path(record["exportedFileName"]).name
            if filename != record["exportedFileName"]:
                raise ValueError("xcresult attachment filename was not a simple file name")
            source = exported / filename
            width, height = png_dimensions(source)
            destination_name = f"{scene}.png"
            shutil.copyfile(source, staged / destination_name)
            screenshots.append(
                {
                    "scene": scene,
                    "file": destination_name,
                    "testIdentifier": record["testIdentifier"],
                    "timestamp": record.get("timestamp"),
                    "dimensionsPixels": {"width": width, "height": height},
                    "syntheticData": synthetic_data,
                **(
                    {
                        "routeSource": "https://github.com/JasonSanford/denver-bike-routes/blob/master/routes.geojson",
                        "routeFeature": "Littleton to REI Flagship - Downtown Denver",
                    }
                    if scene == "ride-tracking"
                    else {}
                ),
                }
            )

        manifest = {
            "sourceRevision": revision,
            "device": device,
            "environmentDescription": environment,
            "captureSettings": {
                "appearance": "dark",
                "increaseContrast": "disabled",
                "contentSize": "large",
                "orientation": "portrait",
                "language": "en",
                "locale": "en_US",
            },
            "screenshots": screenshots,
        }
        (staged / "manifest.json").write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n")

        OUTPUT.mkdir(parents=True, exist_ok=True)
        for scene in CASES:
            os.replace(staged / f"{scene}.png", OUTPUT / f"{scene}.png")
        os.replace(staged / "manifest.json", OUTPUT / "manifest.json")
    print(f"Exported five full-screen native PNGs and manifest to {OUTPUT}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
