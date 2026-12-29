#!/usr/bin/env python3
"""Check narrowly scoped UI state ownership regressions across iOS and Android."""

from __future__ import annotations

import argparse
import dataclasses
import re
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

IOS_LINK_STATE_FILES = (
    "swift/CutoutMobile/Apps/CutoutApp/DevicePresentationModel.swift",
    "swift/CutoutMobile/Apps/CutoutApp/CutoutAppModel.swift",
    "swift/CutoutMobile/Sources/CutoutMobile/CutoutSessionCore.swift",
)
FORBIDDEN_IOS_LINK_NAMES = frozenset(
    {
        "connectionState",
        "link",
        "linkView",
        "linkSnapshot",
        "phase",
        "pickerPhase",
        "lastLivePhase",
        "selectedModel",
        "suppressReconnect",
        "pendingReconnectToken",
        "pendingSavedConnect",
        "pendingSavedConnectGeneration",
        "selectionRestored",
        "rideSessionRestorationState",
        "pendingBluetoothRestoration",
        "activeCockpitDeviceIdentity",
        "activeCockpitVehicleKind",
        "activeCockpitPresentationVehicleKind",
        "lastGarageObservationAtMs",
        "garageTask",
        "garageGeneration",
        "garageSnapshotRecorder",
        "vescMotorConfigurationToken",
        "vescMotorConfigurationRevision",
    }
)
FORBIDDEN_IOS_LINK_TYPE_RE = re.compile(
    r"\b(?:ConnectionState|MobileLinkViewDto|SessionConnectionPhase|MobileGarageSnapshotRecorder)\b"
)
FORBIDDEN_IOS_LINK_INIT_RE = re.compile(
    r"\b(?:ConnectionState|MobileLinkViewDto|SessionConnectionPhase|MobileGarageSnapshotRecorder)\s*(?:\.|\()"
)
SWIFT_MEMBER_DECL_RE = re.compile(
    r"^[ \t]*(?:@[A-Za-z_]\w*(?:\([^)]*\))?[ \t]+)*"
    r"(?:(?:public|internal|private|fileprivate|open)[ \t]+)*"
    r"(?:(?:private|fileprivate|internal)\(set\)[ \t]+)*"
    r"(?:static[ \t]+)?(var|let)[ \t]+([A-Za-z_]\w*)\b"
)
SWIFT_OBSERVER_RE = re.compile(r"\b(?:willSet|didSet)\b")
SWIFT_LIVE_ACTIVITY_RETRY_RE = re.compile(
    r"\bmayRetryCurrentSelection\s*:\s*[^,)]*\bliveActivityError\b"
)
ANDROID_DUPLICATE_CONNECT_RE = re.compile(
    r"\b(pendingGarageConnectId|autoConnectAttemptedId|pendingConnectId|pendingRetry|"
    r"selectionLoadInFlight|selectionLoaded|restoreSuppressed|recoverySuppressed|"
    r"garageSessionMaybeActive|lastGarageObserveAtMs|garageSyncInFlight|"
    r"pendingGarageCommands|GarageSyncCommand)\b"
)
NATIVE_STORAGE_STATE_RE = re.compile(
    r"\b(?:var|let|val)\s+(rideDisplayPreferences(?:LoadTask|SaveTask|Generation|SaveGenerations|SavingIdentity)|"
    r"horizonScenePreferencesSave(?:Generations|Task)|pendingHorizonScenes|committedHorizonScenes|"
    r"committedRideDisplayPreferencesByIdentity|loadingPreferencesTarget|loadingPreferencesGeneration|"
    r"loadedDisplayVehicle|failedDisplayVehicle|sceneIdentity|customPreferencesLoaded|"
    r"batteryEstimator(?:SyncedToken|ActiveIdentity|SyncedPackRevision|SyncedVescConfigRevision|"
    r"SyncGeneration|MutationGeneration|PreferenceRevision|SyncStarted|SyncCompleted|LastPersistMs)|"
    r"batterySetup(?:ConnectionToken|RestoreToken|RestoreGeneration|PackRevision|PollKey)|"
    r"batteryRestoreStarted|syncedBatteryPackRevision|syncedVescConfigRevision)\b"
)
SPLIT_STORAGE_READ_RE = re.compile(
    r"\.\s*(rideDisplayPreferences|horizonScenePreferences|selectedDevice)\s*\("
)
DIRECT_DATABASE_RE = re.compile(
    r"\b(import\s+(?:SQLite3|android\.database\.sqlite|androidx\.(?:sqlite|room))\b"
    r"|(?:sqlite3_\w+|rawQuery|execSQL|openOrCreateDatabase)(?=\s*\())"
)
DIRECT_GARAGE_RE = re.compile(
    r"\b(garageSnapshotRecorder|admitGarageObservation|admitGarageDisconnect|MobileGarageSnapshotRecorder)\s*\("
)
NEARBY_VIEW_FORBIDDEN_RE = re.compile(
    r"\b(onStartScan|disconnectAndScan|resetConnection|startScanningForNearbyVehicles)\b"
)
NEARBY_CALL_FORBIDDEN_RE = re.compile(r"\bonStartScan\s*:|\bdisconnectAndScan\b")
NEARBY_CASE_APPEAR_RE = re.compile(
    r"\.(?:onAppear|task)\s*\{[^}]*\b"
    r"(startScanningForNearbyVehicles|disconnectAndScan|resetConnection|onStartScan)\b"
)
START_SCAN_FORBIDDEN_RE = re.compile(r"\b(disconnectAndScan|resetConnection)\b")


