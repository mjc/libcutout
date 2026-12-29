#!/usr/bin/env python3
"""Run charging-service or account-deletion UI tests against a disposable local server."""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import http.client
import http.server
import json
import os
import platform
import shutil
import socket
import sqlite3
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))
RIDES_HOST = "rides.cutout.lol"
ANONYMOUS_ID = "00000000-0000-4000-8000-000000000001"
HOP_HEADERS = {"connection", "keep-alive", "proxy-authenticate", "proxy-authorization",
               "te", "trailers", "transfer-encoding", "upgrade", "host", "content-length"}
DROP_HEADERS = HOP_HEADERS | {"forwarded", "x-forwarded-host", "x-original-host",
                              "x-cutout-host", "x-cutout-vhost", "x-cutout-route", "x-real-ip"}
CHARGING_SELECTOR = "CutoutAppUITests/ChargingMapDeviceUITests/testTwoClientsConvergeThroughService"
CHARGING_FINAL_NOTE = "Service sync outlet. Use the north entrance."
DELETION_FIXTURES = [
    ("11111111-1111-4111-8111-111111111111", "c" * 64, "normal"),
    ("22222222-2222-4222-8222-222222222222", "e" * 64, "accessibility"),
    ("33333333-3333-4333-8333-333333333333", "f" * 64, "unrelated"),
]
DELETION_BODY = {
    "coordinate": {"latitude_e7": 397392000, "longitude_e7": -1049903000},
    "access_note": "Account deletion test outlet", "cost": "free",
    "name": None, "venue": None, "hours": None, "paid_terms": None, "price": None, "supplies": [],
}


def music_environment(output: Path) -> dict[str, str]:
    creds = output / "credentials"
    creds.mkdir()
    (creds / "soundcloud.json").write_bytes(b'{"client_id":"fixture-client","client_secret":"fixture-secret"}')
    return {"CREDENTIALS_DIRECTORY": str(creds), "SOUNDCLOUD_TOKEN_STATE_FILE": str(output / "music-tokens.json")}


def run(cmd: list[str], *, env: dict[str, str] | None = None, check: bool = True, timeout: float = 600, **kw):
    full_env = {**(os.environ if env is None else env), "CARGO_BUILD_JOBS": "2", "CARGO_INCREMENTAL": "0"}
    return subprocess.run(cmd, cwd=ROOT, env=full_env, check=check, timeout=timeout, **kw)


def api(port: int, path: str, token: str | None = None, payload: dict | None = None) -> tuple[int, object]:
    headers = {"Accept": "application/json", **({"Authorization": f"Bearer {token}"} if token else {})}
    data = json.dumps(payload).encode() if payload is not None else None
    if data is not None:
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data, headers)
    try:
        with HTTP.open(req, timeout=5) as resp:
            body = resp.read()
            return resp.status, json.loads(body) if body else None
    except urllib.error.HTTPError as err:
        return err.code, err.read().decode(errors="replace")


def check_env(ports: tuple[int, int]) -> None:
    if platform.system() != "Darwin" or platform.machine() != "arm64":
        raise RuntimeError("This harness requires an arm64 Darwin host.")
    if Path(os.environ.get("DEVENV_ROOT", "")).resolve() != ROOT:
        raise RuntimeError(f"Run through this repository's Devenv shell (DEVENV_ROOT={ROOT}).")
    for tool in ("cargo", "rustc", "xcrun"):
        if shutil.which(tool) is None:
            raise RuntimeError(f"Required Devenv command is missing: {tool}")
    for port in ports:
        with socket.socket() as sock:
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            sock.bind(("127.0.0.1", port))


class ProxyState:
    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.offline, self.forwarded, self.failed_offline, self.last_published = False, 0, 0, None

    def snapshot(self) -> dict:
        with self.lock:
            return {"offline": self.offline, "forwarded_requests": self.forwarded,
                    "requests_failed_while_offline": self.failed_offline, "last_published_spot": self.last_published}

    def record_feed(self, path: str, status: int, body: bytes) -> None:
        parsed = urllib.parse.urlsplit(path)
        if status != 200 or parsed.path != "/v1/charging-spots/changes" or not parsed.query:
            return
        try:
            items = json.loads(body).get("items", [])
        except (AttributeError, ValueError, UnicodeDecodeError):
            return
        spots = [i["spot"] for i in items if isinstance(i, dict) and i.get("status") == "published"
                 and isinstance(i.get("spot"), dict) and isinstance(i["spot"].get("change_sequence"), int)
                 and not isinstance(i["spot"]["change_sequence"], bool)]
        if spots:
            best = max(spots, key=lambda s: s["change_sequence"])
            with self.lock:
                if self.last_published is None or best["change_sequence"] >= self.last_published["change_sequence"]:
                    self.last_published = best


