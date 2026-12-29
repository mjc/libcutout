#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "Usage: scripts/run-ios-ui-tests.sh [--clean] [--build-only] [--smoke] [--verbose] [--enumerate-tests output.json] [--timeout seconds] [--appearance light|dark] [--increase-contrast enabled|disabled] [--content-size size] [xcodebuild options]"
  echo "  --smoke    Run production-root checks in their compatible simulator-settings groups."
  echo "  --verbose  Show full xcodebuild output instead of the bounded default."
  echo "  --enumerate-tests writes Xcode's compiled test graph without executing tests."
  echo "  --timeout sets the outer deadline for this build-and-test invocation."
  echo "  --appearance, --increase-contrast, and --content-size apply and verify simulator settings for this run, then restore them."
  echo "  Test runs require --smoke or at least one -only-testing selector; an unqualified run mixes incompatible settings cells."
}

if [[ "${1:-}" == "--help" ]]; then
  usage
  exit 0
fi

script_directory="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
runner_arguments=("$@")
smoke_requested=false
for argument in "$@"; do
  [[ "$argument" == "--smoke" ]] && smoke_requested=true
done
if [[ "$smoke_requested" == true ]]; then
  if [[ $# -ne 1 ]]; then
    echo "--smoke owns its settings and timeout; do not combine it with low-level runner options" >&2
    exit 2
  fi
  exec "$script_directory/run-ios-ui-test-matrix.sh" --smoke
fi

if [[ "$(uname -s)" != Darwin || "$(uname -m)" != arm64 ]]; then
  echo "CutoutApp iOS UI tests require Apple Silicon Darwin" >&2
  exit 1
fi

source "$script_directory/swift-package-common.sh"

root="$(cutout_repo_root)"
cd "$root"

cutout_use_xcode_developer_dir

mode="test"
enumeration_output=""
clean=false
quiet=true
requested_appearance="${CUTOUT_IOS_SIMULATOR_APPEARANCE:-}"
requested_increase_contrast="${CUTOUT_IOS_SIMULATOR_INCREASE_CONTRAST:-}"
requested_content_size="${CUTOUT_IOS_SIMULATOR_CONTENT_SIZE:-}"
requested_timeout="${CUTOUT_IOS_UI_TEST_RUN_TIMEOUT:-}"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --clean)
      clean=true
      shift
      ;;
    --build-only)
      mode="build-for-testing"
      shift
      ;;
    --verbose)
      quiet=false
      shift
      ;;
    --enumerate-tests)
      [[ $# -ge 2 ]] || { echo "--enumerate-tests requires an output JSON path" >&2; exit 2; }
      mode="enumerate-tests"
      enumeration_output="$2"
      shift 2
      ;;
    --timeout)
      [[ $# -ge 2 ]] || { echo "--timeout requires a positive integer number of seconds" >&2; exit 2; }
      requested_timeout="$2"
      shift 2
      ;;
    --appearance)
      [[ $# -ge 2 ]] || { echo "--appearance requires light or dark" >&2; exit 2; }
      requested_appearance="$2"
      shift 2
      ;;
    --increase-contrast)
      [[ $# -ge 2 ]] || { echo "--increase-contrast requires enabled or disabled" >&2; exit 2; }
      requested_increase_contrast="$2"
      shift 2
      ;;
    --content-size)
      [[ $# -ge 2 ]] || { echo "--content-size requires a simctl content-size value" >&2; exit 2; }
      requested_content_size="$2"
      shift 2
      ;;
    --no-build)
      echo "--no-build is unsupported; an incremental test build is required" >&2
      exit 2
      ;;
    *) break ;;
  esac
done

if [[ "${CUTOUT_IOS_UI_TEST_SKIP_BUILD:-}" == "1" ]]; then
  echo "CUTOUT_IOS_UI_TEST_SKIP_BUILD is unsupported; an incremental test build is required" >&2
  exit 2
fi
if [[ -n "$requested_timeout" && ! "$requested_timeout" =~ ^[1-9][0-9]*$ ]]; then
  echo "--timeout must be a positive integer number of seconds" >&2
  exit 2
fi

selected_tests="$*"
has_selected_test=false
for argument in "$@"; do
  if [[ "$argument" == -only-testing || "$argument" == -only-testing:* ]]; then
    has_selected_test=true
    break
  fi
done
if [[ "$mode" == test && "$has_selected_test" == false ]]; then
  echo "iOS UI test runs require --smoke or at least one -only-testing selector; an unqualified run mixes incompatible simulator settings" >&2
  exit 2
fi
if [[ "$selected_tests" == *InLightAppearance* && "$selected_tests" == *InDarkAppearance* ]]; then
  echo "Light and Dark UI tests require separate runner invocations" >&2
  exit 2
fi
if [[ "$selected_tests" == *InLightAppearance* ]]; then
  [[ -z "$requested_appearance" || "$requested_appearance" == light ]] || {
    echo "the selected Light test conflicts with --appearance $requested_appearance" >&2
    exit 2
  }
  requested_appearance=light
elif [[ "$selected_tests" == *InDarkAppearance* ]]; then
  [[ -z "$requested_appearance" || "$requested_appearance" == dark ]] || {
    echo "the selected Dark test conflicts with --appearance $requested_appearance" >&2
    exit 2
  }
  requested_appearance=dark
fi

if [[ "$selected_tests" == *AccessibilityDynamicType* || "$selected_tests" == *RightToLeft* ]]; then
  [[ -z "$requested_content_size" || "$requested_content_size" == accessibility-extra-extra-extra-large ]] || {
    echo "the selected Accessibility Dynamic Type test conflicts with --content-size $requested_content_size" >&2
    exit 2
  }
  requested_content_size=accessibility-extra-extra-extra-large
elif [[ "$selected_tests" == *ExtraExtraExtraLarge* ]]; then
  [[ -z "$requested_content_size" || "$requested_content_size" == extra-extra-extra-large ]] || {
    echo "the selected XXXL test conflicts with --content-size $requested_content_size" >&2
    exit 2
  }
  requested_content_size=extra-extra-extra-large
fi

if [[ "$selected_tests" == *IncreasedContrast* ]]; then
  [[ -z "$requested_increase_contrast" || "$requested_increase_contrast" == enabled ]] || {
    echo "the selected Increased Contrast test conflicts with --increase-contrast $requested_increase_contrast" >&2
    exit 2
  }
  requested_increase_contrast=enabled
fi

destination="${CUTOUT_IOS_TEST_DESTINATION:-${CUTOUT_IOS_SIMULATOR_DESTINATION:-platform=iOS Simulator,name=Cutout iPhone 15 iOS 27,OS=latest}}"
passed_xcode_options=("$@")
for ((option_index = 0; option_index < ${#passed_xcode_options[@]}; option_index++)); do
  argument="${passed_xcode_options[$option_index]}"
  case "$argument" in
    ARCHS=arm64|ONLY_ACTIVE_ARCH=YES|VALID_ARCHS=arm64) ;;
    ARCHS=*|ARCHS\[*|VALID_ARCHS=*|VALID_ARCHS\[*|ONLY_ACTIVE_ARCH=*|-arch)
      echo "iOS test runners support only arm64; architecture overrides are not supported" >&2
      exit 2
      ;;
  esac
  if [[ "${passed_xcode_options[$option_index]}" == -destination ]]; then
    if ((option_index + 1 >= ${#passed_xcode_options[@]})); then
      echo "-destination requires a value" >&2
      exit 2
    fi
    destination="${passed_xcode_options[$((option_index + 1))]}"
  fi
done
IFS=',' read -r -a destination_parts <<<"$destination"
for part in "${destination_parts[@]}"; do
  case "$part" in
    arch=arm64) ;;
    arch=*)
      echo "iOS test runners support only arm64 destinations" >&2
      exit 2
      ;;
  esac
done
project="${CUTOUT_IOS_APP_PROJECT:-swift/CutoutMobile/CutoutApp.xcodeproj}"
scheme="${CUTOUT_IOS_APP_SCHEME:-CutoutApp}"
derived_data="${CUTOUT_IOS_UI_TEST_DERIVED_DATA:-$root/target/xcode-ui-tests}"
spotify_client_id=""
if [[ "$destination" == platform=iOS,* ]]; then
  if [[ "${CUTOUT_IOS_UI_TEST_SECRETSPEC_RESOLVED:-}" != 1 ]]; then
    export CUTOUT_IOS_UI_TEST_SECRETSPEC_RESOLVED=1
    exec secretspec run --profile development --scope ios-device-deploy \
      --reason "Build signed physical iOS UI tests" -- \
      "$script_directory/run-ios-ui-tests.sh" "${runner_arguments[@]}"
  fi
  spotify_client_id="$(cutout_require_spotify_client_id)" || exit
fi
lock_directory="$derived_data/.run-ios-ui-tests.lock"
reclaim_lock_directory="$derived_data/.run-ios-ui-tests.lock.reclaim"
lock_acquired=false
lock_owner_written=false
reclaim_lock_held=false
cleanup_started=false
my_pid=""
my_start=""
lock_owner_pid=""
lock_owner_start=""
active_child_pid=""
simulator_device=""
prior_appearance=""
prior_increase_contrast=""
prior_content_size=""

process_start_time() {
  local pid="$1" output
  output="$(/bin/ps -o lstart= -p "$pid" 2>/dev/null || true)"
  output="${output#"${output%%[![:space:]]*}"}"
  output="${output%"${output##*[![:space:]]}"}"
  printf '%s' "$output"
}

read_lock_owner() {
  local owner_file="$1" line
  lock_owner_pid=""
  lock_owner_start=""
  [[ -f "$owner_file" ]] || return 1
  while IFS= read -r line || [[ -n "$line" ]]; do
    case "$line" in
      pid=*) lock_owner_pid="${line#pid=}" ;;
      start=*) lock_owner_start="${line#start=}" ;;
    esac
  done <"$owner_file"
  [[ "$lock_owner_pid" =~ ^[0-9]+$ && -n "$lock_owner_start" ]]
}

write_lock_owner() {
  local owner_pid="$1" owner_start="$2" tmp_owner
  tmp_owner="$lock_directory/.owner.$$.$RANDOM"
  if ! printf 'pid=%s\nstart=%s\n' "$owner_pid" "$owner_start" >"$tmp_owner"; then
    rm -f "$tmp_owner" 2>/dev/null || true
    return 1
  fi
  if ! mv -f "$tmp_owner" "$lock_directory/owner"; then
    rm -f "$tmp_owner" 2>/dev/null || true
    return 1
  fi
}

is_lock_owner_stale() {
  local owner_pid="$1" recorded_start="$2" current_start kill_err
  if kill_err="$(LC_ALL=C /bin/kill -0 "$owner_pid" 2>&1)"; then
    :
  elif [[ "$kill_err" == *"Operation not permitted"* ]]; then
    :
  else
    return 0
  fi
  current_start="$(process_start_time "$owner_pid")"
  if [[ -z "$current_start" || "$current_start" != "$recorded_start" ]]; then
    return 0
  fi
  return 1
}

release_reclaim_lock() {
  if [[ "$reclaim_lock_held" == true ]]; then
    rmdir "$reclaim_lock_directory" 2>/dev/null || true
    reclaim_lock_held=false
  fi
}

collect_descendants() {
  local parent="$1" child
  for child in $(/usr/bin/pgrep -P "$parent" 2>/dev/null || true); do
    collect_descendants "$child"
    printf '%s\n' "$child"
  done
}

stop_process_tree() {
  local root_pid="$1"
  local -a tree_pids=()
  local child="" any_alive=false
  [[ -n "$root_pid" ]] || return 0
  while IFS= read -r child; do
    [[ -n "$child" ]] && tree_pids+=("$child")
  done < <(collect_descendants "$root_pid")
  tree_pids+=("$root_pid")

  # Signal descendants bottom-up before root_pid so child trees stay intact.
  for child in "${tree_pids[@]}"; do
    /bin/kill -TERM "$child" 2>/dev/null || true
  done
  for _ in {1..10}; do
    any_alive=false
    for child in "${tree_pids[@]}"; do
      if /bin/kill -0 "$child" 2>/dev/null; then
        any_alive=true
        break
      fi
    done
    [[ "$any_alive" == false ]] && break
    sleep 0.1
  done
  if /bin/kill -0 "$root_pid" 2>/dev/null; then
    while IFS= read -r child; do
      [[ -n "$child" ]] && tree_pids+=("$child")
    done < <(collect_descendants "$root_pid")
  fi
  for child in "${tree_pids[@]}"; do
    /bin/kill -KILL "$child" 2>/dev/null || true
  done
  wait "$root_pid" 2>/dev/null || true
}

acquire_lock() {
  local owner_pid_local owner_start_local
  local missing_owner_attempts=0 max_missing_owner_attempts=20
  local reclaim_attempts=0 max_reclaim_attempts=20
  local total_attempts=0 max_total_attempts=50

  my_pid="$$"
  my_start="$(process_start_time "$my_pid")"
  if [[ -z "$my_start" ]]; then
    echo "failed to determine process start time for iOS UI test lock" >&2
    return 1
  fi

  mkdir -p "$derived_data"

  while (( total_attempts < max_total_attempts )); do
    total_attempts=$((total_attempts + 1))

    if mkdir "$lock_directory" 2>/dev/null; then
      lock_acquired=true
      lock_owner_written=false
      if ! write_lock_owner "$my_pid" "$my_start"; then
        echo "failed to write owner metadata for iOS UI test lock" >&2
        return 1
      fi
      lock_owner_written=true
      return 0
    fi

    if [[ ! -d "$lock_directory" ]]; then
      continue
    fi

    if ! read_lock_owner "$lock_directory/owner"; then
      missing_owner_attempts=$((missing_owner_attempts + 1))
      if (( missing_owner_attempts < max_missing_owner_attempts )); then
        sleep 0.05
        continue
      fi
      echo "iOS UI tests are already running for $derived_data" >&2
      return 1
    fi

    owner_pid_local="$lock_owner_pid"
    owner_start_local="$lock_owner_start"

    if ! is_lock_owner_stale "$owner_pid_local" "$owner_start_local"; then
      echo "iOS UI tests are already running for $derived_data" >&2
      return 1
    fi

    if ! mkdir "$reclaim_lock_directory" 2>/dev/null; then
      reclaim_attempts=$((reclaim_attempts + 1))
      if (( reclaim_attempts < max_reclaim_attempts )); then
        sleep 0.05
        continue
      fi
      echo "iOS UI tests are already running for $derived_data" >&2
      return 1
    fi
    reclaim_lock_held=true

    if [[ ! -d "$lock_directory" ]]; then
      release_reclaim_lock
      continue
    fi

    if ! read_lock_owner "$lock_directory/owner"; then
      release_reclaim_lock
      missing_owner_attempts=$((missing_owner_attempts + 1))
      if (( missing_owner_attempts < max_missing_owner_attempts )); then
        sleep 0.05
        continue
      fi
      echo "iOS UI tests are already running for $derived_data" >&2
      return 1
    fi

    owner_pid_local="$lock_owner_pid"
    owner_start_local="$lock_owner_start"

    if ! is_lock_owner_stale "$owner_pid_local" "$owner_start_local"; then
      release_reclaim_lock
      echo "iOS UI tests are already running for $derived_data" >&2
      return 1
    fi

    echo "reclaiming stale iOS UI test lock for $derived_data (pid=$owner_pid_local)" >&2
    rm -f "$lock_directory/owner" "$lock_directory"/.owner.* 2>/dev/null || true
    if ! rmdir "$lock_directory" 2>/dev/null; then
      release_reclaim_lock
      echo "iOS UI tests are already running for $derived_data" >&2
      return 1
    fi

    if mkdir "$lock_directory" 2>/dev/null; then
      lock_acquired=true
      lock_owner_written=false
      if ! write_lock_owner "$my_pid" "$my_start"; then
        release_reclaim_lock
        echo "failed to write owner metadata for iOS UI test lock" >&2
        return 1
      fi
      lock_owner_written=true
      release_reclaim_lock
      return 0
    fi

    release_reclaim_lock
  done

  echo "iOS UI tests are already running for $derived_data" >&2
  return 1
}

cleanup() {
  cleanup_status="${1:-$?}"
  local restore_status=0 current_owner_pid="" current_owner_start=""
  if [[ "$cleanup_started" == true ]]; then
    exit "$cleanup_status"
  fi
  cleanup_started=true
  trap - EXIT
  trap '' INT TERM HUP
  set +e

  if [[ -n "$active_child_pid" ]]; then
    stop_process_tree "$active_child_pid"
    active_child_pid=""
  fi

  if [[ -n "$simulator_device" ]]; then
    [[ -z "$prior_appearance" ]] || /usr/bin/xcrun simctl ui "$simulator_device" appearance "$prior_appearance" >/dev/null || restore_status=$?
    [[ -z "$prior_increase_contrast" ]] || /usr/bin/xcrun simctl ui "$simulator_device" increase_contrast "$prior_increase_contrast" >/dev/null || restore_status=$?
    [[ -z "$prior_content_size" ]] || /usr/bin/xcrun simctl ui "$simulator_device" content_size "$prior_content_size" >/dev/null || restore_status=$?
  fi

  if [[ "$lock_acquired" == true && -d "$lock_directory" ]]; then
    if [[ -f "$lock_directory/owner" ]]; then
      if read_lock_owner "$lock_directory/owner"; then
        current_owner_pid="$lock_owner_pid"
        current_owner_start="$lock_owner_start"
      fi
      if [[ "$current_owner_pid" == "$my_pid" && "$current_owner_start" == "$my_start" ]]; then
        rm -f "$lock_directory/owner" "$lock_directory"/.owner.* || restore_status=$?
        rmdir "$lock_directory" || restore_status=$?
      fi
    elif [[ "$lock_owner_written" == false ]]; then
      rm -f "$lock_directory"/.owner.* || restore_status=$?
      rmdir "$lock_directory" || restore_status=$?
    fi
    lock_acquired=false
  fi

  release_reclaim_lock

  if (( cleanup_status == 0 && restore_status != 0 )); then
    echo "failed to restore simulator UI settings or release the test lock" >&2
    cleanup_status=$restore_status
  fi
  exit "$cleanup_status"
}
trap 'cleanup' EXIT
trap 'cleanup 129' HUP
trap 'cleanup 130' INT
trap 'cleanup 143' TERM

acquire_lock || exit 1

if [[ -n "$requested_appearance$requested_increase_contrast$requested_content_size" ]]; then
  if [[ "$destination" != platform=iOS\ Simulator,* ]]; then
    echo "simulator UI settings require an iOS Simulator destination" >&2
    exit 2
  fi
  if [[ "$destination" =~ ,id=([^,]+) ]]; then
    simulator_device="${BASH_REMATCH[1]}"
  elif [[ "$destination" =~ ,name=([^,]+) ]]; then
    simulator_device="${BASH_REMATCH[1]}"
  else
    echo "simulator UI settings require a destination with id= or name=" >&2
    exit 2
  fi

  case "$requested_appearance" in
    ""|light|dark) ;;
    *) echo "CUTOUT_IOS_SIMULATOR_APPEARANCE must be light or dark" >&2; exit 2 ;;
  esac
  case "$requested_increase_contrast" in
    ""|enabled|disabled) ;;
    *) echo "CUTOUT_IOS_SIMULATOR_INCREASE_CONTRAST must be enabled or disabled" >&2; exit 2 ;;
  esac

  /usr/bin/xcrun simctl boot "$simulator_device" 2>/dev/null || true
  /usr/bin/xcrun simctl bootstatus "$simulator_device" -b

  if [[ -n "$requested_appearance" ]]; then
    prior_appearance="$(/usr/bin/xcrun simctl ui "$simulator_device" appearance)"
    /usr/bin/xcrun simctl ui "$simulator_device" appearance "$requested_appearance"
    [[ "$(/usr/bin/xcrun simctl ui "$simulator_device" appearance)" == "$requested_appearance" ]]
  fi
  if [[ -n "$requested_increase_contrast" ]]; then
    prior_increase_contrast="$(/usr/bin/xcrun simctl ui "$simulator_device" increase_contrast)"
    /usr/bin/xcrun simctl ui "$simulator_device" increase_contrast "$requested_increase_contrast"
    [[ "$(/usr/bin/xcrun simctl ui "$simulator_device" increase_contrast)" == "$requested_increase_contrast" ]]
  fi
  if [[ -n "$requested_content_size" ]]; then
    prior_content_size="$(/usr/bin/xcrun simctl ui "$simulator_device" content_size)"
    /usr/bin/xcrun simctl ui "$simulator_device" content_size "$requested_content_size"
    [[ "$(/usr/bin/xcrun simctl ui "$simulator_device" content_size)" == "$requested_content_size" ]]
  fi
fi

xcodebuild_args=(
  -project "$root/$project"
  -scheme "$scheme"
  -destination "$destination"
  -derivedDataPath "$derived_data"
)

if [[ "$destination" == platform=iOS,* ]]; then
  cutout_validate_xcode_auth_env || exit
  auth_args=()
  while IFS= read -r -d '' arg; do
    auth_args+=("$arg")
  done < <(cutout_xcode_auth_args)
  xcodebuild_args=(
    -project "$root/$project"
    -scheme "$scheme"
    -destination "$destination"
    -derivedDataPath "$derived_data"
    -allowProvisioningUpdates
    ${auth_args[@]+"${auth_args[@]}"}
    CODE_SIGNING_ALLOWED=YES
    CODE_SIGNING_REQUIRED=YES
    CODE_SIGN_STYLE=Automatic
    CODE_SIGN_IDENTITY="Apple Development"
    DEVELOPMENT_TEAM="$(cutout_ios_development_team)"
  )
fi
xcodebuild_args+=("$@")
xcodebuild_args+=(ARCHS=arm64 ONLY_ACTIVE_ARCH=YES)
if [[ -n "$spotify_client_id" ]]; then
  xcodebuild_args+=("SPOTIFY_CLIENT_ID=$spotify_client_id")
fi
if [[ "$quiet" == true ]]; then
  xcodebuild_args+=(-quiet)
fi

run_managed_command() {
  local status=0
  "$@" &
  active_child_pid=$!
  wait "$active_child_pid" || status=$?
  active_child_pid=""
  return "$status"
}

run_timed_xcodebuild() {
  local duration="$1"
  shift
  local pid deadline=$((SECONDS + duration)) status=0
  "$@" &
  pid=$!
  active_child_pid="$pid"
  while /bin/kill -0 "$pid" 2>/dev/null; do
    if (( SECONDS >= deadline )); then
      stop_process_tree "$pid"
      active_child_pid=""
      return 124
    fi
    sleep 0.2
  done
  wait "$pid" || status=$?
  active_child_pid=""
  return "$status"
}

if [[ "$clean" == true ]]; then
  run_managed_command cargo cutout xcodebuild -- "${xcodebuild_args[@]}" clean
fi

if [[ "$mode" == "enumerate-tests" ]]; then
  if [[ -e "$enumeration_output" ]]; then
    echo "test enumeration output already exists: $enumeration_output" >&2
    exit 2
  fi
  mkdir -p "$(dirname "$enumeration_output")"
  run_managed_command cargo cutout xcodebuild -- \
    "${xcodebuild_args[@]}" \
    -parallel-testing-enabled NO \
    -enumerate-tests \
    -test-enumeration-style flat \
    -test-enumeration-format json \
    -test-enumeration-output-path "$enumeration_output" \
    test
  enumeration_errors="$(jq '[.errors[]?] | length' "$enumeration_output")"
  enumerated_test_count="$(jq '[.values[].enabledTests | length] | add // 0' "$enumeration_output")"
  if [[ "$enumeration_errors" -ne 0 || "$enumerated_test_count" -eq 0 ]]; then
    echo "Xcode test enumeration returned $enumerated_test_count tests and $enumeration_errors errors" >&2
    exit 1
  fi
  echo "Enumerated $enumerated_test_count iOS UI tests ($enumeration_output)"
  exit 0
fi

if [[ -n "$requested_timeout" ]]; then
  ui_test_run_timeout="$requested_timeout"
elif [[ " ${xcodebuild_args[*]} " == *" -only-testing:"* ]]; then
  ui_test_run_timeout=150
else
  ui_test_run_timeout=1800
fi

if [[ "$mode" == "test" ]]; then
  result_bundle="$(cutout_create_ios_ui_test_result_bundle "$derived_data")"
  test_status=0
  test_started_at=$SECONDS
  if run_timed_xcodebuild "$ui_test_run_timeout" \
    cargo cutout xcodebuild -- \
    "${xcodebuild_args[@]}" \
    -parallel-testing-enabled NO \
    -collect-test-diagnostics never \
    -test-timeouts-enabled YES \
    -default-test-execution-time-allowance 120 \
    -maximum-test-execution-time-allowance 360 \
    -resultBundlePath "$result_bundle" \
    test
  then
    :
  else
    test_status=$?
  fi

  if [[ ! -f "$result_bundle/Info.plist" ]]; then
    echo "iOS UI test failed without a complete .xcresult; do not treat this run as product evidence" >&2
    exit 1
  fi

  if [[ "$test_status" -eq 0 ]]; then
    if [[ -n "$spotify_client_id" ]]; then
      cutout_verify_embedded_spotify_client_id \
        "$derived_data/Build/Products/Debug-iphoneos/CutoutApp.app" \
        "$spotify_client_id" || exit
    fi
    result_summary="$(/usr/bin/xcrun xcresulttool get test-results summary --path "$result_bundle")"
    test_count="$(cutout_require_complete_ios_ui_test_summary "$result_summary")" || exit 1
    echo "iOS UI tests passed: $test_count in $((SECONDS - test_started_at))s ($result_bundle)"
  fi

  exit "$test_status"
fi

run_managed_command cargo cutout xcodebuild -- "${xcodebuild_args[@]}" build-for-testing
if [[ -n "$spotify_client_id" ]]; then
  cutout_verify_embedded_spotify_client_id \
    "$derived_data/Build/Products/Debug-iphoneos/CutoutApp.app" \
    "$spotify_client_id"
fi