@dataclasses.dataclass(frozen=True)
class Violation:
    rule: str
    path: str
    line: int
    message: str

    def format(self) -> str:
        return f"{self.path}:{self.line}: [{self.rule}] {self.message}"


def strip_comments(source: str) -> str:
    """Replace // and /* */ comments with spaces while preserving line numbers."""
    out: list[str] = []
    i = 0
    n = len(source)
    block_depth = 0
    in_line = False
    in_string = False
    triple_string = False

    while i < n:
        ch = source[i]
        nxt = source[i + 1] if i + 1 < n else ""

        if in_line:
            if ch == "\n":
                in_line = False
                out.append("\n")
            else:
                out.append(" ")
            i += 1
            continue

        if block_depth > 0:
            if ch == "/" and nxt == "*":
                block_depth += 1
                out.append("  ")
                i += 2
            elif ch == "*" and nxt == "/":
                block_depth -= 1
                out.append("  ")
                i += 2
            elif ch == "\n":
                out.append("\n")
            else:
                out.append(" ")
            i += 1
            continue

        if in_string:
            out.append(ch)
            if ch == "\\" and i + 1 < n:
                out.append(nxt)
                i += 2
                continue
            if triple_string and source[i : i + 3] == '"""':
                out.append('""')
                i += 3
                in_string = False
                triple_string = False
                continue
            if not triple_string and ch == '"':
                in_string = False
            i += 1
            continue

        if ch == "/" and nxt == "/":
            in_line = True
            out.append("  ")
            i += 2
            continue
        if ch == "/" and nxt == "*":
            block_depth = 1
            out.append("  ")
            i += 2
            continue
        if source[i : i + 3] == '"""':
            in_string = True
            triple_string = True
            out.append('"""')
            i += 3
            continue
        if ch == '"':
            in_string = True
            out.append(ch)
            i += 1
            continue

        out.append(ch)
        i += 1

    return "".join(out)


def line_number(text: str, offset: int) -> int:
    return text.count("\n", 0, offset) + 1


def extract_delimited(text: str, start_index: int, open_ch: str, close_ch: str) -> tuple[str, int] | None:
    open_pos = text.find(open_ch, start_index)
    if open_pos == -1:
        return None
    depth = 0
    for i in range(open_pos, len(text)):
        if text[i] == open_ch:
            depth += 1
        elif text[i] == close_ch:
            depth -= 1
            if depth == 0:
                return text[open_pos : i + 1], open_pos
    return None


