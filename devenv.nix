{
  pkgs,
  lib,
  config,
  ...
}:

let
  androidCi = (config.env.CUTOUT_ANDROID_CI or "") == "1";
  cutoutSwiftFormat = import ./nix/swift-format { inherit pkgs; };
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
  swiftTask = command: {
    exec = command;
    after = [ "build:swift-ffi-package" ];
  };
  iosSigningSetup = ''
    set -euo pipefail
    export DEVELOPER_DIR="''${CUTOUT_DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
    unset SDKROOT RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER
    team="''${CUTOUT_IOS_DEVELOPMENT_TEAM:-}"
    team="$(printf '%s' "$team" | sed -E 's/^[[:space:]]+|[[:space:]]+$//g')"
    [[ -n "$team" ]] || { echo "CUTOUT_IOS_DEVELOPMENT_TEAM is required" >&2; exit 1; }
    spotify_id="''${CUTOUT_SPOTIFY_CLIENT_ID:-''${SPOTIFY_CLIENT_ID:-}}"
    [[ -n "''${spotify_id//[[:space:]]/}" ]] || { echo "CUTOUT_SPOTIFY_CLIENT_ID or SPOTIFY_CLIENT_ID is required" >&2; exit 1; }
    auth_args=()
    key_path="''${CUTOUT_APPSTORE_AUTH_KEY_PATH:-}"
    key_id="''${CUTOUT_APPSTORE_AUTH_KEY_ID:-}"
    key_issuer="''${CUTOUT_APPSTORE_AUTH_KEY_ISSUER_ID:-}"
    if [[ -n "$key_path" || -n "$key_id" || -n "$key_issuer" ]]; then
      [[ -n "$key_path" && -n "$key_id" && -n "$key_issuer" ]] || {
        echo "App Store auth key path, ID, and issuer ID must all be set or all unset" >&2
        exit 1
      }
      [[ -f "$key_path" ]] || { echo "auth key does not exist: $key_path" >&2; exit 1; }
      auth_args=(-authenticationKeyPath "$key_path" -authenticationKeyID "$key_id" -authenticationKeyIssuerID "$key_issuer")
    fi
    bundle_args=()
    if [[ -n "''${CUTOUT_IOS_APP_BUNDLE_ID:-}" && -n "''${CUTOUT_IOS_APP_BUNDLE_ID//[[:space:]]/}" ]]; then
      bundle_args+=("PRODUCT_BUNDLE_IDENTIFIER=$CUTOUT_IOS_APP_BUNDLE_ID")
    fi
  '';
  iosExportTask =
    {
      sub,
      plistMethod,
      reason,
    }:
    swiftTask ''
      secretspec run --profile development --scope ios-signing --reason ${lib.escapeShellArg reason} -- bash -euo pipefail -c ${lib.escapeShellArg ''
        ${iosSigningSetup}
        tmp="$(mktemp -d)"
        trap 'rm -rf "$tmp"' EXIT
        base="$DEVENV_ROOT/${sub}"
        arc="$base/CutoutApp.xcarchive"
        exp="$base/export"
        /usr/bin/xcrun xcodebuild \
          -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
          -scheme CutoutApp \
          -destination 'generic/platform=iOS' \
          -allowProvisioningUpdates \
          "''${auth_args[@]+"''${auth_args[@]}"}" \
          CODE_SIGNING_ALLOWED=YES CODE_SIGNING_REQUIRED=YES CODE_SIGN_STYLE=Automatic \
          "DEVELOPMENT_TEAM=$team" "SPOTIFY_CLIENT_ID=$spotify_id" \
          "''${bundle_args[@]+"''${bundle_args[@]}"}" \
          -archivePath "$arc" archive
        rm -rf "$exp"
        mkdir -p "$exp"
        python3 - "$team" "$tmp/ExportOptions.plist" <<'PY'
        import html, sys
        team, out = sys.argv[1], sys.argv[2]
        with open(out, "w", encoding="utf-8") as f:
            f.write(
                '<?xml version="1.0" encoding="UTF-8"?>'
                '<plist version="1.0"><dict>'
                '<key>method</key><string>${plistMethod}</string>'
                '<key>signingStyle</key><string>automatic</string>'
                f'<key>teamID</key><string>{html.escape(team)}</string>'
                '</dict></plist>\n'
            )
        PY
        /usr/bin/xcrun xcodebuild -exportArchive \
          -archivePath "$arc" \
          -exportPath "$exp" \
          -exportOptionsPlist "$tmp/ExportOptions.plist" \
          -allowProvisioningUpdates \
          "''${auth_args[@]+"''${auth_args[@]}"}"
        shopt -s nullglob
        ipas=("$exp"/*.ipa)
        [[ "''${#ipas[@]}" -gt 0 ]] || { echo "no .ipa produced in $exp" >&2; exit 1; }
        printf '%s\n' "''${ipas[0]}"
      ''}
    '';
  iosSimulatorTestDestination =
    "$"
    + "{CUTOUT_IOS_TEST_DESTINATION:-"
    + "$"
    + "{CUTOUT_IOS_SIMULATOR_DESTINATION:-platform=iOS Simulator,name=Cutout iPhone 15 iOS 27,OS=latest}}";
  androidMinApi = "33";
  androidApi = "37";
  androidMinorApi = "2";
  androidPlatform = "${androidApi}.${androidMinorApi}";
  wearOsPlatform = androidPlatform;
  androidBuildTools = "37.0.0";
  androidPackages = (pkgs.androidenv.override { licenseAccepted = true; }).composeAndroidPackages {
    repoJson = ./nix/android-repository.json;
    cmdLineToolsVersion = "23.0";
    platformToolsVersion = "37.0.1";
    includeNDK = true;
    ndkVersion = "30.0.16248370";
    platformVersions = [ androidPlatform ];
    buildToolsVersions = [ androidBuildTools ];
    toolsVersion = null;
    cmakeVersions = [ ];
  };
  androidNdk = androidPackages.ndk-bundle;
  androidNdkRoot = "${androidNdk}/libexec/android-sdk/ndk-bundle";
  androidNdkHost = if pkgs.stdenv.isDarwin then "darwin-x86_64" else "linux-x86_64";
  androidArm64Clang = "${androidNdkRoot}/toolchains/llvm/prebuilt/${androidNdkHost}/bin/aarch64-linux-android${androidMinApi}-clang";
  androidLlvmAr = "${androidNdkRoot}/toolchains/llvm/prebuilt/${androidNdkHost}/bin/llvm-ar";
  androidGradle = "gradle --no-daemon --max-workers=2 --console=plain --project-cache-dir \"$DEVENV_ROOT/target/android-tests/gradle-cache\" -p \"$DEVENV_ROOT/android\"";
  androidDeviceTask =
    {
      runTests,
    }:
    ''
      set -euo pipefail
      selector="''${CUTOUT_ANDROID_DEVICE:-}"
      expected_serial="''${CUTOUT_ANDROID_SERIAL:-}"
      mapfile -t attached < <(adb devices -l | awk 'NR > 1 && ($2 == "device" || $2 == "offline" || $2 == "unauthorized") { print $1 " " $2 }')
      if [[ -z "$selector" ]]; then
        if [[ "''${#attached[@]}" -ne 1 ]]; then
          echo "Select one device explicitly with CUTOUT_ANDROID_DEVICE" >&2
          exit 1
        fi
        selector="''${attached[0]%% *}"
      fi
      state=""
      for entry in "''${attached[@]}"; do
        if [[ "''${entry%% *}" == "$selector" ]]; then
          state="''${entry#* }"
          break
        fi
      done
      if [[ "$state" != "device" ]]; then
        echo "Android device '$selector' is ''${state:-missing}" >&2
        exit 1
      fi
      serial="$(adb -s "$selector" shell getprop ro.serialno | tr -d '\r')"
      api="$(adb -s "$selector" shell getprop ro.build.version.sdk | tr -d '\r')"
      abi="$(adb -s "$selector" shell getprop ro.product.cpu.abi | tr -d '\r')"
      emulator="$(adb -s "$selector" shell getprop ro.kernel.qemu | tr -d '\r')"
      if [[ -z "$serial" || "$abi" != "arm64-v8a" || "$api" -lt 33 || "$emulator" == "1" ]]; then
        echo "Expected a physical ARM64 Android 33+ phone (serial=$serial abi=$abi api=$api emulator=$emulator)" >&2
        exit 1
      fi
      if [[ -n "$expected_serial" && "$serial" != "$expected_serial" ]]; then
        echo "Physical serial does not match CUTOUT_ANDROID_SERIAL; nothing installed" >&2
        exit 1
      fi
      ${androidGradle} assembleDebug${lib.optionalString runTests " assembleDebugAndroidTest"}
      apk_path() {
        local dir="$DEVENV_ROOT/target/android-tests/build/outputs/apk/$1"
        python3 - "$dir" <<'PY'
      import json, sys
      from pathlib import Path
      folder = Path(sys.argv[1])
      elems = json.loads((folder / "output-metadata.json").read_text())["elements"]
      if len(elems) != 1:
          raise SystemExit(f"Expected exactly one APK in {folder}, found {elems}")
      print(folder / elems[0]["outputFile"])
      PY
      }
      adb -s "$selector" install -r -t "$(apk_path debug)"
      ${lib.optionalString runTests ''
        adb -s "$selector" install -r -t "$(apk_path androidTest/debug)"
        out="$(adb -s "$selector" shell am instrument -w -r lol.cutout.test/androidx.test.runner.AndroidJUnitRunner)"
        printf '%s' "$out"
        python3 - "$selector" "$out" <<'PY'
        import sys
        selector, out = sys.argv[1], sys.argv[2]
        status, results, expected, final_code = {}, [], None, None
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
            raise SystemExit("Android instrumentation failed or did not finish advertised tests")
        print(f"PASS {len(results)} Android tests over {selector}", flush=True)
        PY
      ''}
      ${lib.optionalString (!runTests) ''
        launch="$(adb -s "$selector" shell am start -W -n lol.cutout/.MainActivity)"
        printf '%s\n' "$launch"
        if [[ "$launch" != *"Status: ok"* ]]; then
          echo "Android did not confirm activity launch" >&2
          exit 1
        fi
      ''}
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
      # Java tooling shares this Gradle/JDK selection.
      gradle =
        (prev.gradle-packages.mkGradle {
          version = "9.9.4";
          hash = "sha256-sulIhJiiSV0S9JnVXJoW/Eixlh7wUdOE4TJ24zPen5s=";
          defaultJava = final.temurin-bin-27;
        }).wrapped;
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
    pkgs.cargo-deny
    pkgs.cargo-nextest
    pkgs.secretspec
  ]
  ++ lib.optionals pkgs.stdenv.isLinux [
    pkgs.dbus
    pkgs.pkg-config
    # devenv maps packages into nativeBuildInputs, which activates this hook.
    pkgs.rustPlatform.bindgenHook
  ];

  env.ANDROID_NDK_ROOT = androidNdkRoot;
  env.ANDROID_HOME = "${androidPackages.androidsdk}/libexec/android-sdk";
  env.ANDROID_SDK_ROOT = config.env.ANDROID_HOME;
  env.CUTOUT_WEAR_OS_COMPILE_API = wearOsPlatform;
  env.CUTOUT_ANDROID_MIN_API = androidMinApi;
  env.CUTOUT_ANDROID_API = androidApi;
  env.CUTOUT_ANDROID_API_MINOR = androidMinorApi;
  env.CUTOUT_ANDROID_SDK_PLATFORM = androidPlatform;
  env.CUTOUT_ANDROID_BUILD_TOOLS = androidBuildTools;
  env.CUTOUT_JNA_VERSION = pkgs.jna.version;
  env.CC_aarch64_linux_android = androidArm64Clang;
  env.AR_aarch64_linux_android = androidLlvmAr;
  env.CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = androidArm64Clang;
  env.JNA_JAR = "${pkgs.jna}/share/java/jna.jar";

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
      "test:kotlin-bindings-smoke"
    ]
    ++ lib.optionals pkgs.stdenv.isDarwin [
      "test:swift-package"
      "test:ios-unit"
    ];
  };

  tasks."project:dependency-policy".exec = ''
    set -euo pipefail
    cargo deny --locked check
    for target in aarch64-apple-ios aarch64-linux-android; do
      tree="$(cargo tree --locked -p cutout-mobile-ffi --target "$target" --edges normal --prefix none --format '{p}')"
      if hits="$(awk '{print $1}' <<<"$tree" | grep -E '^(cutout-server|libpq|postgres|postgis|tokio-postgres)($|-)' | sort -u)"; then
        printf 'Phone library (%s) depends on server database crates:\n%s\n' "$target" "$hits" >&2
        exit 1
      fi
    done
  '';

  tasks."check:android-camera-protocols".exec =
    "cargo check --locked -p cutout-protocols --target aarch64-linux-android";

  tasks."check:android-camera-ffi".exec =
    "cargo check --locked -p cutout-mobile-ffi --target aarch64-linux-android";

  tasks."project:quality-gate" = {
    # Run formatting after the other checks so it cannot edit their inputs.
    exec = "treefmt --ci";
    after = [
      "project:lint"
      "project:tests"
      "project:dependency-policy"
    ]
    ++ lib.optionals pkgs.stdenv.isDarwin [
      "build:ios-ui-tests"
    ];
  };

  tasks."build:swift-ffi-package" = {
    after = [ "check:xcode-ios" ];
    exec = ''
      set -euo pipefail
      export DEVELOPER_DIR="''${CUTOUT_DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
      unset SDKROOT RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER
      rust_target="$DEVENV_ROOT/target/swift-ffi/rust-target"
      gens="$DEVENV_ROOT/target/swift-ffi/generations"
      mkdir -p "$gens"
      tmp="$(mktemp -d "$gens/.tmp-XXXXXX")"
      trap 'rm -rf "$tmp"' EXIT
      CARGO_TARGET_DIR="$rust_target" IPHONEOS_DEPLOYMENT_TARGET=27.0 MACOSX_DEPLOYMENT_TARGET=27.0 \
        cargo build --release --locked -p cutout-mobile-ffi \
        --target aarch64-apple-ios --target aarch64-apple-ios-sim --target aarch64-apple-darwin
      ios_a="$rust_target/aarch64-apple-ios/release/libcutout_mobile_ffi.a"
      sim_a="$rust_target/aarch64-apple-ios-sim/release/libcutout_mobile_ffi.a"
      mac_a="$rust_target/aarch64-apple-darwin/release/libcutout_mobile_ffi.a"
      CARGO_TARGET_DIR="$DEVENV_ROOT/target" cargo run --locked --jobs 1 -p cutout-uniffi-bindgen -- \
        generate --language swift --no-format --library "$mac_a" --out-dir "$tmp/bindgen"
      swift_src="$tmp/bindgen/cutout_mobile_ffi.swift"
      header_src="$tmp/bindgen/cutout_mobile_ffiFFI.h"
      map_src="$tmp/bindgen/cutout_mobile_ffiFFI.modulemap"
      for f in "$ios_a" "$sim_a" "$mac_a" "$swift_src" "$header_src" "$map_src"; do
        [[ -s "$f" ]] || { echo "empty FFI input: $f" >&2; exit 1; }
      done
      gen="$(cat "$ios_a" "$sim_a" "$mac_a" "$swift_src" "$header_src" "$map_src" | shasum -a 256 | awk '{print $1}')"
      dest="$gens/$gen/CutoutMobileFFI"
      if [[ ! -d "$dest" ]]; then
        headers="$tmp/headers"
        stage="$tmp/pkg"
        mkdir -p "$headers/cutout_mobile_ffiFFI" "$stage/Sources/CutoutMobileFFI" "$gens/$gen"
        cp "$header_src" "$headers/cutout_mobile_ffiFFI/cutout_mobile_ffiFFI.h"
        cp "$map_src" "$headers/cutout_mobile_ffiFFI/module.modulemap"
        cp "$swift_src" "$stage/Sources/CutoutMobileFFI/cutout_mobile_ffi.swift"
        /usr/bin/xcrun xcodebuild -create-xcframework \
          -library "$ios_a" -headers "$headers" \
          -library "$sim_a" -headers "$headers" \
          -library "$mac_a" -headers "$headers" \
          -output "$stage/cutout_mobile_ffiFFI.xcframework"
        mv "$stage" "$dest"
      fi
      cat >"$tmp/Package.swift" <<EOF
      // swift-tools-version: 6.4
      // cutout-generation: $gen
      import PackageDescription
      let package = Package(
          name: "CutoutMobileFFI",
          platforms: [.iOS(.v27), .macOS(.v27)],
          products: [.library(name: "CutoutMobileFFI", targets: ["CutoutMobileFFI"])],
          targets: [
              .binaryTarget(name: "cutout_mobile_ffiFFI", path: "generations/$gen/CutoutMobileFFI/cutout_mobile_ffiFFI.xcframework"),
              .target(name: "CutoutMobileFFI", dependencies: ["cutout_mobile_ffiFFI"], path: "generations/$gen/CutoutMobileFFI/Sources/CutoutMobileFFI"),
          ]
      )
      EOF
      selector="$DEVENV_ROOT/target/swift-ffi/Package.swift"
      if ! cmp -s "$tmp/Package.swift" "$selector"; then
        cp "$tmp/Package.swift" "$selector.tmp-$$"
        mv "$selector.tmp-$$" "$selector"
      fi
      for entry in "$gens"/*; do
        name="$(basename "$entry")"
        if [[ -d "$entry" && "$name" =~ ^[0-9a-f]{64}$ && "$name" != "$gen" ]]; then
          rm -rf "$entry"
        fi
      done
    '';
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
    /usr/bin/xcrun swift test --package-path "$DEVENV_ROOT/swift/CutoutMobile" --jobs 2 --arch arm64
  '';

  tasks."test:kotlin-bindings-smoke".exec = ''
    ${androidGradle} :testDebugUnitTest --tests lol.cutout.local.LocalMobileFfiSmokeTest
  '';
  tasks."build:android-tests".exec = ''
    ${androidGradle} assembleDebug assembleDebugAndroidTest
  '';
  tasks."build:android-release" = {
    after = [ "build:android-tests" ];
    exec = ''
      set -euo pipefail
      abi="''${CUTOUT_ANDROID_ABI:-arm64-v8a}"
      keystore="''${CUTOUT_ANDROID_RELEASE_KEYSTORE:-$HOME/.config/secrets/android-release.keystore}"
      password_file="''${CUTOUT_ANDROID_RELEASE_PASSWORD_FILE:-''${CUTOUT_ANDROID_RELEASE_KEYSTORE_PASSWORD_FILE:-$HOME/.config/secrets/android-release.password}}"
      alias_name="''${CUTOUT_ANDROID_RELEASE_KEY_ALIAS:-''${CUTOUT_ANDROID_RELEASE_KEYSTORE_ALIAS:-cutout-release}}"
      expected_cert_sha256="''${CUTOUT_ANDROID_RELEASE_KEYSTORE_SHA256:-94bc38434b9423f8941e58b193dbefd14de8d7dec083e7ea4033d428110b004a}"
      expected_cert_sha256="$(printf '%s' "''${expected_cert_sha256//:/}" | tr '[:upper:]' '[:lower:]')"
      apksigner="''${ANDROID_SDK_ROOT:-}/build-tools/''${CUTOUT_ANDROID_BUILD_TOOLS:-}/apksigner"
      [[ -r "$keystore" ]] || { echo "error: missing readable Android release keystore at $keystore" >&2; exit 1; }
      [[ -s "$password_file" && -r "$password_file" ]] || { echo "error: missing readable Android release password file at $password_file" >&2; exit 1; }
      [[ -x "$apksigner" ]] || { echo "error: apksigner not found at $apksigner" >&2; exit 1; }
      CUTOUT_ANDROID_RELEASE_KEYSTORE="$keystore" \
      CUTOUT_ANDROID_RELEASE_KEY_ALIAS="$alias_name" \
      CUTOUT_ANDROID_RELEASE_PASSWORD_FILE="$password_file" \
        ${androidGradle} -Pcutout.android.abi="$abi" -Pcutout.android.release=true :assembleRelease
      signed_apk="$DEVENV_ROOT/target/android-tests/build/outputs/apk/release/cutout-release.apk"
      [[ -f "$signed_apk" ]] || { echo "error: expected signed release APK at $signed_apk" >&2; exit 1; }
      cert_line="$("$apksigner" verify --print-certs "$signed_apk" | grep -m 1 'certificate SHA-256 digest:' || true)"
      actual_cert_sha256="$(printf '%s' "$cert_line" | sed -E 's/.*digest:[[:space:]]*//' | tr -d ':' | tr '[:upper:]' '[:lower:]')"
      [[ "$actual_cert_sha256" == "$expected_cert_sha256" ]] || {
        echo "error: signed APK cert SHA-256 mismatch (expected $expected_cert_sha256, got ''${actual_cert_sha256:-none})" >&2
        exit 1
      }
      printf 'signed_apk=%s\napk_bytes=%s\napk_sha256=%s\ncert_sha256=%s\n' \
        "$signed_apk" "$(wc -c < "$signed_apk" | tr -d '[:space:]')" "$(sha256sum "$signed_apk" | awk '{print $1}')" "$actual_cert_sha256"
    '';
  };
  tasks."deploy:android-alpha" = {
    after = [ "build:android-release" ];
    exec = ''
      set -euo pipefail
      signed_apk="$DEVENV_ROOT/target/android-tests/build/outputs/apk/release/cutout-release.apk"
      download_host="''${CUTOUT_ANDROID_DOWNLOAD_HOST:-tina}"
      download_path="''${CUTOUT_ANDROID_DOWNLOAD_PATH:-/var/lib/cutout-downloads/cutout-alpha.apk}"
      download_url="''${CUTOUT_ANDROID_DOWNLOAD_URL:-https://cutout.lol/downloads/cutout-alpha.apk}"
      [[ -f "$signed_apk" ]] || { echo "error: expected signed release APK at $signed_apk" >&2; exit 1; }
      rsync -a --chmod=F644 --delay-updates "$signed_apk" "''${download_host}:''${download_path}"
      curl -fsSI "$download_url"
    '';
  };
  tasks."test:android-device".exec = androidDeviceTask { runTests = true; };
  tasks."test:android-ui".exec = ''
    ${androidGradle} :testDebugUnitTest
  '';
  tasks."run:android-app".exec = androidDeviceTask { runTests = false; };
  tasks."build:ios-ui-tests" = swiftTask ''
    /usr/bin/xcrun xcodebuild \
      -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
      -scheme CutoutApp \
      -destination 'generic/platform=iOS Simulator' \
      -derivedDataPath "$DEVENV_ROOT/target/xcode-ui-tests" \
      -jobs 2 ARCHS=arm64 ONLY_ACTIVE_ARCH=YES -quiet build-for-testing
  '';
  tasks."test:ios-unit" = swiftTask ''
    /usr/bin/xcrun xcodebuild \
      -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
      -scheme CutoutAppIOSUnitTests \
      -destination "${iosSimulatorTestDestination}" \
      -derivedDataPath "$DEVENV_ROOT/target/xcode-unit-tests" \
      -only-testing:CutoutAppIOSUnitTests/MusicFeatureModelTests \
      -only-testing:CutoutAppIOSUnitTests/PhoneDriveTests \
      -only-testing:CutoutAppIOSUnitTests/CaptureStagingFilesystemTests \
      -parallel-testing-enabled NO \
      -collect-test-diagnostics never \
      ARCHS=arm64 ONLY_ACTIVE_ARCH=YES test
  '';
  tasks."test:ios-locked-ride" = swiftTask ''
    /usr/bin/xcrun xcodebuild \
      -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
      -scheme CutoutAppIOSUnitTests \
      -destination "${iosSimulatorTestDestination}" \
      -derivedDataPath "$DEVENV_ROOT/target/xcode-unit-tests" \
      -only-testing:CutoutAppIOSUnitTests/PhoneLocationAdapterTests \
      -only-testing:CutoutAppIOSUnitTests/LockedRideMainThreadTests \
      -only-testing:CutoutAppIOSUnitTests/RideSessionMarkerNonblockingTests \
      -parallel-testing-enabled NO \
      -collect-test-diagnostics never \
      ARCHS=arm64 ONLY_ACTIVE_ARCH=YES test
  '';

  tasks."build:ios-app" = swiftTask ''
    /usr/bin/xcrun xcodebuild \
      -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
      -scheme CutoutApp \
      -destination 'generic/platform=iOS Simulator' \
      -jobs 2 \
      ARCHS=arm64 ONLY_ACTIVE_ARCH=YES build
  '';
  tasks."run:ios-app-on-mac" = swiftTask ''
    dd="''${CUTOUT_IOS_APP_DERIVED_DATA:-$DEVENV_ROOT/target/xcode-designed-for-iphone}"
    dest="''${CUTOUT_IOS_APP_BUILD_DESTINATION:-platform=macOS,id=00008103-001935121A8A001E}"
    spotify_args=()
    spotify_id="''${CUTOUT_SPOTIFY_CLIENT_ID:-''${SPOTIFY_CLIENT_ID:-}}"
    if [[ -n "$spotify_id" ]]; then
      spotify_args+=("SPOTIFY_CLIENT_ID=$spotify_id")
    fi
    /usr/bin/xcrun xcodebuild \
      -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
      -scheme CutoutApp \
      -destination "$dest" \
      -configuration Debug \
      -derivedDataPath "$dd" \
      "''${spotify_args[@]+"''${spotify_args[@]}"}" \
      build
    exec /usr/bin/open -n "$dd/Build/Products/Debug-iphoneos/CutoutApp.app"
  '';
  tasks."deploy:ios-device" = swiftTask ''
    secretspec run --profile development --scope ios-signing --reason "Deploy signed CutoutApp to a connected iPhone" -- bash -euo pipefail -c ${lib.escapeShellArg ''
      ${iosSigningSetup}
      tmp="$(mktemp -d)"
      trap 'rm -rf "$tmp"' EXIT
      device="''${CUTOUT_IOS_DEVICE_UDID:-}"
      if [[ -z "$device" ]]; then
        /usr/bin/xcrun devicectl --quiet list devices --json-output "$tmp/devices.json"
        device="$(python3 - "$tmp/devices.json" <<'PY'
      import json, sys
      doc = json.load(open(sys.argv[1], encoding="utf-8"))
      for d in doc.get("result", {}).get("devices", []):
          hw = d.get("hardwareProperties", {})
          props = d.get("properties", {})
          if hw.get("platform") == "iOS" and hw.get("reality") == "physical" and props.get("state", {}).get("bootState") == "booted":
              udid = props.get("hardware", {}).get("udid")
              if udid:
                  print(udid)
                  raise SystemExit(0)
      raise SystemExit("no connected booted physical iOS device found")
      PY
        )"
      fi
      derived="$DEVENV_ROOT/target/xcode-device-signed"
      product="$derived/Build/Products/Debug-iphoneos/CutoutApp.app"
      /usr/bin/xcrun xcodebuild \
        -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" \
        -scheme CutoutApp \
        -destination "platform=iOS,id=$device" \
        -allowProvisioningUpdates \
        "''${auth_args[@]+"''${auth_args[@]}"}" \
        CODE_SIGNING_ALLOWED=YES CODE_SIGNING_REQUIRED=YES CODE_SIGN_STYLE=Automatic \
        "DEVELOPMENT_TEAM=$team" "SPOTIFY_CLIENT_ID=$spotify_id" \
        "''${bundle_args[@]+"''${bundle_args[@]}"}" \
        -derivedDataPath "$derived" \
        "CODE_SIGN_IDENTITY=Apple Development" build
      [[ -d "$product" ]] || { echo "missing $product" >&2; exit 1; }
      bundle_id="$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - -- "$product/Info.plist")"
      /usr/bin/xcrun devicectl --quiet device install app --device "$device" "$product"
      printf 'ios_device_udid=%s\nios_app_bundle_id=%s\nios_app_product=%s\n' "$device" "$bundle_id" "$product"
    ''}
  '';
  tasks."export:ios-ad-hoc-ipa" = iosExportTask {
    sub = "target/xcode-ad-hoc";
    plistMethod = "release-testing";
    reason = "Export a signed CutoutApp ad-hoc archive";
  };
  tasks."export:ios-app-store-connect-ipa" = iosExportTask {
    sub = "target/xcode-app-store";
    plistMethod = "app-store-connect";
    reason = "Export a signed CutoutApp App Store Connect IPA without uploading it";
  };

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
