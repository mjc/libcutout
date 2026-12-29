#!/usr/bin/env python3
"""Check UI state ownership regressions across iOS and Android."""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
IOS_LINK_STATE_FILES = frozenset({
    "swift/CutoutMobile/Apps/CutoutApp/DevicePresentationModel.swift",
    "swift/CutoutMobile/Apps/CutoutApp/CutoutAppModel.swift",
    "swift/CutoutMobile/Sources/CutoutMobile/CutoutSessionCore.swift",
})
FORBIDDEN_IOS_LINK_NAMES = frozenset({
    "connectionState", "link", "linkView", "linkSnapshot", "phase", "pickerPhase", "lastLivePhase", "selectedModel",
    "suppressReconnect", "pendingReconnectToken", "pendingSavedConnect", "pendingSavedConnectGeneration",
    "selectionRestored", "rideSessionRestorationState", "pendingBluetoothRestoration", "activeCockpitDeviceIdentity",
    "activeCockpitVehicleKind", "activeCockpitPresentationVehicleKind", "lastGarageObservationAtMs", "garageTask",
    "garageGeneration", "garageSnapshotRecorder", "vescMotorConfigurationToken", "vescMotorConfigurationRevision",
})
GENERIC_IOS_LINK_NAMES = frozenset({"phase", "link", "linkView", "connectionState"})
LINK_TYPES = r"ConnectionState|MobileLinkViewDto|SessionConnectionPhase|MobileGarageSnapshotRecorder"
LINK_TYPE_RE, LINK_INIT_RE = re.compile(rf"\b(?:{LINK_TYPES})\b"), re.compile(rf"\b(?:{LINK_TYPES})\s*(?:\.|\()")
SWIFT_MEMBER_RE = re.compile(
    r"^[ \t]*(?:@[A-Za-z_]\w*(?:\([^)]*\))?[ \t]+)*(?:(?:public|internal|private|fileprivate|open)[ \t]+)*"
    r"(?:(?:private|fileprivate|internal)\(set\)[ \t]+)*(?:static[ \t]+)?(var|let)[ \t]+([A-Za-z_]\w*)\b"
)
SWIFT_PROP_HEAD_RE = re.compile(r"((?:[^\n={]*(?::|->)[ \t]*\n)*[^\n={]*)[ \t]*([={]?)")
SWIFT_OBSERVER_RE = re.compile(r"\b(?:willSet|didSet)\b")
LIVE_ACTIVITY_RETRY_RE = re.compile(r"\bmayRetryCurrentSelection\s*:\s*[^,)]*\bliveActivityError\b")
ANDROID_CONNECT_RE = re.compile(
    r"\b(pendingGarageConnectId|autoConnectAttemptedId|pendingConnectId|pendingRetry|selectionLoadInFlight|"
    r"selectionLoaded|restoreSuppressed|recoverySuppressed|garageSessionMaybeActive|lastGarageObserveAtMs|"
    r"garageSyncInFlight|pendingGarageCommands|GarageSyncCommand)\b"
)
STORAGE_RULES = (
    re.compile(
        r"\b(?:var|let|val)\s+(rideDisplayPreferences(?:LoadTask|SaveTask|Generation|SaveGenerations|SavingIdentity)|"
        r"horizonScenePreferencesSave(?:Generations|Task)|pendingHorizonScenes|committedHorizonScenes|"
        r"committedRideDisplayPreferencesByIdentity|loadingPreferencesTarget|loadingPreferencesGeneration|"
        r"loadedDisplayVehicle|failedDisplayVehicle|sceneIdentity|customPreferencesLoaded|"
        r"batteryEstimator(?:SyncedToken|ActiveIdentity|SyncedPackRevision|SyncedVescConfigRevision|"
        r"SyncGeneration|MutationGeneration|PreferenceRevision|SyncStarted|SyncCompleted|LastPersistMs)|"
        r"batterySetup(?:ConnectionToken|RestoreToken|RestoreGeneration|PackRevision|PollKey)|"
        r"batteryRestoreStarted|syncedBatteryPackRevision|syncedVescConfigRevision)\b"
    ),
    re.compile(r"\.\s*(rideDisplayPreferences|horizonScenePreferences|selectedDevice)\s*\("),
    re.compile(r"\b(import\s+(?:SQLite3|android\.database\.sqlite|androidx\.(?:sqlite|room))\b|(?:sqlite3_\w+|rawQuery|execSQL|openOrCreateDatabase)(?=\s*\())"),
)
DIRECT_GARAGE_RE = re.compile(r"\b(garageSnapshotRecorder|admitGarageObservation|admitGarageDisconnect|MobileGarageSnapshotRecorder)\s*\(")
NEARBY_CASE_RE = re.compile(r"\.(?:onAppear|task)\s*\{[^}]*\b(startScanningForNearbyVehicles|disconnectAndScan|resetConnection|onStartScan)\b")
NEARBY_BLOCK_RULES = (
    ("swift/CutoutMobile/Apps/CutoutApp/DevicePickerViews.swift", r"\bstruct\s+NearbyVehicleScanView\b", "{", "}",
     re.compile(r"\b(onStartScan|disconnectAndScan|resetConnection|startScanningForNearbyVehicles)\b"),
     "NearbyVehicleScanView must not invoke `{}`; keep browsing non-disruptive and outside view appearance"),
    ("swift/CutoutMobile/Apps/CutoutApp/ContentView.swift", r"\bNearbyVehicleScanView\s*\(", "(", ")",
     re.compile(r"\bonStartScan\s*:|\bdisconnectAndScan\b"),
     "NearbyVehicleScanView call must not pass `{}`; trigger non-disruptive scan from navigation action instead"),
    ("swift/CutoutMobile/Apps/CutoutApp/CutoutAppModel.swift", r"\bfunc\s+startScanningForNearbyVehicles\s*\(", "{", "}",
     re.compile(r"\b(disconnectAndScan|resetConnection)\b"),
     "`startScanningForNearbyVehicles` must not call `{}`; use `core.beginNearbyScan()`"),
)
COMMENT_RE = re.compile(r'"""[\s\S]*?"""|"(?:\\.|[^"\\])*"|(//[^\n]*|/\*[\s\S]*?\*/)')