def make_proxy(service_port: int, state: ProxyState | None):
    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"
        log_message = lambda self, *_a: None

        def reply(self, status: int, payload: dict) -> None:
            body = json.dumps(payload, separators=(",", ":")).encode()
            self.send_response(status)
            for k, v in (("Content-Type", "application/json"), ("Content-Length", str(len(body))), ("Connection", "close")):
                self.send_header(k, v)
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self) -> None:
            if state is not None and self.path == "/__test/offline":
                try:
                    data = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
                except (ValueError, UnicodeDecodeError):
                    return self.reply(400, {"error": "invalid_json"})
                if not isinstance(data, dict) or not isinstance(data.get("offline"), bool):
                    return self.reply(400, {"error": "offline_boolean_required"})
                with state.lock:
                    state.offline = data["offline"]
                return self.reply(200, {"offline": data["offline"]})
            self._forward()

        def do_GET(self) -> None:
            return self.reply(200, state.snapshot()) if state is not None and self.path == "/__test/state" else self._forward()

        do_PUT = do_PATCH = do_DELETE = do_OPTIONS = lambda self: self._forward()

        def _forward(self) -> None:
            if state is not None:
                with state.lock:
                    offline = state.offline
                    state.failed_offline += int(offline)
                    state.forwarded += int(not offline)
                if offline:
                    return self.reply(503, {"error": "test_service_offline"})
            length = int(self.headers.get("Content-Length", "0"))
            headers = {k: v for k, v in self.headers.items() if k.lower() not in DROP_HEADERS}
            headers.update({"Host": RIDES_HOST, "X-Real-IP": "127.0.0.1"})
            conn = http.client.HTTPConnection("127.0.0.1", service_port, timeout=10)
            try:
                conn.request(self.command, self.path, body=self.rfile.read(length) if length else None, headers=headers)
                resp = conn.getresponse()
                body = resp.read()
                if state is not None and self.command == "GET":
                    state.record_feed(self.path, resp.status, body)
                self.send_response(resp.status)
                for k, v in resp.getheaders():
                    if k.lower() not in HOP_HEADERS:
                        self.send_header(k, v)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Connection", "close")
                self.end_headers()
                self.wfile.write(body)
            except OSError:
                self.reply(503, {"error": "local_service_unavailable"})
            finally:
                conn.close()

    return Handler


def build_server(output: Path) -> Path:
    with (output / "cargo-build.log").open("w") as log:
        run(["cargo", "build", "--locked", "-p", "cutout-server"], stdout=log, stderr=subprocess.STDOUT)
    binary = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "debug/cutout-server"
    if not binary.is_file():
        raise RuntimeError(f"Built cutout-server binary not found: {binary}")
    return binary


@contextlib.contextmanager
def local_service(binary: Path, db: Path, output: Path, svc_port: int, proxy_port: int, state: ProxyState | None):
    proxy = http.server.ThreadingHTTPServer(("127.0.0.1", proxy_port), make_proxy(svc_port, state))
    thread = threading.Thread(target=proxy.serve_forever, daemon=True)
    thread.start()
    server = None
    try:
        with (output / "server.log").open("w") as slog:
            server = subprocess.Popen(
                [str(binary), "--database", str(db), "serve", "--listen", f"127.0.0.1:{svc_port}", "--trusted-proxy", "127.0.0.1"],
                cwd=ROOT, env={**os.environ, **music_environment(output)}, stdout=slog, stderr=subprocess.STDOUT)
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                if server.poll() is not None:
                    raise RuntimeError("Local cutout-server exited before readiness; see server.log.")
                try:
                    if api(proxy_port, "/readyz")[0] == 200:
                        break
                except (OSError, urllib.error.URLError):
                    pass
                time.sleep(0.25)
            else:
                raise RuntimeError("Local cutout-server did not become ready within 30 seconds.")
            yield
    finally:
        if server is not None:
            server.terminate() if server.poll() is None else None
            try:
                server.wait(timeout=10)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()
        proxy.shutdown()
        proxy.server_close()
        thread.join(timeout=5)


