#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
source "$root/scripts/swift-package-common.sh"

tmp="$(mktemp -d "${TMPDIR:-/tmp}/cutout-ui-test-runner.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

assert_equal() {
  if [[ "$1" != "$2" ]]; then
    echo "expected '$1', got '$2'" >&2
    exit 1
  fi
}

help_output="$("$root/scripts/run-ios-ui-tests.sh" --help)"
if ! grep -q -- "--smoke" <<<"$help_output"; then
  echo "expected UI test runner help to document the smoke lane" >&2
  exit 1
fi
if "$root/scripts/run-ios-ui-tests.sh" --smoke --timeout 10 >"$tmp/smoke-options.log" 2>&1; then
  echo "expected the settings-aware smoke lane to reject low-level runner options" >&2
  exit 1
fi
if ! grep -q "owns its settings and timeout" "$tmp/smoke-options.log"; then
  cat "$tmp/smoke-options.log" >&2
  exit 1
fi
if ! grep -q -- "--verbose" <<<"$help_output"; then
  echo "expected UI test runner help to document verbose diagnostics" >&2
  exit 1
fi
for option in --appearance --increase-contrast --content-size --enumerate-tests --timeout; do
  if ! grep -q -- "$option" <<<"$help_output"; then
    echo "expected UI test runner help to document $option" >&2
    exit 1
  fi
  if "$root/scripts/run-ios-ui-tests.sh" "$option" >"$tmp/missing-option-value.log" 2>&1; then
    echo "expected $option without a value to be rejected" >&2
    exit 1
  fi
  if ! grep -q "requires" "$tmp/missing-option-value.log"; then
    cat "$tmp/missing-option-value.log" >&2
    exit 1
  fi
done

if "$root/scripts/run-ios-ui-tests.sh" --timeout nope \
  -only-testing:CutoutAppUITests/CutoutAppUITests/testExample >"$tmp/invalid-timeout.log" 2>&1
then
  echo "expected a non-numeric UI test timeout to be rejected" >&2
  exit 1
fi
if ! grep -q "positive integer" "$tmp/invalid-timeout.log"; then
  cat "$tmp/invalid-timeout.log" >&2
  exit 1
fi

conflicting_options=(
  "--appearance light -only-testing:CutoutAppUITests/CutoutAppUITests/testExampleInDarkAppearance"
  "--content-size large -only-testing:CutoutAppUITests/CutoutAppUITests/testExampleAtAccessibilityDynamicType"
  "--increase-contrast disabled -only-testing:CutoutAppUITests/CutoutAppUITests/testExampleWithIncreasedContrast"
)
for arguments in "${conflicting_options[@]}"; do
  if "$root/scripts/run-ios-ui-tests.sh" $arguments >"$tmp/conflicting-settings.log" 2>&1; then
    echo "expected conflicting inferred simulator settings to be rejected: $arguments" >&2
    exit 1
  fi
  if ! grep -q "conflicts" "$tmp/conflicting-settings.log"; then
    cat "$tmp/conflicting-settings.log" >&2
    exit 1
  fi
done

mkdir -p "$tmp/unqualified-derived-data/.run-ios-ui-tests.lock"
if CUTOUT_IOS_UI_TEST_DERIVED_DATA="$tmp/unqualified-derived-data" \
  "$root/scripts/run-ios-ui-tests.sh" >"$tmp/unqualified-run.log" 2>&1
then
  echo "expected an unqualified all-tests run to be rejected" >&2
  exit 1
fi
if ! grep -q "require --smoke or at least one -only-testing selector" "$tmp/unqualified-run.log"; then
  cat "$tmp/unqualified-run.log" >&2
  exit 1
fi

mkdir -p "$tmp/derived-data/.run-ios-ui-tests.lock"
if CUTOUT_IOS_UI_TEST_DERIVED_DATA="$tmp/derived-data" \
  "$root/scripts/run-ios-ui-tests.sh" --no-build >"$tmp/no-build.log" 2>&1
then
  echo "expected --no-build to be rejected" >&2
  exit 1
fi
if ! grep -q "an incremental test build is required" "$tmp/no-build.log"; then
  cat "$tmp/no-build.log" >&2
  exit 1
fi
rmdir "$tmp/derived-data/.run-ios-ui-tests.lock"

