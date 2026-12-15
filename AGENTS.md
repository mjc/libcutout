# libcutout agent guide

## UI implementation

- Start at [the mockup library](docs/mockups/index.html) and [screen ownership guide](docs/mockups/README.md). **Copy the current interactive HTML on main** for layout, typography, artwork, controls, gestures, state transitions and animation timing. Open the matching screen, follow the interaction and inspect the rendered elements and code before changing native UI.
- [Horizon Ride](docs/mockups/ride-cockpit/horizon-drive.html#vehicles) owns the live instruments for all six vehicle types. [The Horizon walkthrough](docs/mockups/ride-cockpit/horizon-apex-echo.html#app) owns navigation, Tune, Map, Pack, tools and Community. Use the [Watch prototype](docs/mockups/watch/index.html) for the watch itself. See the guide for specialist flows.
- If references disagree, the current interactive screen wins over screenshots, ZIP snapshots, old ticket attachments, archived face studies and existing native layouts. Use Rust capabilities and actual telemetry for availability and values. Record missing reference states explicitly.
- For visual acceptance on iOS and Android, match the reference pixel for pixel with the same data, viewport, scale, insets and clock. Compare synchronized motion frames, transitions, recovery and reduced motion. Document remaining differences on each platform.

## Project commands and bindings

- Reuse the shared Swift FFI ensure boundary; do not add consumer-specific generation or linker workarounds.
- Run project commands from the repository root through Devenv. For Swift package tests use `devenv tasks run test:swift-package`; for an iOS Simulator app build use `devenv tasks run build:ios-app`; for the full non-device gate use `devenv tasks run project:quality-gate`. These tasks regenerate stale Rust FFI and build in the same invocation through `cargo cutout swift -- ...` or `cargo cutout xcodebuild -- ...`. Do not substitute bare `swift`, `xcodebuild`, or `devenv test` for these checks.
- Direct Xcode Product > Build validates an already-prepared FFI package; it cannot generate a missing package before SwiftPM resolution. Use `devenv tasks run build:swift-ffi-package` only to prepare SourceKit/Xcode project opening, not as a required separate step before the supported build tasks.
- Keep generated Swift FFI output ignored and never commit generated bindings, headers, module maps, fingerprints, or static libraries.
- Treat `crates/cutout-mobile-ffi/src/**/*.rs` as handwritten UniFFI boundary source. The only valid generated Swift package is the generation selected by `target/swift-ffi/Package.swift`; never inspect or edit the legacy `target/swift-ffi/CutoutMobileFFI` or `crates/cutout-mobile-ffi/CutoutMobileFFI` paths, and remove those exact directories if they remain in a checkout.
- Read [the music scope contract](docs/music-integration.md) before changing music, listening history, or ride-replay code.