def classify_swift_property(text: str, after_name: int) -> tuple[bool, str, str]:
    """Return (is_stored, type_annotation, initializer) for a Swift member declaration."""
    i = after_name
    n = len(text)
    paren = 0
    bracket = 0
    type_end = n
    eq_pos: int | None = None
    brace_pos: int | None = None

    while i < n:
        ch = text[i]
        if ch == "(":
            paren += 1
        elif ch == ")" and paren > 0:
            paren -= 1
        elif ch == "[":
            bracket += 1
        elif ch == "]" and bracket > 0:
            bracket -= 1
        elif paren == 0 and bracket == 0:
            if ch == "=":
                eq_pos = i
                type_end = i
                break
            if ch == "{":
                brace_pos = i
                type_end = i
                break
            if ch == "\n":
                # Allow multiline type annotations when line ends with `:` or `?`.
                prev = text[after_name:i].rstrip()
                if not prev.endswith((":", "->")):
                    type_end = i
                    break
        i += 1

    head = text[after_name:type_end]
    type_annotation = ""
    if ":" in head:
        _, _, type_annotation = head.partition(":")
        type_annotation = type_annotation.strip()

    if eq_pos is not None:
        line_end = text.find("\n", eq_pos)
        initializer = text[eq_pos + 1 : n if line_end == -1 else line_end].strip()
        return True, type_annotation, initializer

    if brace_pos is not None:
        block = extract_delimited(text, brace_pos, "{", "}")
        if block is not None and SWIFT_OBSERVER_RE.search(block[0]):
            return True, type_annotation, ""
        return False, type_annotation, ""

    return True, type_annotation, ""


def is_forbidden_ios_link_property(name: str, type_annotation: str, initializer: str) -> bool:
    if name in FORBIDDEN_IOS_LINK_NAMES:
        return True
    # Ignore callback/closure properties (e.g. `((MobileLinkViewDto) -> Void)?`).
    if "->" not in type_annotation and FORBIDDEN_IOS_LINK_TYPE_RE.search(type_annotation):
        return True
    if initializer and FORBIDDEN_IOS_LINK_INIT_RE.search(initializer):
        return True
    return False


def check_storage_boundary(path: str, text: str, platform: str) -> list[Violation]:
    return [
        Violation(
            rule=f"{platform}-storage-owner", path=path, line=line_number(text, match.start()),
            message=f"Use the shared Rust storage projection instead of {match.group(1)}",
        )
        for pattern in (NATIVE_STORAGE_STATE_RE, SPLIT_STORAGE_READ_RE, DIRECT_DATABASE_RE)
        for match in pattern.finditer(text)
    ]


def check_garage_boundary(path: str, text: str, platform: str) -> list[Violation]:
    return [
        Violation(
            rule=f"{platform}-garage-owner", path=path, line=line_number(text, match.start()),
            message=f"Submit Garage commands to MobileGarageOwner instead of calling {match.group(1)}",
        )
        for match in DIRECT_GARAGE_RE.finditer(text)
    ]


def check_ios_stored_link_state(root: Path) -> list[Violation]:
    violations: list[Violation] = []
    paths = (file for area in ("Apps", "Sources") for file in (root / "swift/CutoutMobile" / area).rglob("*.swift"))
    for path in sorted(paths):
        rel_path = path.relative_to(root).as_posix()
        # Navigation values and immutable inputs in view structs are projections.
        # Check new classes too, even when a duplicate snapshot has a different name.
        owner = rel_path in IOS_LINK_STATE_FILES
        cleaned = strip_comments(path.read_text(encoding="utf-8"))
        violations.extend(check_garage_boundary(rel_path, cleaned, "ios"))
        violations.extend(check_storage_boundary(rel_path, cleaned, "ios"))
        depth = 0
        in_protocol = False
        in_class = False
        offset = 0
        for raw_line in cleaned.splitlines(keepends=True):
            if depth == 0 and re.search(r"\bprotocol\b", raw_line):
                in_protocol = True
            if depth == 0 and re.search(r"\b(?:class|actor)\s+\w+", raw_line):
                in_class = True
            if depth == 1 and not in_protocol and (owner or in_class):
                match = SWIFT_MEMBER_DECL_RE.match(raw_line)
                if match:
                    name = match.group(2)
                    after_name = offset + match.end(2)
                    is_stored, type_ann, init = classify_swift_property(cleaned, after_name)
                    specific = owner or name not in {"phase", "link", "linkView", "connectionState"}
                    if is_stored and is_forbidden_ios_link_property(name if specific else "", type_ann, init):
                        violations.append(
                            Violation(
                                rule="ios-stored-link-state",
                                path=rel_path,
                                line=line_number(cleaned, offset),
                                message=(
                                    f"stored property `{name}` duplicates Rust link/connection state; "
                                    "compute from the Rust link view instead"
                                ),
                            )
                        )
            depth += raw_line.count("{") - raw_line.count("}")
            if depth <= 0:
                depth = 0
                in_protocol = False
                in_class = False
            offset += len(raw_line)
    return violations