first_result="$(cutout_create_ios_ui_test_result_bundle "$tmp/derived-data")"
second_result="$(cutout_create_ios_ui_test_result_bundle "$tmp/derived-data")"

if [[ "$first_result" == "$second_result" ]]; then
  echo "expected each UI test invocation to own a distinct result bundle" >&2
  exit 1
fi
if [[ -e "$first_result" || -e "$second_result" ]]; then
  echo "xcodebuild result bundle paths must not exist before the run" >&2
  exit 1
fi

assert_equal "Result.xcresult" "$(basename "$first_result")"
assert_equal "$tmp/derived-data/TestResults" "$(dirname "$(dirname "$first_result")")"

for architecture in 'ARCHS=x86_64' 'ARCHS=arm64 x86_64' 'VALID_ARCHS=x86_64' 'ONLY_ACTIVE_ARCH=NO' '-arch'; do
  if "$root/scripts/run-ios-ui-tests.sh" --build-only "$architecture" >"$tmp/architecture.log" 2>&1; then
    echo "expected architecture override to be rejected: $architecture" >&2
    exit 1
  fi
  if ! grep -q 'support only arm64' "$tmp/architecture.log"; then
    cat "$tmp/architecture.log" >&2
    exit 1
  fi
done
if "$root/scripts/run-ios-ui-tests.sh" --build-only \
  -destination 'platform=iOS Simulator,name=Test,arch=x86_64' >"$tmp/architecture.log" 2>&1; then
  echo "expected x86_64 destination to be rejected" >&2
  exit 1
fi
if ! grep -q 'support only arm64' "$tmp/architecture.log"; then
  cat "$tmp/architecture.log" >&2
  exit 1
fi

# A physical UI test build must keep the Spotify configuration of the app it replaces.
mkdir -p "$tmp/bin"
cat >"$tmp/bin/physical-ui-test-cargo" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
derived_data=""
client_id=""
arm64=false
active_arch=false
while [[ $# -gt 0 ]]; do
  case "$1" in
    -derivedDataPath) derived_data="$2"; shift 2 ;;
    SPOTIFY_CLIENT_ID=*) client_id="${1#SPOTIFY_CLIENT_ID=}"; shift ;;
    ARCHS=arm64) arm64=true; shift ;;
    ONLY_ACTIVE_ARCH=YES) active_arch=true; shift ;;
    *) shift ;;
  esac
done
[[ "$arm64" == true && "$active_arch" == true ]] || {
  echo "iOS test runner must build only arm64" >&2
  exit 1
}
[[ "$client_id" == "runner-test-id" ]] || {
  echo "physical UI test build lost its configured Spotify client ID" >&2
  exit 1
}
product="$derived_data/Build/Products/Debug-iphoneos/CutoutApp.app"
mkdir -p "$product"
cat >"$product/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>SpotifyClientID</key><string>$client_id</string></dict></plist>
PLIST
EOF
cat >"$tmp/bin/secretspec" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
[[ "$1" == run ]]
shift
profile=""
scope=""
while [[ "$1" != -- ]]; do
  case "$1" in
    --profile) profile="$2"; shift 2 ;;
    --scope) scope="$2"; shift 2 ;;
    --reason) shift 2 ;;
    *) exit 2 ;;
  esac
done
[[ "$profile" == development && "$scope" == ios-device-deploy ]]
shift
touch "$CUTOUT_UI_TEST_FAKE_KEYRING_USED"
CUTOUT_SPOTIFY_CLIENT_ID=runner-test-id \
  CUTOUT_IOS_DEVELOPMENT_TEAM=runner-test-team exec "$@"
EOF
cp "$tmp/bin/physical-ui-test-cargo" "$tmp/bin/cargo"
chmod +x "$tmp/bin/cargo" "$tmp/bin/secretspec"
if ! env -u CUTOUT_SPOTIFY_CLIENT_ID -u SPOTIFY_CLIENT_ID \
  -u CUTOUT_IOS_UI_TEST_SECRETSPEC_RESOLVED \
  PATH="$tmp/bin:$PATH" CUTOUT_SPOTIFY_CLIENT_ID_FILE="$tmp/missing-client-id" \
  CUTOUT_UI_TEST_FAKE_KEYRING_USED="$tmp/keyring-used" \
  CUTOUT_IOS_TEST_DESTINATION='platform=iOS,id=physical-test-device' \
  CUTOUT_IOS_UI_TEST_DERIVED_DATA="$tmp/physical-derived-data" \
  "$root/scripts/run-ios-ui-tests.sh" --build-only >"$tmp/physical-build.log" 2>&1
