# libcutout agent guide

## UI implementation

- **Use the live, interactive HTML on main for every UI change.** Open [the mockup library](docs/mockups/index.html) and [screen ownership guide](docs/mockups/README.md). Choose the matching screen, interact with it and inspect its HTML, styles, artwork and behavior before editing native UI. Follow the same route for review. Include the HTML path and fragment and the states you exercised in the verification notes.
- **Horizon is the only Ride design.** Screenshots, PNGs, videos, exported sheets, ZIPs and ticket attachments are historical or test evidence only. Never implement from a picture. If a state is missing from the interactive example, record the gap explicitly.
- [Horizon Ride](docs/mockups/ride-cockpit/horizon-drive.html#vehicles) owns the live instruments for all six vehicle types. Use [Operating states](docs/mockups/ride-cockpit/horizon-drive.html#states) and the [vehicle matrix](docs/mockups/ride-cockpit/operating-states.md) for balancing, charging, parked, stop and recovery transitions. For eligible skateboard connections, follow the [interactive Ride controls](docs/mockups/ride-cockpit/horizon-app.html#app/skateboard) for the settings gear, activation, holds and cancellation. [The Horizon walkthrough](docs/mockups/ride-cockpit/horizon-app.html#app) owns navigation, Tune, Map, Pack, tools and Community. Use [Watch Horizon](docs/mockups/watch/index.html#horizon) for the Apple Watch app and [Faces](docs/mockups/watch/index.html#faces) for its complications. The [screen guide](docs/mockups/README.md) flags simulated Refloat inputs that the paired snapshot still lacks. See the guide for specialist flows.
- Follow the current interactive screen when native layouts or older studies differ. Use Rust capabilities and actual telemetry for availability and values.
- For visual acceptance on iOS and Android, match the reference pixel for pixel with the same data, viewport, scale, insets and clock. Compare synchronized motion frames, transitions, recovery and reduced motion. Document remaining differences on each platform.

## State ownership

- **Keep product and connection state in Rust.** Protocols, detection, pairing/auto-connect decisions, retry eligibility, readiness, and link/session projections belong in Rust crates. Do not mirror `connectionState`, link snapshots, `phase`, or pending/auto-connect identifiers in Swift presentation/transport types or Android activities/panels, and do not gate retry behavior on unrelated UI errors (such as `liveActivityError`).
- **Keep native code to effects and screen-only state.** Platform layers execute BLE/OS/storage/notification effects, forward events to Rust, and render Rust projections. Native state is limited to framework handles, effect deduplication/cancellation, and transient screen-only state (navigation, sheet/focus/scroll, local drafts). Browsing Nearby devices must not disconnect an active session or reset link state on view appearance.
- **Test transitions independently of views.** Cover connection, retry, recovery, and ownership transitions with Rust and model-level tests that do not rely on SwiftUI/Android view lifecycles, callbacks, or appearance hooks.
- Run `python3 scripts/check-ui-state-ownership.py` (and `--self-test`, wired into `project:quality-gate` as `project:ui-ownership-policy`) to catch ownership regressions.

## Project commands and bindings

- Reuse the shared Swift FFI ensure boundary; do not add consumer-specific generation or linker workarounds.
- Run project commands from the repository root through Devenv. For Swift package tests use `devenv tasks run test:swift-package`; for an iOS Simulator app build use `devenv tasks run build:ios-app`; for the full non-device gate use `devenv tasks run project:quality-gate`. These tasks regenerate stale Rust FFI and build in the same invocation through `cargo cutout swift -- ...` or `cargo cutout xcodebuild -- ...`. Do not substitute bare `swift`, `xcodebuild`, or `devenv test` for these checks.
- Direct Xcode Product > Build validates an already-prepared FFI package; it cannot generate a missing package before SwiftPM resolution. Use `devenv tasks run build:swift-ffi-package` only to prepare SourceKit/Xcode project opening, not as a required separate step before the supported build tasks.
- Keep generated Swift FFI output ignored and never commit generated bindings, headers, module maps, fingerprints, or static libraries.
- Treat `crates/cutout-mobile-ffi/src/**/*.rs` as handwritten UniFFI boundary source. The only valid generated Swift package is the generation selected by `target/swift-ffi/Package.swift`; never inspect or edit the legacy `target/swift-ffi/CutoutMobileFFI` or `crates/cutout-mobile-ffi/CutoutMobileFFI` paths, and remove those exact directories if they remain in a checkout.
- Read [the music scope contract](docs/music-integration.md) before changing music, listening history, or ride-replay code.