def simctl_ui(udid: str, size: str, env: dict[str, str] | None, log) -> None:
    run(["xcrun", "simctl", "boot", udid], env=env, check=False, stdout=log, stderr=subprocess.STDOUT, timeout=60)
    for cmd in (["xcrun", "simctl", "bootstatus", udid, "-b"],
                ["xcrun", "simctl", "ui", udid, "appearance", "light"],
                ["xcrun", "simctl", "ui", udid, "content_size", size]):
        run(cmd, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=60)


def run_xcodebuild(udid: str, selector: str, env: dict[str, str] | None, log, timeout: float) -> None:
    run(["cargo", "cutout", "xcodebuild", "--", "-project", str(ROOT / "swift/CutoutMobile/CutoutApp.xcodeproj"),
         "-scheme", "CutoutApp", "-destination", f"platform=iOS Simulator,id={udid}",
         "-derivedDataPath", str(ROOT / "target/xcode-ui-tests"), "-jobs", "2",
         "-parallel-testing-enabled", "NO", f"-only-testing:{selector}", "test"],
        env=env, stdout=log, stderr=subprocess.STDOUT, timeout=timeout)


def charging_readback(db_path: Path, port: int, state: ProxyState) -> dict:
    with sqlite3.connect(db_path) as db:
        identities = [{"role": r, "count": c} for r, c in db.execute(
            "SELECT role, COUNT(*) FROM contributors WHERE revoked_at_ms IS NULL GROUP BY role ORDER BY role")]
        spots = [{"id": sid, "owner_id": o, "revision": r, "status": st, "change_sequence": seq,
                  "body": json.loads(b) if b else None, "public_readback_status": (p := api(port, f"/v1/charging-spots/{sid}"))[0],
                  "public_readback": p[1] if p[0] == 200 else None}
                 for sid, o, r, st, b, seq in db.execute("SELECT id, owner_id, revision, status, body, change_sequence FROM spots ORDER BY change_sequence")]
        anon = db.execute("SELECT COUNT(*) FROM contributors WHERE id=? AND revoked_at_ms IS NOT NULL", (ANONYMOUS_ID,)).fetchone()[0]
        active_votes = db.execute("SELECT COUNT(*) FROM votes WHERE value IS NOT NULL").fetchone()[0]
    list_status, pub_list = api(port, "/v1/charging-spots")
    changes_status, changes = api(port, "/v1/charging-spots/changes?after=0&limit=100")
    return {"active_identity_counts_by_role": identities, "anonymous_tombstone_count": anon, "spots": spots,
            "active_vote_count": active_votes, "proxy": state.snapshot(),
            "public_list_status": list_status, "public_list": pub_list, "changes_status": changes_status, "changes": changes}


def verify_charging(res: dict, *, native_only: bool) -> None:
    if res["proxy"]["forwarded_requests"] < 1 or res["proxy"]["requests_failed_while_offline"] < 1:
        raise RuntimeError("Expected app traffic to reach the service and fail during the offline interval.")
    if len(res["spots"]) != 1 or res["spots"][0]["status"] != "withdrawn":
        raise RuntimeError("Expected exactly one service spot, withdrawn by its owner.")
    spot = res["spots"][0]
    if spot["body"] is not None or spot["public_readback_status"] != 404:
        raise RuntimeError("Expected withdrawal to clear the service body and return 404 on detail readback.")
    if sum(i["count"] for i in res["active_identity_counts_by_role"]) != 2 or res["anonymous_tombstone_count"] != 1:
        raise RuntimeError("Expected two registered contributors and the Anonymous system principal.")
    if res["active_vote_count"] != 0:
        raise RuntimeError("Expected withdrawal to leave no active votes.")
    if res["public_list_status"] != 200 or res["public_list"].get("items") != []:
        raise RuntimeError(f"Expected empty public discovery list (HTTP {res['public_list_status']}).")
    if res["changes_status"] != 200 or not any(i.get("status") == "withdrawn" and i.get("id") == spot["id"] for i in res["changes"].get("items", [])):
        raise RuntimeError(f"Expected withdrawal tombstone in change feed (HTTP {res['changes_status']}).")
    pub = res["proxy"].get("last_published_spot")
    if not isinstance(pub, dict) or pub.get("id") != spot["id"]:
        raise RuntimeError("Expected proxy to retain the matching published body observed before withdrawal.")
    if not native_only:
        opt = ("name", "venue", "hours", "paid_terms", "price")
        expected = {"id", "revision", "created_at_ms", "updated_at_ms", "change_sequence", "last_verified_at_ms",
                    "votes", "coordinate", "access_note", "cost", *opt, "supplies"}
        if pub.get("access_note") != CHARGING_FINAL_NOTE or pub.get("cost") != "free" or pub.get("supplies") != []:
            raise RuntimeError("Published feed snapshot did not match the UI test's free-charging offline edit.")
        if set(pub) != expected or not isinstance(pub.get("coordinate"), dict) or any(pub.get(f) is not None for f in opt):
            raise RuntimeError("Published feed snapshot fields did not match expected public metadata and empty optionals.")