then
  cat "$tmp/physical-build.log" >&2
  exit 1
fi
[[ -f "$tmp/keyring-used" ]]
rm "$tmp/keyring-used"
if ! env -u CUTOUT_SPOTIFY_CLIENT_ID -u SPOTIFY_CLIENT_ID \
  -u CUTOUT_IOS_UI_TEST_SECRETSPEC_RESOLVED \
  -u CUTOUT_IOS_TEST_DESTINATION -u CUTOUT_IOS_SIMULATOR_DESTINATION \
  PATH="$tmp/bin:$PATH" CUTOUT_SPOTIFY_CLIENT_ID_FILE="$tmp/missing-client-id" \
  CUTOUT_UI_TEST_FAKE_KEYRING_USED="$tmp/keyring-used" \
  CUTOUT_IOS_UI_TEST_DERIVED_DATA="$tmp/physical-override-derived-data" \
  "$root/scripts/run-ios-ui-tests.sh" --build-only \
  -destination 'platform=iOS,id=physical-test-device' >"$tmp/physical-override-build.log" 2>&1
then
  cat "$tmp/physical-override-build.log" >&2
  exit 1
fi
[[ -f "$tmp/keyring-used" ]]

# A timeout must stop resistant descendants before this runner releases its lock.
cp "$root/tests/scripts/fixtures/ui-test-timeout-cargo.sh" "$tmp/bin/cargo"
chmod +x "$tmp/bin/cargo"
if PATH="$tmp/bin:$PATH" CUTOUT_TIMEOUT_TEST_DIR="$tmp" \
  CUTOUT_IOS_UI_TEST_DERIVED_DATA="$tmp/timeout-derived-data" \
  "$root/scripts/run-ios-ui-tests.sh" --timeout 1 \
  -only-testing:CutoutAppUITests/CutoutAppUITests/testExample >"$tmp/timeout.log" 2>&1
then
  echo "expected UI test timeout to fail" >&2
  exit 1
fi
[[ -f "$tmp/child-started" && -f "$tmp/child.pid" ]]
child="$(<"$tmp/child.pid")"
for attempt in {1..50}; do
  if ! kill -0 "$child" 2>/dev/null; then
    break
  fi
  sleep 0.1
done
if [[ "$child" =~ ^[0-9]+$ ]] && kill -0 "$child" 2>/dev/null; then
  kill "$child" 2>/dev/null || true
  echo "UI test timeout left a build descendant running" >&2
  exit 1
fi
[[ ! -e "$tmp/timeout-derived-data/.run-ios-ui-tests.lock" ]]

assert_equal "2" "$(cutout_require_complete_ios_ui_test_summary '{"totalTestCount":2,"skippedTests":0}')"
if cutout_require_complete_ios_ui_test_summary \
  '{"totalTestCount":2,"skippedTests":1}' >"$tmp/skipped-result.log" 2>&1
then
  echo "expected a completed UI result with a skipped test to be rejected" >&2
  exit 1
fi
if ! grep -q "skipped 1" "$tmp/skipped-result.log"; then
  cat "$tmp/skipped-result.log" >&2
  exit 1
fi

# Lock ownership, live contention, SIGTERM cleanup, and stale-lock recovery.
mkdir -p "$tmp/sigterm-run" "$tmp/lock-bin" "$tmp/succeed-bin"
cp "$root/tests/scripts/fixtures/ui-test-timeout-cargo.sh" "$tmp/lock-bin/cargo"
cat >"$tmp/succeed-bin/cargo" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
exit 0
EOF
chmod +x "$tmp/lock-bin/cargo" "$tmp/succeed-bin/cargo"

live_derived_data="$tmp/live-lock-derived-data"
PATH="$tmp/lock-bin:$PATH" CUTOUT_TIMEOUT_TEST_DIR="$tmp/sigterm-run" \
  CUTOUT_IOS_UI_TEST_DERIVED_DATA="$live_derived_data" \
  "$root/scripts/run-ios-ui-tests.sh" --timeout 30 \
  -only-testing:CutoutAppUITests/CutoutAppUITests/testExample \
  >"$tmp/live-holder.log" 2>&1 &
