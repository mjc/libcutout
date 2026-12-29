# Mobile FFI Build, Test, and Deploy Reference

`cutout-mobile-ffi` adapts the shared Rust application layer (`cutout-application`) to Swift and Kotlin through UniFFI. Rust owns protocol logic, connection/session policy, validation, recording invariants, and persistence; native code owns platform handles, effects, and UI presentation.

## Generated package layout

`crates/cutout-mobile-ffi/src/**/*.rs` is handwritten UniFFI boundary source. Generated output stays ignored and must never be committed:

```text
target/swift-ffi/
├── Package.swift
└── generations/<sha256>/CutoutMobileFFI/
    ├── Sources/CutoutMobileFFI/cutout_mobile_ffi.swift
    └── cutout_mobile_ffiFFI.xcframework
```

- `target/swift-ffi/Package.swift` selects the single active content-hashed generation (Swift tools 6.4, iOS 27 / macOS 27) and prunes obsolete 64-hex generation directories.
- Never inspect, edit, or recreate legacy `target/swift-ffi/CutoutMobileFFI` or `crates/cutout-mobile-ffi/CutoutMobileFFI` directories.
- Android generated Kotlin bindings live in `target/uniffi-smoke/kotlin`; Android intermediates and `libcutout_mobile_ffi.so` symlinks live in `target/android-tests`.

## Common tasks

Run all commands from the repository root through Devenv:

| Task | Purpose |
| --- | --- |
| `devenv tasks run project:quality-gate` | Full non-device gate: Clippy (`-D warnings`), nextest, doctests, dependency policy, `treefmt --ci`, and on Darwin `test:swift-package` + `build:ios-ui-tests`. |
| `devenv tasks run build:swift-ffi-package` | Build ARM64 iOS, iOS Simulator, and macOS release static libs, run `cutout-uniffi-bindgen`, create the XCFramework, and atomically update `target/swift-ffi/Package.swift`. |
| `devenv tasks run check:xcode-ios` | Verify the active Xcode `DEVELOPER_DIR`, cleared `SDKROOT`, `xcodebuild`, `devicectl`, and iOS SDK. |
| `devenv tasks run test:swift-package` | Run SwiftPM tests in `swift/CutoutMobile` (depends on `build:swift-ffi-package`). |
| `devenv tasks run build:ios-app` | Build `CutoutApp` for `generic/platform=iOS Simulator` (`arm64`). |
| `devenv tasks run build:ios-ui-tests` | Build the iOS UI test graph (`build-for-testing`). |
| `devenv tasks run test:ios-phone-control` | Run `PhoneDriveTests` on the configured iOS Simulator. |
| `devenv tasks run test:ios-music-monitor` | Run `MusicFeatureModelTests` on the configured iOS Simulator. |
| `devenv tasks run test:ios-locked-ride` | Run location, main-thread SQL, and ride-marker unit tests on the iOS Simulator. |
| `devenv tasks run test:ios-capture-staging` | Run `CaptureStagingFilesystemTests` on the iOS Simulator. |
| `devenv tasks run run:ios-app-on-mac` | Build and open `CutoutApp` as Designed for iPhone on Apple Silicon Mac. |
| `devenv tasks run deploy:ios-device` | Build, sign, and install `CutoutApp` on a connected physical iPhone (without launching). |
| `devenv tasks run export:ios-ad-hoc-ipa` | Archive and export a `release-testing` IPA to `target/xcode-ad-hoc/export/`. |
| `devenv tasks run export:ios-app-store-connect-ipa` | Archive and export an `app-store-connect` IPA (no upload) to `target/xcode-app-store/export/`. |
| `devenv tasks run test:kotlin-bindings-smoke` | Run Gradle `:testDebugUnitTest --tests lol.cutout.local.LocalMobileFfiSmokeTest`. |
| `devenv tasks run test:android-ui` | Run Robolectric UI and replay unit tests (`:testDebugUnitTest`). |
| `devenv tasks run build:android-tests` | Build debug APK and instrumentation test APK (`assembleDebug assembleDebugAndroidTest`). |
| `devenv tasks run test:android-device` | Build, install, and run instrumentation tests on a physical ARM64 Android 33+ device. |
| `devenv tasks run run:android-app` | Build, install, and launch `lol.cutout/.MainActivity` on a physical ARM64 Android 33+ device. |
| `devenv tasks run build:android-release` | Build signed release APK (`-Pcutout.android.release=true :assembleRelease`) and verify its signing certificate SHA-256 via `apksigner`. |
| `devenv tasks run deploy:android-alpha` | Upload `target/android-tests/build/outputs/apk/release/cutout-release.apk` via `rsync` and verify HTTP 200 with `curl -fsSI`. |