def run_charging(args: argparse.Namespace, output: Path) -> None:
    if args.native_only == (args.simulator_udid is not None):
        raise SystemExit("provide --simulator-udid for UI acceptance, or --native-only for host-native acceptance")
    check_env((18473, 18474))
    binary, db, state = build_server(output), output / "charging-service.sqlite", ProxyState()
    origin = "http://127.0.0.1:18474/"
    env = {**os.environ, "CUTOUT_UI_TEST_CHARGING_SERVICE_BASE_URL": origin, "TEST_RUNNER_CUTOUT_UI_TEST_CHARGING_SERVICE_BASE_URL": origin}
    try:
        with local_service(binary, db, output, 18473, 18474, state):
            res = None
            try:
                with (output / ("native-test.log" if args.native_only else "ui-test.log")).open("w") as tlog:
                    if args.native_only:
                        run(["cargo", "cutout", "swift", "--", "test", "--package-path", "swift/CutoutMobile",
                             "--jobs", "2", "--arch", "arm64", "--filter", "ChargingServiceSyncTests"],
                            env=env, stdout=tlog, stderr=subprocess.STDOUT, timeout=1800)
                    else:
                        simctl_ui(args.simulator_udid, "large", env, tlog)
                        run_xcodebuild(args.simulator_udid, CHARGING_SELECTOR, env, tlog, 1500)
                res = charging_readback(db, 18474, state)
                (output / "readback.json").write_text(json.dumps(res, indent=2) + "\n")
            finally:
                if res is None:
                    try:
                        (output / "readback.json").write_text(json.dumps(charging_readback(db, 18474, state), indent=2) + "\n")
                    except Exception:
                        pass
        verify_charging(res, native_only=args.native_only)
    finally:
        if args.simulator_udid is not None:
            subprocess.run(["xcrun", "simctl", "shutdown", args.simulator_udid], cwd=ROOT, timeout=30, capture_output=True)


