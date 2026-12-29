use std::{
    env,
    ffi::OsStr,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};

const GENERATED_PACKAGE: &str = "target/swift-ffi";
const FFI_GENERATIONS: &str = "target/swift-ffi/generations";
const RUST_TARGETS: [&str; 3] = [
    "aarch64-apple-ios",
    "aarch64-apple-ios-sim",
    "aarch64-apple-darwin",
];
const SWIFT_TOOLS_VERSION: &str = "6.4";
const DEPLOYMENT_MAJOR: u16 = 27;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ExportMethod {
    AdHoc,
    AppStore,
}

#[derive(Debug, Eq, PartialEq)]
enum DevCommand {
    SwiftFfi,
    Swift(Vec<String>),
    Xcodebuild(Vec<String>),
    IosDeploy(Option<Vec<String>>),
    IosExport(ExportMethod),
}

fn main() -> ExitCode {
    run_cli().unwrap_or_else(|err| {
        eprintln!("error: {err:#}");
        ExitCode::FAILURE
    })
}

fn run_cli() -> Result<ExitCode> {
    let args: Vec<String> = env::args().skip(1).collect();
    let root = workspace_root()?;
    match parse_cli(&args)? {
        DevCommand::SwiftFfi => {
            let _lock = lock_swift_ffi(&root)?;
            prepare_swift_ffi(&root)?;
            Ok(ExitCode::SUCCESS)
        }
        DevCommand::Swift(rest) => build_apple_client(&root, "swift", &rest),
        DevCommand::Xcodebuild(rest) => build_apple_client(&root, "xcodebuild", &rest),
        DevCommand::IosDeploy(launch) => deploy_ios(&root, launch).map(|()| ExitCode::SUCCESS),
        DevCommand::IosExport(method) => export_ios(&root, method).map(|()| ExitCode::SUCCESS),
    }
}

fn parse_cli(args: &[String]) -> Result<DevCommand> {
    let parts: Vec<&str> = args.iter().map(String::as_str).collect();
    let own = |s: &[&str]| s.iter().map(|i| (*i).to_owned()).collect();
    match parts.as_slice() {
        ["swift-ffi"] => Ok(DevCommand::SwiftFfi),
        ["swift", "--", rest @ ..] => Ok(DevCommand::Swift(own(rest))),
        ["xcodebuild", "--", rest @ ..] => Ok(DevCommand::Xcodebuild(own(rest))),
        ["ios", "deploy"] => Ok(DevCommand::IosDeploy(None)),
        ["ios", "deploy", "--launch"] => Ok(DevCommand::IosDeploy(Some(Vec::new()))),
        ["ios", "deploy", "--launch", "--", rest @ ..] => {
            Ok(DevCommand::IosDeploy(Some(own(rest))))
        }
        ["ios", "export", "--method", "ad-hoc"] => Ok(DevCommand::IosExport(ExportMethod::AdHoc)),
        ["ios", "export", "--method", "app-store"] => {
            Ok(DevCommand::IosExport(ExportMethod::AppStore))
        }
        _ => bail!(
            "usage: cutout-dev swift-ffi | swift -- <args> | xcodebuild -- <args> | ios deploy [--launch [-- <args>...]] | ios export --method <ad-hoc|app-store>"
        ),
    }
}

fn workspace_root() -> Result<PathBuf> {
    let cwd = env::current_dir().context("read current directory")?;
    env::var_os("CARGO_MANIFEST_DIR")
        .as_deref()
        .map(Path::new)
        .into_iter()
        .chain(std::iter::once(cwd.as_path()))
        .flat_map(Path::ancestors)
        .find(|d| {
            d.join("Cargo.toml").is_file() && d.join("crates/cutout-dev/Cargo.toml").is_file()
        })
        .map(Path::to_path_buf)
        .context("run cutout-dev inside a libcutout checkout")
}

fn lock_swift_ffi(root: &Path) -> Result<fs::File> {
    let path = root.join(GENERATED_PACKAGE).join(".generation.lock");
    fs::create_dir_all(path.parent().context("FFI lock parent")?)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    lock.lock().context("lock Swift FFI publication")?;
    Ok(lock)
}

fn build_apple_client(root: &Path, tool: &str, args: &[String]) -> Result<ExitCode> {
    ensure!(
        !args
            .iter()
            .any(|a| a == "--skip-build" || a == "test-without-building"),
        "the FFI build pipeline requires a build; skip-build is not allowed"
    );
    let lock = lock_swift_ffi(root)?;
    prepare_swift_ffi(root)?;
    let status = command("/usr/bin/xcrun")
        .current_dir(root)
        .arg(tool)
        .args(args)
        .status()?;
    drop(lock);
    Ok(ExitCode::from(
        status
            .code()
            .and_then(|c| u8::try_from(c).ok())
            .unwrap_or(1),
    ))
}

