# libcutout

## Development

The workspace requires Rust 1.100, pinned to 1.100.1 in `rust-toolchain.toml`.
Keep this pin and the workspace `rust-version` requirement aligned when updating
to a newer stable release. The pin includes the iOS device/simulator targets and
Android ARM64; Apple builds require Xcode and Android builds use the Devenv NDK.

Use the pinned Devenv environment for repository commands:

```console
devenv shell -- <command>
```

On Darwin, the shell uses Xcode beta's Swift compiler and matching Apple SDKs.
Set `CUTOUT_DEVELOPER_DIR` to select another Xcode installation for both shell
commands and iOS tasks. `devenv test`, the Xcode preflight, and the Darwin quality
gate verify this selection and type-check a Foundation import to catch SDK/compiler
mismatches before building the application.

The main checks and workflows are exposed as named tasks:

```console
devenv tasks run project:quality-gate
devenv tasks run test:swift-package
devenv tasks run build:ios-app
devenv tasks run validate:aero-live-connection
devenv shell -- cutout-melk-live
```

Swift package test output is always saved under `target/test-logs/` when run
through `devenv tasks run test:swift-package`.

Format Rust and Nix with `devenv shell -- treefmt`. The treefmt hook uses the
same configuration. `treefmt --ci` formats files and fails if it changes them;
it is not a read-only check.

For iOS work, use `deploy:ios-device` to build, install, and launch on a phone,
or `export:ios-ad-hoc-ipa` to produce an ad-hoc IPA. Keep signing values in the
OS keyring through SecretSpec's `development` profile:

```console
devenv shell -- secretspec set --profile development NAME --provider keyring
```

See [the mobile FFI guide](docs/mobile-ffi.md) for Swift, Kotlin, Xcode, and
capture workflows. `devenv test` only checks Devenv's lightweight lifecycle;
the project quality gate is the canonical non-device check. On Darwin it also
runs Swift package tests and builds the iOS UI-test graph. The named Swift and
Xcode tasks rebuild stale Rust FFI without a separate preparation run.

## Interface mockups

Open the [interactive mockup library](docs/mockups/index.html) from a local checkout. The [screen guide](docs/mockups/README.md) identifies the current reference for each surface and the older studies.

## Website

The public website mockup lives in [`docs/mockups/cutout-site/`](docs/mockups/cutout-site/). It follows the Horizon design system and describes the Ride, Map, Tune, and More app structure. Its screenshots are rendered from the local source mockups in `docs/mockups/cutout-site/assets/screenshots/en/mockup-source/`. See that directory’s README for preview and screenshot-rendering instructions.