live_pid=$!

for attempt in {1..50}; do
  if [[ -f "$live_derived_data/.run-ios-ui-tests.lock/owner" && -f "$tmp/sigterm-run/child.pid" ]]; then
    break
  fi
  sleep 0.1
done
if [[ ! -f "$live_derived_data/.run-ios-ui-tests.lock/owner" || ! -f "$tmp/sigterm-run/child.pid" ]]; then
  kill -KILL "$live_pid" 2>/dev/null || true
  wait "$live_pid" 2>/dev/null || true
  cat "$tmp/live-holder.log" >&2
  echo "live lock holder did not initialize owner metadata and child process" >&2
  exit 1
fi

expected_live_start="$(/bin/ps -o lstart= -p "$live_pid")"
expected_live_start="${expected_live_start#"${expected_live_start%%[![:space:]]*}"}"
expected_live_start="${expected_live_start%"${expected_live_start##*[![:space:]]}"}"
if ! grep -Fxq "pid=$live_pid" "$live_derived_data/.run-ios-ui-tests.lock/owner" \
  || ! grep -Fxq "start=$expected_live_start" "$live_derived_data/.run-ios-ui-tests.lock/owner"; then
  cat "$live_derived_data/.run-ios-ui-tests.lock/owner" >&2
  kill -TERM "$live_pid" 2>/dev/null || true
  wait "$live_pid" 2>/dev/null || true
  echo "lock owner metadata did not match live holder pid and start time" >&2
  exit 1
fi

# A concurrent invocation must fail closed while the lock holder is alive.
if PATH="$tmp/succeed-bin:$PATH" \
  CUTOUT_IOS_UI_TEST_DERIVED_DATA="$live_derived_data" \
  "$root/scripts/run-ios-ui-tests.sh" --build-only >"$tmp/contention.log" 2>&1
then
  kill -TERM "$live_pid" 2>/dev/null || true
  wait "$live_pid" 2>/dev/null || true
  echo "expected live lock holder to reject concurrent invocation" >&2
  exit 1
fi
if ! grep -Fq "iOS UI tests are already running for $live_derived_data" "$tmp/contention.log"; then
  kill -TERM "$live_pid" 2>/dev/null || true
  wait "$live_pid" 2>/dev/null || true
  cat "$tmp/contention.log" >&2
  exit 1
fi
[[ -d "$live_derived_data/.run-ios-ui-tests.lock" ]]

# SIGTERM must stop the runner and its resistant descendant, exit 143, and release the lock.
live_child="$(<"$tmp/sigterm-run/child.pid")"
kill -TERM "$live_pid"
live_status=0
wait "$live_pid" || live_status=$?
assert_equal "143" "$live_status"
for attempt in {1..50}; do
  if ! kill -0 "$live_child" 2>/dev/null; then
    break
  fi
  sleep 0.1
done
if [[ "$live_child" =~ ^[0-9]+$ ]] && kill -0 "$live_child" 2>/dev/null; then
  kill -KILL "$live_child" 2>/dev/null || true
  echo "SIGTERM left a test descendant running" >&2
  exit 1
fi
[[ ! -e "$live_derived_data/.run-ios-ui-tests.lock" ]]
[[ ! -e "$live_derived_data/.run-ios-ui-tests.lock.reclaim" ]]

# SIGTERM during --build-only (run_managed_command) must also exit 143 and release the lock.
mkdir -p "$tmp/build-sigterm-run"
build_derived_data="$tmp/build-sigterm-derived-data"
PATH="$tmp/lock-bin:$PATH" CUTOUT_TIMEOUT_TEST_DIR="$tmp/build-sigterm-run" \
  CUTOUT_IOS_UI_TEST_DERIVED_DATA="$build_derived_data" \
  "$root/scripts/run-ios-ui-tests.sh" --build-only \
  >"$tmp/build-sigterm.log" 2>&1 &
build_pid=$!

for attempt in {1..50}; do
  if [[ -f "$build_derived_data/.run-ios-ui-tests.lock/owner" && -f "$tmp/build-sigterm-run/child.pid" ]]; then
    break
  fi
  sleep 0.1
done
[[ -f "$build_derived_data/.run-ios-ui-tests.lock/owner" && -f "$tmp/build-sigterm-run/child.pid" ]]
build_child="$(<"$tmp/build-sigterm-run/child.pid")"
kill -TERM "$build_pid"
build_status=0
wait "$build_pid" || build_status=$?
assert_equal "143" "$build_status"
for attempt in {1..50}; do
  if ! kill -0 "$build_child" 2>/dev/null; then
    break
  fi
  sleep 0.1
done
if [[ "$build_child" =~ ^[0-9]+$ ]] && kill -0 "$build_child" 2>/dev/null; then
  kill -KILL "$build_child" 2>/dev/null || true
  echo "SIGTERM during --build-only left a build descendant running" >&2
  exit 1
fi
[[ ! -e "$build_derived_data/.run-ios-ui-tests.lock" ]]
[[ ! -e "$build_derived_data/.run-ios-ui-tests.lock.reclaim" ]]

# Stale lock left by a dead PID (simulating SIGKILL) must be reclaimed cleanly.
true &
dead_pid=$!
wait "$dead_pid"
stale_dead_derived_data="$tmp/stale-dead-derived-data"
mkdir -p "$stale_dead_derived_data/.run-ios-ui-tests.lock"
printf 'pid=%s\nstart=Mon Jan  1 00:00:00 1970\n' "$dead_pid" \
  >"$stale_dead_derived_data/.run-ios-ui-tests.lock/owner"
touch "$stale_dead_derived_data/.run-ios-ui-tests.lock/.owner.$dead_pid.1234"
if ! PATH="$tmp/succeed-bin:$PATH" \
  CUTOUT_IOS_UI_TEST_DERIVED_DATA="$stale_dead_derived_data" \
  "$root/scripts/run-ios-ui-tests.sh" --build-only >"$tmp/stale-dead.log" 2>&1
then
  cat "$tmp/stale-dead.log" >&2
  echo "expected stale lock from dead PID to be reclaimed" >&2
  exit 1
fi
if ! grep -Fq "reclaiming stale iOS UI test lock" "$tmp/stale-dead.log"; then
  cat "$tmp/stale-dead.log" >&2
  exit 1
fi
[[ ! -e "$stale_dead_derived_data/.run-ios-ui-tests.lock" ]]
[[ ! -e "$stale_dead_derived_data/.run-ios-ui-tests.lock.reclaim" ]]

# Stale lock with a mismatched lstart for a reused PID must be reclaimed without signaling it.
reused_derived_data="$tmp/reused-pid-derived-data"
mkdir -p "$reused_derived_data/.run-ios-ui-tests.lock"
printf 'pid=%s\nstart=Mon Jan  1 00:00:00 1970\n' "$$" \
  >"$reused_derived_data/.run-ios-ui-tests.lock/owner"
if ! PATH="$tmp/succeed-bin:$PATH" \
  CUTOUT_IOS_UI_TEST_DERIVED_DATA="$reused_derived_data" \
  "$root/scripts/run-ios-ui-tests.sh" --build-only >"$tmp/reused-pid.log" 2>&1
then
  cat "$tmp/reused-pid.log" >&2
  echo "expected stale lock with mismatched lstart to be reclaimed" >&2
  exit 1
fi
if ! grep -Fq "reclaiming stale iOS UI test lock" "$tmp/reused-pid.log"; then
  cat "$tmp/reused-pid.log" >&2
  exit 1
fi
[[ ! -e "$reused_derived_data/.run-ios-ui-tests.lock" ]]
[[ ! -e "$reused_derived_data/.run-ios-ui-tests.lock.reclaim" ]]

# An unowned empty lock directory must continue to fail closed.
unowned_derived_data="$tmp/unowned-lock-derived-data"
mkdir -p "$unowned_derived_data/.run-ios-ui-tests.lock"
if PATH="$tmp/succeed-bin:$PATH" \
  CUTOUT_IOS_UI_TEST_DERIVED_DATA="$unowned_derived_data" \
  "$root/scripts/run-ios-ui-tests.sh" --build-only >"$tmp/unowned-lock.log" 2>&1
then
  echo "expected unowned empty lock directory to fail closed" >&2
  exit 1
fi
if ! grep -Fq "iOS UI tests are already running for $unowned_derived_data" "$tmp/unowned-lock.log"; then
  cat "$tmp/unowned-lock.log" >&2
  exit 1
fi
[[ -d "$unowned_derived_data/.run-ios-ui-tests.lock" ]]