fn prepare_swift_ffi(root: &Path) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "Swift FFI requires macOS");
    let rust_target = root.join(GENERATED_PACKAGE).join("rust-target");
    let deploy = format!("{DEPLOYMENT_MAJOR}.0");
    let mut build = command("cargo");
    build
        .current_dir(root)
        .env("CARGO_TARGET_DIR", &rust_target)
        .env("IPHONEOS_DEPLOYMENT_TARGET", &deploy)
        .env("MACOSX_DEPLOYMENT_TARGET", &deploy)
        .args(["build", "--release", "--locked", "-p", "cutout-mobile-ffi"]);
    for triple in RUST_TARGETS {
        build.args(["--target", triple]);
    }
    run(&mut build, "build cutout-mobile-ffi staticlibs")?;
    let generations = root.join(FFI_GENERATIONS);
    fs::create_dir_all(&generations)?;
    let temp = tempfile::tempdir_in(&generations)?;
    let bindgen = temp.path().join("bindgen");
    let libs: Vec<PathBuf> = RUST_TARGETS
        .iter()
        .map(|t| rust_target.join(t).join("release/libcutout_mobile_ffi.a"))
        .collect();
    run(
        command("cargo")
            .current_dir(root)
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
            .arg(&libs[2])
            .arg("--out-dir")
            .arg(&bindgen),
        "generate Swift bindings",
    )?;
    let (swift_src, header_src, map_src) = (
        bindgen.join("cutout_mobile_ffi.swift"),
        bindgen.join("cutout_mobile_ffiFFI.h"),
        bindgen.join("cutout_mobile_ffiFFI.modulemap"),
    );
    let generation = generation_hash(&[
        (RUST_TARGETS[0], &libs[0]),
        (RUST_TARGETS[1], &libs[1]),
        (RUST_TARGETS[2], &libs[2]),
        ("cutout_mobile_ffi.swift", &swift_src),
        ("cutout_mobile_ffiFFI.h", &header_src),
        ("cutout_mobile_ffiFFI.modulemap", &map_src),
    ])?;
    let dest = generations.join(&generation).join("CutoutMobileFFI");
    if !dest.exists() {
        publish_xcframework(temp.path(), &libs, &swift_src, &header_src, &map_src, &dest)?;
    }
    let selector = root.join(GENERATED_PACKAGE).join("Package.swift");
    let manifest = ffi_selector_manifest(&generation);
    if fs::read_to_string(&selector).ok().as_deref() != Some(manifest.as_str()) {
        let staged = selector.with_file_name(format!(".Package.swift-{}", std::process::id()));
        fs::write(&staged, manifest)?;
        fs::rename(staged, selector)?;
    }
    drop(temp);
    prune_generations(root, &generation)
}

fn publish_xcframework(
    tmp: &Path,
    libs: &[PathBuf],
    swift: &Path,
    header: &Path,
    map: &Path,
    dest: &Path,
) -> Result<()> {
    let (headers, pkg) = (tmp.join("headers"), tmp.join("pkg"));
    let (header_mod, sources) = (
        headers.join("cutout_mobile_ffiFFI"),
        pkg.join("Sources/CutoutMobileFFI"),
    );
    fs::create_dir_all(&header_mod)?;
    fs::create_dir_all(&sources)?;
    fs::copy(header, header_mod.join("cutout_mobile_ffiFFI.h"))?;
    fs::copy(map, header_mod.join("module.modulemap"))?;
    fs::copy(swift, sources.join("cutout_mobile_ffi.swift"))?;
    let mut xc = command("/usr/bin/xcrun");
    xc.args(["xcodebuild", "-create-xcframework"]);
    for lib in libs {
        xc.arg("-library").arg(lib).arg("-headers").arg(&headers);
    }
    run(
        xc.arg("-output")
            .arg(pkg.join("cutout_mobile_ffiFFI.xcframework")),
        "create Swift xcframework",
    )?;
    fs::create_dir_all(dest.parent().context("generation parent")?)?;
    fs::rename(&pkg, dest)?;
    Ok(())
}