def run_account_deletion(args: argparse.Namespace, output: Path) -> None:
    check_env((45986, 45987))
    binary, db_path = build_server(output), output / "directory.sqlite"
    identity = json.loads(run([str(binary), "--database", str(db_path), "identity"], capture_output=True, text=True).stdout)
    with sqlite3.connect(db_path) as db:
        db.execute("DELETE FROM contributors WHERE id = ?", (identity["id"],))
        if db.execute("SELECT token_hash, revoked_at_ms FROM contributors WHERE id=?", (ANONYMOUS_ID,)).fetchone() != ("anonymous-system-principal-no-login", 0):
            raise RuntimeError("Server migration did not create the non-login Anonymous principal.")
        for cid, token, _ in DELETION_FIXTURES:
            db.execute("INSERT INTO contributors (id, token_hash, role, created_at_ms) VALUES (?, ?, 'contributor', 0)",
                       (cid, hashlib.sha256(token.encode()).hexdigest()))
    with local_service(binary, db_path, output, 45986, 45987, None):
        points = []
        for cid, token, label in DELETION_FIXTURES:
            body = {**DELETION_BODY, "access_note": f"Account deletion test outlet {label[0]}"}
            status, resp = api(45987, "/v1/charging-spots", token, {"operation_id": str(uuid.uuid4()), "spot": body})
            if status != 201:
                raise RuntimeError(f"Creating {label} fixture failed: HTTP {status}: {resp}")
            st = resp.get("state", resp)
            points.append({"label": label, "owner_id": cid, "token": token, "body": body,
                           "id": st["id"], "revision": st["revision"], "status": st["status"], "change_sequence": st.get("change_sequence")})
        (output / "seeded-public-spots.json").write_text(json.dumps([{k: v for k, v in p.items() if k != "token"} for p in points], indent=2) + "\n")
        for test, size, log_name in (
            ("testPickerSurfaceHomeMapRouteAccountDeletionRetainsLocalData", "large", "ui-test-normal.log"),
            ("testPickerSurfaceHomeMapRouteAccountDeletionAtAccessibilityDynamicTypeRetainsLocalData", "accessibility-extra-extra-extra-large", "ui-test-accessibility.log"),
        ):
            with (output / log_name).open("w") as tlog:
                simctl_ui(args.simulator_udid, size, None, tlog)
                run_xcodebuild(args.simulator_udid, f"CutoutAppUITests/CutoutAppUITests/{test}", None, tlog, 1200)
        with sqlite3.connect(db_path) as db:
            contributors = {r[0] for r in db.execute("SELECT id FROM contributors")}
            receipts = {r[0] for r in db.execute("SELECT token_hash FROM deletion_receipts")}
            rows = {r[0]: r[1:] for r in db.execute("SELECT id, owner_id, revision, status, body, change_sequence FROM spots")}
        if contributors != {ANONYMOUS_ID, DELETION_FIXTURES[2][0]}:
            raise RuntimeError("Expected only Anonymous and the unrelated contributor.")
        if receipts != {hashlib.sha256(t.encode()).hexdigest() for _, t, _ in DELETION_FIXTURES[:2]}:
            raise RuntimeError("Deletion receipt hashes do not match the two deleted accounts.")
        checks = []
        for p in points:
            row = rows.get(p["id"])
            owner = ANONYMOUS_ID if p["label"] in ("normal", "accessibility") else p["owner_id"]
            if not row or row[0] != owner or json.loads(row[3]) != p["body"] or row[2] != p["status"]:
                raise RuntimeError(f"Database row changed unexpectedly for {p['label']}.")
            if p["label"] == "unrelated" and (row[1] != p["revision"] or row[4] != p["change_sequence"]):
                raise RuntimeError("The unrelated point's revision or change sequence changed.")
            status, result = api(45987, f"/v1/charging-spots/{p['id']}")
            if status != 200 or any(result.get(k) != v for k, v in p["body"].items()):
                raise RuntimeError(f"Public readback failed for {p['label']}.")
            checks.append({"label": p["label"], "id": p["id"], "owner_id": owner, "status": row[2], "revision": row[1], "change_sequence": row[4]})
        for _, token, label in DELETION_FIXTURES:
            status, _ = api(45987, "/v1/moderation/audit", token)
            expected = 403 if label == "unrelated" else 401
            if status != expected:
                raise RuntimeError(f"{label} token moderation readback was HTTP {status}, expected {expected}.")
        (output / "result.json").write_text(json.dumps({"deleted_contributor_ids": sorted(c for c, _, _ in DELETION_FIXTURES[:2]),
                                                         "receipt_count": len(receipts), "points": checks,
                                                         "moderation_status": {"deleted": 401, "unrelated": 403}}, indent=2) + "\n")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="suite", required=True)
    ch = sub.add_parser("charging", help="run charging-service UI or host-native sync tests")
    ch.add_argument("--simulator-udid", help="available iOS Simulator UDID")
    ch.add_argument("--native-only", action="store_true", help="run Swift package sync tests without a Simulator")
    ch.add_argument("--output", type=Path, default=Path.home() / "Library/Logs/Cutout/charging-service-ui-tests")
    ad = sub.add_parser("account-deletion", help="run account-deletion UI tests")
    ad.add_argument("--simulator-udid", required=True, help="available iOS Simulator UDID")
    ad.add_argument("--output", type=Path, default=Path.home() / "Library/Logs/Cutout/account-deletion-ui-tests")
    args = parser.parse_args()
    output = args.output.expanduser().resolve() / f"run-{datetime.now(timezone.utc):%Y%m%dT%H%M%SZ}-{uuid.uuid4().hex[:8]}"
    output.mkdir(parents=True)
    print(f"Output: {output}", flush=True)
    try:
        (run_charging if args.suite == "charging" else run_account_deletion)(args, output)
    except (RuntimeError, subprocess.CalledProcessError) as error:
        print(f"{args.suite} harness failed: {error}", file=sys.stderr)
        return 1
    print(f"Passed; output retained at {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
