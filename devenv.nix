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
    [[ "$(uname -s)" == Darwin ]] || { echo "iOS/Xcode tasks require Darwin" >&2; exit 1; }
    printf 'import Foundation\n' | swiftc -typecheck -
    /usr/bin/xcrun --sdk iphoneos --show-sdk-path >/dev/null
  '';
  swiftTask = command: {
    exec = command;
    after = [ "build:swift-ffi-package" ];
  };
  iosSigningSetup = ''
    set -euo pipefail
    team="''${CUTOUT_IOS_DEVELOPMENT_TEAM:?}"
    spotify_id="''${CUTOUT_SPOTIFY_CLIENT_ID:-''${SPOTIFY_CLIENT_ID:?}}"
    auth_args=()
    if [[ -n "''${CUTOUT_APPSTORE_AUTH_KEY_PATH:-}''${CUTOUT_APPSTORE_AUTH_KEY_ID:-}''${CUTOUT_APPSTORE_AUTH_KEY_ISSUER_ID:-}" ]]; then
      [[ -f "''${CUTOUT_APPSTORE_AUTH_KEY_PATH:?}" ]] || { echo "missing auth key: $CUTOUT_APPSTORE_AUTH_KEY_PATH" >&2; exit 1; }
      auth_args=(-authenticationKeyPath "$CUTOUT_APPSTORE_AUTH_KEY_PATH" -authenticationKeyID "''${CUTOUT_APPSTORE_AUTH_KEY_ID:?}" -authenticationKeyIssuerID "''${CUTOUT_APPSTORE_AUTH_KEY_ISSUER_ID:?}")
    fi
    bundle_args=()
    if [[ -n "''${CUTOUT_IOS_APP_BUNDLE_ID:-}" ]]; then bundle_args=("PRODUCT_BUNDLE_IDENTIFIER=$CUTOUT_IOS_APP_BUNDLE_ID"); fi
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
        tmp="$(mktemp -d)" && trap 'rm -rf "$tmp"' EXIT
        arc="$DEVENV_ROOT/${sub}/CutoutApp.xcarchive"; exp="$DEVENV_ROOT/${sub}/export"
        /usr/bin/xcrun xcodebuild -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" -scheme CutoutApp \
          -destination 'generic/platform=iOS' -allowProvisioningUpdates "''${auth_args[@]+"''${auth_args[@]}"}" \
          CODE_SIGNING_ALLOWED=YES CODE_SIGNING_REQUIRED=YES CODE_SIGN_STYLE=Automatic \
          "DEVELOPMENT_TEAM=$team" "SPOTIFY_CLIENT_ID=$spotify_id" "''${bundle_args[@]+"''${bundle_args[@]}"}" \
          -archivePath "$arc" archive
        rm -rf "$exp" && mkdir -p "$exp"
        printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>method</key><string>${plistMethod}</string><key>signingStyle</key><string>automatic</string><key>teamID</key><string>%s</string></dict></plist>\n' "$team" >"$tmp/ExportOptions.plist"
        /usr/bin/xcrun xcodebuild -exportArchive -archivePath "$arc" -exportPath "$exp" \
          -exportOptionsPlist "$tmp/ExportOptions.plist" -allowProvisioningUpdates "''${auth_args[@]+"''${auth_args[@]}"}"
        shopt -s nullglob; ipas=("$exp"/*.ipa); [[ "''${#ipas[@]}" -gt 0 ]] || { echo "no .ipa produced in $exp" >&2; exit 1; }
        printf '%s\n' "''${ipas[0]}"
      ''}
    '';
  iosSimulatorTestDestination = "\${CUTOUT_IOS_TEST_DESTINATION:-\${CUTOUT_IOS_SIMULATOR_DESTINATION:-platform=iOS Simulator,name=Cutout iPhone 15 iOS 27,OS=latest}}";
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
  androidGradle = ''gradle --no-daemon --max-workers=2 --console=plain --project-cache-dir "$DEVENV_ROOT/target/android-tests/gradle-cache" -p "$DEVENV_ROOT/android"'';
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
    for t in aarch64-apple-ios aarch64-linux-android; do tree="$(cargo tree --locked -p cutout-mobile-ffi --target "$t" --edges normal --prefix none --format '{p}')"; if awk '{print $1}' <<<"$tree" | grep -Eq '^(cutout-server|libpq|postgres|postgis|tokio-postgres)($|-)'; then echo "server db crate in $t" >&2; exit 1; fi; done
  '';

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
      rt="$DEVENV_ROOT/target/swift-ffi/rust-target"; gens="$DEVENV_ROOT/target/swift-ffi/generations"
      mkdir -p "$gens"; tmp="$(mktemp -d "$gens/.tmp-XXXXXX")"; trap 'rm -rf "$tmp"' EXIT
      CARGO_TARGET_DIR="$rt" IPHONEOS_DEPLOYMENT_TARGET=27.0 MACOSX_DEPLOYMENT_TARGET=27.0 \
        cargo build --release --locked -p cutout-mobile-ffi \
        --target aarch64-apple-ios --target aarch64-apple-ios-sim --target aarch64-apple-darwin
      ios_a="$rt/aarch64-apple-ios/release/libcutout_mobile_ffi.a"
      sim_a="$rt/aarch64-apple-ios-sim/release/libcutout_mobile_ffi.a"
      mac_a="$rt/aarch64-apple-darwin/release/libcutout_mobile_ffi.a"
      CARGO_TARGET_DIR="$DEVENV_ROOT/target" cargo run --locked --jobs 1 -p cutout-uniffi-bindgen -- \
        generate --language swift --no-format --library "$mac_a" --out-dir "$tmp/bindgen"
      b="$tmp/bindgen"; gen="$(cat "$ios_a" "$sim_a" "$mac_a" "$b/cutout_mobile_ffi.swift" "$b/cutout_mobile_ffiFFI.h" "$b/cutout_mobile_ffiFFI.modulemap" | shasum -a 256 | awk '{print $1}')"
      dest="$gens/$gen/CutoutMobileFFI"
      if [[ ! -d "$dest" ]]; then
        mkdir -p "$tmp/headers/cutout_mobile_ffiFFI" "$tmp/pkg/Sources/CutoutMobileFFI" "$gens/$gen"
        cp "$b/cutout_mobile_ffiFFI.h" "$tmp/headers/cutout_mobile_ffiFFI/cutout_mobile_ffiFFI.h"
        cp "$b/cutout_mobile_ffiFFI.modulemap" "$tmp/headers/cutout_mobile_ffiFFI/module.modulemap"
        cp "$b/cutout_mobile_ffi.swift" "$tmp/pkg/Sources/CutoutMobileFFI/cutout_mobile_ffi.swift"
        /usr/bin/xcrun xcodebuild -create-xcframework \
          -library "$ios_a" -headers "$tmp/headers" -library "$sim_a" -headers "$tmp/headers" \
          -library "$mac_a" -headers "$tmp/headers" -output "$tmp/pkg/cutout_mobile_ffiFFI.xcframework"
        mv "$tmp/pkg" "$dest"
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
      sel="$DEVENV_ROOT/target/swift-ffi/Package.swift"
      cmp -s "$tmp/Package.swift" "$sel" || { cp "$tmp/Package.swift" "$sel.tmp-$$" && mv "$sel.tmp-$$" "$sel"; }
      for d in "$gens"/*; do n="$(basename "$d")"; [[ -d "$d" && "$n" =~ ^[0-9a-f]{64}$ && "$n" != "$gen" ]] && rm -rf "$d" || true; done
    '';
  };

  tasks."check:xcode-ios".exec = swiftToolchainCheck;

  tasks."test:swift-package" = swiftTask ''
    /usr/bin/xcrun swift test --package-path "$DEVENV_ROOT/swift/CutoutMobile" --jobs 2 --arch arm64
  '';

  tasks."test:kotlin-bindings-smoke".exec =
    "${androidGradle} :testDebugUnitTest --tests lol.cutout.local.LocalMobileFfiSmokeTest";
  tasks."build:android-tests".exec = "${androidGradle} assembleDebug assembleDebugAndroidTest";
  tasks."build:android-release".exec = ''
    set -euo pipefail
    export CUTOUT_ANDROID_RELEASE_KEYSTORE="''${CUTOUT_ANDROID_RELEASE_KEYSTORE:-$HOME/.config/secrets/android-release.keystore}"
    export CUTOUT_ANDROID_RELEASE_KEY_ALIAS="''${CUTOUT_ANDROID_RELEASE_KEY_ALIAS:-cutout-release}"
    export CUTOUT_ANDROID_RELEASE_PASSWORD_FILE="''${CUTOUT_ANDROID_RELEASE_PASSWORD_FILE:-$HOME/.config/secrets/android-release.password}"
    ${androidGradle} -Pcutout.android.release=true :assembleRelease
    apk="$DEVENV_ROOT/target/android-tests/build/outputs/apk/release/cutout-release.apk"
    expected="''${CUTOUT_ANDROID_RELEASE_KEYSTORE_SHA256:-94bc38434b9423f8941e58b193dbefd14de8d7dec083e7ea4033d428110b004a}"
    expected="$(printf '%s' "''${expected//:/}" | tr '[:upper:]' '[:lower:]')"
    if [[ -n "$expected" ]]; then
      actual="$("$ANDROID_SDK_ROOT/build-tools/$CUTOUT_ANDROID_BUILD_TOOLS/apksigner" verify --print-certs "$apk" | sed -n 's/.*certificate SHA-256 digest:[[:space:]]*//p' | head -n1 | tr -d ':' | tr '[:upper:]' '[:lower:]')"
      [[ "$actual" == "$expected" ]] || { echo "cert SHA-256 mismatch: expected $expected, got ''${actual:-none}" >&2; exit 1; }
    fi
    printf 'signed_apk=%s\napk_bytes=%s\napk_sha256=%s\n' "$apk" "$(wc -c <"$apk" | tr -d '[:space:]')" "$(sha256sum "$apk" | awk '{print $1}')"
  '';
  tasks."deploy:android-alpha" = {
    after = [ "build:android-release" ];
    exec = ''
      set -euo pipefail
      apk="$DEVENV_ROOT/target/android-tests/build/outputs/apk/release/cutout-release.apk"
      rsync -a --chmod=F644 --delay-updates "$apk" "''${CUTOUT_ANDROID_DOWNLOAD_HOST:-tina}:''${CUTOUT_ANDROID_DOWNLOAD_PATH:-/var/lib/cutout-downloads/cutout-alpha.apk}"
      curl -fsSI "''${CUTOUT_ANDROID_DOWNLOAD_URL:-https://cutout.lol/downloads/cutout-alpha.apk}"
    '';
  };
  tasks."test:android-device".exec = "${androidGradle} :connectedDebugAndroidTest";
  tasks."test:android-ui".exec = "${androidGradle} :testDebugUnitTest";
  tasks."run:android-app".exec =
    "${androidGradle} :installDebug && adb shell am start -W -n lol.cutout/.MainActivity";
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
      tmp="$(mktemp -d)" && trap 'rm -rf "$tmp"' EXIT
      device="''${CUTOUT_IOS_DEVICE_UDID:-}"
      if [[ -z "$device" ]]; then
        /usr/bin/xcrun devicectl --quiet list devices --json-output "$tmp/devices.json"
        device="$(python3 -c 'import json,sys; ds=[d.get("properties",{}).get("hardware",{}).get("udid") for d in json.load(open(sys.argv[1],encoding="utf-8")).get("result",{}).get("devices",[]) if d.get("hardwareProperties",{}).get("platform")=="iOS" and d.get("hardwareProperties",{}).get("reality")=="physical" and d.get("properties",{}).get("state",{}).get("bootState")=="booted"]; ds=[u for u in ds if u]; sys.exit("no connected booted physical iOS device found") if not ds else print(ds[0])' "$tmp/devices.json")"
      fi
      derived="$DEVENV_ROOT/target/xcode-device-signed"
      product="$derived/Build/Products/Debug-iphoneos/CutoutApp.app"
      /usr/bin/xcrun xcodebuild -project "$DEVENV_ROOT/swift/CutoutMobile/CutoutApp.xcodeproj" -scheme CutoutApp \
        -destination "platform=iOS,id=$device" -allowProvisioningUpdates "''${auth_args[@]+"''${auth_args[@]}"}" \
        CODE_SIGNING_ALLOWED=YES CODE_SIGNING_REQUIRED=YES CODE_SIGN_STYLE=Automatic \
        "DEVELOPMENT_TEAM=$team" "SPOTIFY_CLIENT_ID=$spotify_id" "''${bundle_args[@]+"''${bundle_args[@]}"}" \
        -derivedDataPath "$derived" "CODE_SIGN_IDENTITY=Apple Development" build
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