def strip_comments(source: str) -> str:
    return COMMENT_RE.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)) if m.group(1) else m.group(0), source)


def fmt(path: str, text: str, offset: int, rule: str, msg: str) -> str:
    return f"{path}:{text.count(chr(10), 0, offset) + 1}: [{rule}] {msg}"


def extract_block(text: str, start: int, open_ch: str = "{", close_ch: str = "}") -> tuple[str, int] | None:
    pos, depth = text.find(open_ch, start), 0
    for i in range(pos, len(text)) if pos != -1 else ():
        depth += (text[i] == open_ch) - (text[i] == close_ch)
        if depth == 0:
            return text[pos : i + 1], pos
    return None


def is_forbidden_ios_prop(text: str, after_name: int, name: str, owner: bool) -> bool:
    head_match = SWIFT_PROP_HEAD_RE.match(text, after_name)
    head, delim = (head_match.group(1), head_match.group(2)) if head_match else ("", "")
    if delim == "{" and not ((b := extract_block(text, head_match.end(2) - 1)) and SWIFT_OBSERVER_RE.search(b[0])):
        return False
    type_ann = head.partition(":")[2].strip()
    end = text.find("\n", head_match.end(2)) if delim == "=" else -1
    init = text[head_match.end(2) : end if end != -1 else len(text)].strip() if delim == "=" else ""
    checked = name if owner or name not in GENERIC_IOS_LINK_NAMES else ""
    return checked in FORBIDDEN_IOS_LINK_NAMES or ("->" not in type_ann and bool(LINK_TYPE_RE.search(type_ann))) or bool(init and LINK_INIT_RE.search(init))


def check_shared(rel: str, text: str, platform: str) -> list[str]:
    out = [fmt(rel, text, m.start(), f"{platform}-garage-owner", f"Submit Garage commands to MobileGarageOwner instead of calling {m.group(1)}") for m in DIRECT_GARAGE_RE.finditer(text)]
    return out + [fmt(rel, text, m.start(), f"{platform}-storage-owner", f"Use the shared Rust storage projection instead of {m.group(1)}") for pat in STORAGE_RULES for m in pat.finditer(text)]


