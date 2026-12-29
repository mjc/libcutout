#![cfg_attr(test, allow(clippy::disallowed_macros))]

use std::{
    collections::BTreeSet,
    env,
    ffi::OsStr,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};

const GENERATED_PACKAGE: &str = "target/swift-ffi";
const CARGO_SWIFT_PACKAGE: &str = "crates/cutout-mobile-ffi/CutoutMobileFFI";
const SWIFT_FFI_LOCK: &str = "target/swift-ffi/.generation.lock";
const FFI_GENERATIONS: &str = "target/swift-ffi/generations";
const FFI_SLICES: [&str; 3] = ["ios-arm64", "ios-arm64-simulator", "macos-arm64"];
const SWIFT_TOOLS_VERSION: &str = "6.4";
const DEPLOYMENT_MAJOR: u16 = 27;
const DEFAULT_DEVELOPER_DIR: &str = "/Applications/Xcode.app/Contents/Developer";

#[derive(Debug, Eq, PartialEq)]
enum DevCommand {
    SwiftFfi,
    Swift(Vec<String>),
    Xcodebuild(Vec<String>),
    IosDeploy(LaunchIntent),
    IosCaptures,
}

#[derive(Debug, Eq, PartialEq)]
enum LaunchIntent {
    InstallOnly,
    Launch(Vec<String>),
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_cli(&args)? {
        DevCommand::SwiftFfi => {
            let root = workspace_root()?;
            let lock = lock_swift_ffi(&root)?;
            prepare_swift_ffi(&root, &lock)
        }
        DevCommand::Swift(rest) => build_apple_client(&workspace_root()?, "swift", &rest),
        DevCommand::Xcodebuild(rest) => build_apple_client(&workspace_root()?, "xcodebuild", &rest),
        DevCommand::IosDeploy(intent) => deploy_ios(&workspace_root()?, intent),
        DevCommand::IosCaptures => pull_ios_captures(&workspace_root()?),
    }
}

fn parse_cli(args: &[String]) -> Result<DevCommand> {
    let parts: Vec<&str> = args.iter().map(String::as_str).collect();
    let owned = |slice: &[&str]| slice.iter().map(|item| (*item).to_owned()).collect();
    match parts.as_slice() {
        ["swift-ffi"] => Ok(DevCommand::SwiftFfi),
        ["swift", "--", rest @ ..] => Ok(DevCommand::Swift(owned(rest))),
        ["xcodebuild", "--", rest @ ..] => Ok(DevCommand::Xcodebuild(owned(rest))),
        ["ios", "captures"] => Ok(DevCommand::IosCaptures),
        ["ios", "deploy"] => Ok(DevCommand::IosDeploy(LaunchIntent::InstallOnly)),
        ["ios", "deploy", "--launch"] => Ok(DevCommand::IosDeploy(LaunchIntent::Launch(vec![]))),
        ["ios", "deploy", "--launch", "--", rest @ ..] | ["ios", "deploy", "--", rest @ ..] => {
            Ok(DevCommand::IosDeploy(LaunchIntent::Launch(owned(rest))))
        }
        _ => bail!(
            "usage: cutout-dev swift-ffi | swift -- <args> | xcodebuild -- <args> | ios deploy [--launch [-- <launch args>...]] | ios captures"
        ),
    }
}

fn workspace_root() -> Result<PathBuf> {
    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR");
    let current_dir = env::current_dir().context("read current directory")?;
    manifest_dir
        .as_deref()
        .map(Path::new)
        .into_iter()
        .chain(std::iter::once(current_dir.as_path()))
        .flat_map(Path::ancestors)
        .find(|dir| {
            dir.join("Cargo.toml").is_file() && dir.join("crates/cutout-dev/Cargo.toml").is_file()
        })
        .map(Path::to_path_buf)
        .context("run cutout-dev inside a libcutout checkout")
}