fn generation_hash(inputs: &[(&str, &Path)]) -> Result<String> {
    let (mut hasher, mut buf) = (Sha256::new(), [0u8; 8192]);
    for (label, path) in inputs {
        let mut file = fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
        ensure!(file.metadata()?.len() > 0, "empty FFI input: {label}");
        hasher.update(label.as_bytes());
        hasher.update(b"\0");
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        hasher.update(b"\0");
    }
    Ok(hex::encode(hasher.finalize()))
}

fn ffi_selector_manifest(generation: &str) -> String {
    format!(
        "// swift-tools-version: {SWIFT_TOOLS_VERSION}\n// cutout-generation: {generation}\nimport PackageDescription\nlet package = Package(\n    name: \"CutoutMobileFFI\",\n    platforms: [.iOS(.v{DEPLOYMENT_MAJOR}), .macOS(.v{DEPLOYMENT_MAJOR})],\n    products: [.library(name: \"CutoutMobileFFI\", targets: [\"CutoutMobileFFI\"])],\n    targets: [\n        .binaryTarget(name: \"cutout_mobile_ffiFFI\", path: \"generations/{generation}/CutoutMobileFFI/cutout_mobile_ffiFFI.xcframework\"),\n        .target(name: \"CutoutMobileFFI\", dependencies: [\"cutout_mobile_ffiFFI\"], path: \"generations/{generation}/CutoutMobileFFI/Sources/CutoutMobileFFI\"),\n    ]\n)\n"
    )
}

fn prune_generations(root: &Path, selected: &str) -> Result<()> {
    let dir = root.join(FFI_GENERATIONS);
    if !dir.is_dir() {
        return Ok(());
    }
    let is_hex = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir()
            && entry
                .file_name()
                .to_str()
                .is_some_and(|s| is_hex(s) && s != selected)
        {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

fn deploy_ios(root: &Path, launch: Option<Vec<String>>) -> Result<()> {
    ensure!(
        cfg!(target_os = "macos"),
        "iPhone deployment requires macOS"
    );
    let lock = lock_swift_ffi(root)?;
    prepare_swift_ffi(root)?;
    let device = resolve_device_udid()?;
    let team = ios_development_team()?;
    let spotify_id = spotify_client_id()?;
    let auth = ios_appstore_auth_arguments()?;
    let derived = root.join("target/xcode-device-signed");
    let product = derived.join("Build/Products/Debug-iphoneos/CutoutApp.app");
    let mut build = ios_xcodebuild(
        root,
        &format!("platform=iOS,id={device}"),
        &team,
        &spotify_id,
        &auth,
    );
    build
        .arg("-derivedDataPath")
        .arg(&derived)
        .arg("CODE_SIGN_IDENTITY=Apple Development")
        .arg("build");
    run(&mut build, "build signed iPhone app")?;
    drop(lock);
    install_and_launch_ios(&device, &product, launch)
}

fn export_ios(root: &Path, method: ExportMethod) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "iOS export requires macOS");
    let lock = lock_swift_ffi(root)?;
    prepare_swift_ffi(root)?;
    let team = ios_development_team()?;
    let spotify_id = spotify_client_id()?;
    let auth = ios_appstore_auth_arguments()?;
    let (sub, plist_method) = match method {
        ExportMethod::AdHoc => ("target/xcode-ad-hoc", "release-testing"),
        ExportMethod::AppStore => ("target/xcode-app-store", "app-store-connect"),
    };
    let base = root.join(sub);
    let arc_path = base.join("CutoutApp.xcarchive");
    let exp_dir = base.join("export");
    let mut archive = ios_xcodebuild(root, "generic/platform=iOS", &team, &spotify_id, &auth);
    archive.arg("-archivePath").arg(&arc_path).arg("archive");
    run(&mut archive, "archive signed iOS app")?;
    drop(lock);
    if exp_dir.exists() {
        fs::remove_dir_all(&exp_dir)?;
    }
    fs::create_dir_all(&exp_dir)?;
    let tmp = tempfile::tempdir()?;
    let plist = tmp.path().join("ExportOptions.plist");
    fs::write(&plist, export_options_plist(plist_method, &team))?;
    run(
        command("/usr/bin/xcrun")
            .args(["xcodebuild", "-exportArchive", "-archivePath"])
            .arg(&arc_path)
            .arg("-exportPath")
            .arg(&exp_dir)
            .arg("-exportOptionsPlist")
            .arg(&plist)
            .arg("-allowProvisioningUpdates")
            .args(&auth),
        "export iOS IPA",
    )?;
    for entry in fs::read_dir(&exp_dir)? {
        let path = entry?.path();
        if path.extension() == Some(OsStr::new("ipa")) {
            println!("{}", path.display());
            return Ok(());
        }
    }
    bail!("no .ipa produced in {}", exp_dir.display());
}