def run_checks(root: Path) -> list[str]:
    violations: list[str] = []
    for path in sorted(p for area in ("Apps", "Sources") for p in (root / "swift/CutoutMobile" / area).rglob("*.swift")):
        rel, text = path.relative_to(root).as_posix(), strip_comments(path.read_text(encoding="utf-8"))
        owner = rel in IOS_LINK_STATE_FILES
        violations.extend(check_shared(rel, text, "ios"))
        violations.extend(fmt(rel, text, m.start(), "ios-live-activity-retry-override", "do not gate `mayRetryCurrentSelection` on `liveActivityError`; retry eligibility is owned by Rust") for m in LIVE_ACTIVITY_RETRY_RE.finditer(text))
        depth = offset = 0
        in_protocol = in_class = False
        for line in text.splitlines(keepends=True):
            if depth == 0:
                in_protocol |= bool(re.search(r"\bprotocol\b", line))
                in_class |= bool(re.search(r"\b(?:class|actor)\s+\w+", line))
            if depth == 1 and not in_protocol and (owner or in_class):
                if (m := SWIFT_MEMBER_RE.match(line)) and is_forbidden_ios_prop(text, offset + m.end(2), m.group(2), owner):
                    violations.append(fmt(rel, text, offset, "ios-stored-link-state", f"stored property `{m.group(2)}` duplicates Rust link/connection state; compute from the Rust link view instead"))
            depth += line.count("{") - line.count("}")
            if depth <= 0:
                depth, in_protocol, in_class = 0, False, False
            offset += len(line)

    for path in sorted(p for src in (root / "android/src/main", root / "android/wear/src/main") for p in src.rglob("*.kt")):
        rel, text = path.relative_to(root).as_posix(), strip_comments(path.read_text(encoding="utf-8"))
        violations.extend(check_shared(rel, text, "android"))
        if path.name in ("PackPanel.kt", "SettingsPanel.kt"):
            violations.extend(fmt(rel, text, m.start(), "android-pack-clock", "Read Pack and Tune battery values through the timed Rust Pack projection") for m in re.finditer(r"\bmobileRiderDashboardProjection\b", text))
        violations.extend(fmt(rel, text, m.start(), "android-duplicate-connect-state", f"`{m.group(1)}` duplicates Rust connection/pairing state; render and decide from the shared Rust session") for m in ANDROID_CONNECT_RE.finditer(text))

    for rel, anchor, open_ch, close_ch, bad, msg in NEARBY_BLOCK_RULES:
        text = strip_comments((root / rel).read_text(encoding="utf-8")) if (root / rel).is_file() else ""
        for m in re.finditer(anchor, text):
            block = extract_block(text, m.end() - (open_ch == "("), open_ch, close_ch)
            violations.extend(fmt(rel, text, block[1] + h.start(), "ios-nearby-scan-disconnect", msg.format(h.group(0).strip())) for h in (bad.finditer(block[0]) if block else ()))

    content_rel = "swift/CutoutMobile/Apps/CutoutApp/ContentView.swift"
    if (root / content_rel).is_file():
        text = strip_comments((root / content_rel).read_text(encoding="utf-8"))
        for m in re.finditer(r"\bcase\s+\.nearbyScan\s*:", text):
            tail = text[m.end() :]
            end = re.search(r"\n[ \t]*(?:case\b|default\s*:|\})", tail)
            violations.extend(fmt(content_rel, text, m.end() + h.start(), "ios-nearby-scan-disconnect", f"`case .nearbyScan` must not trigger `{h.group(1)}` from view appearance") for h in NEARBY_CASE_RE.finditer(tail[: end.start()] if end else tail))
    return violations


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="Repository root to inspect.")
    if violations := run_checks(parser.parse_args().root.resolve()):
        print("UI state ownership regressions detected:\n" + "\n".join(f"  {v}" for v in violations), file=sys.stderr)
        return 1
    print("UI state ownership checks passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