fn lock_swift_ffi(root: &Path) -> Result<fs::File> {
    let path = root.join(SWIFT_FFI_LOCK);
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

fn build_apple_client(root: &Path, tool: &str, args: &[String]) -> Result<()> {
    ensure!(
        !args
            .iter()
            .any(|arg| arg == "--skip-build" || arg == "test-without-building"),
        "the FFI build pipeline requires a build; skip-build is not allowed"
    );
    let lock = lock_swift_ffi(root)?;
    prepare_swift_ffi(root, &lock)?;
    let mut build = command("/usr/bin/xcrun");
    build.current_dir(root).arg(tool).args(args);
    handoff_apple_client(build, &lock)
}

#[cfg(unix)]
fn handoff_apple_client(mut build: Command, lock: &fs::File) -> Result<()> {
    use std::os::unix::process::CommandExt;
    attach_lock_handle(&mut build, lock)?;
    Err(build.exec()).context("failed to exec Apple client")
}

#[cfg(not(unix))]
fn handoff_apple_client(_build: Command, _lock: &fs::File) -> Result<()> {
    bail!("native Apple builds require Unix file-descriptor inheritance")
}

#[cfg(unix)]
fn run_waited_apple_client(mut build: Command, lock: &fs::File, desc: &str) -> Result<()> {
    attach_lock_handle(&mut build, lock)?;
    run(&mut build, desc)
}

#[cfg(not(unix))]
fn run_waited_apple_client(_build: Command, _lock: &fs::File, _desc: &str) -> Result<()> {
    bail!("native Apple builds require Unix file-descriptor inheritance")
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn attach_lock_handle(cmd: &mut Command, lock: &fs::File) -> Result<()> {
    use std::os::{fd::AsRawFd, unix::process::CommandExt};
    let inherited = lock.try_clone()?;
    // SAFETY: closure owns `inherited`; reading its fd and calling async-signal-safe fcntl
    // require no allocation or locks.
    unsafe {
        cmd.pre_exec(move || {
            if libc::fcntl(inherited.as_raw_fd(), libc::F_SETFD, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(())
}

fn prepare_swift_ffi(root: &Path, lock: &fs::File) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "Swift FFI requires macOS");
    let staged = root.join(CARGO_SWIFT_PACKAGE);
    if staged.exists() {
        fs::remove_dir_all(&staged)?;
    }
    let _cleanup = RemoveOnDrop(staged.clone());
    run(
        swift_ffi_package_command(root).stdin(lock.try_clone()?),
        "generate Swift FFI package",
    )?;
    regenerate_swift_bindings(root, &staged, lock)?;
    verify_ffi_outputs(&staged)?;

    let generation = generation_hash(root, &staged)?;
    fs::write(
        staged.join("Sources/CutoutMobileFFI/CutoutArtifactIdentity.swift"),
        format!(
            "// Generated Swift FFI identity.\npublic let cutoutFfiGeneration = \"{generation}\"\n"
        ),
    )?;
    let dest = root
        .join(FFI_GENERATIONS)
        .join(&generation)
        .join("CutoutMobileFFI");
    if !dest.exists() {
        fs::create_dir_all(dest.parent().context("generation parent")?)?;
        fs::rename(&staged, &dest)?;
    }
    let selector = root.join(GENERATED_PACKAGE).join("Package.swift");
    let manifest = ffi_selector_manifest(&generation);
    if fs::read_to_string(&selector).ok().as_deref() != Some(manifest.as_str()) {
        let tmp = selector.with_file_name(format!(".Package.swift-{}", std::process::id()));
        fs::write(&tmp, manifest)?;
        fs::rename(tmp, selector)?;
    }
    prune_generations(root, &generation)
}

fn swift_ffi_package_command(root: &Path) -> Command {
    let mut cmd = command("cargo");
    let target = format!("{DEPLOYMENT_MAJOR}.0");
    let ios = format!("ios@{DEPLOYMENT_MAJOR}");
    let macos = format!("macos@{DEPLOYMENT_MAJOR}");
    cmd.current_dir(root.join("crates/cutout-mobile-ffi"))
        .env(
            "CARGO_TARGET_DIR",
            root.join("target/swift-ffi/rust-target"),
        )
        .env("IPHONEOS_DEPLOYMENT_TARGET", &target)
        .env("MACOSX_DEPLOYMENT_TARGET", &target)
        .args(["swift", "package", "--platforms", &ios, &macos])
        .args([
            "--release",
            "--name",
            "CutoutMobileFFI",
            "--lib-type",
            "static",
        ])
        .args([
            "--exclude-arch",
            "x86_64-apple-ios",
            "--exclude-arch",
            "x86_64-apple-darwin",
        ])
        .args(["--skip-toolchains-check", "--accept-all", "--silent"])
        .args(["--swift-tools-version", SWIFT_TOOLS_VERSION]);
    cmd
}

fn regenerate_swift_bindings(root: &Path, staged: &Path, lock: &fs::File) -> Result<()> {
    let out = tempfile::Builder::new()
        .prefix(".workspace-bindings-")
        .tempdir_in(staged)?;
    let lib = staged.join("cutout_mobile_ffiFFI.xcframework/macos-arm64/libcutout_mobile_ffi.a");
    run(
        command("cargo")
            .stdin(lock.try_clone()?)
            .current_dir(root)
            .env("CARGO_TARGET_DIR", root.join("target"))
            .args([
                "run",
                "--locked",
                "--jobs",
                "1",
                "-p",
                "cutout-uniffi-bindgen",
            ])
            .args([
                "--",
                "generate",
                "--language",
                "swift",
                "--no-format",
                "--library",
            ])
            .arg(lib)
            .arg("--out-dir")
            .arg(out.path()),
        "generate Swift bindings with workspace UniFFI",
    )?;
    let swift_src = out.path().join("cutout_mobile_ffi.swift");
    let header_src = out.path().join("cutout_mobile_ffiFFI.h");
    let map_src = out.path().join("cutout_mobile_ffiFFI.modulemap");
    for file in [&swift_src, &header_src, &map_src] {
        ensure!(
            file.is_file() && fs::metadata(file)?.len() > 0,
            "missing generated binding: {}",
            file.display()
        );
    }
    fs::copy(
        swift_src,
        staged.join("Sources/CutoutMobileFFI/cutout_mobile_ffi.swift"),
    )?;
    for slice in FFI_SLICES {
        let headers = staged.join(format!(
            "cutout_mobile_ffiFFI.xcframework/{slice}/Headers/cutout_mobile_ffiFFI"
        ));
        fs::copy(&header_src, headers.join("cutout_mobile_ffiFFI.h"))?;
        fs::copy(&map_src, headers.join("module.modulemap"))?;
    }
    Ok(())
}

fn required_ffi_outputs() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from(
        "Sources/CutoutMobileFFI/cutout_mobile_ffi.swift",
    )];
    for slice in FFI_SLICES {
        let base = format!("cutout_mobile_ffiFFI.xcframework/{slice}");
        paths.push(format!("{base}/libcutout_mobile_ffi.a").into());
        paths.push(format!("{base}/Headers/cutout_mobile_ffiFFI/cutout_mobile_ffiFFI.h").into());
        paths.push(format!("{base}/Headers/cutout_mobile_ffiFFI/module.modulemap").into());
    }
    paths
}

fn verify_ffi_outputs(staged: &Path) -> Result<()> {
    for rel in required_ffi_outputs() {
        let full = staged.join(&rel);
        ensure!(
            full.is_file() && fs::metadata(&full)?.len() > 0,
            "missing or empty Swift FFI output: {}",
            rel.display()
        );
    }
    Ok(())
}

fn generation_hash(root: &Path, staged: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut sources = BTreeSet::new();
    for top in ["Cargo.toml", "Cargo.lock"] {
        if root.join(top).is_file() {
            sources.insert(PathBuf::from(top));
        }
    }
    let crates_dir = root.join("crates");
    if crates_dir.is_dir() {
        for entry in fs::read_dir(crates_dir)? {
            let crate_path = entry?.path();
            if !crate_path.join("Cargo.toml").is_file() {
                continue;
            }
            let rel = crate_path.strip_prefix(root)?;
            for name in ["Cargo.toml", "build.rs", "uniffi.toml"] {
                if crate_path.join(name).is_file() {
                    sources.insert(rel.join(name));
                }
            }
            collect_files(root, &rel.join("src"), &mut sources)?;
        }
    }
    for rel in sources {
        hash_file(&mut hasher, root, &rel)?;
    }
    for rel in required_ffi_outputs() {
        hash_file(&mut hasher, staged, &rel)?;
    }
    Ok(hex::encode(hasher.finalize()))
}

fn hash_file(hasher: &mut Sha256, base: &Path, rel: &Path) -> Result<()> {
    hasher.update(rel.as_os_str().as_encoded_bytes());
    hasher.update(b"\0");
    let mut file =
        fs::File::open(base.join(rel)).with_context(|| format!("hash input {}", rel.display()))?;
    let mut buf = [0u8; 8192];
    loop {
        let count = file.read(&mut buf)?;
        if count == 0 {
            break;
        }
        hasher.update(&buf[..count]);
    }
    hasher.update(b"\0");
    Ok(())
}

fn collect_files(root: &Path, rel: &Path, out: &mut BTreeSet<PathBuf>) -> Result<()> {
    let dir = root.join(rel);
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let entry_rel = path.strip_prefix(root)?.to_path_buf();
        if path.is_dir() {
            collect_files(root, &entry_rel, out)?;
        } else if path.is_file() {
            out.insert(entry_rel);
        }
    }
    Ok(())
}

fn is_generation_id(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn ffi_selector_manifest(generation: &str) -> String {
    format!(
        "// swift-tools-version: {SWIFT_TOOLS_VERSION}
// cutout-generation: {generation}
import PackageDescription
let package = Package(
    name: \"CutoutMobileFFI\",
    platforms: [.iOS(.v{DEPLOYMENT_MAJOR}), .macOS(.v{DEPLOYMENT_MAJOR})],
    products: [.library(name: \"CutoutMobileFFI\", targets: [\"CutoutMobileFFI\"])],
    targets: [
        .binaryTarget(
            name: \"cutout_mobile_ffiFFI\",
            path: \"generations/{generation}/CutoutMobileFFI/cutout_mobile_ffiFFI.xcframework\"
        ),
        .target(
            name: \"CutoutMobileFFI\",
            dependencies: [\"cutout_mobile_ffiFFI\"],
            path: \"generations/{generation}/CutoutMobileFFI/Sources/CutoutMobileFFI\"
        ),
    ]
)
"
    )
}

fn prune_generations(root: &Path, selected: &str) -> Result<()> {
    let generations_dir = root.join(FFI_GENERATIONS);
    if generations_dir.is_dir() {
        for entry in fs::read_dir(generations_dir)? {
            let entry = entry?;
            let is_stale = entry.file_type()?.is_dir()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|text| is_generation_id(text) && text != selected);
            if is_stale {
                fs::remove_dir_all(entry.path())?;
            }
        }
    }
    let legacy = root.join(GENERATED_PACKAGE).join("CutoutMobileFFI");
    if let Ok(meta) = fs::symlink_metadata(&legacy) {
        if meta.is_dir() {
            fs::remove_dir_all(&legacy)?;
        } else {
            fs::remove_file(&legacy)?;
        }
    }
    Ok(())
}

fn deploy_ios(root: &Path, intent: LaunchIntent) -> Result<()> {
    ensure!(
        cfg!(target_os = "macos"),
        "iPhone deployment requires macOS"
    );
    let lock = lock_swift_ffi(root)?;
    prepare_swift_ffi(root, &lock)?;
    let device = resolve_device_udid(root)?;
    let team = env::var("CUTOUT_IOS_DEVELOPMENT_TEAM")
        .context("CUTOUT_IOS_DEVELOPMENT_TEAM is required for iPhone deployment")?;
    let spotify_id = spotify_client_id()?;
    let auth_args = ios_appstore_auth_arguments(
        env::var("CUTOUT_APPSTORE_AUTH_KEY_PATH").ok().as_deref(),
        env::var("CUTOUT_APPSTORE_AUTH_KEY_ID").ok().as_deref(),
        env::var("CUTOUT_APPSTORE_AUTH_KEY_ISSUER_ID")
            .ok()
            .as_deref(),
    )?;
    let derived = root.join("target/xcode-device-signed");
    let product = derived.join("Build/Products/Debug-iphoneos/CutoutApp.app");
    let mut build = command("xcodebuild");
    build
        .current_dir(root.join("swift/CutoutMobile"))
        .args(["-project", "CutoutApp.xcodeproj", "-scheme", "CutoutApp"])
        .args(["-destination", &format!("platform=iOS,id={device}")])
        .arg("-derivedDataPath")
        .arg(&derived)
        .arg("-allowProvisioningUpdates")
        .args(&auth_args)
        .args(["CODE_SIGNING_ALLOWED=YES", "CODE_SIGNING_REQUIRED=YES"])
        .args([
            "CODE_SIGN_STYLE=Automatic",
            "CODE_SIGN_IDENTITY=Apple Development",
        ])
        .arg(format!("DEVELOPMENT_TEAM={team}"));
    if let Ok(bundle) = env::var("CUTOUT_IOS_APP_BUNDLE_ID") {
        build.arg(format!("PRODUCT_BUNDLE_IDENTIFIER={bundle}"));
    }
    build
        .arg(format!("SPOTIFY_CLIENT_ID={spotify_id}"))
        .arg("build");
    run_waited_apple_client(build, &lock, "build signed iPhone app")?;
    drop(lock);
    ensure!(product.is_dir(), "missing {}", product.display());
    install_and_launch_ios(&device, &product, &spotify_id, intent)
}

fn install_and_launch_ios(
    device: &str,
    product: &Path,
    spotify_id: &str,
    intent: LaunchIntent,
) -> Result<()> {
    let info = plist_json(&product.join("Info.plist"))?;
    let bundle_id = info["CFBundleIdentifier"]
        .as_str()
        .context("missing CFBundleIdentifier")?;
    let embedded = info["SpotifyClientID"]
        .as_str()
        .context("missing SpotifyClientID")?;
    ensure!(
        embedded == spotify_id,
        "Spotify client ID mismatch in Info.plist"
    );
    run(
        devicectl(&["device", "install", "app", "--device", device]).arg(product),
        "install iPhone app",
    )?;
    if let LaunchIntent::Launch(args) = intent {
        let mut launch = devicectl(&["device", "process", "launch", "--device", device]);
        launch
            .args(["--terminate-existing", "--activate", bundle_id])
            .args(args);
        run(&mut launch, "launch iPhone app")?;
    }
    println!("ios_device_udid={device}");
    println!("ios_app_bundle_id={bundle_id}");
    println!("ios_app_product={}", product.display());
    Ok(())
}

fn pull_ios_captures(root: &Path) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "iOS capture pull requires macOS");
    let device = resolve_device_udid(root)?;
    let bundle = env::var("CUTOUT_IOS_APP_BUNDLE_ID").unwrap_or_else(|_| "lol.cutout.app".into());
    let dest = env::var_os("CUTOUT_IOS_CAPTURE_DESTINATION")
        .map_or_else(|| root.join("target/ios-captures"), PathBuf::from);
    let limit: usize = env::var("CUTOUT_IOS_CAPTURE_LIMIT")
        .unwrap_or_else(|_| "5".into())
        .parse()
        .context("CUTOUT_IOS_CAPTURE_LIMIT must be a positive integer")?;
    ensure!(limit > 0, "CUTOUT_IOS_CAPTURE_LIMIT must be positive");
    let tmp_dir = tempfile::tempdir_in(ensure_target_dir(root)?)?;
    let listing = tmp_dir.path().join("captures.json");
    let container = [
        "--domain-type",
        "appDataContainer",
        "--domain-identifier",
        &bundle,
    ];
    run(
        devicectl(&["device", "info", "files", "--device", &device])
            .args(container)
            .args(["--subdirectory", "Documents", "--json-output"])
            .arg(&listing),
        &format!("list captures on {device} in {bundle}"),
    )?;
    let doc: Value = serde_json::from_slice(&fs::read(&listing)?)?;
    let captures = capture_names(&doc, limit)?;
    ensure!(!captures.is_empty(), "no captures found in {bundle}");
    fs::create_dir_all(&dest)?;
    for name in captures {
        let out = dest.join(name);
        let source = format!("Documents/{name}");
        run(
            devicectl(&["device", "copy", "from", "--device", &device])
                .args(container)
                .args(["--source", &source, "--destination"])
                .arg(&out),
            &format!("copy {name} from {device}"),
        )?;
        println!("{}", out.display());
    }
    Ok(())
}

fn capture_names(doc: &Value, limit: usize) -> Result<Vec<&str>> {
    let files = doc["result"]["files"]
        .as_array()
        .context("no files array")?;
    let mut items: Vec<(&str, &str)> = files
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
        .collect();
    items.sort_by(|left, right| right.1.cmp(left.1).then_with(|| left.0.cmp(right.0)));
    Ok(items
        .into_iter()
        .take(limit)
        .map(|(name, _)| name)
        .collect())
}

fn resolve_device_udid(root: &Path) -> Result<String> {
    if let Some(udid) = env::var("CUTOUT_IOS_DEVICE_UDID")
        .ok()
        .filter(|v| !v.is_empty())
    {
        return Ok(udid);
    }
    let tmp_dir = tempfile::tempdir_in(ensure_target_dir(root)?)?;
    let out = tmp_dir.path().join("devices.json");
    run(
        devicectl(&["list", "devices", "--json-output"]).arg(&out),
        "list connected iOS devices",
    )?;
    let doc: Value = serde_json::from_slice(&fs::read(&out)?)?;
    doc["result"]["devices"]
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

fn devicectl(args: &[&str]) -> Command {
    let mut cmd = command("xcrun");
    cmd.args(["devicectl", "--quiet"]).args(args);
    cmd
}

fn ensure_target_dir(root: &Path) -> Result<PathBuf> {
    let dir = root.join("target");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn plist_json(path: &Path) -> Result<Value> {
    let output = command("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "--"])
        .arg(path)
        .output()?;
    ensure_success(output.status, &format!("read {}", path.display()))?;
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn spotify_client_id() -> Result<String> {
    for name in ["CUTOUT_SPOTIFY_CLIENT_ID", "SPOTIFY_CLIENT_ID"] {
        if let Ok(val) = env::var(name)
            && !val.trim().is_empty()
        {
            return Ok(val);
        }
    }
    let path = env::var_os("CUTOUT_SPOTIFY_CLIENT_ID_FILE")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("XDG_CONFIG_HOME")
                .map(|d| PathBuf::from(d).join("libcutout/spotify-client-id"))
        })
        .or_else(|| {
            env::var_os("HOME")
                .map(|d| PathBuf::from(d).join(".config/libcutout/spotify-client-id"))
        })
        .context("CUTOUT_SPOTIFY_CLIENT_ID is required for iPhone deployment")?;
    let val = fs::read_to_string(&path)
        .with_context(|| format!("read Spotify client ID from {}", path.display()))?
        .trim()
        .to_owned();
    ensure!(!val.is_empty(), "Spotify client ID must not be empty");
    Ok(val)
}

fn ios_appstore_auth_arguments(
    key_path: Option<&str>,
    key_id: Option<&str>,
    issuer_id: Option<&str>,
) -> Result<Vec<String>> {
    let path = key_path.map(str::trim).filter(|val| !val.is_empty());
    let id = key_id.map(str::trim).filter(|val| !val.is_empty());
    let issuer = issuer_id.map(str::trim).filter(|val| !val.is_empty());
    match (path, id, issuer) {
        (None, None, None) => Ok(Vec::new()),
        (Some(path), Some(id), Some(issuer)) => {
            ensure!(Path::new(path).is_file(), "auth key does not exist: {path}");
            Ok(vec![
                "-authenticationKeyPath".into(),
                path.into(),
                "-authenticationKeyID".into(),
                id.into(),
                "-authenticationKeyIssuerID".into(),
                issuer.into(),
            ])
        }
        _ => bail!("App Store auth key path, ID, and issuer ID must all be set or all unset"),
    }
}

fn xcode_developer_dir() -> PathBuf {
    if let Some(dir) = env::var_os("CUTOUT_DEVELOPER_DIR").filter(|val| !val.is_empty()) {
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
    ensure_success(status, desc)
}

fn ensure_success(status: ExitStatus, desc: &str) -> Result<()> {
    ensure!(status.success(), "failed to {desc}: {status}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn parses_all_five_subcommands_and_rejects_invalid_invocations() {
        assert_eq!(
            parse_cli(&sv(&["swift-ffi"])).unwrap(),
            DevCommand::SwiftFfi
        );
        assert_eq!(
            parse_cli(&sv(&["swift", "--", "test", "--jobs", "2"])).unwrap(),
            DevCommand::Swift(sv(&["test", "--jobs", "2"]))
        );
        assert_eq!(
            parse_cli(&sv(&["xcodebuild", "--", "-scheme", "CutoutApp"])).unwrap(),
            DevCommand::Xcodebuild(sv(&["-scheme", "CutoutApp"]))
        );
        assert_eq!(
            parse_cli(&sv(&["ios", "deploy"])).unwrap(),
            DevCommand::IosDeploy(LaunchIntent::InstallOnly)
        );
        assert_eq!(
            parse_cli(&sv(&["ios", "deploy", "--launch"])).unwrap(),
            DevCommand::IosDeploy(LaunchIntent::Launch(vec![]))
        );
        assert_eq!(
            parse_cli(&sv(&["ios", "deploy", "--launch", "--", "--smoke"])).unwrap(),
            DevCommand::IosDeploy(LaunchIntent::Launch(sv(&["--smoke"])))
        );
        assert_eq!(
            parse_cli(&sv(&["ios", "deploy", "--", "--smoke"])).unwrap(),
            DevCommand::IosDeploy(LaunchIntent::Launch(sv(&["--smoke"])))
        );
        assert_eq!(
            parse_cli(&sv(&["ios", "captures"])).unwrap(),
            DevCommand::IosCaptures
        );
        for bad in [
            sv(&[]),
            sv(&["swift", "test"]),
            sv(&["ios", "verify-app", "Cutout.app"]),
            sv(&["simulator", "aero-settings"]),
            sv(&["swift-ffi-check", "a", "b", "c"]),
        ] {
            assert!(parse_cli(&bad).is_err(), "expected error for {bad:?}");
        }
    }

    #[test]
    fn rejects_skip_build_and_test_without_building() {
        for (tool, flag) in [
            ("swift", "--skip-build"),
            ("xcodebuild", "test-without-building"),
        ] {
            let err = build_apple_client(Path::new("unused"), tool, &sv(&[flag])).unwrap_err();
            assert!(err.to_string().contains("requires a build"));
        }
    }

    #[test]
    fn selector_manifest_and_generation_id_format() {
        let id = "a".repeat(64);
        assert!(is_generation_id(&id));
        assert!(!is_generation_id(&"A".repeat(64)));
        assert!(!is_generation_id(&"a".repeat(63)));
        assert!(!is_generation_id(&format!("{}z", "a".repeat(63))));
        let manifest = ffi_selector_manifest(&id);
        assert!(manifest.starts_with("// swift-tools-version: 6.4\n"));
        assert!(manifest.contains(&format!("// cutout-generation: {id}\n")));
        assert!(manifest.contains(".iOS(.v27), .macOS(.v27)"));
        assert!(manifest.contains(&format!("generations/{id}/CutoutMobileFFI/")));
    }

    #[test]
    fn prune_generations_removes_only_other_hex_dirs_and_legacy_package() {
        let root = tempfile::tempdir().unwrap();
        let (selected, stale) = ("a".repeat(64), "b".repeat(64));
        let base = root.path().join(FFI_GENERATIONS);
        for name in [&selected, &stale, "keep-me"] {
            fs::create_dir_all(base.join(name)).unwrap();
        }
        let legacy = root.path().join(GENERATED_PACKAGE).join("CutoutMobileFFI");
        fs::create_dir_all(&legacy).unwrap();
        prune_generations(root.path(), &selected).unwrap();
        assert!(base.join(&selected).is_dir());
        assert!(!base.join(&stale).exists());
        assert!(base.join("keep-me").is_dir());
        assert!(!legacy.exists());
    }

    #[test]
    fn generation_hash_is_deterministic_and_tracks_sources_and_archives() {
        let (root, staged) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir_all(root.path().join("crates/core/src")).unwrap();
        fs::write(root.path().join("Cargo.toml"), "[workspace]\n").unwrap();
        fs::write(root.path().join("Cargo.lock"), "version = 4\n").unwrap();
        fs::write(root.path().join("crates/core/Cargo.toml"), "[package]\n").unwrap();
        let rs_file = root.path().join("crates/core/src/lib.rs");
        fs::write(&rs_file, "pub fn a() {}\n").unwrap();
        for rel in required_ffi_outputs() {
            let full = staged.path().join(rel);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, "artifact").unwrap();
        }
        let initial = generation_hash(root.path(), staged.path()).unwrap();
        assert_eq!(
            initial,
            generation_hash(root.path(), staged.path()).unwrap()
        );
        assert!(is_generation_id(&initial));
        fs::write(&rs_file, "pub fn b() {}\n").unwrap();
        let after_rs = generation_hash(root.path(), staged.path()).unwrap();
        assert_ne!(initial, after_rs);
        let archive = staged
            .path()
            .join("cutout_mobile_ffiFFI.xcframework/ios-arm64/libcutout_mobile_ffi.a");
        fs::write(archive, "updated-archive").unwrap();
        assert_ne!(
            after_rs,
            generation_hash(root.path(), staged.path()).unwrap()
        );
    }

    #[test]
    fn capture_names_filters_sorts_newest_first_and_limits() {
        let doc = serde_json::json!({"result": {"files": [
            {"name": "cutout-btle-capture-old.jsonl", "metadata": {"lastModDate": "2026-01-01"}},
            {"name": "other.jsonl", "metadata": {"lastModDate": "2026-12-01"}},
            {"name": "cutout-btle-capture-new.jsonl", "metadata": {"lastModDate": "2026-02-01"}},
            {"name": "cutout-btle-capture-../escape.jsonl"},
            {"name": "cutout-btle-capture-note.txt"}
        ]}});
        assert_eq!(
            capture_names(&doc, 1).unwrap(),
            ["cutout-btle-capture-new.jsonl"]
        );
        assert_eq!(
            capture_names(&doc, 5).unwrap(),
            [
                "cutout-btle-capture-new.jsonl",
                "cutout-btle-capture-old.jsonl"
            ]
        );
        assert!(capture_names(&serde_json::json!({}), 5).is_err());
    }

    #[test]
    fn appstore_auth_validates_all_or_none() {
        let empty: Vec<String> = Vec::new();
        assert_eq!(
            ios_appstore_auth_arguments(None, None, None).unwrap(),
            empty
        );
        assert_eq!(
            ios_appstore_auth_arguments(Some(" "), Some(""), None).unwrap(),
            empty
        );
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("AuthKey.p8");
        fs::write(&key, "key").unwrap();
        let key_str = key.to_str().unwrap();
        assert!(ios_appstore_auth_arguments(Some(key_str), Some("K"), None).is_err());
        assert!(
            ios_appstore_auth_arguments(
                Some(dir.path().join("missing.p8").to_str().unwrap()),
                Some("K"),
                Some("I")
            )
            .is_err()
        );
        assert_eq!(
            ios_appstore_auth_arguments(Some(key_str), Some("K"), Some("I")).unwrap(),
            [
                "-authenticationKeyPath",
                key_str,
                "-authenticationKeyID",
                "K",
                "-authenticationKeyIssuerID",
                "I"
            ]
        );
    }

    #[test]
    fn lock_serializes_and_remove_on_drop_cleans_directory() {
        let root = tempfile::tempdir().unwrap();
        let lock = lock_swift_ffi(root.path()).unwrap();
        let contender = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.path().join(SWIFT_FFI_LOCK))
            .unwrap();
        assert!(matches!(
            contender.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        drop(lock);
        contender.try_lock().unwrap();
        let scratch = root.path().join("staged");
        fs::create_dir_all(&scratch).unwrap();
        fs::write(scratch.join("file"), "data").unwrap();
        drop(RemoveOnDrop(scratch.clone()));
        assert!(!scratch.exists());
    }
}