def check_ios_live_activity_retry_override(root: Path) -> list[Violation]:
    violations: list[Violation] = []
    for subdir in ("swift/CutoutMobile/Apps", "swift/CutoutMobile/Sources"):
        base = root / subdir
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*.swift")):
            rel_path = path.relative_to(root).as_posix()
            cleaned = strip_comments(path.read_text(encoding="utf-8"))
            for match in SWIFT_LIVE_ACTIVITY_RETRY_RE.finditer(cleaned):
                violations.append(
                    Violation(
                        rule="ios-live-activity-retry-override",
                        path=rel_path,
                        line=line_number(cleaned, match.start()),
                        message=(
                            "do not gate `mayRetryCurrentSelection` on `liveActivityError`; "
                            "retry eligibility is owned by Rust"
                        ),
                    )
                )
    return violations


def check_android_duplicate_connect_state(root: Path) -> list[Violation]:
    violations: list[Violation] = []
    sources = (root / "android/src/main", root / "android/wear/src/main")
    for path in sorted(file for source in sources for file in source.rglob("*.kt")):
        rel_path = path.relative_to(root).as_posix()
        cleaned = strip_comments(path.read_text(encoding="utf-8"))
        violations.extend(check_garage_boundary(rel_path, cleaned, "android"))
        violations.extend(check_storage_boundary(rel_path, cleaned, "android"))
        if path.name in ("PackPanel.kt", "SettingsPanel.kt"):
            for match in re.finditer(r"\bmobileRiderDashboardProjection\b", cleaned):
                violations.append(Violation(
                    rule="android-pack-clock", path=rel_path, line=line_number(cleaned, match.start()),
                    message="Read Pack and Tune battery values through the timed Rust Pack projection",
                ))
        for match in ANDROID_DUPLICATE_CONNECT_RE.finditer(cleaned):
            ident = match.group(1)
            violations.append(
                Violation(
                    rule="android-duplicate-connect-state",
                    path=rel_path,
                    line=line_number(cleaned, match.start()),
                    message=(
                        f"`{ident}` duplicates Rust connection/pairing state; "
                        "render and decide from the shared Rust session"
                    ),
                )
            )
    return violations


def check_ios_nearby_scan_disconnect(root: Path) -> list[Violation]:
    violations: list[Violation] = []

    picker_rel = "swift/CutoutMobile/Apps/CutoutApp/DevicePickerViews.swift"
    picker_path = root / picker_rel
    if picker_path.is_file():
        cleaned = strip_comments(picker_path.read_text(encoding="utf-8"))
        struct_match = re.search(r"\bstruct\s+NearbyVehicleScanView\b", cleaned)
        if struct_match:
            block = extract_delimited(cleaned, struct_match.end(), "{", "}")
            if block:
                body, start = block
                for match in NEARBY_VIEW_FORBIDDEN_RE.finditer(body):
                    violations.append(
                        Violation(
                            rule="ios-nearby-scan-disconnect",
                            path=picker_rel,
                            line=line_number(cleaned, start + match.start()),
                            message=(
                                f"NearbyVehicleScanView must not invoke `{match.group(1)}`; "
                                "keep browsing non-disruptive and outside view appearance"
                            ),
                        )
                    )

    content_rel = "swift/CutoutMobile/Apps/CutoutApp/ContentView.swift"
    content_path = root / content_rel
    if content_path.is_file():
        cleaned = strip_comments(content_path.read_text(encoding="utf-8"))
        for call_match in re.finditer(r"\bNearbyVehicleScanView\s*\(", cleaned):
            args = extract_delimited(cleaned, call_match.end() - 1, "(", ")")
            if args:
                body, start = args
                for hit in NEARBY_CALL_FORBIDDEN_RE.finditer(body):
                    violations.append(
                        Violation(
                            rule="ios-nearby-scan-disconnect",
                            path=content_rel,
                            line=line_number(cleaned, start + hit.start()),
                            message=(
                                f"NearbyVehicleScanView call must not pass `{hit.group(0).strip()}`; "
                                "trigger non-disruptive scan from navigation action instead"
                            ),
                        )
                    )
        for case_match in re.finditer(r"\bcase\s+\.nearbyScan\s*:", cleaned):
            tail = cleaned[case_match.end() :]
            next_case = re.search(r"\n[ \t]*(?:case\b|default\s*:|\})", tail)
            branch = tail[: next_case.start()] if next_case else tail
            for hit in NEARBY_CASE_APPEAR_RE.finditer(branch):
                violations.append(
                    Violation(
                        rule="ios-nearby-scan-disconnect",
                        path=content_rel,
                        line=line_number(cleaned, case_match.end() + hit.start()),
                        message=(
                            f"`case .nearbyScan` must not trigger `{hit.group(1)}` from view appearance"
                        ),
                    )
                )

    app_model_rel = "swift/CutoutMobile/Apps/CutoutApp/CutoutAppModel.swift"
    app_model_path = root / app_model_rel
    if app_model_path.is_file():
        cleaned = strip_comments(app_model_path.read_text(encoding="utf-8"))
        for fn_match in re.finditer(r"\bfunc\s+startScanningForNearbyVehicles\s*\(", cleaned):
            block = extract_delimited(cleaned, fn_match.end(), "{", "}")
            if block:
                body, start = block
                for hit in START_SCAN_FORBIDDEN_RE.finditer(body):
                    violations.append(
                        Violation(
                            rule="ios-nearby-scan-disconnect",
                            path=app_model_rel,
                            line=line_number(cleaned, start + hit.start()),
                            message=(
                                f"`startScanningForNearbyVehicles` must not call `{hit.group(1)}`; "
                                "use `core.beginNearbyScan()`"
                            ),
                        )
                    )

    return violations


