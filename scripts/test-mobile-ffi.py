#!/usr/bin/env python3
"""Kotlin FFI smoke and Android test/device runner."""

from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TARGET, ANDROID = ROOT / "target", ROOT / "android"
BINDINGS = TARGET / "uniffi-smoke/kotlin"
REPLAY_SOURCE = TARGET / "uniffi-smoke/replay/EucReplayFixture.kt"
REPLAY_CAPTURE = ROOT / "crates/cutout-cli/fixtures/pevcap/aero-veteran-live.jsonl"
APP, GRADLE_CACHE = "lol.cutout", TARGET / "android-tests/gradle-cache"
RUNNER = f"{APP}.test/androidx.test.runner.AndroidJUnitRunner"
ANDROID_TARGETS = {"arm64-v8a": "aarch64-linux-android", "x86_64": "x86_64-linux-android"}
HOST_SMOKE_TEST = "lol.cutout.local.LocalMobileFfiSmokeTest"
SHARED_LABEL_PREFIXES = (
    "device.", "settings.", "actions.", "controls.", "euc.", "vesc.", "ride.", "status.",
    "footpad.", "music.", "bms.", "lighting.", "charging.", "setup.", "navigation.",
    "ride_map.", "camera.", "captures.", "capture.",
)


def run(args: list[str], env: dict[str, str], *, capture: bool = False, timeout: int = 1800) -> str:
    return subprocess.run(
        args, cwd=ROOT, env=env, check=True, text=True, timeout=timeout,
        stdout=subprocess.PIPE if capture else None, stderr=subprocess.STDOUT if capture else None,
    ).stdout or ""


def adb(selector: str, args: list[str], env: dict[str, str], *, capture: bool = True, timeout: int = 30) -> str:
    return run(["adb", "-s", selector, *args], env, capture=capture, timeout=timeout)


