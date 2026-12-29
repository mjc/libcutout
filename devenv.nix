{
  pkgs,
  lib,
  config,
  ...
}:

let
  androidCi = (config.env.CUTOUT_ANDROID_CI or "") == "1";
  cutoutSwiftFormat = import ./nix/swift-format { inherit pkgs; };
  cutoutCargoSwift = import ./nix/cargo-swift { inherit pkgs; };
  swiftToolchainCheck = ''
    expected_developer_dir="''${CUTOUT_DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
    if [[ "''${DEVELOPER_DIR:-}" != "$expected_developer_dir" || -n "''${SDKROOT:-}" ]]; then
      echo "Devenv must select $expected_developer_dir and clear inherited SDKROOT before running Swift" >&2
      exit 1
    fi
    # A version check alone misses mismatched SDKs. Exercise SDK module loading
    # with the same bare Swift compiler used by direct shell commands.
    printf 'import Foundation\n' | swiftc -typecheck -
  '';
  exportIosIpa =
    method: sub:
    let
      isAdHoc = method == "ad-hoc";
      plistMethod = if isAdHoc then "release-testing" else "app-store-connect";
      reason =
        if isAdHoc then
          "Export a signed CutoutApp ad-hoc archive"
        else
          "Export a signed CutoutApp App Store Connect IPA without uploading it";
      exportScript = ''
        base="$DEVENV_ROOT/target/${sub}"
        arc_path="$base/CutoutApp.xcarchive"
        exp_dir="$base/export"
        team="''${CUTOUT_IOS_DEVELOPMENT_TEAM:-2RH32Y5HM5}"
        spotify_id="''${CUTOUT_SPOTIFY_CLIENT_ID:?CUTOUT_SPOTIFY_CLIENT_ID is required}"
        auth_args=()
        key_path="''${CUTOUT_APPSTORE_AUTH_KEY_PATH:-}"
        key_id="''${CUTOUT_APPSTORE_AUTH_KEY_ID:-}"
        issuer_id="''${CUTOUT_APPSTORE_AUTH_KEY_ISSUER_ID:-}"
        if [[ -n "$key_path" || -n "$key_id" || -n "$issuer_id" ]]; then
          if [[ -z "$key_path" || -z "$key_id" || -z "$issuer_id" ]]; then
            echo "Set all three CUTOUT_APPSTORE_AUTH_KEY_{PATH,ID,ISSUER_ID} values together" >&2
            exit 1
          fi
          if [[ ! -f "$key_path" ]]; then
            echo "CUTOUT_APPSTORE_AUTH_KEY_PATH does not point to an existing file: $key_path" >&2
            exit 1
          fi
          auth_args=(
            -authenticationKeyPath "$key_path"
            -authenticationKeyID "$key_id"
            -authenticationKeyIssuerID "$issuer_id"
          )
        fi
        signing_args=(
          CODE_SIGNING_ALLOWED=YES
          CODE_SIGNING_REQUIRED=YES
          CODE_SIGN_STYLE=Automatic
          "DEVELOPMENT_TEAM=$team"
        )
        if [[ -n "''${CUTOUT_IOS_APP_BUNDLE_ID:-}" ]]; then
          signing_args+=("PRODUCT_BUNDLE_IDENTIFIER=$CUTOUT_IOS_APP_BUNDLE_ID")
        fi
        cargo cutout xcodebuild -- \
          -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
          -scheme CutoutApp \
          -destination 'generic/platform=iOS' \
          -archivePath "$arc_path" \
          -allowProvisioningUpdates \
          "''${auth_args[@]+"''${auth_args[@]}"}" \
          "''${signing_args[@]}" \
          "SPOTIFY_CLIENT_ID=$spotify_id" \
          archive
        rm -rf "$exp_dir"
        mkdir -p "$exp_dir"
        plist_dir="$(mktemp -d)"
        trap 'rm -rf "$plist_dir"' EXIT
        plist="$plist_dir/ExportOptions.plist"
        esc_team="''${team//&/&amp;}"
        esc_team="''${esc_team//</&lt;}"
        esc_team="''${esc_team//>/&gt;}"
        team_xml=""
        if [[ -n "$team" ]]; then
          team_xml="<key>teamID</key><string>$esc_team</string>"
        fi
        printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>method</key><string>${plistMethod}</string><key>signingStyle</key><string>automatic</string>%s</dict></plist>\n' "$team_xml" > "$plist"
        /usr/bin/xcrun xcodebuild -exportArchive \
          -archivePath "$arc_path" \
          -exportPath "$exp_dir" \
          -exportOptionsPlist "$plist" \
          -allowProvisioningUpdates \
          "''${auth_args[@]+"''${auth_args[@]}"}"
        shopt -s nullglob
        ipas=("$exp_dir"/*.ipa)
        if (( ''${#ipas[@]} == 0 )); then
          echo "no .ipa produced in $exp_dir" >&2
          exit 1
        fi
        printf '%s\n' "''${ipas[0]}"
      '';
    in
    assert method == "ad-hoc" || method == "app-store";
    {
      exec = ''
        secretspec run --profile development --scope ios-ad-hoc-export --reason ${lib.escapeShellArg reason} -- \
          bash -euo pipefail -c ${lib.escapeShellArg exportScript}
      '';
      after = [ "check:xcode-ios" ];
    };
  swiftTask = command: {
    exec = command;
    after = [ "check:xcode-ios" ];
  };
  iosSimulatorTestDestination =
    "$"
    + "{CUTOUT_IOS_TEST_DESTINATION:-"
    + "$"
    + "{CUTOUT_IOS_SIMULATOR_DESTINATION:-platform=iOS Simulator,name=Cutout iPhone 15 iOS 27,OS=latest}}";
  nightlyRust = pkgs.rust-bin.nightly.latest.default;
  androidMinApi = "33";
  androidApi = "37";
  androidMinorApi = "2";
  androidPlatform = "${androidApi}.${androidMinorApi}";
  wearOsPlatform = androidPlatform;
  androidSystemImageType = "google_apis_ps16k";
  androidBuildTools = "37.0.0";
  androidPackages = (pkgs.androidenv.override { licenseAccepted = true; }).composeAndroidPackages {
    repoJson = ./nix/android-repository.json;
    cmdLineToolsVersion = "23.0";
    platformToolsVersion = "37.0.1";
    emulatorVersion = "37.2.12";
    includeNDK = true;
    ndkVersion = "30.0.16248370";
    platformVersions = [ androidPlatform ];
    buildToolsVersions = [ androidBuildTools ];
    toolsVersion = null;
    includeEmulator = pkgs.stdenv.hostPlatform.system == "x86_64-linux";
    includeSystemImages = pkgs.stdenv.hostPlatform.system == "x86_64-linux";
    systemImageTypes = [ androidSystemImageType ];
    abiVersions = [ "x86_64" ];
    cmakeVersions = [ ];
  };
  androidNdk = androidPackages.ndk-bundle;
  androidNdkRoot = "${androidNdk}/libexec/android-sdk/ndk-bundle";
  androidNdkHost = if pkgs.stdenv.isDarwin then "darwin-x86_64" else "linux-x86_64";
  androidArm64Clang = "${androidNdkRoot}/toolchains/llvm/prebuilt/${androidNdkHost}/bin/aarch64-linux-android${androidMinApi}-clang";
  androidLlvmAr = "${androidNdkRoot}/toolchains/llvm/prebuilt/${androidNdkHost}/bin/llvm-ar";
  cutoutCargoFuzz = pkgs.writeShellScriptBin "cutout-cargo-fuzz" ''
    export PATH="${nightlyRust}/bin:${pkgs.cargo-fuzz}/bin:$PATH"
    exec cargo fuzz "$@"
  '';
in
{
  languages.rust = {
    enable = true;
    toolchainFile = ./rust-toolchain.toml;
    clangLinker.enable = false;
  };
  overlays = [
    (final: prev: {
      cargo-nextest =
        let
          binaries = {
            aarch64-darwin = {
              url = "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.152/cargo-nextest-0.9.152-universal-apple-darwin.tar.gz";
              hash = "sha256-L631ffQkPmkfCI7jv/T0q5rxbaDJWh24S1yxaF4JinY=";
            };
            x86_64-linux = {
              url = "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.152/cargo-nextest-0.9.152-x86_64-unknown-linux-gnu.tar.gz";
              hash = "sha256-0Dm0PD4JWEQbatCjnIiE0Biz0uj7mSjyCQdLEQC14Xo=";
            };
            aarch64-linux = {
              url = "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.152/cargo-nextest-0.9.152-aarch64-unknown-linux-gnu.tar.gz";
              hash = "sha256-yh+BpbhlM+tFq5fgBkqojpJeU6q5ppjKYzGnytH4Xwc=";
            };
          };
          binary = binaries.${prev.stdenv.hostPlatform.system};
        in
        prev.stdenvNoCC.mkDerivation {
          pname = "cargo-nextest";
          version = "0.9.152";
          src = prev.fetchurl binary;
          sourceRoot = ".";
          dontBuild = true;
          nativeBuildInputs = lib.optionals prev.stdenv.isLinux [ prev.autoPatchelfHook ];
          buildInputs = lib.optionals prev.stdenv.isLinux [ prev.stdenv.cc.cc.lib ];
          installPhase = ''
            runHook preInstall
            install -Dm755 cargo-nextest "$out/bin/cargo-nextest"
            runHook postInstall
          '';
          meta = prev.cargo-nextest.meta // {
            platforms = builtins.attrNames binaries;
          };
        };
      # Kotlin and Java tooling share this Gradle/JDK selection.
      gradle =
        (prev.gradle-packages.mkGradle {
          version = "9.9.4";
          hash = "sha256-sulIhJiiSV0S9JnVXJoW/Eixlh7wUdOE4TJ24zPen5s=";
          defaultJava = final.temurin-bin-27;
        }).wrapped;
      kotlin = (prev.kotlin.override { jre = final.temurin-bin-27; }).overrideAttrs (_: {
        version = "2.5.0";
        src = prev.fetchurl {
          url = "https://github.com/JetBrains/kotlin/releases/download/v2.5.0/kotlin-compiler-2.5.0.zip";
          hash = "sha256-7tPgyZTXWI0n906AxWI6lxGABteO0sW7dWr5eQOBWic=";
        };
      });
    })
  ];

  languages.java = {
    enable = true;
    jdk.package = pkgs.temurin-bin-27;
    lsp.enable = false;
  };
  languages.kotlin.enable = true;
  languages.nix.enable = true;

  # Keep the shared output directory serialized in one devenv invocation.
  profiles.android-ci.module = {
    env.CUTOUT_ANDROID_CI = "1";
    languages.c.lsp.enable = false;
    languages.kotlin.lsp.enable = false;
    languages.rust.lsp.enable = false;
    languages.nix.enable = false;
    treefmt.enable = false;
    tasks."test:android-ui".after = [ "test:kotlin-bindings-smoke" ];
    tasks."build:android-tests".after = [ "test:android-ui" ];
  };

  packages = [
    androidPackages.androidsdk
    pkgs.jna
    pkgs.python315
  ]
  ++ lib.optionals (!androidCi) [
    cutoutCargoFuzz
    pkgs.cargo-deny
    pkgs.cargo-fuzz
    pkgs.cargo-mutants
    pkgs.cargo-nextest
    pkgs.secretspec
  ]
  ++ lib.optionals (pkgs.stdenv.isDarwin && !androidCi) [
    cutoutCargoSwift
  ]
  ++ lib.optionals pkgs.stdenv.isLinux [
    pkgs.dbus
    pkgs.pkg-config
    # devenv maps packages into nativeBuildInputs, which activates this hook.
    pkgs.rustPlatform.bindgenHook
    pkgs.valgrind
  ];

  env.ANDROID_NDK_ROOT = androidNdkRoot;
  env.ANDROID_HOME = "${androidPackages.androidsdk}/libexec/android-sdk";
  env.ANDROID_SDK_ROOT = config.env.ANDROID_HOME;
  env.CUTOUT_WEAR_OS_COMPILE_API = wearOsPlatform;
  env.CUTOUT_ANDROID_MIN_API = androidMinApi;
  env.CUTOUT_ANDROID_API = androidApi;
  env.CUTOUT_ANDROID_API_MINOR = androidMinorApi;
  env.CUTOUT_ANDROID_SDK_PLATFORM = androidPlatform;
  env.CUTOUT_ANDROID_SYSTEM_IMAGE_TYPE = androidSystemImageType;
  env.CUTOUT_ANDROID_BUILD_TOOLS = androidBuildTools;
  env.CUTOUT_JNA_VERSION = pkgs.jna.version;
  env.CC_aarch64_linux_android = androidArm64Clang;
  env.AR_aarch64_linux_android = androidLlvmAr;
  env.CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = androidArm64Clang;
  env.CC_x86_64_linux_android = "${androidNdkRoot}/toolchains/llvm/prebuilt/${androidNdkHost}/bin/x86_64-linux-android${androidMinApi}-clang";
  env.AR_x86_64_linux_android = androidLlvmAr;
  env.CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER = "${androidNdkRoot}/toolchains/llvm/prebuilt/${androidNdkHost}/bin/x86_64-linux-android${androidMinApi}-clang";
  env.JNA_JAR = "${pkgs.jna}/share/java/jna.jar";
  env.KOTLIN_COROUTINES_JAR = "${pkgs.kotlin}/lib/kotlinx-coroutines-core-jvm.jar";

  treefmt = {
    enable = true;
    # Keep pinned third-party sources comparable with their upstream release.
    config.settings.excludes = [ "vendor/**" ];
    # Override the default ["-i"] without list concatenation so multi-file runs parallelize.
    config.settings.formatter.swift-format.options = lib.mkForce [
      "-i"
      "-p"
    ];
    config.programs = {
      nixfmt.enable = true;
      rustfmt = {
        enable = true;
        package = config.languages.rust.toolchainPackage;
      };
      swift-format = {
        enable = true;
        package = cutoutSwiftFormat;
      };
    };
  };

  # treefmt caches per file without tracking .swift-format; clear cache after config edits.
  # Keep project:quality-gate on `treefmt --ci` for uncached exhaustive checks.
  git-hooks.hooks.treefmt = {
    enable = config.treefmt.enable;
    require_serial = true;
    types_or = [
      "rust"
      "swift"
      "nix"
    ];
    excludes = [ "^vendor/" ];
    settings = {
      fail-on-change = true;
      no-cache = false;
    };
  };

  # Formatting belongs to the explicit project tasks and commits—not every
  # interactive shell or Codex command.
  tasks."devenv:treefmt:run".before = lib.mkIf config.treefmt.enable (lib.mkForce [ ]);

  tasks."project:lint".exec = ''
    cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
  '';

  tasks."project:test".exec = ''
    cargo nextest run --workspace --locked
    cargo test --workspace --doc --locked
  '';

  # One deterministic test entry point for local use and CI. Keep live-device
  # validators and deployment tasks opt-in because they require external state.
  tasks."project:tests" = {
    exec = "true";
    after = [
      "project:test"
      "test:rust-lint-policy"
      "test:kotlin-bindings-smoke"
      "test:dashboard-input"
    ]
    ++ lib.optionals pkgs.stdenv.isDarwin [
      "test:swift-package"
      "test:ios-phone-control"
      "test:ios-music-monitor"
      "test:ios-capture-staging"
      "test:shell-regressions"
    ];
  };

  tasks."project:dependency-policy".exec = ''
    cargo deny --locked check
    python3 scripts/check-phone-dependencies.py
  '';

  tasks."project:ui-ownership-policy".exec = ''
    python3 scripts/check-ui-state-ownership.py --self-test
    python3 scripts/check-ui-state-ownership.py
  '';

  tasks."check:android-camera-protocols".exec =
    "cargo check --locked -p cutout-protocols --target aarch64-linux-android";

  tasks."check:android-camera-ffi".exec =
    "cargo check --locked -p cutout-mobile-ffi --target aarch64-linux-android";

  tasks."test:rust-lint-policy".exec = "bash tests/fixtures/macro-policy/run.sh";

  tasks."test:dashboard-input".exec = ''
    cargo build --locked -p cutout-cli
    python3 tests/scripts/dashboard-input.py target/debug/cutout
  '';

  tasks."project:quality-gate" = {
    # Run formatting after the other checks so it cannot edit their inputs.
    exec = "treefmt --ci";
    after = [
      "project:lint"
      "project:tests"
      "project:dependency-policy"
      "project:ui-ownership-policy"
    ]
    ++ lib.optionals pkgs.stdenv.isDarwin [
      "build:ios-ui-tests"
    ];
  };

  tasks."build:swift-ffi-package" = {
    exec = "cargo cutout swift-ffi";
    after = [ "check:xcode-ios" ];
  };

  tasks."check:xcode-ios".exec = ''
    if [[ "$(uname -s)" != Darwin ]]; then
      echo "iOS and Xcode tasks require Darwin/Xcode" >&2
      exit 1
    fi
    ${swiftToolchainCheck}
    export DEVELOPER_DIR="''${CUTOUT_DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
    unset SDKROOT
    printf 'Using Xcode developer directory: %s\n' "$DEVELOPER_DIR"
    /usr/bin/xcrun --find xcodebuild
    /usr/bin/xcrun --find devicectl
    /usr/bin/xcrun xcodebuild -version
    /usr/bin/xcrun swift --version
    /usr/bin/xcrun --sdk iphoneos --show-sdk-path >/dev/null
  '';

  tasks."test:swift-package" = swiftTask ''
    cargo cutout swift -- test --package-path "$DEVENV_ROOT/swift/CutoutMobile" --jobs 2 --arch arm64
  '';

  tasks."validate:aero-live-connection" =
    (swiftTask ''
      echo "libcutout_commit=$(git rev-parse HEAD)"
      validator_args=( "''${CUTOUT_AERO_VALIDATION_TIMEOUT:-45}" )
      if [[ "''${CUTOUT_AERO_SETTINGS_TEST:-0}" == "1" ]]; then
        validator_args+=(--settings)
      fi
      exec cargo cutout swift -- run \
        --package-path "$DEVENV_ROOT/swift/CutoutMobile" \
        CutoutMobileLiveValidator \
        "''${validator_args[@]}"
    '')
    // {
      showOutput = true;
    };

  scripts.cutout-melk-live.exec = ''
    if [[ "$(uname -s)" != Darwin ]]; then
      echo "MELK validation requires Darwin/CoreBluetooth" >&2
      exit 1
    fi
    timeout_seconds="''${CUTOUT_MELK_VALIDATION_TIMEOUT:-60}"
    platform_identifier="''${CUTOUT_MELK_PLATFORM_IDENTIFIER:-}"
    if ! [[ "$timeout_seconds" =~ ^[0-9]+([.][0-9]+)?$ ]]; then
      echo "CUTOUT_MELK_VALIDATION_TIMEOUT must be a non-negative number of seconds" >&2
      exit 2
    fi
    echo "libcutout_commit=$(git rev-parse HEAD)"
    args=("$timeout_seconds")
    if [[ -n "$platform_identifier" ]]; then
      args+=("$platform_identifier")
    fi
    exec cargo cutout swift -- run \
      --package-path "$DEVENV_ROOT/swift/CutoutMobile" \
      MelkLightingLiveValidator \
      "''${args[@]}"
  '';

  tasks."test:kotlin-bindings-smoke".exec = ''
    python3 scripts/test-mobile-ffi.py host
  '';
  tasks."test:kotlin-bindings-smoke".after = [ "test:mobile-ffi-runner" ];
  tasks."test:mobile-ffi-runner".exec =
    "python3 -m unittest discover -s tests/mobile-ffi -p 'test_runner.py'";
  tasks."build:android-tests".exec = "python3 scripts/test-mobile-ffi.py build";
  tasks."build:android-app".after = [ "build:android-tests" ];
  tasks."build:android-release" = {
    exec = "CUTOUT_ANDROID_SKIP_UPLOAD=1 bash scripts/publish-android-alpha.sh";
    after = [ "build:android-tests" ];
  };
  tasks."deploy:android-alpha" = {
    exec = "bash scripts/publish-android-alpha.sh";
    after = [ "build:android-tests" ];
  };
  tasks."test:android-device".exec = "python3 scripts/test-mobile-ffi.py device";
  tasks."test:android-emulator".exec = "python3 scripts/test-mobile-ffi.py emulator";
  tasks."test:android-ui".exec = "python3 scripts/test-mobile-ffi.py local";
  tasks."run:android-app".exec = "python3 scripts/test-mobile-ffi.py app";
  tasks."build:ios-ui-tests" = {
    exec = ''
      cargo cutout xcodebuild -- \
        -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
        -scheme CutoutApp \
        -destination 'generic/platform=iOS Simulator' \
        -derivedDataPath "$DEVENV_ROOT/target/xcode-ui-tests" \
        -jobs 2 ARCHS=arm64 ONLY_ACTIVE_ARCH=YES -quiet build-for-testing
    '';
    after = [ "check:xcode-ios" ];
  };
  tasks."test:ios-music-monitor" = {
    exec = ''
      destination="${iosSimulatorTestDestination}"
      cargo cutout xcodebuild -- \
        -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
        -scheme CutoutAppIOSUnitTests \
        -destination "$destination" \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testActualMonitorTaskUsesPassiveAuthorizationAndCancelsOnBackground \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testSoundCloudRestorationAndSwitchingNeverDispatchAppleMusicOrHistory \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testExplicitConnectAllowsAuthorizationPrompt \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testConnectAllowsAuthorizationPromptForUnauthorizedSnapshot \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testConnectReusesAuthorizationForExistingPlaybackSnapshots \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testColdStartRestoreUsesPassiveAuthorizationAndShowsPlayer \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testRestorePlayerPreservesCurrentFeedbackWhenMonitorIsAlreadyActive \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testExplicitShutdownInvalidatesLateMonitorObservationBeforeAdapterTeardown \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testAppModelDeallocationStopsMusicMonitor \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testAppModelKeepsOneMusicMonitorAcrossStartupAndSceneResume \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testOpeningHistoricalRideDetailDoesNotDispatchMusicTransport \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testSpotifyCallbackAdmissionSurvivesEitherSceneEventOrder \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testStopWaitsForAcceptedHistoryWithoutABluetoothCaptureReceipt \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testProviderResetMakesUnsettledAcceptedObservationFailStopExplicitly \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testOptionalOldMusicReadbackCannotDelayStopOrOverwriteNewerPresentation \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testHistoryDeletionPreventsLateReadbackFromRestoringMetadataAndKeepsLivePlayer \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testStaleRideContextFailsStopBeforeOptionalErrorReadbackReturns \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testSpotifyDisconnectRemovesOnlySpotifyHistoryAndPersistsMonitoringOptOut \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testSpotifyDisconnectReportsFailedDeletionAndCanRetryWithoutReconnect \
        -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests/testSpotifyDisconnectRejectsAnObservationWhoseHistoryReadbackFinishesLate \
        -parallel-testing-enabled NO \
        -collect-test-diagnostics never \
        ARCHS=arm64 ONLY_ACTIVE_ARCH=YES \
        test
    '';
    after = [ "check:xcode-ios" ];
  };
  tasks."test:ios-phone-control" = swiftTask ''
    cargo cutout xcodebuild -- \
      -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
      -scheme CutoutAppIOSUnitTests \
      -destination "${iosSimulatorTestDestination}" \
      -only-testing:CutoutAppIOSUnitTests/PhoneDriveTests \
      -parallel-testing-enabled NO \
      -collect-test-diagnostics never \
      ARCHS=arm64 ONLY_ACTIVE_ARCH=YES test
  '';
  tasks."test:ios-locked-ride" = {
    exec = ''
      destination="${iosSimulatorTestDestination}"
      cargo cutout xcodebuild -- \
        -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
        -scheme CutoutAppIOSUnitTests \
        -destination "$destination" \
        -only-testing:CutoutAppIOSUnitTests/PhoneLocationAdapterTests \
        -only-testing:CutoutAppIOSUnitTests/LockedRideMainThreadTests \
        -only-testing:CutoutAppIOSUnitTests/RideSessionMarkerNonblockingTests \
        -parallel-testing-enabled NO \
        -collect-test-diagnostics never \
        ARCHS=arm64 ONLY_ACTIVE_ARCH=YES \
        test
    '';
    after = [ "check:xcode-ios" ];
  };
  tasks."test:ios-capture-staging" = swiftTask ''
    cargo cutout xcodebuild -- \
      -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
      -scheme CutoutMobileIOSRuntimeTests \
      -destination "${iosSimulatorTestDestination}" \
      -only-testing:CutoutMobileIOSRuntimeTests \
      -parallel-testing-enabled NO \
      -collect-test-diagnostics never \
        ARCHS=arm64 ONLY_ACTIVE_ARCH=YES test
  '';

  tasks."test:shell-regressions" = {
    # The production FFI fixture temporarily changes Rust source. Run it after
    # native checks so it cannot invalidate their captured source generations.
    after = [
      "test:swift-package"
      "test:ios-phone-control"
      "test:ios-music-monitor"
      "test:ios-capture-staging"
      "build:ios-ui-tests"
    ];
    exec = ''
      bash tests/fixtures/ffi-freshness/run.sh
      bash tests/fixtures/ffi-production/run.sh
      scripts/probe-novatek-camera.sh --self-test
      scripts/probe-novatek-camera-controls.sh --self-test
    '';
  };
  tasks."build:ios-app" = swiftTask ''
    cargo cutout xcodebuild -- \
      -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
      -scheme CutoutApp \
      -destination 'generic/platform=iOS Simulator' \
      -jobs 2 \
      ARCHS=arm64 ONLY_ACTIVE_ARCH=YES build
  '';
  tasks."run:ios-app-on-mac" = {
    exec = ''
      dd="''${CUTOUT_IOS_APP_DERIVED_DATA:-$DEVENV_ROOT/target/xcode-designed-for-iphone}"
      dest="''${CUTOUT_IOS_APP_BUILD_DESTINATION:-platform=macOS,id=00008103-001935121A8A001E}"
      spotify_args=()
      spotify_id="''${CUTOUT_SPOTIFY_CLIENT_ID:-''${SPOTIFY_CLIENT_ID:-}}"
      if [[ -n "$spotify_id" ]]; then
        spotify_args+=("SPOTIFY_CLIENT_ID=$spotify_id")
      fi
      cargo cutout xcodebuild -- \
        -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
        -scheme CutoutApp \
        -destination "$dest" \
        -configuration Debug \
        -derivedDataPath "$dd" \
        "''${spotify_args[@]+"''${spotify_args[@]}"}" \
        build
      exec /usr/bin/open -n "$dd/Build/Products/Debug-iphoneos/CutoutApp.app"
    '';
    after = [ "check:xcode-ios" ];
  };
  tasks."deploy:ios-device" = {
    exec = ''
      secretspec run --profile development --scope ios-device-deploy --reason "Deploy signed CutoutApp to a connected iPhone" -- cargo cutout ios deploy
    '';
    after = [ "check:xcode-ios" ];
  };
  tasks."export:ios-ad-hoc-ipa" = exportIosIpa "ad-hoc" "xcode-ad-hoc";
  tasks."export:ios-app-store-connect-ipa" = exportIosIpa "app-store" "xcode-app-store";

  tasks."devenv:enterTest".exec = lib.mkIf pkgs.stdenv.isDarwin swiftToolchainCheck;

  enterShell = lib.optionalString pkgs.stdenv.isDarwin ''
    export PATH="${pkgs.python315}/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
    # Nix's SDK setup can supply DEVELOPER_DIR independently of SDKROOT.
    # Keep direct Swift commands on the same Xcode toolchain as the iOS tasks.
    export DEVELOPER_DIR="''${CUTOUT_DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
    # Task environment propagation retains inherited variables when merely unset.
    export SDKROOT=""
    unset CC CXX LD AR RANLIB
    unset NIX_CC NIX_CFLAGS_COMPILE NIX_CXXSTDLIB_COMPILE NIX_LDFLAGS
    unset CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER
    unset CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER
    export RUSTC_WRAPPER=""
    export RUSTC_WORKSPACE_WRAPPER=""
  '';
}