fn ios_xcodebuild(
    root: &Path,
    destination: &str,
    team: &str,
    spotify_id: &str,
    auth: &[String],
) -> Command {
    let mut cmd = command("/usr/bin/xcrun");
    cmd.current_dir(root.join("swift/CutoutMobile"))
        .args([
            "xcodebuild",
            "-project",
            "CutoutApp.xcodeproj",
            "-scheme",
            "CutoutApp",
            "-destination",
            destination,
            "-allowProvisioningUpdates",
        ])
        .args(auth)
        .args([
            "CODE_SIGNING_ALLOWED=YES",
            "CODE_SIGNING_REQUIRED=YES",
            "CODE_SIGN_STYLE=Automatic",
        ])
        .arg(format!("DEVELOPMENT_TEAM={team}"))
        .arg(format!("SPOTIFY_CLIENT_ID={spotify_id}"));
    if let Some(bundle) = env::var("CUTOUT_IOS_APP_BUNDLE_ID")
        .ok()
        .filter(|v| !v.trim().is_empty())
    {
        cmd.arg(format!("PRODUCT_BUNDLE_IDENTIFIER={bundle}"));
    }
    cmd
}

fn export_options_plist(method: &str, team: &str) -> String {
    let escaped = team
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>method</key><string>{method}</string><key>signingStyle</key><string>automatic</string><key>teamID</key><string>{escaped}</string></dict></plist>\n"
    )
}

fn install_and_launch_ios(device: &str, product: &Path, launch: Option<Vec<String>>) -> Result<()> {
    ensure!(product.is_dir(), "missing {}", product.display());
    let out = command("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "--"])
        .arg(product.join("Info.plist"))
        .output()?;
    ensure!(
        out.status.success(),
        "failed to read Info.plist: {}",
        out.status
    );
    let info: Value = serde_json::from_slice(&out.stdout)?;
    let bundle_id = info["CFBundleIdentifier"]
        .as_str()
        .context("missing CFBundleIdentifier")?;
    run(
        devicectl(&["device", "install", "app", "--device", device]).arg(product),
        "install iPhone app",
    )?;
    if let Some(args) = launch {
        run(
            devicectl(&[
                "device",
                "process",
                "launch",
                "--device",
                device,
                "--terminate-existing",
                "--activate",
                bundle_id,
            ])
            .args(args),
            "launch iPhone app",
        )?;
    }
    println!(
        "ios_device_udid={device}\nios_app_bundle_id={bundle_id}\nios_app_product={}",
        product.display()
    );
    Ok(())
}

fn resolve_device_udid() -> Result<String> {
    if let Some(udid) = env::var("CUTOUT_IOS_DEVICE_UDID")
        .ok()
        .filter(|v| !v.is_empty())
    {
        return Ok(udid);
    }
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("devices.json");
    run(
        devicectl(&["list", "devices", "--json-output"]).arg(&out),
        "list connected iOS devices",
    )?;
    let doc: Value = serde_json::from_slice(&fs::read(&out)?)?;
    doc["result"]["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|d| {
            d["hardwareProperties"]["platform"] == "iOS"
                && d["hardwareProperties"]["reality"] == "physical"
                && d["properties"]["state"]["bootState"] == "booted"
        })
        .and_then(|d| d["properties"]["hardware"]["udid"].as_str())
        .map(str::to_owned)
        .context("no connected booted physical iOS device found")
}

fn ios_development_team() -> Result<String> {
    env::var("CUTOUT_IOS_DEVELOPMENT_TEAM")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .context("CUTOUT_IOS_DEVELOPMENT_TEAM is required")
}

fn spotify_client_id() -> Result<String> {
    ["CUTOUT_SPOTIFY_CLIENT_ID", "SPOTIFY_CLIENT_ID"]
        .into_iter()
        .find_map(|k| env::var(k).ok().filter(|v| !v.trim().is_empty()))
        .context("CUTOUT_SPOTIFY_CLIENT_ID or SPOTIFY_CLIENT_ID is required")
}