All Swift and Xcode tasks declare `after = [ "build:swift-ffi-package" ]`, so FFI preparation runs once before dependent tasks execute. Run `devenv tasks run build:swift-ffi-package` directly only when preparing SourceKit or opening `swift/CutoutMobile/CutoutApp.xcodeproj`.

For Android CI, use `devenv --profile android-ci tasks run build:android-tests` to serialize smoke, UI, and APK tasks with three Cargo jobs.

## Signing and environment variables

SecretSpec scopes live in `secretspec.toml` (`--profile development`, keyring provider):

- **`ios-signing`** (used by `deploy:ios-device`, `export:ios-ad-hoc-ipa`, `export:ios-app-store-connect-ipa`):
  - `CUTOUT_IOS_DEVELOPMENT_TEAM`, `CUTOUT_SPOTIFY_CLIENT_ID` (required).
  - `CUTOUT_APPSTORE_AUTH_KEY_PATH` (PEM content with `as_path = true`), `CUTOUT_APPSTORE_AUTH_KEY_ID`, `CUTOUT_APPSTORE_AUTH_KEY_ISSUER_ID` (optional, must be all set or all unset).
  - Optional selectors: `CUTOUT_IOS_DEVICE_UDID`, `CUTOUT_IOS_APP_BUNDLE_ID`, `CUTOUT_IOS_TEST_DESTINATION` (or `CUTOUT_IOS_SIMULATOR_DESTINATION`), `CUTOUT_DEVELOPER_DIR`.
- **`android-release`** (used by `build:android-release` / `deploy:android-alpha`):
  - `CUTOUT_ANDROID_RELEASE_KEYSTORE` (default `~/.config/secrets/android-release.keystore`).
  - `CUTOUT_ANDROID_RELEASE_KEY_ALIAS` (default `cutout-release`; Gradle also accepts `CUTOUT_ANDROID_RELEASE_KEYSTORE_ALIAS`).
  - `CUTOUT_ANDROID_RELEASE_PASSWORD_FILE` (default `~/.config/secrets/android-release.password`; Gradle also accepts `CUTOUT_ANDROID_RELEASE_KEYSTORE_PASSWORD_FILE` or `CUTOUT_ANDROID_RELEASE_KEYSTORE_PASSWORD`).
  - Optional overrides: `CUTOUT_ANDROID_ABI` (`arm64-v8a`), `CUTOUT_ANDROID_RELEASE_KEYSTORE_SHA256`, `CUTOUT_ANDROID_DOWNLOAD_HOST` (`tina`), `CUTOUT_ANDROID_DOWNLOAD_PATH` (`/var/lib/cutout-downloads/cutout-alpha.apk`), `CUTOUT_ANDROID_DOWNLOAD_URL` (`https://cutout.lol/downloads/cutout-alpha.apk`).
- **Physical Android selection**: `CUTOUT_ANDROID_DEVICE` (explicit ADB selector when multiple devices are attached) and `CUTOUT_ANDROID_SERIAL` (expected `ro.serialno`).

Store SecretSpec values with:

```console
devenv shell -- secretspec set --profile development NAME --provider keyring
```

## Notes

- Kotlin/Android session usage is exercised by `tests/mobile-ffi/shared/EucReplaySmoke.kt` and `tests/mobile-ffi/shared/MobileFfiSmoke.kt` against `crates/cutout-cli/fixtures/pevcap/aero-veteran-live.jsonl`.
- Keep one ordered background owner per session handle and pass the original attempt token with every callback and receipt.
- For settings lifecycle and open hardware gaps, see [settings-design-review.md](settings-design-review.md).
