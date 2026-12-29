#![cfg_attr(test, allow(clippy::disallowed_macros))]

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsStr,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

use anyhow::{Context, Result, bail, ensure};
use cutout_core::{
    DeviceActionId, DeviceActionRequest, DeviceActionStep, DeviceCommand, DeviceSettingValue,
    LightState, MonotonicTimestamp, RideOperatingState, SettingId,
};
use cutout_protocols::AeroSettingsSimulator;
use serde_json::Value;
use sha2::{Digest, Sha256};

mod ios_runners;

const GENERATED_PACKAGE: &str = "target/swift-ffi";
const CARGO_SWIFT_PACKAGE: &str = "crates/cutout-mobile-ffi/CutoutMobileFFI";
const SWIFT_FFI_LOCK: &str = "target/swift-ffi/.generation.lock";
const FFI_RECEIPT: &str = ".cutout-artifact.json";
const FFI_CHECKER: &str = ".cutout-ffi-check";
const FFI_GENERATIONS: &str = "target/swift-ffi/generations";
const SWIFT_FFI_SLICES: [&str; 3] = ["ios-arm64", "ios-arm64-simulator", "macos-arm64"];
const SWIFT_FFI_TOOLS_VERSION: &str = "6.4";
const SWIFT_FFI_IOS_MINIMUM_MAJOR: u16 = 27;
const SWIFT_FFI_MACOS_MINIMUM_MAJOR: u16 = 27;

fn lock_swift_ffi(root: &Path) -> Result<fs::File> {
    let path = root.join(SWIFT_FFI_LOCK);
    fs::create_dir_all(path.parent().context("FFI lock parent")?)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    // Kernel ownership lasts until the handle closes, including process death.
    // Never unlink the file: waiters must all lock the same inode.
    lock.lock().context("lock Swift FFI publication")?;
    Ok(lock)
}

#[derive(Debug, Eq, PartialEq)]
enum DevCommand {
    AeroSettingsSimulator,
    SwiftFfi,
    Swift(Vec<String>),
    Xcodebuild(Vec<String>),
    SwiftFfiCheck {
        root: PathBuf,
        package: PathBuf,
        output: PathBuf,
    },
    IosDeploy(IosLaunchIntent),
    IosVerifyApp(PathBuf),
    IosCaptures,
    IosBuildMac(ios_runners::BuildConfiguration),
    IosExportIpa(ios_runners::ExportMethod),
    IosUiTest(ios_runners::UiTestArgs),
}

#[derive(Debug, Eq, PartialEq)]
enum IosLaunchIntent {
    InstallOnly,
    Launch { arguments: Vec<String> },
}

fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match parse_cli(&args)? {
        DevCommand::AeroSettingsSimulator => run_aero_settings_simulator(),
        DevCommand::SwiftFfi => ensure_swift_ffi(&workspace_root()?),
        DevCommand::Swift(args) => build_apple_client(&workspace_root()?, "swift", &args),
        DevCommand::Xcodebuild(args) => build_apple_client(&workspace_root()?, "xcodebuild", &args),
        DevCommand::SwiftFfiCheck {
            root,
            package,
            output,
        } => check_swift_ffi_build(&root, &package, &output),
        DevCommand::IosDeploy(launch_intent) => deploy_ios(&workspace_root()?, launch_intent),
        DevCommand::IosVerifyApp(product) => verify_ios_app(&product),
        DevCommand::IosCaptures => pull_ios_captures(&workspace_root()?),
        DevCommand::IosBuildMac(config) => ios_runners::build_mac(&workspace_root()?, config),
        DevCommand::IosExportIpa(method) => ios_runners::export_ipa(&workspace_root()?, method),
        DevCommand::IosUiTest(ui_args) => ios_runners::run_ui_tests(&workspace_root()?, &ui_args),
    }
}

fn parse_cli(args: &[String]) -> Result<DevCommand> {
    match args {
        [simulator, scenario] if simulator == "simulator" && scenario == "aero-settings" => {
            Ok(DevCommand::AeroSettingsSimulator)
        }
        [command] if command == "swift-ffi" => Ok(DevCommand::SwiftFfi),
        [command, separator, arguments @ ..] if command == "swift" && separator == "--" => {
            Ok(DevCommand::Swift(arguments.to_vec()))
        }
        [command, separator, arguments @ ..] if command == "xcodebuild" && separator == "--" => {
            Ok(DevCommand::Xcodebuild(arguments.to_vec()))
        }
        [command, root, package, output] if command == "swift-ffi-check" => {
            Ok(DevCommand::SwiftFfiCheck {
                root: root.into(),
                package: package.into(),
                output: output.into(),
            })
        }
        [ios, captures] if ios == "ios" && captures == "captures" => Ok(DevCommand::IosCaptures),
        [ios, verify, product] if ios == "ios" && verify == "verify-app" => {
            Ok(DevCommand::IosVerifyApp(product.into()))
        }
        [ios, deploy] if ios == "ios" && deploy == "deploy" => {
            Ok(DevCommand::IosDeploy(IosLaunchIntent::InstallOnly))
        }
        [ios, deploy, launch] if ios == "ios" && deploy == "deploy" && launch == "--launch" => {
            Ok(DevCommand::IosDeploy(IosLaunchIntent::Launch {
                arguments: Vec::new(),
            }))
        }
        [ios, deploy, launch, separator, launch_args @ ..]
            if ios == "ios" && deploy == "deploy" && launch == "--launch" && separator == "--" =>
        {
            Ok(DevCommand::IosDeploy(IosLaunchIntent::Launch {
                arguments: launch_args.to_vec(),
            }))
        }
        [ios, deploy, separator, launch_args @ ..]
            if ios == "ios" && deploy == "deploy" && separator == "--" =>
        {
            Ok(DevCommand::IosDeploy(IosLaunchIntent::Launch {
                arguments: launch_args.to_vec(),
            }))
        }
        [ios, sub, rest @ ..] if ios == "ios" && sub == "build-mac" => {
            Ok(DevCommand::IosBuildMac(ios_runners::parse_build_mac(rest)?))
        }
        [ios, sub, rest @ ..] if ios == "ios" && sub == "export-ipa" => Ok(
            DevCommand::IosExportIpa(ios_runners::parse_export_ipa(rest)?),
        ),
        [ios, sub, rest @ ..] if ios == "ios" && sub == "ui-test" => {
            Ok(DevCommand::IosUiTest(ios_runners::parse_ui_test(rest)?))
        }
        _ => bail!(
            "usage: cutout-dev simulator aero-settings | cutout-dev swift-ffi | cutout-dev swift -- <args> | cutout-dev xcodebuild -- <args> | cutout-dev ios deploy [--launch [-- <launch args>...]] | cutout-dev ios verify-app <app bundle> | cutout-dev ios captures | cutout-dev ios build-mac [--configuration Debug|Release] | cutout-dev ios export-ipa --method <ad-hoc|app-store> | cutout-dev ios ui-test [options] [-- <xcodebuild args>...]"
        ),
    }
}

fn build_apple_client(root: &Path, tool: &str, args: &[String]) -> Result<()> {
    ensure!(
        !args.iter().any(|arg| match arg.as_str() {
            "--skip-build" | "test-without-building" => true,
            _ => false,
        }),
        "the FFI build pipeline requires a build; skip-build cannot verify the executable"
    );
    let checker = CheckerSnapshot::capture(&env::current_exe()?)?;
    let lock = lock_swift_ffi(root)?;
    prepare_swift_ffi(root, &lock, &checker)?;
    let mut build = command("/usr/bin/xcrun");
    build.current_dir(root).arg(tool).args(args);
    handoff_apple_client(build, &lock)
}

#[cfg(unix)]
fn handoff_apple_client(mut build: Command, lock: &fs::File) -> Result<()> {
    use std::os::unix::process::CommandExt;

    attach_lock_handle(&mut build, lock)?;
    // Replace this coordinator so signals to its PID reach the native tool.
    let error = build.exec();
    drop(build);
    Err(error).context("failed to build Apple client")
}

#[cfg(not(unix))]
fn handoff_apple_client(_build: Command, _lock: &fs::File) -> Result<()> {
    bail!("native Apple builds require Unix file-descriptor inheritance")
}

#[cfg(unix)]
fn run_waited_apple_client(mut build: Command, lock: &fs::File, description: &str) -> Result<()> {
    attach_lock_handle(&mut build, lock)?;
    run(&mut build, description)
}