def run_checks(root: Path) -> list[Violation]:
    return [
        *check_ios_stored_link_state(root),
        *check_ios_live_activity_retry_override(root),
        *check_android_duplicate_connect_state(root),
        *check_ios_nearby_scan_disconnect(root),
    ]


def write_fixture(root: Path, files: dict[str, str]) -> None:
    for rel_path, content in files.items():
        target = root / rel_path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content, encoding="utf-8")


def run_self_test() -> int:
    clean_files = {
        "swift/CutoutMobile/Apps/CutoutApp/DevicePresentationModel.swift": """
final class DevicePresentationModel {
    var link: MobileLinkViewDto { session.linkView() }
    var phase: SessionConnectionPhase { Self.phase(link) }
    var connectionState: ConnectionState { .picker }
    // private var connectionState = ConnectionState.picker
    /* private var phase = SessionConnectionPhase.starting */
}
""",
        "swift/CutoutMobile/Apps/CutoutApp/CutoutAppModel.swift": """
final class CutoutAppModel {
    var phase: SessionConnectionPhase { device.phase }
    var connectionState: ConnectionState { device.connectionState }
    private(set) var liveActivityError: Error?
    func startScanningForNearbyVehicles() { core.beginNearbyScan() }
    func pair() {
        _ = device.pair(platformIdentifier: id)
    }
}
""",
        "swift/CutoutMobile/Sources/CutoutMobile/CutoutSessionCore.swift": """
public final class CutoutSessionCore {
    private var publishedDeviceSessionSnapshot: MobileDeviceSessionSnapshotDto?
    private var publishedPhaseGeneration: UInt64?
    public var onDeviceSessionSnapshotChange: ((MobileDeviceSessionSnapshotDto) -> Void)?
}
""",
        "swift/CutoutMobile/Apps/CutoutApp/DevicePickerViews.swift": """
struct NearbyVehicleScanView: View {
    let pair: (Row) -> Void
    var body: some View { EmptyView() }
}
""",
        "swift/CutoutMobile/Apps/CutoutApp/ContentView.swift": """
switch route {
case .nearbyScan:
    NearbyVehicleScanView(pair: pair)
}
""",
        "android/src/main/java/lol/cutout/DevicePickerPanel.kt": """
// pendingGarageConnectId was removed
class DevicePickerPanel
""",
        "android/src/main/java/lol/cutout/MainActivity.kt": """
/* autoConnectAttemptedId was removed */
class MainActivity
""",
    }

    with tempfile.TemporaryDirectory(prefix="cutout-ui-ownership-clean-") as tmp:
        clean_root = Path(tmp)
        write_fixture(clean_root, clean_files)
        found = run_checks(clean_root)
        if found:
            print("FAIL: clean fixture unexpectedly reported violations:", file=sys.stderr)
            for item in found:
                print(f"  {item.format()}", file=sys.stderr)
            return 1

    cases: list[tuple[str, str, dict[str, str]]] = [
        (
            "ios-stored-connection-state",
            "ios-stored-link-state",
            {
                "swift/CutoutMobile/Apps/CutoutApp/DevicePresentationModel.swift": """
final class DevicePresentationModel {
    private var connectionState: ConnectionState = .picker
}
"""
            },
        ),
        (
            "ios-stored-link-snapshot",
            "ios-stored-link-state",
            {
                "swift/CutoutMobile/Apps/CutoutApp/DevicePresentationModel.swift": """
final class DevicePresentationModel {
    private(set) var link: MobileLinkViewDto
}
"""
            },
        ),
        (
            "ios-stored-transport-phase",
            "ios-stored-link-state",
            {
                "swift/CutoutMobile/Sources/CutoutMobile/CutoutSessionCore.swift": """
public final class CutoutSessionCore {
    public private(set) var phase = SessionConnectionPhase.starting
}
"""
            },
        ),
        (
            "ios-stored-phase-observer",
            "ios-stored-link-state",
            {
                "swift/CutoutMobile/Apps/CutoutApp/DevicePresentationModel.swift": """
final class DevicePresentationModel {
    var observed: SessionConnectionPhase {
        didSet { print(observed) }
    }
}
"""
            },
        ),
        (
            "ios-live-activity-retry-override",
            "ios-live-activity-retry-override",
            {
                "swift/CutoutMobile/Apps/CutoutApp/CutoutAppModel.swift": """
final class CutoutAppModel {
    func pair() {
        _ = device.pair(
            platformIdentifier: id,
            mayRetryCurrentSelection: liveActivityError != nil
        )
    }
}
"""
            },
        ),
        (
            "android-pending-garage-connect",
            "android-duplicate-connect-state",
            {
                "android/src/main/java/lol/cutout/DevicePickerPanel.kt": """
class DevicePickerPanel {
    private var pendingGarageConnectId: String? = null
}
"""
            },
        ),
        (
            "android-auto-connect-attempted",
            "android-duplicate-connect-state",
            {
                "android/src/main/java/lol/cutout/MainActivity.kt": """
class MainActivity {
    private var autoConnectAttemptedId: String? = null
}
"""
            },
        ),
        (
            "ios-nearby-view-on-appear",
            "ios-nearby-scan-disconnect",
            {
                "swift/CutoutMobile/Apps/CutoutApp/DevicePickerViews.swift": """
struct NearbyVehicleScanView: View {
    var onStartScan: () -> Void = {}
    var body: some View { EmptyView().onAppear { onStartScan() } }
}
"""
            },
        ),
        (
            "ios-nearby-content-view-call",
            "ios-nearby-scan-disconnect",
            {
                "swift/CutoutMobile/Apps/CutoutApp/ContentView.swift": """
switch route {
case .nearbyScan:
    NearbyVehicleScanView(
        onStartScan: { model.startScanningForNearbyVehicles() }
    )
}
"""
            },
        ),
        (
            "ios-nearby-case-appear-hook",
            "ios-nearby-scan-disconnect",
            {
                "swift/CutoutMobile/Apps/CutoutApp/ContentView.swift": """
switch route {
case .nearbyScan:
    NearbyVehicleScanView(pair: pair)
        .onAppear { model.startScanningForNearbyVehicles() }
}
"""
            },
        ),
        (
            "ios-start-scan-disconnect",
            "ios-nearby-scan-disconnect",
            {
                "swift/CutoutMobile/Apps/CutoutApp/CutoutAppModel.swift": """
final class CutoutAppModel {
    func startScanningForNearbyVehicles() {
        core.disconnectAndScan()
    }
}
"""
            },
        ),
    ]

    for field in ("garageTask", "garageGeneration", "pendingSavedConnect", "suppressReconnect", "rideSessionRestorationState", "activeCockpitDeviceIdentity"):
        cases.append((field, "ios-stored-link-state", {
            "swift/CutoutMobile/Apps/CutoutApp/NewOwner.swift":
                f"final class NewOwner {{\n    @ObservationIgnored private var {field}: String?\n}}"
        }))
    cases.append(("renamed-link-copy", "ios-stored-link-state", {
        "swift/CutoutMobile/Sources/CutoutMobile/AnotherOwner.swift":
            "final class AnotherOwner {\n    var cached: MobileLinkViewDto?\n}"
    }))
    cases.append(("android-replacement", "android-duplicate-connect-state", {
        "android/src/main/java/lol/cutout/AnotherOwner.kt":
            "class AnotherOwner { private var pendingConnectId: String? = null }"
    }))

    cases.append(("android-garage-queue", "android-duplicate-connect-state", {
        "android/src/main/java/lol/cutout/MainActivity.kt":
            "class MainActivity { private val pendingGarageCommands = ArrayDeque<String>() }"
    }))
    for call in ("garageSnapshotRecorder", "admitGarageObservation", "admitGarageDisconnect"):
        cases.append((call, "android-garage-owner", {
            "android/src/main/java/lol/cutout/Picker.kt":
                f"fun sync() = owner.{call}()"
        }))

    cases.append(("ios-garage-recorder", "ios-garage-owner", {
        "swift/CutoutMobile/Apps/CutoutApp/NewOwner.swift": "func sync() { db.garageSnapshotRecorder() }"
    }))
    for platform, file in (
        ("ios", "swift/CutoutMobile/Apps/CutoutApp/Preferences.swift"),
        ("android", "android/src/main/java/lol/cutout/Preferences.kt"),
    ):
        for snippet in (
            "private var pendingHorizonScenes = []",
            "private var loadingPreferencesGeneration = 0",
            "private var batteryEstimatorPreferenceRevision = 0",
            "private var batteryEstimatorSyncedToken = token",
            "private var batterySetupRestoreToken = token",
            "private var batterySetupPollKey = key",
            "private var batteryRestoreStarted = false",
            "database.rideDisplayPreferences(id, kind)",
            "database.horizonScenePreferences(id)",
            "database.selectedDevice()",
        ):
            cases.append((f"{platform} {snippet}", f"{platform}-storage-owner", {file: snippet}))

    for platform, file, snippet in (
        ("ios", "swift/CutoutMobile/Sources/CutoutMobile/Store.swift", "import SQLite3"),
        ("ios", "swift/CutoutMobile/Apps/CutoutApp/Store.swift", "sqlite3_open(path, &db)"),
        ("android", "android/src/main/java/lol/cutout/Store.kt", "import android.database.sqlite.SQLiteDatabase"),
        ("android", "android/src/main/kotlin/lol/cutout/Store.kt", "import androidx.room.Room"),
        ("android", "android/wear/src/main/java/lol/cutout/Store.kt", "db.rawQuery(sql, args)"),
    ):
        cases.append((snippet, f"{platform}-storage-owner", {file: snippet}))

    for screen in ("PackPanel", "SettingsPanel"):
        cases.append((screen, "android-pack-clock", {
            f"android/src/main/java/lol/cutout/{screen}.kt": "val raw = mobileRiderDashboardProjection(telemetry)"
        }))

    for case_name, expected_rule, files in cases:
        with tempfile.TemporaryDirectory(prefix=f"cutout-ui-ownership-{case_name}-") as tmp:
            fixture_root = Path(tmp)
            write_fixture(fixture_root, files)
            found = run_checks(fixture_root)
            if not any(item.rule == expected_rule for item in found):
                print(
                    f"FAIL: negative fixture `{case_name}` did not trigger `{expected_rule}` "
                    f"(got: {[v.rule for v in found]})",
                    file=sys.stderr,
                )
                return 1

    print(f"PASS: clean fixture + {len(cases)} negative UI state ownership fixtures verified.")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run clean and negative fixtures proving every ownership rule trips.",
    )
    parser.add_argument(
        "--root",
        type=Path,
        default=ROOT,
        help="Repository root to inspect (defaults to this script's repository).",
    )
    args = parser.parse_args()

    if args.self_test:
        return run_self_test()

    violations = run_checks(args.root.resolve())
    if violations:
        print("UI state ownership regressions detected:", file=sys.stderr)
        for item in violations:
            print(f"  {item.format()}", file=sys.stderr)
        return 1

    print("UI state ownership checks passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