def write_if_changed(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    if not path.exists() or path.read_text() != content:
        path.write_text(content)


def prepare_replay() -> None:
    """Compile the public capture into Kotlin inputs without a JSON runtime dependency."""
    rows = [json.loads(line) for line in REPLAY_CAPTURE.read_text().splitlines()]
    if "capture_privacy=public" not in rows[0]["header"]["annotations"]:
        raise ValueError("Only a public capture may be packaged in the test app")
    kinds = {"LinkUp": "LINK_UP", "Inbound": "NOTIFICATION", "LinkDown": "LINK_DOWN"}
    roles = {"Read": "READ", "Write": "WRITE", "WriteWithoutResponse": "WRITE_WITHOUT_RESPONSE",
             "Notify": "NOTIFY", "Indicate": "INDICATE"}
    ba = lambda bs: "byteArrayOf(" + ", ".join(str(b if b < 128 else b - 256) for b in bs) + ")"
    lines = [
        f"// Generated from {REPLAY_CAPTURE.relative_to(ROOT).as_posix()}.",
        "package lol.cutout.smoke", "import uniffi.cutout_mobile_ffi.*",
        "internal fun eucReplayInputs(): List<MobileSessionInputDto> = listOf(",
    ]
    for row in rows[1:]:
        rec = row["record"]
        if (kind := kinds.get(rec["direction"])) is None:
            continue
        lim = "null" if rec.get("link_max_write_len") is None else f"MobileTransportWriteLimitDto({rec['link_max_write_len']}U)"
        lines.append(f"    MobileSessionInputDto(MobileSessionInputKindDto.{kind}, MobileMonotonicMillisDto({rec['monotonic_ms']}UL), {lim}, {ba(rec['characteristic'])}, {ba(rec['bytes'])}),")
    lines.extend([")", "internal fun eucReplayGatt(): List<MobileGattFingerprintDto> = listOf("])
    for fp in rows[0]["header"]["gatt_fingerprints"]:
        rs = ", ".join(f"MobileGattRoleDto.{roles[r]}" for r in fp["roles"]["roles"])
        lines.append(f"    MobileGattFingerprintDto({ba(fp['service'])}, {ba(fp['characteristic'])}, listOf({rs}), MobileVerificationStatusDto.HARDWARE_VERIFIED),")
    write_if_changed(REPLAY_SOURCE, "\n".join([*lines, ")", ""]))


def prepare_shared_labels() -> None:
    labels: dict[str, dict[str, str]] = {}
    for src in (ROOT / "swift/CutoutMobile/Sources/CutoutMobile/Localizable.xcstrings",
                ROOT / "swift/CutoutMobile/Apps/CutoutApp/Localizable.xcstrings"):
        for key, entry in json.loads(src.read_text())["strings"].items():
            if key.startswith(SHARED_LABEL_PREFIXES):
                for lang, val in entry.get("localizations", {}).items():
                    if (text := val.get("stringUnit", {}).get("value")) is not None:
                        labels.setdefault(lang, {})[key] = text
    write_if_changed(TARGET / "android-tests/resources/raw/shared_labels.json",
                     json.dumps(labels, sort_keys=True, ensure_ascii=False))


def prepare(env: dict[str, str], *, android: bool, abi: str = "arm64-v8a") -> Path:
    prepare_replay()
    prepare_shared_labels()
    target = ANDROID_TARGETS[abi] if android else None
    cmd = ["cargo", "build", "--locked", "-p", "cutout-mobile-ffi", "--lib", *(["--target", target] if target else [])]
    run(cmd, env)
    folder = TARGET / target / "debug" if target else TARGET / "debug"
    library = folder / f"libcutout_mobile_ffi.{'dylib' if not android and platform.system() == 'Darwin' else 'so'}"
    run(["cargo", "run", "--locked", "-p", "cutout-uniffi-bindgen", "--", "generate",
         "--library", str(library), "--language", "kotlin", "--no-format", "--out-dir", str(BINDINGS)], env)
    return library


def _run_unit_tests(env: dict[str, str], *extra_args: str) -> None:
    library = prepare(env, android=False)
    shutil.rmtree(TARGET / "android-tests/build/test-results/testDebugUnitTest", ignore_errors=True)
    shutil.rmtree(TARGET / "android-tests/build/ui-artifacts/database", ignore_errors=True)
    run(["gradle", "--no-daemon", "--max-workers=2", "--console=plain", "--project-cache-dir", str(GRADLE_CACHE),
         f"-Pcutout.native.library.dir={library.parent}", "-p", str(ANDROID), ":testDebugUnitTest", *extra_args], env)


def host(env: dict[str, str]) -> None:
    _run_unit_tests(env, "--tests", HOST_SMOKE_TEST)


def local(env: dict[str, str]) -> None:
    if platform.system() != "Darwin" or platform.machine().lower() not in ("arm64", "aarch64"):
        raise ValueError("Local Robolectric UI tests require ARM64 macOS")
    _run_unit_tests(env)


def build(env: dict[str, str], abi: str = "arm64-v8a") -> list[Path]:
    library = prepare(env, android=True, abi=abi)
    link = TARGET / "android-tests/jniLibs" / abi / library.name
    link.parent.mkdir(parents=True, exist_ok=True)
    if not link.is_symlink() or link.resolve() != library:
        link.unlink(missing_ok=True)
        link.symlink_to(library)
    run(["gradle", "--no-daemon", "--max-workers=2", "--console=plain", "--project-cache-dir", str(GRADLE_CACHE),
         f"-Pcutout.android.abi={abi}", "-p", str(ANDROID), "assembleDebug", "assembleDebugAndroidTest"], env)
    apks = []
    for variant in ("debug", "androidTest/debug"):
        folder = TARGET / "android-tests/build/outputs/apk" / variant
        elems = json.loads((folder / "output-metadata.json").read_text())["elements"]
        if len(elems) != 1:
            raise ValueError(f"Expected exactly one {variant} APK, found {elems}")
        apks.append(folder / elems[0]["outputFile"])
    return apks


def install_and_run(selector: str, env: dict[str, str], apks: list[Path],
                    *, run_tests: bool, launch: bool, test_class: str | None) -> None:
    for apk in apks:
        adb(selector, ["install", "-r", "-t", str(apk)], env, capture=False, timeout=180)
    if run_tests:
        sel = ["-e", "class", test_class] if test_class else []
        out = adb(selector, ["shell", "am", "instrument", "-w", "-r", *sel, RUNNER], env, timeout=600)
        print(out, end="", flush=True)
        status: dict[str, str] = {}
        results, expected, final_code = [], None, None
        for line in out.splitlines():
            if line.startswith("INSTRUMENTATION_STATUS: "):
                k, _, v = line.removeprefix("INSTRUMENTATION_STATUS: ").partition("=")
                status[k] = v
            elif line.startswith("INSTRUMENTATION_STATUS_CODE: "):
                code = int(line.split(": ", 1)[1])
                expected = int(status["numtests"]) if "numtests" in status else expected
                if "class" in status and "test" in status and code != 1:
                    results.append(code == 0)
                status = {}
            elif line.startswith("INSTRUMENTATION_CODE: "):
                final_code = int(line.split(": ", 1)[1])
        if final_code != -1 or not results or len(results) != expected or not all(results):
            raise ValueError("Android instrumentation failed or did not finish advertised tests")
        print(f"PASS {len(results)} Android tests over {selector}", flush=True)
    if launch and "Status: ok" not in adb(selector, ["shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity"], env):
        raise ValueError("Android did not confirm activity launch")


def device(env: dict[str, str], selector: str | None, expected_serial: str | None,
           launch: bool, test_class: str | None) -> None:
    devices = {
        f[0]: f[1] for line in run(["adb", "devices", "-l"], env, capture=True, timeout=30).splitlines()
        if len(f := line.split()) >= 2 and f[1] in ("device", "offline", "unauthorized")
    }
    if selector is None:
        if len(devices) != 1:
            raise ValueError("Select one device explicitly with CUTOUT_ANDROID_DEVICE or --device")
        selector = next(iter(devices))
    if devices.get(selector) != "device":
        raise ValueError(f"Android device {selector!r} is {devices.get(selector) or 'missing'}")
    props = {"serial": "ro.serialno", "api": "ro.build.version.sdk", "abi": "ro.product.cpu.abi", "emulator": "ro.kernel.qemu"}
    info = {k: adb(selector, ["shell", "getprop", p], env).strip() for k, p in props.items()}
    if not info["serial"] or info["abi"] != "arm64-v8a" or int(info["api"]) < 33 or info["emulator"] == "1":
        raise ValueError(f"Expected a physical ARM64 Android 33+ phone: {info}")
    if expected_serial and info["serial"] != expected_serial:
        raise ValueError("Physical serial does not match CUTOUT_ANDROID_SERIAL; nothing installed")
    install_and_run(selector, env, build(env, "arm64-v8a"), run_tests=not launch, launch=launch, test_class=test_class)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("host", "build", "device", "app", "local"))
    parser.add_argument("--device", default=os.environ.get("CUTOUT_ANDROID_DEVICE"))
    parser.add_argument("--expected-serial", default=os.environ.get("CUTOUT_ANDROID_SERIAL"))
    parser.add_argument("--abi", choices=tuple(ANDROID_TARGETS), help="JNI ABI for build mode")
    parser.add_argument("--test-class", help="Instrumentation classes (comma separated)")
    args = parser.parse_args()
    if args.abi and args.mode != "build":
        parser.error("--abi is supported only by build mode")
    if not (env_root := os.environ.get("DEVENV_ROOT")) or Path(env_root).resolve() != ROOT:
        parser.error("Run from this repository's devenv")
    env = dict(os.environ, CARGO_BUILD_JOBS="3" if os.environ.get("CUTOUT_ANDROID_CI") == "1" else "1")
    if args.mode == "host":
        host(env)
    elif args.mode == "build":
        build(env, args.abi or "arm64-v8a")
    elif args.mode == "local":
        local(env)
    else:
        device(env, args.device, args.expected_serial, args.mode == "app", args.test_class)
    return 0


if __name__ == "__main__":
    sys.exit(main())