#[cfg(not(unix))]
fn run_waited_apple_client(_build: Command, _lock: &fs::File, _description: &str) -> Result<()> {
    bail!("native Apple builds require Unix file-descriptor inheritance")
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn attach_lock_handle(command: &mut Command, lock: &fs::File) -> Result<()> {
    use std::os::{fd::AsRawFd, unix::process::CommandExt};

    let inherited_lock = lock.try_clone()?;
    // SAFETY: the callback owns the File for as long as the Command can invoke
    // it. Reading its descriptor and calling async-signal-safe fcntl need no
    // allocation or locks. Successful exec preserves the native tool's handle.
    unsafe {
        command.pre_exec(move || {
            let lock_fd = inherited_lock.as_raw_fd();
            if libc::fcntl(lock_fd, libc::F_SETFD, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(())
}

fn run_aero_settings_simulator() -> Result<()> {
    let commands = [
        setting(SettingId::TiltbackSpeed, DeviceSettingValue::Number(530)),
        setting(SettingId::PwmTiltback, DeviceSettingValue::Number(64)),
        setting(
            SettingId::SpeedAlarmThreshold,
            DeviceSettingValue::Number(560),
        ),
        setting(SettingId::PedalAngle, DeviceSettingValue::Number(-12)),
        setting(SettingId::RidingPreset, DeviceSettingValue::Choice(1)),
        setting(SettingId::PedalHardness, DeviceSettingValue::Number(64)),
        setting(SettingId::DisplayBrightness, DeviceSettingValue::Number(80)),
        setting(
            SettingId::BeeperVolumePercent,
            DeviceSettingValue::Number(40),
        ),
        setting(SettingId::DynamicAssist, DeviceSettingValue::Number(35)),
        setting(
            SettingId::PedalDipCompensation,
            DeviceSettingValue::Number(25),
        ),
        setting(SettingId::LateralTiltLimit, DeviceSettingValue::Number(55)),
        setting(SettingId::VoltageCorrection, DeviceSettingValue::Number(-5)),
        setting(SettingId::DisplayUnits, DeviceSettingValue::Choice(1)),
        setting(SettingId::HighSpeedMode, DeviceSettingValue::Boolean(true)),
        setting(
            SettingId::LowBatteryMode,
            DeviceSettingValue::Boolean(false),
        ),
        setting(SettingId::TransportMode, DeviceSettingValue::Boolean(true)),
        setting(
            SettingId::BrakeOverpressureAlarm,
            DeviceSettingValue::Number(110),
        ),
        DeviceCommand::InvokeAction(DeviceActionRequest {
            id: DeviceActionId::GyroCalibration,
            step: DeviceActionStep::Invoke,
        }),
        setting(SettingId::HighBeam, DeviceSettingValue::Boolean(true)),
        DeviceCommand::SetLights(LightState::On),
        DeviceCommand::InvokeAction(DeviceActionRequest {
            id: DeviceActionId::ResetTripMeter,
            step: DeviceActionStep::Invoke,
        }),
    ];
    let mut simulator = AeroSettingsSimulator::default();
    println!("model={}", AeroSettingsSimulator::registry_entry().model);
    println!(
        "gatt_fingerprints={:?}",
        AeroSettingsSimulator::gatt_fingerprints()
    );

    for (index, command) in commands.into_iter().enumerate() {
        let high_beam = match command {
            DeviceCommand::SetSetting {
                id: SettingId::HighBeam,
                ..
            } => true,
            _ => false,
        };
        let before = simulator.writes().len();
        let monotonic_ms =
            10 + u64::try_from(index).context("scenario index fits in a timestamp")?;
        let _ = simulator.issue(
            command,
            RideOperatingState::Parked,
            None,
            MonotonicTimestamp::new(monotonic_ms),
        );
        if high_beam {
            let _ = simulator.tick(MonotonicTimestamp::new(monotonic_ms + 1));
        }
        println!("command={command:?}");
        for write in &simulator.writes()[before..] {
            println!(
                "  write channel={:?} mode={:?} payload={}",
                write.channel,
                write.mode,
                hex::encode(write.payload.as_slice())
            );
        }
        println!("  readback={:?}", simulator.readback());
    }
    Ok(())
}

const fn setting(id: SettingId, value: DeviceSettingValue) -> DeviceCommand {
    DeviceCommand::SetSetting { id, value }
}

fn workspace_root() -> Result<PathBuf> {
    workspace_root_from_context(
        env::var_os("CARGO_MANIFEST_DIR").as_deref().map(Path::new),
        &env::current_dir().context("read current project directory")?,
    )
    .context("run cutout-dev inside a libcutout checkout or through its Cargo alias")
}

fn workspace_root_from_context(manifest_dir: Option<&Path>, current_dir: &Path) -> Option<PathBuf> {
    // The executable can be reused through a shared Cargo target directory.
    // Its compile-time manifest path does not identify the invoking checkout.
    manifest_dir
        .into_iter()
        .chain(std::iter::once(current_dir))
        .flat_map(Path::ancestors)
        .find(|root| {
            root.join("Cargo.toml").is_file() && root.join("crates/cutout-dev/Cargo.toml").is_file()
        })
        .map(Path::to_path_buf)
}

fn ensure_swift_ffi(root: &Path) -> Result<()> {
    let checker = CheckerSnapshot::capture(&env::current_exe()?)?;
    let lock = lock_swift_ffi(root)?;
    prepare_swift_ffi(root, &lock, &checker)
}

struct CheckerSnapshot {
    bytes: Vec<u8>,
    permissions: fs::Permissions,
}

impl CheckerSnapshot {
    fn capture(path: &Path) -> Result<Self> {
        // Cargo may replace the shared executable while this invocation waits
        // for the FFI lock or compiles. Retain its bytes and mode before either.
        let mut executable = fs::File::open(path).context("open FFI checker executable")?;
        let permissions = executable.metadata()?.permissions();
        let mut bytes = Vec::new();
        executable.read_to_end(&mut bytes)?;
        ensure!(!bytes.is_empty(), "empty FFI checker executable");
        Ok(Self { bytes, permissions })
    }

    fn write_to(&self, destination: &Path) -> Result<()> {
        fs::write(destination, &self.bytes)?;
        fs::set_permissions(destination, self.permissions.clone())?;
        Ok(())
    }
}

fn prepare_swift_ffi(root: &Path, lock: &fs::File, checker: &CheckerSnapshot) -> Result<()> {
    let expected = source_fingerprint(root)?;
    // Always ask Cargo. A second source/environment cache cannot reproduce its
    // dependency, profile, build-script and toolchain invalidation rules.
    regenerate_swift_ffi(root, &expected, lock, checker)?;
    Ok(())
}

fn regenerate_swift_ffi(
    root: &Path,
    expected: &str,
    lock: &fs::File,
    checker: &CheckerSnapshot,
) -> Result<()> {
    ensure!(
        cfg!(target_os = "macos"),
        "Swift FFI artifact is stale or missing; regenerate it on macOS with `cargo cutout swift-ffi` before using Swift builds on this host"
    );
    ensure_empty_wrapper("RUSTC_WRAPPER")?;
    ensure_empty_wrapper("RUSTC_WORKSPACE_WRAPPER")?;

    // Compile a private copy, never the editor's mutable working tree.
    let snapshot = FfiSourceSnapshot::capture(root, expected)?;
    let cargo_package = snapshot.path.join(CARGO_SWIFT_PACKAGE);
    if cargo_package.exists() {
        // Only an unpublished generator output, never a consumer's generation.
        fs::remove_dir_all(&cargo_package)?;
    }
    run(
        // The child retains the same kernel lock if this coordinator is killed.
        swift_ffi_package_command(root, &snapshot.path).stdin(lock.try_clone()?),
        "generate Swift FFI package",
    )?;
    regenerate_swift_bindings(root, &snapshot.path, &cargo_package, lock)?;
    if source_fingerprint(&snapshot.path)? != expected {
        let lockfile_changed =
            fs::read(snapshot.path.join("Cargo.lock"))? != fs::read(root.join("Cargo.lock"))?;
        ensure!(
            !lockfile_changed,
            "Cargo.lock is out of date; run `cargo check` from the repository root to refresh it before preparing the Swift FFI"
        );
        bail!("Cargo changed the FFI source snapshot");
    }
    sort_xcframework_plist(&cargo_package)?;
    trim_generated_sources(&cargo_package)?;
    seal_swift_ffi(root, &cargo_package, expected, checker)?;
    publish_swift_ffi(root, &cargo_package, expected, lock)?;
    Ok(())
}

fn swift_ffi_package_command(root: &Path, snapshot: &Path) -> Command {
    let mut command = command("cargo");
    command
        .current_dir(snapshot.join("crates/cutout-mobile-ffi"))
        .env(
            "CARGO_TARGET_DIR",
            root.join("target/swift-ffi/rust-target"),
        )
        // Match the native products for both rustc and C build scripts; their
        // defaults differ, and Cargo Swift's platforms only set package metadata.
        .env(
            "IPHONEOS_DEPLOYMENT_TARGET",
            format!("{SWIFT_FFI_IOS_MINIMUM_MAJOR}.0"),
        )
        .env(
            "MACOSX_DEPLOYMENT_TARGET",
            format!("{SWIFT_FFI_MACOS_MINIMUM_MAJOR}.0"),
        )
        .args(["swift", "package", "--platforms"])
        .args([
            format!("ios@{SWIFT_FFI_IOS_MINIMUM_MAJOR}"),
            format!("macos@{SWIFT_FFI_MACOS_MINIMUM_MAJOR}"),
        ])
        .args([
            "--release",
            "--name",
            "CutoutMobileFFI",
            "--lib-type",
            "static",
            "--exclude-arch",
            "x86_64-apple-ios",
            "--exclude-arch",
            "x86_64-apple-darwin",
            "--skip-toolchains-check",
            "--accept-all",
            "--swift-tools-version",
            SWIFT_FFI_TOOLS_VERSION,
            "--silent",
        ]);
    command
}

/// Cargo Swift owns native compilation and bundling; the workspace-pinned
/// `UniFFI` generator owns bindings, as it already does for Kotlin. The Cargo
/// Swift tool in `nix/cargo-swift` uses the same metadata version for its
/// preliminary extraction before these final workspace bindings replace it.
fn regenerate_swift_bindings(
    root: &Path,
    snapshot: &Path,
    package: &Path,
    lock: &fs::File,
) -> Result<()> {
    let output = tempfile::Builder::new()
        .prefix(".workspace-bindings-")
        .tempdir_in(package)?;
    let library =
        package.join("cutout_mobile_ffiFFI.xcframework/macos-arm64/libcutout_mobile_ffi.a");
    run(
        command("cargo")
            .stdin(lock.try_clone()?)
            .current_dir(snapshot)
            .env("CARGO_TARGET_DIR", root.join("target"))
            .args([
                "run",
                "--locked",
                "--jobs",
                "1",
                "-p",
                "cutout-uniffi-bindgen",
                "--",
                "generate",
                "--language",
                "swift",
                "--no-format",
                "--library",
            ])
            .arg(library)
            .arg("--out-dir")
            .arg(output.path()),
        "generate Swift bindings with the workspace UniFFI version",
    )?;
    install_swift_bindings(package, output.path())
}

fn install_swift_bindings(package: &Path, generated: &Path) -> Result<()> {
    let swift = generated.join("cutout_mobile_ffi.swift");
    let header = generated.join("cutout_mobile_ffiFFI.h");
    let modulemap = generated.join("cutout_mobile_ffiFFI.modulemap");
    for input in [&swift, &header, &modulemap] {
        ensure!(
            input.is_file() && fs::metadata(input)?.len() > 0,
            "missing workspace-generated Swift binding: {}",
            input.display()
        );
    }
    fs::copy(
        swift,
        package.join("Sources/CutoutMobileFFI/cutout_mobile_ffi.swift"),
    )?;
    for slice in SWIFT_FFI_SLICES {
        let headers = package.join(format!(
            "cutout_mobile_ffiFFI.xcframework/{slice}/Headers/cutout_mobile_ffiFFI"
        ));
        fs::copy(&header, headers.join("cutout_mobile_ffiFFI.h"))?;
        fs::copy(&modulemap, headers.join("module.modulemap"))?;
    }
    Ok(())
}

fn seal_swift_ffi(
    root: &Path,
    package: &Path,
    expected: &str,
    checker: &CheckerSnapshot,
) -> Result<()> {
    ensure!(
        source_fingerprint(root)? == expected,
        "Rust inputs changed during Swift FFI generation; refusing to publish a mixed build"
    );
    checker.write_to(&package.join(FFI_CHECKER))?;
    // A Rust implementation-only change must also change a Swift compilation input.
    fs::write(
        package.join("Sources/CutoutMobileFFI/CutoutArtifactIdentity.swift"),
        format!(
            "// Generated Rust source identity.\npublic let cutoutRustSourceIdentity = \"{expected}\"\n"
        ),
    )?;
    verify_swift_ffi(package)?;
    write_ffi_receipt(package, expected)?;
    Ok(())
}

/// Supported native readers retain this same lock until their process exits.
/// Replace the selector atomically, then remove superseded generated packages.
fn publish_swift_ffi(root: &Path, staged: &Path, source: &str, lock: &fs::File) -> Result<PathBuf> {
    let identity = verify_ffi_receipt(staged, source)?;
    let generation = root
        .join(FFI_GENERATIONS)
        .join(&identity)
        .join("CutoutMobileFFI");
    if !generation.exists()
        || verify_ffi_receipt(&generation, source).ok().as_deref() != Some(&identity)
    {
        let parent = generation.parent().context("generation parent")?;
        fs::create_dir_all(parent)?;
        let staging = tempfile::Builder::new()
            .prefix(".artifact-")
            .tempdir_in(parent)?;
        let mut files = BTreeSet::new();
        collect_files(staged, Path::new(""), &mut files)?;
        for relative in files {
            let destination = staging.path().join(&relative);
            fs::create_dir_all(destination.parent().context("artifact parent")?)?;
            fs::copy(staged.join(relative), destination)?;
        }
        verify_ffi_receipt(staging.path(), source)?;
        if generation.exists() {
            // Move the damaged package aside until its verified replacement is selected.
            quarantine(&generation)?;
        }
        fs::rename(staging.path(), &generation)?;
    }
    let current = root.join(GENERATED_PACKAGE).join("Package.swift");
    let next = current.with_file_name(format!(".Package.swift-{}", std::process::id()));
    let manifest = ffi_selector_manifest(&identity);
    if fs::read_to_string(&current).ok().as_deref() != Some(&manifest) {
        fs::write(&next, manifest)?;
        fs::rename(next, current)?;
    }
    fs::remove_dir_all(staged)?;
    prune_ffi_generations(root, &generation, lock)?;
    Ok(generation)
}

fn prune_ffi_generations(root: &Path, selected: &Path, _lock: &fs::File) -> Result<()> {
    ensure!(
        selected_ffi_generation(root)? == selected,
        "refusing to prune without the selected Swift FFI generation"
    );
    let selected_parent = selected.parent().context("selected generation parent")?;
    for entry in fs::read_dir(root.join(FFI_GENERATIONS))? {
        let entry = entry?;
        let path = entry.path();
        if path == selected_parent || !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| is_ffi_generation_name(name)) else {
            continue;
        };
        let package = path.join("CutoutMobileFFI");
        let Ok(receipt) = fs::read(package.join(FFI_RECEIPT)) else {
            continue;
        };
        if hex::encode(Sha256::digest(&receipt)) == name
            && serde_json::from_slice::<Value>(&receipt)
                .is_ok_and(|receipt| receipt["version"] == 2 && receipt["outputs"].is_object())
        {
            fs::remove_dir_all(path)?;
        }
    }
    // Old repairs can predate selected-only retention. Keep no quarantined payloads
    // after successful publication; unrelated directories and symlinks are untouched.
    for entry in fs::read_dir(selected_parent)? {
        let entry = entry?;
        if entry.file_type()?.is_dir()
            && entry
                .file_name()
                .to_string_lossy()
                .starts_with(".quarantine-")
            && entry
                .path()
                .join("CutoutMobileFFI")
                .join(FFI_RECEIPT)
                .is_file()
        {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

fn is_ffi_generation_name(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn ffi_selector_manifest(generation: &str) -> String {
    format!(
        r#"// swift-tools-version: {SWIFT_FFI_TOOLS_VERSION}
// cutout-generation: {generation}
import PackageDescription
let package = Package(
    name: "CutoutMobileFFI",
    platforms: [.iOS(.v{SWIFT_FFI_IOS_MINIMUM_MAJOR}), .macOS(.v{SWIFT_FFI_MACOS_MINIMUM_MAJOR})],
    products: [.library(name: "CutoutMobileFFI", targets: ["CutoutMobileFFI"])],
    targets: [
        .binaryTarget(
            name: "cutout_mobile_ffiFFI",
            path: "generations/{generation}/CutoutMobileFFI/cutout_mobile_ffiFFI.xcframework"
        ),
        .target(
            name: "CutoutMobileFFI",
            dependencies: ["cutout_mobile_ffiFFI"],
            path: "generations/{generation}/CutoutMobileFFI/Sources/CutoutMobileFFI"
        ),
    ]
)
"#
    )
}

fn selected_ffi_generation(root: &Path) -> Result<PathBuf> {
    let manifest = fs::read_to_string(root.join(GENERATED_PACKAGE).join("Package.swift"))?;
    let generation = manifest
        .lines()
        .find_map(|line| line.strip_prefix("// cutout-generation: "))
        .context("missing Swift FFI generation selection")?;
    ensure!(
        generation.len() == 64 && generation.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid Swift FFI generation selection"
    );
    let package = root
        .join(FFI_GENERATIONS)
        .join(generation)
        .join("CutoutMobileFFI");
    ensure!(
        manifest == ffi_selector_manifest(generation),
        "Swift FFI selector manifest changed after publication"
    );
    Ok(package)
}

fn deploy_ios(root: &Path, launch_intent: IosLaunchIntent) -> Result<()> {
    ensure!(
        cfg!(target_os = "macos"),
        "iPhone deployment requires macOS"
    );
    let checker = CheckerSnapshot::capture(&env::current_exe()?)?;
    let lock = lock_swift_ffi(root)?;
    prepare_swift_ffi(root, &lock, &checker)?;

    let device = match env::var("CUTOUT_IOS_DEVICE_UDID") {
        Ok(device) => device,
        Err(_) => discover_ios_device(root)?,
    };
    let derived_data = root.join("target/xcode-device-signed");
    let product = derived_data.join("Build/Products/Debug-iphoneos/CutoutApp.app");
    let team = env::var("CUTOUT_IOS_DEVELOPMENT_TEAM")
        .context("CUTOUT_IOS_DEVELOPMENT_TEAM is required for iPhone deployment")?;
    let spotify_client_id = spotify_client_id()?;
    let bundle_id = env::var("CUTOUT_IOS_APP_BUNDLE_ID").ok();
    let auth_key_path = env::var("CUTOUT_APPSTORE_AUTH_KEY_PATH").ok();
    let auth_key_id = env::var("CUTOUT_APPSTORE_AUTH_KEY_ID").ok();
    let auth_key_issuer_id = env::var("CUTOUT_APPSTORE_AUTH_KEY_ISSUER_ID").ok();
    let appstore_auth_args = ios_appstore_auth_arguments(
        auth_key_path.as_deref(),
        auth_key_id.as_deref(),
        auth_key_issuer_id.as_deref(),
    )?;
    let destination = format!("platform=iOS,id={device}");
    let mut build = command("xcodebuild");
    build.current_dir(root.join("swift/CutoutMobile")).args([
        "-project",
        "CutoutApp.xcodeproj",
        "-scheme",
        "CutoutApp",
        "-destination",
        &destination,
        "-derivedDataPath",
    ]);
    build.arg(&derived_data).arg("-allowProvisioningUpdates");
    build.args(&appstore_auth_args);
    build.args(ios_signing_arguments(Some(&team), bundle_id.as_deref())?);
    build.arg(format!("SPOTIFY_CLIENT_ID={spotify_client_id}"));
    build.arg("build");
    run_waited_apple_client(build, &lock, "build signed iPhone app")?;
    drop(lock);
    ensure!(
        product.is_dir(),
        "Xcode did not produce {}",
        product.display()
    );

    verify_ios_app(&product)?;
    let bundle_id = plist_value(&product.join("Info.plist"), ":CFBundleIdentifier")?;
    let embedded_spotify_client_id = plist_value(&product.join("Info.plist"), ":SpotifyClientID")?;
    ensure!(
        embedded_spotify_client_id == spotify_client_id,
        "built app does not contain the configured Spotify client ID"
    );
    run(
        command("xcrun").args([
            OsStr::new("devicectl"),
            OsStr::new("--quiet"),
            OsStr::new("device"),
            OsStr::new("install"),
            OsStr::new("app"),
            OsStr::new("--device"),
            device.as_ref(),
            product.as_os_str(),
        ]),
        "install iPhone app",
    )?;
    if let Some(mut launch) = ios_launch_command(launch_intent, &device, &bundle_id) {
        run(&mut launch, "launch iPhone app")?;
    }

    println!("ios_device_udid={device}");
    println!("ios_app_bundle_id={bundle_id}");
    println!("ios_app_product={}", product.display());
    Ok(())
}

fn ios_launch_command(intent: IosLaunchIntent, device: &str, bundle_id: &str) -> Option<Command> {
    let IosLaunchIntent::Launch { arguments } = intent else {
        return None;
    };
    let mut launch = command("xcrun");
    launch
        .args([
            "devicectl",
            "--quiet",
            "device",
            "process",
            "launch",
            "--device",
            device,
            "--terminate-existing",
            "--activate",
            bundle_id,
        ])
        .args(arguments);
    Some(launch)
}

fn pull_ios_captures(root: &Path) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "iOS capture pull requires macOS");
    let device =
        env::var("CUTOUT_IOS_DEVICE_UDID").map_or_else(|_| discover_ios_device(root), Ok)?;
    let bundle = env::var("CUTOUT_IOS_APP_BUNDLE_ID").unwrap_or_else(|_| "lol.cutout.app".into());
    let destination = env::var_os("CUTOUT_IOS_CAPTURE_DESTINATION")
        .map_or_else(|| root.join("target/ios-captures"), PathBuf::from);
    let limit = env::var("CUTOUT_IOS_CAPTURE_LIMIT")
        .unwrap_or_else(|_| "5".into())
        .parse::<usize>()
        .context("CUTOUT_IOS_CAPTURE_LIMIT must be a positive integer")?;
    ensure!(limit > 0, "CUTOUT_IOS_CAPTURE_LIMIT must be positive");
    fs::create_dir_all(root.join("target"))?;
    let listing = root.join(format!(
        "target/devicectl-captures-{}.json",
        std::process::id()
    ));
    let listed = run(
        command("xcrun")
            .args([
                "devicectl",
                "--quiet",
                "device",
                "info",
                "files",
                "--device",
                &device,
                "--domain-type",
                "appDataContainer",
                "--domain-identifier",
                &bundle,
                "--subdirectory",
                "Documents",
                "--json-output",
            ])
            .arg(&listing),
        &format!("list captures on device {device} in {bundle}"),
    );
    let bytes = fs::read(&listing);
    let _ = fs::remove_file(&listing);
    listed?;
    let document = serde_json::from_slice(&bytes?)?;
    let captures = capture_names(&document, limit)?;
    ensure!(
        !captures.is_empty(),
        "no cutout-btle-capture JSONL files found in {bundle} Documents"
    );
    fs::create_dir_all(&destination)?;
    for name in captures {
        let path = destination.join(name);
        run(
            command("xcrun")
                .args([
                    "devicectl",
                    "--quiet",
                    "device",
                    "copy",
                    "from",
                    "--device",
                    &device,
                    "--domain-type",
                    "appDataContainer",
                    "--domain-identifier",
                    &bundle,
                    "--source",
                    &format!("Documents/{name}"),
                    "--destination",
                ])
                .arg(&path),
            &format!("copy {name} from device {device} in {bundle}"),
        )?;
        println!("{}", path.display());
    }
    Ok(())
}

fn capture_names(document: &Value, limit: usize) -> Result<Vec<&str>> {
    let files = document["result"]["files"]
        .as_array()
        .context("device listing has no files array")?;
    let mut captures = files
        .iter()
        .filter_map(|file| {
            let name = file["name"].as_str()?;
            (name.starts_with("cutout-btle-capture-")
                && Path::new(name).extension() == Some(OsStr::new("jsonl"))
                && !name.contains(['/', '\\']))
            .then(|| {
                (
                    name,
                    file["metadata"]["lastModDate"].as_str().unwrap_or_default(),
                )
            })
        })
        .collect::<Vec<_>>();
    captures.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    Ok(captures
        .into_iter()
        .take(limit)
        .map(|(name, _)| name)
        .collect())
}

fn verify_ios_app(product: &Path) -> Result<()> {
    let metadata = plist_json(&product.join("Info.plist"))?;
    verify_ios_metadata(&metadata)?;
    let bundle_id =
        env::var("CUTOUT_IOS_APP_BUNDLE_ID").unwrap_or_else(|_| "lol.cutout.app".into());
    ensure!(
        metadata["CFBundleIdentifier"] == bundle_id,
        "app bundle ID mismatch"
    );
    let privacy = plist_json(&product.join("PrivacyInfo.xcprivacy"))?;
    verify_ios_privacy_manifest(&privacy)?;
    let marketing_version = metadata["CFBundleShortVersionString"]
        .as_str()
        .context("app bundle has no marketing version")?;
    let build_version = metadata["CFBundleVersion"]
        .as_str()
        .context("app bundle has no build version")?;
    ensure!(
        !marketing_version.is_empty() && !build_version.is_empty(),
        "app bundle version is empty"
    );
    verify_release_bundle(product, &bundle_id, marketing_version, build_version, false)?;
    let watch = product.join("Watch/CutoutWatch.app");
    verify_release_bundle(
        &watch,
        &format!("{bundle_id}.watchkitapp"),
        marketing_version,
        build_version,
        true,
    )?;
    let complications = watch.join("PlugIns/CutoutComplications.appex");
    verify_release_bundle(
        &complications,
        &format!("{bundle_id}.watchkitapp.complications"),
        marketing_version,
        build_version,
        true,
    )?;
    let live_activity = product.join("PlugIns/CutoutLiveActivityExtension.appex");
    verify_release_bundle(
        &live_activity,
        &format!("{bundle_id}.liveactivity"),
        marketing_version,
        build_version,
        false,
    )?;
    ensure!(
        plist_json(&live_activity.join("PrivacyInfo.xcprivacy"))? == privacy,
        "Live Activity privacy manifest differs from app"
    );
    Ok(())
}

fn verify_release_bundle(
    bundle: &Path,
    expected_id: &str,
    marketing: &str,
    build: &str,
    watch: bool,
) -> Result<()> {
    let metadata = plist_json(&bundle.join("Info.plist"))?;
    verify_release_metadata(&metadata, expected_id, marketing, build, bundle)?;
    if bundle.join("_CodeSignature").is_dir() {
        let mut signature = command("/usr/bin/codesign");
        signature
            .args(["--verify", "--deep", "--strict"])
            .arg(bundle);
        let output = signature.output().context("verify Apple code signature")?;
        ensure_success(
            output.status,
            &format!("verify signature for {}", bundle.display()),
        )?;
    }
    let privacy_path = bundle.join("PrivacyInfo.xcprivacy");
    if watch {
        ensure!(
            privacy_path.is_file(),
            "missing Watch privacy manifest: {}",
            privacy_path.display()
        );
        verify_watch_privacy_manifest(&plist_json(&privacy_path)?)?;
    } else {
        verify_ios_privacy_manifest(&plist_json(&privacy_path)?)?;
    }
    Ok(())
}

fn verify_release_metadata(
    metadata: &Value,
    expected_id: &str,
    marketing: &str,
    build: &str,
    bundle: &Path,
) -> Result<()> {
    ensure!(
        metadata["CFBundleIdentifier"] == expected_id,
        "bundle ID mismatch for {}",
        bundle.display()
    );
    ensure!(
        metadata["CFBundleShortVersionString"] == marketing,
        "marketing version mismatch for {}",
        bundle.display()
    );
    ensure!(
        metadata["CFBundleVersion"] == build,
        "build version mismatch for {}",
        bundle.display()
    );
    ensure!(
        metadata["ITSAppUsesNonExemptEncryption"] == false,
        "missing or invalid ITSAppUsesNonExemptEncryption in {}",
        bundle.display()
    );
    Ok(())
}

fn verify_watch_privacy_manifest(privacy: &Value) -> Result<()> {
    ensure!(
        privacy["NSPrivacyTracking"] == false,
        "unexpected Watch tracking declaration"
    );
    ensure!(
        privacy["NSPrivacyAccessedAPITypes"]
            .as_array()
            .is_some_and(|entries| {
                entries.iter().any(|entry| {
                    entry["NSPrivacyAccessedAPIType"] == "NSPrivacyAccessedAPICategoryUserDefaults"
                        && entry["NSPrivacyAccessedAPITypeReasons"]
                            .as_array()
                            .is_some_and(|reasons| {
                                reasons.iter().any(|reason| reason == "CA92.1")
                                    && reasons.iter().any(|reason| reason == "1C8F.1")
                            })
                })
            }),
        "unexpected Watch privacy API reasons"
    );
    Ok(())
}

fn plist_json(path: &Path) -> Result<Value> {
    let output = command("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "--"])
        .arg(path)
        .output()?;
    ensure_success(output.status, &format!("read {}", path.display()))?;
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn verify_ios_metadata(metadata: &Value) -> Result<()> {
    let expected = serde_json::json!({
        "CFBundleDisplayName": "CutOut",
        "NSBluetoothAlwaysUsageDescription": "CutOut uses Bluetooth to show wheel data and record active rides while the screen is locked.",
        "NSLocationWhenInUseUsageDescription": "CutOut uses your location to record your ride route. An active ride can continue recording when the screen is locked.",
        "UIDeviceFamily": [1],
        "UISupportedInterfaceOrientations": [
            "UIInterfaceOrientationPortrait",
            "UIInterfaceOrientationLandscapeLeft",
            "UIInterfaceOrientationLandscapeRight"
        ]
    });
    for (key, value) in expected
        .as_object()
        .expect("metadata expectations are an object")
    {
        ensure!(
            metadata[key] == *value,
            "app metadata mismatch for {key}: expected {value}, got {}",
            metadata[key]
        );
    }
    for key in [
        "NSLocationAlwaysUsageDescription",
        "NSLocationAlwaysAndWhenInUseUsageDescription",
    ] {
        ensure!(
            metadata.get(key).is_none(),
            "unexpected Always location declaration: {key}"
        );
    }
    ensure!(
        metadata["UIBackgroundModes"]
            == serde_json::json!(["audio", "bluetooth-central", "location"]),
        "unexpected background modes"
    );
    Ok(())
}

fn verify_ios_privacy_manifest(privacy: &Value) -> Result<()> {
    ensure!(
        privacy["NSPrivacyTracking"] == false,
        "unexpected tracking declaration"
    );
    ensure!(
        privacy["NSPrivacyAccessedAPITypes"]
            == serde_json::json!([
                {"NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategoryUserDefaults", "NSPrivacyAccessedAPITypeReasons": ["CA92.1"]},
                {"NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategorySystemBootTime", "NSPrivacyAccessedAPITypeReasons": ["35F9.1"]},
                {"NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategoryFileTimestamp", "NSPrivacyAccessedAPITypeReasons": ["C617.1"]}
            ]),
        "unexpected privacy API reasons"
    );
    Ok(())
}

fn spotify_client_id() -> Result<String> {
    for name in ["CUTOUT_SPOTIFY_CLIENT_ID", "SPOTIFY_CLIENT_ID"] {
        if let Ok(value) = env::var(name)
            && !value.trim().is_empty()
        {
            return Ok(value);
        }
    }
    let path = env::var_os("CUTOUT_SPOTIFY_CLIENT_ID_FILE")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .map(|path| path.join("libcutout/spotify-client-id"))
        })
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .map(|path| path.join(".config/libcutout/spotify-client-id"))
        })
        .context("CUTOUT_SPOTIFY_CLIENT_ID is required for iPhone deployment")?;
    let value = fs::read_to_string(&path)
        .with_context(|| format!("read Spotify client ID from {}", path.display()))?;
    let value = value.trim().to_owned();
    ensure!(!value.is_empty(), "Spotify client ID must not be empty");
    Ok(value)
}

fn discover_ios_device(root: &Path) -> Result<String> {
    let output = device_list_output_path(root, std::process::id());
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    run(
        command("xcrun")
            .args(["devicectl", "--quiet", "list", "devices", "--json-output"])
            .arg(&output),
        "list connected iOS devices",
    )?;
    let bytes = fs::read(&output);
    let cleanup = fs::remove_file(&output);
    cleanup?;
    let document: Value = serde_json::from_slice(&bytes?)?;
    document["result"]["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|device| {
            device["hardwareProperties"]["platform"] == "iOS"
                && device["hardwareProperties"]["reality"] == "physical"
                && device["properties"]["state"]["bootState"] == "booted"
        })
        .and_then(|device| device["properties"]["hardware"]["udid"].as_str())
        .map(str::to_owned)
        .context("no connected booted physical iOS device found")
}

fn ios_signing_arguments(team: Option<&str>, bundle_id: Option<&str>) -> Result<Vec<String>> {
    let team = team.context("CUTOUT_IOS_DEVELOPMENT_TEAM is required for iPhone deployment")?;
    let mut arguments = vec![
        "CODE_SIGNING_ALLOWED=YES".to_owned(),
        "CODE_SIGNING_REQUIRED=YES".to_owned(),
        "CODE_SIGN_STYLE=Automatic".to_owned(),
        "CODE_SIGN_IDENTITY=Apple Development".to_owned(),
        format!("DEVELOPMENT_TEAM={team}"),
    ];
    if let Some(bundle_id) = bundle_id {
        arguments.push(format!("PRODUCT_BUNDLE_IDENTIFIER={bundle_id}"));
    }
    Ok(arguments)
}

fn ios_appstore_auth_arguments(
    key_path: Option<&str>,
    key_id: Option<&str>,
    issuer_id: Option<&str>,
) -> Result<Vec<String>> {
    let key_path = key_path.map(str::trim).filter(|value| !value.is_empty());
    let key_id = key_id.map(str::trim).filter(|value| !value.is_empty());
    let issuer_id = issuer_id.map(str::trim).filter(|value| !value.is_empty());

    match (key_path, key_id, issuer_id) {
        (None, None, None) => Ok(Vec::new()),
        (Some(path), Some(id), Some(issuer)) => {
            ensure!(
                Path::new(path).is_file(),
                "CUTOUT_APPSTORE_AUTH_KEY_PATH does not point to an existing file: {path}"
            );
            Ok(vec![
                "-authenticationKeyPath".to_owned(),
                path.to_owned(),
                "-authenticationKeyID".to_owned(),
                id.to_owned(),
                "-authenticationKeyIssuerID".to_owned(),
                issuer.to_owned(),
            ])
        }
        _ => bail!(
            "CUTOUT_APPSTORE_AUTH_KEY_PATH, CUTOUT_APPSTORE_AUTH_KEY_ID, and CUTOUT_APPSTORE_AUTH_KEY_ISSUER_ID must either all be set or all be unset"
        ),
    }
}

fn device_list_output_path(root: &Path, process_id: u32) -> PathBuf {
    root.join(format!("target/devicectl-devices-{process_id}.json"))
}

fn source_fingerprint(root: &Path) -> Result<String> {
    Ok(fingerprint_source_inputs(&source_inputs(root)?))
}

fn source_inputs(root: &Path) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut files = BTreeSet::from([
        PathBuf::from("Cargo.lock"),
        PathBuf::from("Cargo.toml"),
        PathBuf::from("rust-toolchain.toml"),
    ]);
    for input in [
        ".cargo/config",
        ".cargo/config.toml",
        "devenv.nix",
        "devenv.yaml",
        "devenv.lock",
        "README.md",
    ] {
        if root.join(input).is_file() {
            files.insert(PathBuf::from(input));
        }
    }
    // Include workspace sources, including transitive FFI dependencies and the
    // generator itself. Generated packages and build artifacts are not inputs.
    for entry in fs::read_dir(root.join("crates"))? {
        let path = entry?.path();
        if !path.join("Cargo.toml").is_file() {
            continue;
        }
        let relative = path.strip_prefix(root)?;
        for directory in [
            "src", "registry", "tests", "benches", "fixtures", "examples",
        ] {
            collect_files(root, &relative.join(directory), &mut files)?;
        }
        for name in ["Cargo.toml", "build.rs", "uniffi.toml"] {
            if path.join(name).is_file() {
                files.insert(relative.join(name));
            }
        }
    }
    // Local dependency patches and environment definitions must travel with
    // the immutable snapshot rather than resolving against a mutable checkout.
    for directory in ["vendor", "nix"] {
        collect_files(root, Path::new(directory), &mut files)?;
    }
    collect_config_referenced_inputs(root, &mut files)?;

    files
        .into_iter()
        .map(|relative| {
            let bytes = fs::read(root.join(&relative))
                .with_context(|| format!("reading fingerprint input {}", relative.display()))?;
            Ok((relative, bytes))
        })
        .collect()
}

fn collect_config_referenced_inputs(root: &Path, files: &mut BTreeSet<PathBuf>) -> Result<()> {
    for config in [".cargo/config", ".cargo/config.toml"] {
        let path = root.join(config);
        let Ok(contents) = fs::read_to_string(&path) else {
            continue;
        };
        let bases = [root.to_path_buf(), root.join(".cargo")];
        for quote in ['"', '\''] {
            for (index, value) in contents.split(quote).enumerate() {
                if index % 2 == 0 || value.is_empty() {
                    continue;
                }
                for base in &bases {
                    let candidate = base.join(value);
                    let Ok(relative) = candidate.strip_prefix(root) else {
                        continue;
                    };
                    if candidate.is_file() {
                        files.insert(relative.to_path_buf());
                    } else if candidate.is_dir() {
                        collect_files(root, relative, files)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn fingerprint_source_inputs(inputs: &BTreeMap<PathBuf, Vec<u8>>) -> String {
    let mut aggregate = Sha256::new();
    for (relative, bytes) in inputs {
        // README is required by Cargo package metadata but cannot affect the
        // compiled Rust/Swift artifact identity.
        if relative == Path::new("README.md") {
            continue;
        }
        let file_hash = hex::encode(Sha256::digest(bytes));
        aggregate.update(relative.as_os_str().as_encoded_bytes());
        aggregate.update(b"  ");
        aggregate.update(file_hash.as_bytes());
        aggregate.update(b"  ");
        aggregate.update(relative.as_os_str().as_encoded_bytes());
        aggregate.update(b"\n");
    }
    hex::encode(aggregate.finalize())
}

struct FfiSourceSnapshot {
    path: PathBuf,
}

impl FfiSourceSnapshot {
    fn capture(root: &Path, expected: &str) -> Result<Self> {
        let inputs = source_inputs(root)?;
        ensure!(
            fingerprint_source_inputs(&inputs) == expected,
            "Rust inputs changed before snapshot capture"
        );
        // Keep the snapshot as a sibling so Cargo's ancestor/global config
        // lookup stays stable; project config and its relative inputs are
        // copied into matching paths below.
        let canonical = fs::canonicalize(root)?;
        let repository = hex::encode(Sha256::digest(canonical.as_os_str().as_encoded_bytes()));
        let parent = canonical
            .parent()
            .context("repository parent")?
            .join(".cutout-ffi-sources")
            .join(repository);
        let path = parent.join(expected);
        if path.exists() && source_fingerprint(&path).is_ok_and(|actual| actual == expected) {
            prune_source_snapshots(&parent, &path)?;
            return Ok(Self { path });
        }
        fs::create_dir_all(&parent)?;
        let staging = tempfile::Builder::new()
            .prefix(".source-")
            .tempdir_in(&parent)?;
        for (relative, bytes) in inputs {
            let destination = staging.path().join(relative);
            fs::create_dir_all(destination.parent().context("source parent")?)?;
            fs::write(destination, bytes)?;
        }
        if path.exists() {
            // Cargo can leave a modified lockfile after an interrupted build.
            quarantine(&path)?;
        }
        fs::rename(staging.path(), &path)?;
        prune_source_snapshots(&parent, &path)?;
        Ok(Self { path })
    }
}

fn prune_source_snapshots(parent: &Path, current: &Path) -> Result<()> {
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        let path = entry.path();
        if path == current || !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        if name.to_str().is_some_and(is_ffi_generation_name)
            || name.to_string_lossy().starts_with(".quarantine-")
        {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}

fn quarantine(path: &Path) -> Result<()> {
    let parent = path.parent().context("quarantine parent")?;
    let directory = tempfile::Builder::new()
        .prefix(".quarantine-")
        .tempdir_in(parent)?
        .keep();
    fs::rename(
        path,
        directory.join(path.file_name().context("quarantine name")?),
    )?;
    Ok(())
}

fn collect_files(root: &Path, relative: &Path, files: &mut BTreeSet<PathBuf>) -> Result<()> {
    let directory = root.join(relative);
    if !directory.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let relative_path = path.strip_prefix(root)?.to_path_buf();
        if path.is_dir() {
            collect_files(root, &relative_path, files)?;
        } else if path.is_file() {
            files.insert(relative_path);
        }
    }
    Ok(())
}

fn required_ffi_inputs(package: &Path) -> Vec<PathBuf> {
    [
        package.join("Package.swift"),
        package.join("Sources/CutoutMobileFFI/cutout_mobile_ffi.swift"),
        package.join("cutout_mobile_ffiFFI.xcframework/Info.plist"),
        package.join("cutout_mobile_ffiFFI.xcframework/ios-arm64/libcutout_mobile_ffi.a"),
        package.join("cutout_mobile_ffiFFI.xcframework/ios-arm64/Headers/cutout_mobile_ffiFFI/cutout_mobile_ffiFFI.h"),
        package.join("cutout_mobile_ffiFFI.xcframework/ios-arm64/Headers/cutout_mobile_ffiFFI/module.modulemap"),
        package.join("cutout_mobile_ffiFFI.xcframework/ios-arm64-simulator/libcutout_mobile_ffi.a"),
        package.join("cutout_mobile_ffiFFI.xcframework/ios-arm64-simulator/Headers/cutout_mobile_ffiFFI/cutout_mobile_ffiFFI.h"),
        package.join("cutout_mobile_ffiFFI.xcframework/ios-arm64-simulator/Headers/cutout_mobile_ffiFFI/module.modulemap"),
        package.join("cutout_mobile_ffiFFI.xcframework/macos-arm64/libcutout_mobile_ffi.a"),
        package.join("cutout_mobile_ffiFFI.xcframework/macos-arm64/Headers/cutout_mobile_ffiFFI/cutout_mobile_ffiFFI.h"),
        package.join("cutout_mobile_ffiFFI.xcframework/macos-arm64/Headers/cutout_mobile_ffiFFI/module.modulemap"),
    ]
    .into()
}

fn ffi_output_hashes(package: &Path) -> Result<Value> {
    let mut inputs = BTreeSet::new();
    collect_files(package, Path::new("Sources"), &mut inputs)?;
    collect_files(
        package,
        Path::new("cutout_mobile_ffiFFI.xcframework"),
        &mut inputs,
    )?;
    // Require the known files, and also inventory additions SwiftPM could compile or link.
    for input in required_ffi_inputs(package).into_iter().chain([
        package.join(FFI_CHECKER),
        package.join("Sources/CutoutMobileFFI/CutoutArtifactIdentity.swift"),
    ]) {
        inputs.insert(input.strip_prefix(package)?.to_path_buf());
    }
    let mut hashes = serde_json::Map::new();
    for relative in inputs {
        let input = package.join(&relative);
        let bytes = fs::read(&input)
            .with_context(|| format!("reading Swift FFI artifact {}", input.display()))?;
        ensure!(
            !bytes.is_empty(),
            "empty Swift FFI artifact: {}",
            input.display()
        );
        hashes.insert(
            relative.to_string_lossy().into_owned(),
            Value::String(hex::encode(Sha256::digest(bytes))),
        );
    }
    Ok(Value::Object(hashes))
}

fn write_ffi_receipt(package: &Path, source: &str) -> Result<()> {
    let receipt = serde_json::json!({
        "version": 2,
        "source": source,
        "outputs": ffi_output_hashes(package)?,
    });
    fs::write(package.join(FFI_RECEIPT), serde_json::to_vec(&receipt)?)?;
    Ok(())
}

/// Read-only so the SwiftPM/Xcode build-tool sandbox can run it on every build.
fn verify_ffi_receipt(package: &Path, source: &str) -> Result<String> {
    let bytes =
        fs::read(package.join(FFI_RECEIPT)).context("missing Swift FFI artifact receipt")?;
    let receipt: Value = serde_json::from_slice(&bytes)?;
    ensure!(
        receipt["version"] == 2,
        "unsupported Swift FFI artifact receipt version"
    );
    ensure!(
        receipt["source"] == source,
        "Swift FFI was built from different Rust inputs"
    );
    ensure!(
        receipt["outputs"] == ffi_output_hashes(package)?,
        "Swift FFI artifact contents changed after generation"
    );
    Ok(hex::encode(Sha256::digest(bytes)))
}

fn check_swift_ffi_build(root: &Path, package: &Path, output: &Path) -> Result<()> {
    let selected = selected_ffi_generation(root)?;
    ensure!(
        fs::canonicalize(package)? == fs::canonicalize(selected)?,
        "Swift build graph has an obsolete Rust artifact; resolve the current package"
    );
    // Check the dependency selected by this build graph, not the mutable alias.
    let identity = verify_ffi_receipt(package, &source_fingerprint(root)?)
        .context("Swift FFI is stale or incomplete. Use `devenv shell -- cargo cutout swift -- ...` to prepare and build in one invocation")?;
    fs::create_dir_all(output)?;
    let path = output.join("CutoutVerifiedArtifact.swift");
    let source = format!(
        "// Verified by the Rust FFI build boundary.\nlet cutoutVerifiedArtifact = \"{identity}\"\n"
    );
    if fs::read_to_string(&path).ok().as_deref() != Some(source.as_str()) {
        fs::write(path, source)?;
    }
    Ok(())
}

fn verify_swift_ffi(package: &Path) -> Result<()> {
    verify_swift_ffi_files(package)?;
    if cfg!(target_os = "macos") {
        for slice in SWIFT_FFI_SLICES {
            let library = package.join(format!(
                "cutout_mobile_ffiFFI.xcframework/{slice}/libcutout_mobile_ffi.a"
            ));
            let output = Command::new("/usr/bin/lipo")
                .arg(&library)
                .arg("-archs")
                .output()
                .with_context(|| format!("listing architectures in {}", library.display()))?;
            ensure!(
                output.status.success(),
                "failed to inspect architectures in {}",
                library.display()
            );
            let architectures = String::from_utf8(output.stdout)
                .with_context(|| format!("decoding architectures in {}", library.display()))?;
            ensure!(
                architectures.trim() == "arm64",
                "{} has unexpected architectures: {}",
                library.display(),
                architectures.trim()
            );
        }
    }
    Ok(())
}

fn verify_swift_ffi_files(package: &Path) -> Result<()> {
    for input in required_ffi_inputs(package) {
        ensure!(
            input.is_file() && fs::metadata(&input)?.len() > 0,
            "missing or empty Swift FFI build input: {}",
            input.display()
        );
    }
    let manifest = fs::read_to_string(package.join("Package.swift"))?;
    ensure!(
        manifest.match_indices("Package").any(|(offset, _)| {
            manifest[offset + "Package".len()..]
                .trim_start()
                .starts_with('(')
        }),
        "invalid Swift FFI Package.swift"
    );
    Ok(())
}

fn trim_generated_sources(package: &Path) -> Result<()> {
    let mut pending = vec![package.to_path_buf()];
    while let Some(path) = pending.pop() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if (match path.extension().and_then(OsStr::to_str) {
                Some("swift" | "h") => true,
                _ => false,
            }) || path.file_name() == Some(OsStr::new("module.modulemap"))
            {
                let text = fs::read_to_string(&path)?;
                let trimmed = text
                    .split('\n')
                    .map(|line| line.trim_end_matches([' ', '\t']))
                    .collect::<Vec<_>>()
                    .join("\n");
                fs::write(path, trimmed)?;
            }
        }
    }
    Ok(())
}

fn sort_xcframework_plist(package: &Path) -> Result<()> {
    const SORT_PLIST: &str = r#"
import plistlib, sys
path = sys.argv[1]
with open(path, "rb") as source:
    plist = plistlib.load(source)
plist["AvailableLibraries"].sort(key=lambda library: library["LibraryIdentifier"])
with open(path, "wb") as destination:
    plistlib.dump(plist, destination, sort_keys=False)
"#;
    run(
        command("python3")
            .args(["-c", SORT_PLIST])
            .arg(package.join("cutout_mobile_ffiFFI.xcframework/Info.plist")),
        "sort XCFramework metadata",
    )
}

fn plist_value(path: &Path, key: &str) -> Result<String> {
    let output = command("/usr/libexec/PlistBuddy")
        .args(["-c", &format!("Print {key}")])
        .arg(path)
        .output()?;
    ensure!(
        output.status.success(),
        "PlistBuddy failed for {}",
        path.display()
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn ensure_empty_wrapper(name: &str) -> Result<()> {
    ensure!(
        env::var_os(name).is_none_or(|value| value.is_empty()),
        "{name} must be disabled"
    );
    Ok(())
}

const DEFAULT_DEVELOPER_DIR: &str = "/Applications/Xcode.app/Contents/Developer";

fn xcode_developer_dir() -> PathBuf {
    if let Some(dir) = env::var_os("CUTOUT_DEVELOPER_DIR").filter(|value| !value.is_empty()) {
        return PathBuf::from(dir);
    }
    let default = PathBuf::from(DEFAULT_DEVELOPER_DIR);
    if default.is_dir() {
        return default;
    }
    if let Ok(output) = Command::new("/usr/bin/xcode-select")
        .arg("-p")
        .env_remove("SDKROOT")
        .output()
        && output.status.success()
    {
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !selected.is_empty() {
            return PathBuf::from(selected);
        }
    }
    default
}

fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command
        .env("DEVELOPER_DIR", xcode_developer_dir())
        .env_remove("SDKROOT");
    command
}

fn run(command: &mut Command, description: &str) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("failed to start command to {description}"))?;
    ensure_success(status, description)
}

fn ensure_success(status: ExitStatus, description: &str) -> Result<()> {
    ensure!(status.success(), "failed to {description}: {status}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    struct ReapedChild(std::process::Child);

    #[cfg(unix)]
    impl Drop for ReapedChild {
        fn drop(&mut self) {
            self.0.stdin.take();
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[cfg(unix)]
    #[test]
    fn checker_snapshot_survives_replacement_of_the_shared_executable() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("cutout-dev");
        fs::write(&executable, b"original coordinator").unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        let checker = CheckerSnapshot::capture(&executable).unwrap();

        let replacement = root.path().join("replacement");
        fs::write(&replacement, b"another checkout's coordinator").unwrap();
        fs::set_permissions(&replacement, fs::Permissions::from_mode(0o600)).unwrap();
        fs::rename(&replacement, &executable).unwrap();
        let destination = root.path().join(FFI_CHECKER);
        checker.write_to(&destination).unwrap();

        assert_eq!(fs::read(&destination).unwrap(), b"original coordinator");
        assert_eq!(
            fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }

    fn workspace_fixture(root: &Path) -> PathBuf {
        let manifest_dir = root.join("crates/cutout-dev");
        fs::create_dir_all(&manifest_dir).unwrap();
        fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
        fs::write(
            manifest_dir.join("Cargo.toml"),
            "[package]\nname = 'cutout-dev'\n",
        )
        .unwrap();
        manifest_dir
    }

    #[test]
    fn workspace_context_uses_the_runtime_cargo_checkout() {
        let compiled_checkout = tempfile::tempdir().unwrap();
        workspace_fixture(compiled_checkout.path());
        let current_checkout = tempfile::tempdir().unwrap();
        let manifest = workspace_fixture(current_checkout.path());
        assert_eq!(
            workspace_root_from_context(Some(&manifest), compiled_checkout.path()),
            Some(current_checkout.path().to_path_buf()),
        );
    }

    #[test]
    fn workspace_context_finds_direct_execution_in_the_current_checkout() {
        let root = tempfile::tempdir().unwrap();
        workspace_fixture(root.path());
        let nested = root.path().join("swift/CutoutMobile");
        fs::create_dir_all(&nested).unwrap();
        assert_eq!(
            workspace_root_from_context(None, &nested),
            Some(root.path().to_path_buf())
        );
    }

    #[test]
    fn workspace_context_rejects_an_unrelated_directory() {
        let outside = tempfile::tempdir().unwrap();
        assert_eq!(workspace_root_from_context(None, outside.path()), None);
    }

    #[cfg(unix)]
    #[test]
    fn swift_ffi_generator_propagates_product_minimum_to_native_compilers() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let snapshot = tempfile::tempdir().unwrap();
        fs::create_dir_all(snapshot.path().join("crates/cutout-mobile-ffi")).unwrap();
        let probe = root.path().join("cargo");
        fs::write(
            &probe,
            "#!/bin/sh\nprintf '%s\\n' \"${IPHONEOS_DEPLOYMENT_TARGET-unset}\" \"${MACOSX_DEPLOYMENT_TARGET-unset}\" \"$@\"\n",
        )
        .unwrap();
        fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).unwrap();

        // Execute the production generator boundary without compiling Rust or C.
        // Both compiler families inherit these variables through Cargo Swift.
        let output = swift_ffi_package_command(root.path(), snapshot.path())
            .env("PATH", root.path())
            .output()
            .unwrap();
        assert!(output.status.success());
        let output = String::from_utf8(output.stdout).unwrap();
        let lines: Vec<_> = output.lines().collect();
        assert_eq!(lines[..2], ["27.0", "27.0"]);
        let platforms = lines
            .iter()
            .position(|line| *line == "--platforms")
            .unwrap();
        assert_eq!(lines[platforms + 1..platforms + 3], ["ios@27", "macos@27"]);
        // Cargo Swift emits .v27, which requires PackageDescription 6.4.
        let tools = lines
            .iter()
            .position(|line| *line == "--swift-tools-version")
            .unwrap();
        assert_eq!(lines[tools + 1], "6.4");

        let selector = ffi_selector_manifest(&"a".repeat(64));
        assert_eq!(
            selector.lines().next(),
            Some(format!("// swift-tools-version: {}", lines[tools + 1]).as_str())
        );
        assert!(selector.contains(".iOS(.v27)"));
        assert!(selector.contains(".macOS(.v27)"));
    }

    #[test]
    fn apple_build_commands_preserve_native_arguments() {
        let args = ["swift", "--", "test", "--package-path", "a package"].map(str::to_owned);
        assert_eq!(
            parse_cli(&args).unwrap(),
            DevCommand::Swift(args[2..].to_vec())
        );
        let args = ["xcodebuild", "--", "-scheme", "An App", "build"].map(str::to_owned);
        assert_eq!(
            parse_cli(&args).unwrap(),
            DevCommand::Xcodebuild(args[2..].to_vec())
        );
        assert!(parse_cli(&["swift".into(), "test".into()]).is_err());
    }

    #[test]
    fn apple_build_commands_reject_bypassing_the_build_graph() {
        for (tool, bypass) in [
            ("swift", "--skip-build"),
            ("xcodebuild", "test-without-building"),
        ] {
            let error =
                build_apple_client(Path::new("must-not-be-created"), tool, &[bypass.into()])
                    .unwrap_err();
            assert!(error.to_string().contains("requires a build"));
        }
    }

    fn fixture_sources(root: &Path) {
        fs::create_dir_all(root.join("crates/fixture/src")).unwrap();
        for name in [
            "Cargo.lock",
            "Cargo.toml",
            "rust-toolchain.toml",
            "README.md",
            "crates/fixture/Cargo.toml",
            "crates/fixture/src/lib.rs",
        ] {
            fs::write(root.join(name), "original").unwrap();
        }
    }

    fn fixture_artifact(package: &Path, source: &str, build: &str) {
        for path in required_ffi_inputs(package).into_iter().chain([
            package.join(FFI_CHECKER),
            package.join("Sources/CutoutMobileFFI/CutoutArtifactIdentity.swift"),
        ]) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, build).unwrap();
        }
        write_ffi_receipt(package, source).unwrap();
    }

    #[test]
    fn workspace_bindings_replace_all_slices_without_changing_native_archives() {
        let root = tempfile::tempdir().unwrap();
        let package = root.path().join("package");
        fixture_artifact(&package, "source", "old-bundler");
        let generated = root.path().join("generated");
        fs::create_dir(&generated).unwrap();
        for (name, content) in [
            ("cutout_mobile_ffi.swift", "workspace Swift"),
            ("cutout_mobile_ffiFFI.h", "workspace header"),
        ] {
            fs::write(generated.join(name), content).unwrap();
        }
        // An incomplete generator result must not replace the existing wrapper.
        assert!(install_swift_bindings(&package, &generated).is_err());
        assert_eq!(
            fs::read_to_string(package.join("Sources/CutoutMobileFFI/cutout_mobile_ffi.swift"))
                .unwrap(),
            "old-bundler"
        );
        fs::write(
            generated.join("cutout_mobile_ffiFFI.modulemap"),
            "workspace module map",
        )
        .unwrap();
        install_swift_bindings(&package, &generated).unwrap();
        assert!(verify_ffi_receipt(&package, "source").is_err());
        assert_eq!(
            fs::read_to_string(package.join("Sources/CutoutMobileFFI/cutout_mobile_ffi.swift"))
                .unwrap(),
            "workspace Swift"
        );
        for slice in SWIFT_FFI_SLICES {
            let slice = package.join(format!("cutout_mobile_ffiFFI.xcframework/{slice}"));
            assert_eq!(
                fs::read_to_string(slice.join("libcutout_mobile_ffi.a")).unwrap(),
                "old-bundler"
            );
            let headers = slice.join("Headers/cutout_mobile_ffiFFI");
            assert_eq!(
                fs::read_to_string(headers.join("cutout_mobile_ffiFFI.h")).unwrap(),
                "workspace header"
            );
            assert_eq!(
                fs::read_to_string(headers.join("module.modulemap")).unwrap(),
                "workspace module map"
            );
        }
        write_ffi_receipt(&package, "source").unwrap();
        verify_ffi_receipt(&package, "source").unwrap();
    }

    #[test]
    fn ffi_source_snapshot_is_independent_of_later_worktree_edits() {
        let root = env::temp_dir().join(format!("cutout-ffi-snapshot-{}", std::process::id()));
        fixture_sources(&root);
        let expected = source_fingerprint(&root).unwrap();
        let snapshot = FfiSourceSnapshot::capture(&root, &expected).unwrap();
        assert_eq!(
            fs::read_to_string(snapshot.path.join("README.md")).unwrap(),
            "original"
        );
        fs::write(root.join("README.md"), "documentation-only edit").unwrap();
        assert_eq!(source_fingerprint(&root).unwrap(), expected);
        assert_eq!(
            FfiSourceSnapshot::capture(&root, &expected).unwrap().path,
            snapshot.path
        );
        fs::write(root.join("crates/fixture/src/lib.rs"), "later edit").unwrap();
        assert_eq!(source_fingerprint(&snapshot.path).unwrap(), expected);
        assert_ne!(source_fingerprint(&root).unwrap(), expected);
        assert!(FfiSourceSnapshot::capture(&root, &expected).is_err());
        fs::write(root.join("crates/fixture/src/lib.rs"), "original").unwrap();
        let reused = FfiSourceSnapshot::capture(&root, &expected).unwrap();
        assert_eq!(reused.path, snapshot.path);
        fs::remove_dir_all(snapshot.path.parent().unwrap()).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ffi_source_snapshot_carries_and_fingerprints_local_build_inputs() {
        for (index, input) in [
            "vendor/dependency/src/lib.rs",
            "nix/tooling/default.nix",
            "nix/tooling/Package.resolved",
        ]
        .into_iter()
        .enumerate()
        {
            let root =
                env::temp_dir().join(format!("cutout-ffi-input-{}-{index}", std::process::id()));
            fixture_sources(&root);
            let input = Path::new(input);
            fs::create_dir_all(root.join(input.parent().unwrap())).unwrap();
            fs::write(root.join(input), "original dependency").unwrap();
            let identity = source_fingerprint(&root).unwrap();
            let snapshot = FfiSourceSnapshot::capture(&root, &identity).unwrap();
            assert_eq!(
                fs::read_to_string(snapshot.path.join(input)).unwrap(),
                "original dependency"
            );
            fs::write(root.join(input), "patched dependency").unwrap();
            assert_ne!(source_fingerprint(&root).unwrap(), identity);
            assert_eq!(source_fingerprint(&snapshot.path).unwrap(), identity);
            assert!(FfiSourceSnapshot::capture(&root, &identity).is_err());
            fs::remove_dir_all(snapshot.path.parent().unwrap()).unwrap();
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn ffi_source_snapshot_repairs_poisoned_lockfile_and_copies_cargo_config() {
        let root = env::temp_dir().join(format!("cutout-ffi-config-{}", std::process::id()));
        fixture_sources(&root);
        fs::create_dir_all(root.join(".cargo")).unwrap();
        for config in [".cargo/config", ".cargo/config.toml"] {
            fs::write(root.join(config), config).unwrap();
        }
        let expected = source_fingerprint(&root).unwrap();
        let first = FfiSourceSnapshot::capture(&root, &expected).unwrap();
        for config in [".cargo/config", ".cargo/config.toml"] {
            assert_eq!(
                fs::read(first.path.join(config)).unwrap(),
                config.as_bytes()
            );
            fs::write(root.join(config), "changed").unwrap();
            assert_ne!(source_fingerprint(&root).unwrap(), expected);
            fs::write(root.join(config), config).unwrap();
        }
        fs::write(first.path.join("Cargo.lock"), "poisoned").unwrap();
        let repaired = FfiSourceSnapshot::capture(&root, &expected).unwrap();
        assert_eq!(repaired.path, first.path);
        assert_eq!(source_fingerprint(&repaired.path).unwrap(), expected);
        assert!(
            !fs::read_dir(repaired.path.parent().unwrap())
                .unwrap()
                .any(|entry| entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".quarantine-"))
        );
        fs::remove_dir_all(repaired.path.parent().unwrap()).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ffi_source_snapshot_a_b_a_recreates_inputs_instead_of_reusing_old_mtimes() {
        let root = env::temp_dir().join(format!(
            "cutout-ffi-snapshot-replace-{}",
            std::process::id()
        ));
        fixture_sources(&root);
        let input = Path::new("crates/fixture/src/lib.rs");
        let source_a = source_fingerprint(&root).unwrap();
        let first_a = FfiSourceSnapshot::capture(&root, &source_a).unwrap();
        let old_time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1);
        fs::File::options()
            .write(true)
            .open(first_a.path.join(input))
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(old_time))
            .unwrap();
        let first_mtime = fs::metadata(first_a.path.join(input))
            .unwrap()
            .modified()
            .unwrap();
        fs::write(first_a.path.join("old-snapshot-marker"), "obsolete").unwrap();
        fs::write(root.join(input), "source-b").unwrap();
        // Rejected capture cannot retire the last valid snapshot.
        assert!(FfiSourceSnapshot::capture(&root, &source_a).is_err());
        assert!(first_a.path.join("old-snapshot-marker").exists());
        let source_b = source_fingerprint(&root).unwrap();
        let second_b = FfiSourceSnapshot::capture(&root, &source_b).unwrap();
        assert_ne!(first_a.path, second_b.path);
        assert!(!first_a.path.exists());
        assert_eq!(
            fs::read_dir(second_b.path.parent().unwrap())
                .unwrap()
                .count(),
            1
        );
        fs::write(root.join(input), "original").unwrap();
        assert_eq!(source_fingerprint(&root).unwrap(), source_a);
        let replacement_a = FfiSourceSnapshot::capture(&root, &source_a).unwrap();
        assert_eq!(replacement_a.path, first_a.path);
        assert!(!second_b.path.exists());
        assert!(!replacement_a.path.join("old-snapshot-marker").exists());
        let fresh_mtime = fs::metadata(replacement_a.path.join(input))
            .unwrap()
            .modified()
            .unwrap();
        assert!(
            fresh_mtime > first_mtime,
            "returning to A must copy fresh inputs after B"
        );
        let unchanged_a = FfiSourceSnapshot::capture(&root, &source_a).unwrap();
        assert_eq!(
            fs::metadata(unchanged_a.path.join(input))
                .unwrap()
                .modified()
                .unwrap(),
            fresh_mtime
        );
        assert_eq!(
            fs::read_dir(replacement_a.path.parent().unwrap())
                .unwrap()
                .count(),
            1
        );
        fs::remove_dir_all(replacement_a.path.parent().unwrap()).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ffi_publication_repairs_corrupt_generation_without_rewriting_valid_one() {
        let root = env::temp_dir().join(format!("cutout-ffi-repair-{}", std::process::id()));
        fixture_sources(&root);
        let source = source_fingerprint(&root).unwrap();
        let lock = lock_swift_ffi(&root).unwrap();
        let staged = root.join("staged");
        fixture_artifact(&staged, &source, "build-a");
        let generation = publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
        let selector = fs::read(root.join(GENERATED_PACKAGE).join("Package.swift")).unwrap();
        fixture_artifact(&staged, &source, "build-a");
        publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
        assert!(
            !generation
                .parent()
                .unwrap()
                .read_dir()
                .unwrap()
                .any(|entry| {
                    entry
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".quarantine-")
                })
        );
        fs::write(
            generation.join("Sources/CutoutMobileFFI/cutout_mobile_ffi.swift"),
            "bad",
        )
        .unwrap();
        fixture_artifact(&staged, &source, "build-a");
        assert_eq!(
            publish_swift_ffi(&root, &staged, &source, &lock).unwrap(),
            generation
        );
        verify_ffi_receipt(&generation, &source).unwrap();
        assert_eq!(
            fs::read(root.join(GENERATED_PACKAGE).join("Package.swift")).unwrap(),
            selector
        );
        assert!(
            !generation
                .parent()
                .unwrap()
                .read_dir()
                .unwrap()
                .any(|entry| {
                    entry
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".quarantine-")
                })
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn ffi_publication_waits_for_locked_reader_before_replacing_generation() {
        let root = env::temp_dir().join(format!("cutout-ffi-publish-{}", std::process::id()));
        fixture_sources(&root);
        let source = source_fingerprint(&root).unwrap();
        let staged = root.join("staged");
        fixture_artifact(&staged, &source, "build-a");
        let lock = lock_swift_ffi(&root).unwrap();
        let first = publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
        drop(lock);
        let pinned = selected_ffi_generation(&root).unwrap();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let reader_root = root.clone();
        let reader = std::thread::spawn(move || {
            let _lock = lock_swift_ffi(&reader_root).unwrap();
            let before = fs::read(pinned.join(FFI_RECEIPT)).unwrap();
            check_swift_ffi_build(&reader_root, &pinned, &reader_root.join("plugin-output"))
                .unwrap();
            ready_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            verify_ffi_receipt(&pinned, &source_fingerprint(&reader_root).unwrap()).unwrap();
            assert_eq!(fs::read(pinned.join(FFI_RECEIPT)).unwrap(), before);
        });
        ready_rx.recv().unwrap();
        fixture_artifact(&staged, &source, "build-a");
        fs::write(
            staged.join("Sources/CutoutMobileFFI/CutoutArtifactIdentity.swift"),
            "new artifact, same source and build",
        )
        .unwrap();
        write_ffi_receipt(&staged, &source).unwrap();
        let contender = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join(SWIFT_FFI_LOCK))
            .unwrap();
        assert!(matches!(
            contender.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        let publisher_root = root.clone();
        let publisher_source = source.clone();
        let publisher_staged = staged.clone();
        let publisher = std::thread::spawn(move || {
            let lock = lock_swift_ffi(&publisher_root).unwrap();
            publish_swift_ffi(&publisher_root, &publisher_staged, &publisher_source, &lock).unwrap()
        });
        assert!(first.exists());
        assert_eq!(selected_ffi_generation(&root).unwrap(), first);
        release_tx.send(()).unwrap();
        reader.join().unwrap();
        let second = publisher.join().unwrap();
        assert_ne!(first, second);
        assert_eq!(selected_ffi_generation(&root).unwrap(), second);
        assert!(!first.exists());
        verify_ffi_receipt(&second, &source).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ffi_publication_failure_preserves_selected_and_replacement_rejects_old_graph() {
        let root =
            env::temp_dir().join(format!("cutout-ffi-failed-publish-{}", std::process::id()));
        fixture_sources(&root);
        let source = source_fingerprint(&root).unwrap();
        let lock = lock_swift_ffi(&root).unwrap();
        let staged = root.join("staged");
        fixture_artifact(&staged, &source, "build-a");
        let first = publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
        let selector = fs::read(root.join(GENERATED_PACKAGE).join("Package.swift")).unwrap();
        // A failed/incomplete generation must leave the selection untouched.
        fs::create_dir_all(&staged).unwrap();
        assert!(publish_swift_ffi(&root, &staged, &source, &lock).is_err());
        assert_eq!(selected_ffi_generation(&root).unwrap(), first);
        assert_eq!(
            fs::read(root.join(GENERATED_PACKAGE).join("Package.swift")).unwrap(),
            selector
        );
        verify_ffi_receipt(&first, &source).unwrap();
        // A corrupt selected package cannot pass validation.
        fs::write(
            first.join("Sources/CutoutMobileFFI/CutoutArtifactIdentity.swift"),
            "bad",
        )
        .unwrap();
        assert!(check_swift_ffi_build(&root, &first, &root.join("plugin-output")).is_err());
        // An old graph must not pass after preparation selects a different SDK or flags.
        fixture_artifact(&staged, &source, "build-b");
        let second = publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
        assert!(!first.exists());
        assert!(check_swift_ffi_build(&root, &first, &root.join("plugin-output")).is_err());
        assert!(check_swift_ffi_build(&root, &second, &root.join("plugin-output")).is_ok());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ffi_publication_retains_one_generation_across_replacements_and_repairs() {
        let root = env::temp_dir().join(format!("cutout-ffi-retention-{}", std::process::id()));
        fixture_sources(&root);
        let source = source_fingerprint(&root).unwrap();
        let lock = lock_swift_ffi(&root).unwrap();
        let staged = root.join("staged");
        for build in ["build-a", "build-b", "build-c", "build-d"] {
            fixture_artifact(&staged, &source, build);
            let selected = publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
            assert_eq!(fs::read_dir(root.join(FFI_GENERATIONS)).unwrap().count(), 1);
            for _ in 0..3 {
                fs::write(
                    selected.join("Sources/CutoutMobileFFI/cutout_mobile_ffi.swift"),
                    "corrupt",
                )
                .unwrap();
                fixture_artifact(&staged, &source, build);
                assert_eq!(
                    publish_swift_ffi(&root, &staged, &source, &lock).unwrap(),
                    selected
                );
                assert_eq!(
                    fs::read_dir(selected.parent().unwrap()).unwrap().count(),
                    1,
                    "successful repair must not retain old package payloads"
                );
                verify_ffi_receipt(&selected, &source).unwrap();
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ffi_unchanged_publication_prunes_obsolete_without_mutating_selected() {
        let root =
            env::temp_dir().join(format!("cutout-ffi-unchanged-prune-{}", std::process::id()));
        fixture_sources(&root);
        let source = source_fingerprint(&root).unwrap();
        let lock = lock_swift_ffi(&root).unwrap();
        let staged = root.join("staged");
        fixture_artifact(&staged, &source, "build-a");
        let selected = publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
        let old_stage = root.join("old-stage");
        fixture_artifact(&old_stage, &source, "old-build");
        let old_identity = verify_ffi_receipt(&old_stage, &source).unwrap();
        let old_parent = root.join(FFI_GENERATIONS).join(old_identity);
        fs::create_dir_all(&old_parent).unwrap();
        fs::rename(&old_stage, old_parent.join("CutoutMobileFFI")).unwrap();
        let before = fs::metadata(selected.join(FFI_RECEIPT))
            .unwrap()
            .modified()
            .unwrap();
        let selector_before = fs::metadata(root.join(GENERATED_PACKAGE).join("Package.swift"))
            .unwrap()
            .modified()
            .unwrap();
        fixture_artifact(&staged, &source, "build-a");
        assert_eq!(
            publish_swift_ffi(&root, &staged, &source, &lock).unwrap(),
            selected
        );
        assert!(!old_parent.exists());
        assert_eq!(
            fs::metadata(selected.join(FFI_RECEIPT))
                .unwrap()
                .modified()
                .unwrap(),
            before
        );
        assert_eq!(
            fs::metadata(root.join(GENERATED_PACKAGE).join("Package.swift"))
                .unwrap()
                .modified()
                .unwrap(),
            selector_before
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ffi_selector_write_failure_preserves_current_until_successful_retry() {
        let root =
            env::temp_dir().join(format!("cutout-ffi-selector-retry-{}", std::process::id()));
        fixture_sources(&root);
        let source = source_fingerprint(&root).unwrap();
        let lock = lock_swift_ffi(&root).unwrap();
        let staged = root.join("staged");
        fixture_artifact(&staged, &source, "build-a");
        let first = publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
        let selector = root.join(GENERATED_PACKAGE).join("Package.swift");
        let before = fs::read(&selector).unwrap();
        let blocked_next =
            selector.with_file_name(format!(".Package.swift-{}", std::process::id()));
        fs::create_dir(&blocked_next).unwrap();
        fixture_artifact(&staged, &source, "build-b");
        assert!(publish_swift_ffi(&root, &staged, &source, &lock).is_err());
        assert_eq!(fs::read(&selector).unwrap(), before);
        assert_eq!(selected_ffi_generation(&root).unwrap(), first);
        verify_ffi_receipt(&first, &source).unwrap();
        assert!(staged.exists());
        fs::remove_dir(&blocked_next).unwrap();
        let replacement = publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
        assert!(!first.exists());
        assert_eq!(selected_ffi_generation(&root).unwrap(), replacement);
        assert_eq!(fs::read_dir(root.join(FFI_GENERATIONS)).unwrap().count(), 1);
        verify_ffi_receipt(&replacement, &source).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn ffi_generation_pruning_preserves_unowned_paths_staging_and_symlink_targets() {
        let root =
            env::temp_dir().join(format!("cutout-ffi-prune-ownership-{}", std::process::id()));
        fixture_sources(&root);
        let source = source_fingerprint(&root).unwrap();
        let lock = lock_swift_ffi(&root).unwrap();
        let staged = root.join("staged");
        fixture_artifact(&staged, &source, "build-a");
        let first = publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
        let foreign = root.join(FFI_GENERATIONS).join("0".repeat(64));
        fs::create_dir_all(&foreign).unwrap();
        fs::write(foreign.join("keep.txt"), "unowned").unwrap();
        let staging = root.join(FFI_GENERATIONS).join(".artifact-active");
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("keep.txt"), "staging").unwrap();
        let outside = root.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("keep.txt"), "outside").unwrap();
        std::os::unix::fs::symlink(&outside, root.join(FFI_GENERATIONS).join("1".repeat(64)))
            .unwrap();
        fixture_artifact(&staged, &source, "build-b");
        let selected = publish_swift_ffi(&root, &staged, &source, &lock).unwrap();
        assert!(!first.exists());
        assert!(selected.exists());
        assert_eq!(
            fs::read_to_string(foreign.join("keep.txt")).unwrap(),
            "unowned"
        );
        assert_eq!(
            fs::read_to_string(staging.join("keep.txt")).unwrap(),
            "staging"
        );
        assert_eq!(
            fs::read_to_string(outside.join("keep.txt")).unwrap(),
            "outside"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn swift_ffi_package_matches_the_swift_package_dependency() {
        assert_eq!(GENERATED_PACKAGE, "target/swift-ffi");
    }

    #[test]
    fn swift_ffi_inputs_do_not_require_intel_slices() {
        assert!(
            required_ffi_inputs(Path::new(GENERATED_PACKAGE))
                .iter()
                .all(|path| !path.to_string_lossy().contains("x86_64"))
        );
    }

    #[test]
    fn swift_ffi_rejects_missing_empty_and_invalid_inputs() {
        let package =
            env::temp_dir().join(format!("cutout-dev-ffi-inputs-test-{}", std::process::id()));
        let inputs = required_ffi_inputs(&package);
        for input in &inputs {
            fs::create_dir_all(input.parent().unwrap()).unwrap();
            fs::write(input, "generated\n").unwrap();
        }
        let manifest = package.join("Package.swift");
        fs::write(
            &manifest,
            "let package = Package (name: \"CutoutMobileFFI\")\n",
        )
        .unwrap();
        verify_swift_ffi_files(&package).unwrap();
        for input in &inputs {
            let contents = fs::read(input).unwrap();
            fs::remove_file(input).unwrap();
            assert!(
                verify_swift_ffi_files(&package).is_err(),
                "{}",
                input.display()
            );
            fs::write(input, "").unwrap();
            assert!(
                verify_swift_ffi_files(&package).is_err(),
                "{}",
                input.display()
            );
            fs::write(input, contents).unwrap();
        }
        fs::write(&manifest, "not a package manifest\n").unwrap();
        assert!(verify_swift_ffi_files(&package).is_err());
        fs::remove_dir_all(package).unwrap();
    }

    #[test]
    fn ffi_receipt_rejects_stale_sources_and_changed_artifacts() {
        let package = env::temp_dir().join(format!("cutout-ffi-receipt-{}", std::process::id()));
        for path in required_ffi_inputs(&package).into_iter().chain([
            package.join(FFI_CHECKER),
            package.join("Sources/CutoutMobileFFI/CutoutArtifactIdentity.swift"),
        ]) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "original").unwrap();
        }
        assert!(verify_ffi_receipt(&package, "rust-a").is_err());
        write_ffi_receipt(&package, "rust-a").unwrap();
        let original = verify_ffi_receipt(&package, "rust-a").unwrap();
        assert!(verify_ffi_receipt(&package, "rust-b").is_err());
        let added = package.join("Sources/CutoutMobileFFI/Unexpected.swift");
        fs::write(&added, "let unexpected = true").unwrap();
        assert!(
            verify_ffi_receipt(&package, "rust-a").is_err(),
            "new compiled source must fail"
        );
        fs::remove_file(added).unwrap();
        let library =
            package.join("cutout_mobile_ffiFFI.xcframework/macos-arm64/libcutout_mobile_ffi.a");
        fs::write(&library, "modified").unwrap();
        assert!(
            verify_ffi_receipt(&package, "rust-a").is_err(),
            "same-size archive replacement must fail"
        );
        fs::write(&library, "original").unwrap();
        write_ffi_receipt(&package, "rust-b").unwrap();
        assert_ne!(original, verify_ffi_receipt(&package, "rust-b").unwrap());
        fs::remove_file(&library).unwrap();
        assert!(verify_ffi_receipt(&package, "rust-b").is_err());
        fs::remove_dir_all(package).unwrap();
    }

    #[test]
    fn ios_deploy_is_install_only_unless_launch_is_explicit() {
        assert_eq!(
            parse_cli(&["ios".into(), "deploy".into()]).unwrap(),
            DevCommand::IosDeploy(IosLaunchIntent::InstallOnly)
        );
        assert_eq!(
            parse_cli(&["ios".into(), "deploy".into(), "--launch".into()]).unwrap(),
            DevCommand::IosDeploy(IosLaunchIntent::Launch {
                arguments: Vec::new(),
            })
        );
        assert!(
            ios_launch_command(IosLaunchIntent::InstallOnly, "device-id", "lol.cutout.app")
                .is_none()
        );
    }

    #[test]
    fn ios_deploy_preserves_explicit_launch_arguments_and_command_construction() {
        let args = ["ios", "deploy", "--", "--launch-smoke"].map(str::to_owned);
        assert_eq!(
            parse_cli(&args).unwrap(),
            DevCommand::IosDeploy(IosLaunchIntent::Launch {
                arguments: vec!["--launch-smoke".to_owned()],
            })
        );

        let args = ["ios", "deploy", "--launch", "--", "--launch-smoke"].map(str::to_owned);
        assert_eq!(
            parse_cli(&args).unwrap(),
            DevCommand::IosDeploy(IosLaunchIntent::Launch {
                arguments: vec!["--launch-smoke".to_owned()],
            })
        );

        let launch = ios_launch_command(
            IosLaunchIntent::Launch {
                arguments: vec!["--launch-smoke".to_owned()],
            },
            "device-id",
            "lol.cutout.app",
        )
        .unwrap();
        assert_eq!(launch.get_program(), OsStr::new("xcrun"));
        assert_eq!(
            launch.get_args().collect::<Vec<_>>(),
            [
                OsStr::new("devicectl"),
                OsStr::new("--quiet"),
                OsStr::new("device"),
                OsStr::new("process"),
                OsStr::new("launch"),
                OsStr::new("--device"),
                OsStr::new("device-id"),
                OsStr::new("--terminate-existing"),
                OsStr::new("--activate"),
                OsStr::new("lol.cutout.app"),
                OsStr::new("--launch-smoke"),
            ]
        );
    }

    #[test]
    fn simulator_accepts_the_aero_settings_scenario() {
        let args = ["simulator", "aero-settings"].map(str::to_owned);

        assert_eq!(parse_cli(&args).unwrap(), DevCommand::AeroSettingsSimulator);
    }

    #[test]
    fn ios_metadata_rejects_missing_and_incorrect_values() {
        let valid = serde_json::json!({
            "CFBundleDisplayName": "CutOut",
            "NSBluetoothAlwaysUsageDescription": "CutOut uses Bluetooth to show wheel data and record active rides while the screen is locked.",
            "NSLocationWhenInUseUsageDescription": "CutOut uses your location to record your ride route. An active ride can continue recording when the screen is locked.",
            "UIBackgroundModes": ["audio", "bluetooth-central", "location"],
            "UIDeviceFamily": [1],
            "UISupportedInterfaceOrientations": [
                "UIInterfaceOrientationPortrait",
                "UIInterfaceOrientationLandscapeLeft",
                "UIInterfaceOrientationLandscapeRight"
            ]
        });
        verify_ios_metadata(&valid).unwrap();
        for key in valid.as_object().unwrap().keys() {
            let mut changed = valid.clone();
            changed.as_object_mut().unwrap().remove(key);
            assert!(verify_ios_metadata(&changed).is_err(), "missing {key}");
            changed[key] = serde_json::json!("incorrect");
            assert!(verify_ios_metadata(&changed).is_err(), "incorrect {key}");
        }
        for key in [
            "NSLocationAlwaysUsageDescription",
            "NSLocationAlwaysAndWhenInUseUsageDescription",
        ] {
            let mut changed = valid.clone();
            changed[key] = serde_json::json!("unused");
            assert!(verify_ios_metadata(&changed).is_err(), "unexpected {key}");
        }
        let mut unexpected_mode = valid.clone();
        unexpected_mode["UIBackgroundModes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!("voip"));
        assert!(verify_ios_metadata(&unexpected_mode).is_err());
        let mut missing_audio = valid.clone();
        missing_audio["UIBackgroundModes"] = serde_json::json!(["bluetooth-central", "location"]);
        assert!(verify_ios_metadata(&missing_audio).is_err());
        assert_eq!(
            parse_cli(&["ios".into(), "verify-app".into(), "Cutout App.app".into()]).unwrap(),
            DevCommand::IosVerifyApp(PathBuf::from("Cutout App.app"))
        );
    }

    #[test]
    fn ios_source_plist_matches_location_metadata_policy() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../swift/CutoutMobile/Apps/CutoutApp/Info.plist");
        let source = fs::read_to_string(path).unwrap();

        assert!(source.contains("<key>NSLocationWhenInUseUsageDescription</key>"));
        for key in [
            "NSLocationAlwaysUsageDescription",
            "NSLocationAlwaysAndWhenInUseUsageDescription",
        ] {
            assert!(
                !source.contains(&format!("<key>{key}</key>")),
                "source Info.plist declares rejected location key {key}"
            );
        }
    }

    #[test]
    fn ios_privacy_manifest_rejects_missing_reasons_and_tracking() {
        let valid = serde_json::json!({
            "NSPrivacyTracking": false,
            "NSPrivacyAccessedAPITypes": [
                {"NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategoryUserDefaults", "NSPrivacyAccessedAPITypeReasons": ["CA92.1"]},
                {"NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategorySystemBootTime", "NSPrivacyAccessedAPITypeReasons": ["35F9.1"]},
                {"NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategoryFileTimestamp", "NSPrivacyAccessedAPITypeReasons": ["C617.1"]}
            ]
        });
        verify_ios_privacy_manifest(&valid).unwrap();
        let mut missing = valid.clone();
        missing["NSPrivacyAccessedAPITypes"]
            .as_array_mut()
            .unwrap()
            .pop();
        assert!(verify_ios_privacy_manifest(&missing).is_err());
        let mut tracking = valid;
        tracking["NSPrivacyTracking"] = serde_json::json!(true);
        assert!(verify_ios_privacy_manifest(&tracking).is_err());
    }

    #[test]
    fn release_metadata_requires_matching_versions_and_encryption_declaration() {
        let bundle = Path::new("Cutout.app");
        let valid = serde_json::json!({
            "CFBundleIdentifier": "lol.cutout.app",
            "CFBundleShortVersionString": "1.2.3",
            "CFBundleVersion": "42",
            "ITSAppUsesNonExemptEncryption": false
        });
        verify_release_metadata(&valid, "lol.cutout.app", "1.2.3", "42", bundle).unwrap();
        for (key, value) in [
            ("CFBundleIdentifier", serde_json::json!("wrong.bundle")),
            ("CFBundleShortVersionString", serde_json::json!("1.2.4")),
            ("CFBundleVersion", serde_json::json!("41")),
            ("ITSAppUsesNonExemptEncryption", serde_json::json!(true)),
        ] {
            let mut changed = valid.clone();
            changed[key] = value;
            assert!(
                verify_release_metadata(&changed, "lol.cutout.app", "1.2.3", "42", bundle).is_err(),
                "accepted incorrect {key}"
            );
        }
        let mut missing_encryption = valid;
        missing_encryption
            .as_object_mut()
            .unwrap()
            .remove("ITSAppUsesNonExemptEncryption");
        assert!(
            verify_release_metadata(&missing_encryption, "lol.cutout.app", "1.2.3", "42", bundle)
                .is_err()
        );
    }

    #[test]
    fn watch_privacy_manifest_requires_declared_user_defaults_reasons() {
        let valid = serde_json::json!({
            "NSPrivacyTracking": false,
            "NSPrivacyAccessedAPITypes": [{
                "NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategoryUserDefaults",
                "NSPrivacyAccessedAPITypeReasons": ["CA92.1", "1C8F.1"]
            }]
        });
        verify_watch_privacy_manifest(&valid).unwrap();
        let mut missing = valid;
        missing["NSPrivacyAccessedAPITypes"][0]["NSPrivacyAccessedAPITypeReasons"] =
            serde_json::json!(["CA92.1"]);
        assert!(verify_watch_privacy_manifest(&missing).is_err());
    }

    #[test]
    fn capture_selection_filters_sorts_and_limits_device_files() {
        let files = serde_json::json!({"result": {"files": [
            {"name": "cutout-btle-capture-old.jsonl", "metadata": {"lastModDate": "2026-01-01"}},
            {"name": "unrelated.jsonl", "metadata": {"lastModDate": "2026-12-01"}},
            {"name": "cutout-btle-capture-new.jsonl", "metadata": {"lastModDate": "2026-02-01"}},
            {"name": "cutout-btle-capture-../../bad.jsonl"},
            {"name": "cutout-btle-capture-backup.txt"}
        ]}});
        assert_eq!(
            capture_names(&files, 1).unwrap(),
            ["cutout-btle-capture-new.jsonl"]
        );
        assert_eq!(
            capture_names(&files, 5).unwrap(),
            [
                "cutout-btle-capture-new.jsonl",
                "cutout-btle-capture-old.jsonl"
            ]
        );
        assert!(capture_names(&serde_json::json!({}), 5).is_err());
        assert_eq!(
            capture_names(&serde_json::json!({"result": {"files": []}}), 5).unwrap(),
            [] as [&str; 0]
        );
        assert_eq!(
            parse_cli(&["ios".into(), "captures".into()]).unwrap(),
            DevCommand::IosCaptures
        );
    }

    #[test]
    fn ios_signing_requires_a_team_and_forwards_bundle_id() {
        assert!(ios_signing_arguments(None, None).is_err());
        assert_eq!(
            ios_signing_arguments(Some("TEAM"), Some("org.example.cutout")).unwrap(),
            [
                "CODE_SIGNING_ALLOWED=YES",
                "CODE_SIGNING_REQUIRED=YES",
                "CODE_SIGN_STYLE=Automatic",
                "CODE_SIGN_IDENTITY=Apple Development",
                "DEVELOPMENT_TEAM=TEAM",
                "PRODUCT_BUNDLE_IDENTIFIER=org.example.cutout",
            ]
        );
    }

    #[test]
    fn ios_appstore_auth_arguments_validates_all_or_none_and_emits_xcodebuild_flags() {
        assert_eq!(
            ios_appstore_auth_arguments(None, None, None).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            ios_appstore_auth_arguments(Some(""), Some(" "), None).unwrap(),
            Vec::<String>::new()
        );

        let temp = tempfile::tempdir().unwrap();
        let key_file = temp.path().join("AuthKey_TEST123456.p8");
        fs::write(
            &key_file,
            "-----BEGIN PRIVATE KEY-----\ntest\n-----END PRIVATE KEY-----\n",
        )
        .unwrap();
        let key_path = key_file.to_str().unwrap();

        assert!(ios_appstore_auth_arguments(Some(key_path), Some("KEY123"), None).is_err());
        assert!(ios_appstore_auth_arguments(None, Some("KEY123"), Some("ISSUER123")).is_err());
        assert!(
            ios_appstore_auth_arguments(
                Some(temp.path().join("missing.p8").to_str().unwrap()),
                Some("KEY123"),
                Some("ISSUER123"),
            )
            .is_err()
        );

        assert_eq!(
            ios_appstore_auth_arguments(Some(key_path), Some("KEY123"), Some("ISSUER123")).unwrap(),
            [
                "-authenticationKeyPath",
                key_path,
                "-authenticationKeyID",
                "KEY123",
                "-authenticationKeyIssuerID",
                "ISSUER123",
            ]
        );
    }

    #[test]
    fn device_list_output_is_unique_between_processes() {
        let root = Path::new("workspace");

        assert_ne!(
            device_list_output_path(root, 41),
            device_list_output_path(root, 42)
        );
    }

    #[test]
    fn usage_rejects_failed_commands() {
        let failed = if cfg!(unix) {
            Command::new("false").status().unwrap()
        } else {
            Command::new("cmd").args(["/C", "exit 1"]).status().unwrap()
        };
        assert!(ensure_success(failed, "test command").is_err());
    }

    #[test]
    fn source_fingerprint_preserves_the_existing_hex_digest_format() {
        let inputs = BTreeMap::from([
            (PathBuf::from("Cargo.toml"), b"[workspace]\n".to_vec()),
            (
                PathBuf::from("README.md"),
                b"ignored documentation".to_vec(),
            ),
            (
                PathBuf::from("crates/fixture/src/lib.rs"),
                (0..=u8::MAX).collect(),
            ),
        ]);

        // Independent SHA-256 reference over path + "  " + lowercase file digest
        // + "  " + path + newline, in BTreeMap order, excluding README.md.
        assert_eq!(
            fingerprint_source_inputs(&inputs),
            "c7c898e816b00e93c108f17ca7e85f2efeb0239fd4e50fd18d2abdcd84036031"
        );
    }

    #[test]
    fn fingerprint_changes_with_rust_inputs() {
        let root = env::temp_dir().join(format!("cutout-dev-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for directory in [
            "crates/cutout-application/src",
            "crates/cutout-core/src",
            "crates/cutout-mobile-ffi/src",
            "crates/cutout-protocols/src",
            "crates/cutout-ride-maps/src",
            "crates/libcutout-persistence/src",
            "crates/cutout-uniffi-bindgen/src",
        ] {
            fs::create_dir_all(root.join(directory)).unwrap();
        }
        for file in [
            "Cargo.lock",
            "Cargo.toml",
            "rust-toolchain.toml",
            "crates/cutout-application/Cargo.toml",
            "crates/cutout-core/Cargo.toml",
            "crates/cutout-mobile-ffi/Cargo.toml",
            "crates/cutout-protocols/Cargo.toml",
            "crates/cutout-ride-maps/Cargo.toml",
            "crates/libcutout-persistence/Cargo.toml",
            "crates/cutout-uniffi-bindgen/Cargo.toml",
            "crates/cutout-core/src/lib.rs",
        ] {
            fs::write(root.join(file), "original\n").unwrap();
        }

        for file in [
            "crates/cutout-application/src/lib.rs",
            "crates/cutout-core/src/lib.rs",
            "crates/cutout-ride-maps/src/lib.rs",
            "crates/libcutout-persistence/src/lib.rs",
            "crates/cutout-uniffi-bindgen/src/main.rs",
            "crates/libcutout-persistence/build.rs",
        ] {
            let before = source_fingerprint(&root).unwrap();
            fs::write(root.join(file), "changed\n").unwrap();
            assert_ne!(before, source_fingerprint(&root).unwrap(), "{file}");
        }
        let before = source_fingerprint(&root).unwrap();
        let artifact = root.join("crates/cutout-mobile-ffi/generated");
        fs::create_dir_all(&artifact).unwrap();
        fs::write(artifact.join("lib.a"), "generated").unwrap();
        assert_eq!(before, source_fingerprint(&root).unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn swift_ffi_lock_is_exclusive_and_released_with_its_handle() {
        let root =
            env::temp_dir().join(format!("cutout-dev-stale-lock-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let lock = lock_swift_ffi(&root).unwrap();
        let contender = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join(SWIFT_FFI_LOCK))
            .unwrap();
        assert!(matches!(
            contender.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        drop(lock);
        contender.try_lock().unwrap();
        drop(contender);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn terminal_native_handoff_reports_exec_failure_without_leaking_lock() {
        // Run exec failure in a disposable process: pre_exec may change its FDs.
        if let Some(root) = env::var_os("CUTOUT_HANDOFF_FAILURE_ROOT") {
            let root = PathBuf::from(root);
            // Keep an unrelated descriptor open before acquiring the lock.
            let _unrelated = fs::File::create(root.join("unrelated")).unwrap();
            let lock = lock_swift_ffi(&root).unwrap();
            let error =
                handoff_apple_client(Command::new(root.join("missing")), &lock).unwrap_err();
            assert!(error.to_string().contains("build Apple client"));
            assert_eq!(
                error.downcast_ref::<std::io::Error>().unwrap().kind(),
                std::io::ErrorKind::NotFound
            );
            drop(lock);
            let contender = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(root.join(SWIFT_FFI_LOCK))
                .unwrap();
            wait_for_lock_release(&contender);
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let result = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::terminal_native_handoff_reports_exec_failure_without_leaking_lock",
                "--nocapture",
            ])
            .env("CUTOUT_HANDOFF_FAILURE_ROOT", root.path())
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    }

    #[cfg(unix)]
    fn spawn_blocked_lock_contender(
        root: &Path,
    ) -> (ReapedChild, std::sync::mpsc::Receiver<String>) {
        use std::{io::BufRead, process::Stdio, sync::mpsc, time::Duration};

        let mut child = ReapedChild(
            Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tests::waited_native_client_returns_and_failed_spawn_releases_inherited_handle",
                    "--nocapture",
                ])
                .env("CUTOUT_WAITED_LOCK_CONTENDER_ROOT", root)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let output = child.0.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                if let Some((_, event)) = line.split_once("lock-contender:")
                    && sender.send(event.to_owned()).is_err()
                {
                    break;
                }
            }
        });
        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(10)).unwrap(),
            "ready"
        );
        (child, receiver)
    }

    #[cfg(unix)]
    fn wait_for_lock_release(contender: &fs::File) {
        use std::time::{Duration, Instant};

        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match contender.try_lock() {
                Ok(()) => return,
                Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("failed exec did not release the lock: {error}"),
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn terminal_native_handoff_preserves_pid_lock_and_interrupt_exit() {
        check_terminal_native_handoff("INT", libc::SIGINT);
    }

    #[cfg(unix)]
    #[test]
    fn terminal_native_handoff_preserves_pid_lock_and_terminate_exit() {
        check_terminal_native_handoff("TERM", libc::SIGTERM);
    }

    #[cfg(unix)]
    fn check_terminal_native_handoff(signal: &str, expected_signal: i32) {
        use std::{
            io::{BufRead, Write},
            os::unix::process::ExitStatusExt,
            process::Stdio,
            sync::mpsc,
            time::{Duration, Instant},
        };

        let test = if signal == "INT" {
            "tests::terminal_native_handoff_preserves_pid_lock_and_interrupt_exit"
        } else {
            "tests::terminal_native_handoff_preserves_pid_lock_and_terminate_exit"
        };
        if let Some(root) = env::var_os("CUTOUT_HANDOFF_ROOT") {
            let root = PathBuf::from(root);
            if env::var_os("CUTOUT_HANDOFF_REPLACEMENT").is_some() {
                println!("replacement_pid={}", std::process::id());
                std::io::stdout().flush().unwrap();
                // Stay alive until signalled, or exit on EOF if the parent fails.
                let _ = std::io::stdin().read_line(&mut String::new());
                return;
            }
            let lock = lock_swift_ffi(&root).unwrap();
            let mut replacement = Command::new(env::current_exe().unwrap());
            replacement.args(["--exact", test, "--nocapture"]);
            replacement.env("CUTOUT_HANDOFF_REPLACEMENT", "1");
            handoff_apple_client(replacement, &lock).unwrap();
            return;
        }

        let root = tempfile::tempdir().unwrap();
        let mut child = ReapedChild(
            Command::new(env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env("CUTOUT_HANDOFF_ROOT", root.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let output = child.0.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                if let Some(pid) = line.strip_prefix("replacement_pid=") {
                    let _ = sender.send(pid.parse::<u32>().unwrap());
                    break;
                }
            }
        });
        let pid = receiver.recv_timeout(Duration::from_secs(10)).unwrap();
        let contender = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.path().join(SWIFT_FFI_LOCK))
            .unwrap();
        let lock_was_held = matches!(contender.try_lock(), Err(fs::TryLockError::WouldBlock));
        assert!(
            Command::new("kill")
                .args([&format!("-{signal}"), &pid.to_string()])
                .status()
                .unwrap()
                .success()
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "replacement failed to exit");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(
            pid,
            child.0.id(),
            "native handoff must replace the coordinator"
        );
        assert!(lock_was_held, "replacement must retain the FFI lock");
        assert_eq!(status.signal(), Some(expected_signal));
        contender
            .try_lock()
            .expect("replacement exit must release the lock");
    }

    #[cfg(unix)]
    #[test]
    fn ffi_child_keeps_lock_after_coordinator_is_killed() {
        use std::io::{BufRead, Write};

        let root = env::var_os("CUTOUT_FFI_LOCK_TEST_ROOT").map_or_else(
            || env::temp_dir().join(format!("cutout-ffi-orphan-{}", std::process::id())),
            PathBuf::from,
        );
        if env::var_os("CUTOUT_FFI_LOCK_TEST_CHILD").is_some() {
            let lock = lock_swift_ffi(&root).unwrap();
            let mut child = Command::new("sleep")
                .arg("30")
                .stdin(lock.try_clone().unwrap())
                .spawn()
                .unwrap();
            println!("{}", child.id());
            std::io::stdout().flush().unwrap();
            child.wait().unwrap();
            return;
        }

        let mut coordinator = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::ffi_child_keeps_lock_after_coordinator_is_killed",
                "--nocapture",
            ])
            .env("CUTOUT_FFI_LOCK_TEST_CHILD", "1")
            .env("CUTOUT_FFI_LOCK_TEST_ROOT", &root)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = std::io::BufReader::new(coordinator.stdout.take().unwrap());
        let mut line = String::new();
        let child_pid = loop {
            line.clear();
            assert_ne!(
                output.read_line(&mut line).unwrap(),
                0,
                "coordinator exited early"
            );
            if let Ok(pid) = line.trim().parse::<u32>() {
                break pid;
            }
        };
        assert!(
            Command::new("kill")
                .args(["-KILL", &coordinator.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
        coordinator.wait().unwrap();
        let contender = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join(SWIFT_FFI_LOCK))
            .unwrap();
        assert!(matches!(
            contender.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        assert!(
            Command::new("kill")
                .args(["-TERM", &child_pid.to_string()])
                .status()
                .unwrap()
                .success()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn native_child_keeps_lock_after_coordinator_is_killed() {
        use std::io::BufRead;

        let root = env::var_os("CUTOUT_NATIVE_LOCK_TEST_ROOT").map_or_else(
            || env::temp_dir().join(format!("cutout-native-orphan-{}", std::process::id())),
            PathBuf::from,
        );
        if env::var_os("CUTOUT_NATIVE_LOCK_TEST_CHILD").is_some() {
            let lock = lock_swift_ffi(&root).unwrap();
            let mut child = Command::new("sh");
            child.args(["-c", "echo $$; exec sleep 30"]);
            run_waited_apple_client(child, &lock, "wait for disposable native child").unwrap();
            return;
        }

        let mut coordinator = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::native_child_keeps_lock_after_coordinator_is_killed",
                "--nocapture",
            ])
            .env("CUTOUT_NATIVE_LOCK_TEST_CHILD", "1")
            .env("CUTOUT_NATIVE_LOCK_TEST_ROOT", &root)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = std::io::BufReader::new(coordinator.stdout.take().unwrap());
        let mut line = String::new();
        let child_pid = loop {
            line.clear();
            assert_ne!(
                output.read_line(&mut line).unwrap(),
                0,
                "coordinator exited early"
            );
            if let Ok(pid) = line.trim().parse::<u32>() {
                break pid;
            }
        };
        assert!(
            Command::new("kill")
                .args(["-KILL", &coordinator.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
        coordinator.wait().unwrap();
        let contender = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join(SWIFT_FFI_LOCK))
            .unwrap();
        assert!(matches!(
            contender.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        assert!(
            Command::new("kill")
                .args(["-TERM", &child_pid.to_string()])
                .status()
                .unwrap()
                .success()
        );
        wait_for_lock_release(&contender);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn native_command_owns_its_lock_across_repeated_launches() {
        let root = tempfile::tempdir().unwrap();
        let lock = lock_swift_ffi(root.path()).unwrap();
        let mut native = Command::new("sh");
        native.args(["-c", "exit 0"]);
        attach_lock_handle(&mut native, &lock).unwrap();
        drop(lock);
        let contender = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.path().join(SWIFT_FFI_LOCK))
            .unwrap();
        assert!(
            matches!(contender.try_lock(), Err(fs::TryLockError::WouldBlock)),
            "the command must own the descriptor used by its retained callback"
        );
        let (mut waiter, events) = spawn_blocked_lock_contender(root.path());
        run(&mut native, "launch native command once").unwrap();
        run(&mut native, "reuse native command").unwrap();
        assert!(matches!(
            events.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));
        drop(native);
        assert_eq!(
            events
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap(),
            "acquired"
        );
        assert!(waiter.0.wait().unwrap().success());
    }

    #[cfg(unix)]
    #[test]
    fn waited_native_client_returns_and_failed_spawn_releases_inherited_handle() {
        use std::{io::Write, sync::mpsc::TryRecvError, time::Duration};

        if let Some(root) = env::var_os("CUTOUT_WAITED_LOCK_CONTENDER_ROOT") {
            let root = PathBuf::from(root);
            let contender = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(root.join(SWIFT_FFI_LOCK))
                .unwrap();
            assert!(matches!(
                contender.try_lock(),
                Err(fs::TryLockError::WouldBlock)
            ));
            drop(contender);
            println!("lock-contender:ready");
            std::io::stdout().flush().unwrap();
            let _lock = lock_swift_ffi(&root).unwrap();
            println!("lock-contender:acquired");
            std::io::stdout().flush().unwrap();
            return;
        }

        let root = tempfile::tempdir().unwrap();
        let lock = lock_swift_ffi(root.path()).unwrap();
        let (mut waiter, events) = spawn_blocked_lock_contender(root.path());
        let mut native = Command::new("sh");
        native.args(["-c", "exit 0"]);
        run_waited_apple_client(native, &lock, "wait for disposable successful child").unwrap();
        let error = run_waited_apple_client(
            Command::new(root.path().join("missing-native-tool")),
            &lock,
            "start missing native tool",
        )
        .unwrap_err();
        assert!(error.to_string().contains("failed to start command"));
        let contender = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.path().join(SWIFT_FFI_LOCK))
            .unwrap();
        assert!(matches!(
            contender.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
        drop(lock);
        assert_eq!(
            events
                .recv_timeout(Duration::from_secs(10))
                .expect("helper completion must release every inherited lock handle"),
            "acquired"
        );
        assert!(waiter.0.wait().unwrap().success());
    }
}