fn ios_appstore_auth_arguments() -> Result<Vec<String>> {
    let var = |k| {
        env::var(k)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    match (
        var("CUTOUT_APPSTORE_AUTH_KEY_PATH"),
        var("CUTOUT_APPSTORE_AUTH_KEY_ID"),
        var("CUTOUT_APPSTORE_AUTH_KEY_ISSUER_ID"),
    ) {
        (None, None, None) => Ok(Vec::new()),
        (Some(p), Some(id), Some(issuer)) => {
            ensure!(Path::new(&p).is_file(), "auth key does not exist: {p}");
            Ok(vec![
                "-authenticationKeyPath".into(),
                p,
                "-authenticationKeyID".into(),
                id,
                "-authenticationKeyIssuerID".into(),
                issuer,
            ])
        }
        _ => bail!("App Store auth key path, ID, and issuer ID must all be set or all unset"),
    }
}

fn devicectl(args: &[&str]) -> Command {
    let mut cmd = command("/usr/bin/xcrun");
    cmd.args(["devicectl", "--quiet"]).args(args);
    cmd
}

fn xcode_developer_dir() -> PathBuf {
    env::var_os("CUTOUT_DEVELOPER_DIR")
        .filter(|v| !v.is_empty())
        .map_or_else(
            || PathBuf::from("/Applications/Xcode.app/Contents/Developer"),
            PathBuf::from,
        )
}

fn command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    cmd.env("DEVELOPER_DIR", xcode_developer_dir())
        .env_remove("SDKROOT")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("RUSTC_WORKSPACE_WRAPPER");
    cmd
}

fn run(cmd: &mut Command, desc: &str) -> Result<()> {
    let status = cmd
        .status()
        .with_context(|| format!("failed to start {desc}"))?;
    ensure!(status.success(), "failed to {desc}: {status}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sv(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| (*i).to_owned()).collect()
    }

    #[test]
    fn parses_subcommands_and_rejects_invalid_invocations() {
        for (args, expected) in [
            (sv(&["swift-ffi"]), DevCommand::SwiftFfi),
            (
                sv(&["swift", "--", "test"]),
                DevCommand::Swift(sv(&["test"])),
            ),
            (
                sv(&["xcodebuild", "--", "-scheme", "CutoutApp"]),
                DevCommand::Xcodebuild(sv(&["-scheme", "CutoutApp"])),
            ),
            (sv(&["ios", "deploy"]), DevCommand::IosDeploy(None)),
            (
                sv(&["ios", "deploy", "--launch"]),
                DevCommand::IosDeploy(Some(vec![])),
            ),
            (
                sv(&["ios", "deploy", "--launch", "--", "--smoke"]),
                DevCommand::IosDeploy(Some(sv(&["--smoke"]))),
            ),
            (
                sv(&["ios", "export", "--method", "ad-hoc"]),
                DevCommand::IosExport(ExportMethod::AdHoc),
            ),
            (
                sv(&["ios", "export", "--method", "app-store"]),
                DevCommand::IosExport(ExportMethod::AppStore),
            ),
        ] {
            assert_eq!(parse_cli(&args).unwrap(), expected);
        }
        for bad in [
            sv(&[]),
            sv(&["swift", "test"]),
            sv(&["ios", "deploy", "--", "--smoke"]),
            sv(&["ios", "export"]),
            sv(&["ios", "export", "--method", "enterprise"]),
            sv(&["ios", "captures"]),
        ] {
            assert!(parse_cli(&bad).is_err());
        }
        assert!(build_apple_client(Path::new("unused"), "swift", &sv(&["--skip-build"])).is_err());
    }

    #[test]
    fn selector_manifest_and_prune_generations() {
        let (selected, stale) = ("a".repeat(64), "b".repeat(64));
        let manifest = ffi_selector_manifest(&selected);
        assert!(manifest.starts_with("// swift-tools-version: 6.4\n// cutout-generation: "));
        assert!(manifest.contains(".iOS(.v27), .macOS(.v27)"));
        assert!(manifest.contains(&format!("generations/{selected}/CutoutMobileFFI/")));
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join(FFI_GENERATIONS);
        for name in [&selected, &stale, "keep-me"] {
            fs::create_dir_all(base.join(name)).unwrap();
        }
        prune_generations(root.path(), &selected).unwrap();
        assert!(
            base.join(&selected).is_dir()
                && !base.join(&stale).exists()
                && base.join("keep-me").is_dir()
        );
    }

    #[test]
    fn export_options_plist_escapes_team_id() {
        let plist = export_options_plist("release-testing", "A&B<C>");
        assert!(plist.contains("<key>method</key><string>release-testing</string>"));
        assert!(plist.contains("<key>teamID</key><string>A&amp;B&lt;C&gt;</string>"));
    }
}
