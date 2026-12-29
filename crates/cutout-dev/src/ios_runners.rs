use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};
use std::{env, ffi::OsStr, thread};

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

const APP_PROJECT: &str = "swift/CutoutMobile/CutoutApp.xcodeproj";
const APP_SCHEME: &str = "CutoutApp";
const DEFAULT_TEAM_ID: &str = "2RH32Y5HM5";
const DEFAULT_MAC_DEST: &str = "platform=macOS,id=00008103-001935121A8A001E";
const DEFAULT_SIM_DEST: &str = "platform=iOS Simulator,name=Cutout iPhone 15 iOS 27,OS=latest";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BuildConfiguration {
    Debug,
    Release,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExportMethod {
    AdHoc,
    AppStore,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct UiTestArgs {
    clean: bool,
    build_only: bool,
    verbose: bool,
    timeout_secs: Option<u64>,
    appearance: Option<String>,
    increase_contrast: Option<String>,
    content_size: Option<String>,
    xcode_args: Vec<String>,
}

fn parse_opt<'a>(args: &'a [String], flag: &str, eq: &str, usage: &str) -> Result<&'a str> {
    match args {
        [f, v] if f == flag => Ok(v.as_str()),
        [f] => f.strip_prefix(eq).context(usage.to_owned()),
        _ => bail!("{usage}"),
    }
}

pub(crate) fn parse_build_mac(args: &[String]) -> Result<BuildConfiguration> {
    let usage = "usage: cutout-dev ios build-mac [--configuration Debug|Release]";
    let val = if args.is_empty() {
        "Debug"
    } else {
        parse_opt(args, "--configuration", "--configuration=", usage)?
    };
    match val {
        "Debug" => Ok(BuildConfiguration::Debug),
        "Release" => Ok(BuildConfiguration::Release),
        _ => bail!("configuration must be Debug or Release"),
    }
}

pub(crate) fn parse_export_ipa(args: &[String]) -> Result<ExportMethod> {
    let usage = "usage: cutout-dev ios export-ipa --method <ad-hoc|app-store>";
    match parse_opt(args, "--method", "--method=", usage)? {
        "ad-hoc" => Ok(ExportMethod::AdHoc),
        "app-store" => Ok(ExportMethod::AppStore),
        _ => bail!("export method must be ad-hoc or app-store"),
    }
}

fn parse_ui_test_flag(p: &mut UiTestArgs, flag: &str, val: &str) -> Result<()> {
    match flag {
        "--timeout" => {
            let secs = val.parse()?;
            ensure!(secs > 0, "--timeout must be > 0");
            p.timeout_secs = Some(secs);
        }
        "--appearance" => {
            ensure!(val == "light" || val == "dark", "bad --appearance: {val}");
            p.appearance = Some(val.into());
        }
        "--increase-contrast" => {
            ensure!(val == "enabled" || val == "disabled", "bad contrast: {val}");
            p.increase_contrast = Some(val.into());
        }
        _ => p.content_size = Some(val.into()),
    }
    Ok(())
}

pub(crate) fn parse_ui_test(args: &[String]) -> Result<UiTestArgs> {
    let (mut p, mut it) = (UiTestArgs::default(), args.iter());
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--" => {
                p.xcode_args.extend(it.cloned());
                break;
            }
            "--clean" => p.clean = true,
            "--build-only" => p.build_only = true,
            "--verbose" => p.verbose = true,
            f @ ("--timeout" | "--appearance" | "--increase-contrast" | "--content-size") => {
                let v = it.next().with_context(|| format!("{f} needs value"))?;
                parse_ui_test_flag(&mut p, f, v)?;
            }
            _ => {
                p.xcode_args.push(arg.clone());
                p.xcode_args.extend(it.cloned());
                break;
            }
        }
    }
    let has_sel = p.xcode_args.iter().any(|a| a.starts_with("-only-testing"));
    ensure!(p.build_only || has_sel, "require -only-testing selector");
    Ok(p)
}

fn check_mac() -> Result<()> {
    ensure!(
        cfg!(all(target_os = "macos", target_arch = "aarch64")),
        "requires Apple Silicon"
    );
    Ok(())
}

pub(crate) fn build_mac(root: &Path, config: BuildConfiguration) -> Result<()> {
    check_mac()?;
    let cfg = match config {
        BuildConfiguration::Debug => "Debug",
        BuildConfiguration::Release => "Release",
    };
    let dest = env_opt("CUTOUT_IOS_APP_BUILD_DESTINATION").unwrap_or(DEFAULT_MAC_DEST.into());
    let dd = env_path(
        "CUTOUT_IOS_APP_DERIVED_DATA",
        root,
        "target/xcode-designed-for-iphone",
    );
    let product = dd.join(format!("Build/Products/{cfg}-iphoneos/CutoutApp.app"));
    let lock = prepare_ffi(root)?;
    let mut cmd = xcbuild(root, &dest, true)?;
    cmd.args(["-configuration", cfg, "-derivedDataPath"])
        .arg(&dd);
    if let Ok(id) = super::spotify_client_id() {
        cmd.arg(format!("SPOTIFY_CLIENT_ID={id}"));
    }
    cmd.arg("build");
    super::run_waited_apple_client(cmd, &lock, "build CutoutApp for Mac")?;
    drop(lock);
    super::verify_ios_app(&product)?;
    println!("{}", product.display());
    Ok(())
}

pub(crate) fn export_ipa(root: &Path, method: ExportMethod) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "iOS IPA export requires macOS");
    let (sub, pm) = match method {
        ExportMethod::AdHoc => ("xcode-ad-hoc", "release-testing"),
        ExportMethod::AppStore => ("xcode-app-store", "app-store-connect"),
    };
    let base = root.join("target").join(sub);
    let (arc_path, exp_dir) = (base.join("CutoutApp.xcarchive"), base.join("export"));
    let team = env_opt("CUTOUT_IOS_DEVELOPMENT_TEAM").unwrap_or(DEFAULT_TEAM_ID.into());
    let auth = super::ios_appstore_auth_arguments(
        env_opt("CUTOUT_APPSTORE_AUTH_KEY_PATH").as_deref(),
        env_opt("CUTOUT_APPSTORE_AUTH_KEY_ID").as_deref(),
        env_opt("CUTOUT_APPSTORE_AUTH_KEY_ISSUER_ID").as_deref(),
    )?;
    let signing =
        super::ios_signing_arguments(Some(&team), env_opt("CUTOUT_IOS_APP_BUNDLE_ID").as_deref())?;
    let spotify_id = super::spotify_client_id()?;
    let lock = prepare_ffi(root)?;
    let mut arc = xcbuild(root, "generic/platform=iOS", true)?;
    arc.arg("-archivePath")
        .arg(&arc_path)
        .arg("-allowProvisioningUpdates")
        .args(&auth);
    for a in signing
        .into_iter()
        .filter(|a| !a.starts_with("CODE_SIGN_IDENTITY="))
    {
        arc.arg(a);
    }
    arc.args([format!("SPOTIFY_CLIENT_ID={spotify_id}"), "archive".into()]);
    super::run_waited_apple_client(arc, &lock, "archive CutoutApp")?;
    drop(lock);
    super::verify_ios_app(&arc_path.join("Products/Applications/CutoutApp.app"))?;
    let _ = fs::remove_dir_all(&exp_dir);
    fs::create_dir_all(&exp_dir)?;
    let plist = tempfile::Builder::new().suffix(".plist").tempfile()?;
    fs::write(plist.path(), export_options_plist(pm, &team))?;
    let mut exp = xcrun_cmd(root, true)?;
    exp.args(["xcodebuild", "-exportArchive", "-archivePath"])
        .arg(&arc_path)
        .arg("-exportPath")
        .arg(&exp_dir)
        .arg("-exportOptionsPlist")
        .arg(plist.path())
        .arg("-allowProvisioningUpdates")
        .args(&auth);
    super::run(&mut exp, "export iOS IPA")?;
    let is_ipa = |p: &PathBuf| p.is_file() && p.extension() == Some(OsStr::new("ipa"));
    let ipa = fs::read_dir(&exp_dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(is_ipa);
    println!("{}", ipa.context("no .ipa produced")?.display());
    Ok(())
}

fn export_options_plist(method: &str, team: &str) -> String {
    let e = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let tid = if team.is_empty() {
        String::new()
    } else {
        format!("<key>teamID</key><string>{}</string>", e(team))
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>method</key><string>{}</string><key>signingStyle</key><string>automatic</string>{tid}</dict></plist>\n",
        e(method)
    )
}

pub(crate) fn run_ui_tests(root: &Path, args: &UiTestArgs) -> Result<()> {
    check_mac()?;
    let dest = args
        .xcode_args
        .windows(2)
        .rfind(|w| w[0] == "-destination")
        .map(|w| w[1].clone())
        .or_else(|| env_opt("CUTOUT_IOS_TEST_DESTINATION"))
        .unwrap_or(DEFAULT_SIM_DEST.into());
    let dd = env_path(
        "CUTOUT_IOS_UI_TEST_DERIVED_DATA",
        root,
        "target/xcode-ui-tests",
    );
    let ui_lock = acquire_lock(&dd)?;
    let _sim = SimGuard::apply(&dest, args)?;
    let ffi_lock = prepare_ffi(root)?;
    let (proj, dds) = (
        root.join(APP_PROJECT).to_string_lossy().into_owned(),
        dd.to_string_lossy().into_owned(),
    );
    let mut base = vec!["-project".into(), proj, "-scheme".into(), APP_SCHEME.into()];
    base.extend(["-destination".into(), dest, "-derivedDataPath".into(), dds]);
    base.extend(args.xcode_args.iter().cloned());
    if !args.verbose {
        base.push("-quiet".into());
    }
    let exec = |a: &[String], to| run_xcodebuild(root, a, to, &ffi_lock, &ui_lock);
    if args.clean {
        let c: Vec<_> = base.iter().cloned().chain(["clean".into()]).collect();
        super::ensure_success(exec(&c, None)?, "clean")?;
    }
    if args.build_only {
        base.push("build-for-testing".into());
        return super::ensure_success(exec(&base, None)?, "build iOS UI tests");
    }
    let dir = dd.join("TestResults");
    fs::create_dir_all(&dir)?;
    let xcr = tempfile::Builder::new()
        .prefix("run.")
        .tempdir_in(dir)?
        .keep()
        .join("Result.xcresult");
    let xcr_s = xcr.to_string_lossy().into_owned();
    base.extend([
        "-parallel-testing-enabled".into(),
        "NO".into(),
        "-resultBundlePath".into(),
        xcr_s,
        "test".into(),
    ]);
    let t0 = Instant::now();
    super::ensure_success(
        exec(
            &base,
            Some(Duration::from_secs(args.timeout_secs.unwrap_or(1800))),
        )?,
        "UI tests",
    )?;
    let mut sc = super::command("/usr/bin/xcrun");
    sc.args(["xcresulttool", "get", "test-results", "summary", "--path"])
        .arg(&xcr);
    let out = sc.output()?;
    super::ensure_success(out.status, "xcresulttool summary")?;
    let count = validate_summary(&serde_json::from_slice(&out.stdout)?)?;
    println!(
        "iOS UI tests passed: {count} in {}s ({})",
        t0.elapsed().as_secs(),
        xcr.display()
    );
    Ok(())
}

fn validate_summary(s: &Value) -> Result<u64> {
    let total = s["totalTestCount"].as_u64().context("no totalTestCount")?;
    let skipped = match s.get("skippedTests") {
        None | Some(Value::Null) => 0,
        Some(v) => v.as_u64().context("bad skippedTests")?,
    };
    ensure!(total > 0 && skipped == 0, "total={total} skipped={skipped}");
    Ok(total)
}

fn acquire_lock(dd: &Path) -> Result<File> {
    fs::create_dir_all(dd)?;
    let mut o = OpenOptions::new();
    let f = o.read(true).write(true).create(true).truncate(false);
    let f = f.open(dd.join(".ui-tests.lock"))?;
    match f.try_lock() {
        Ok(()) => Ok(f),
        Err(TryLockError::WouldBlock) => {
            bail!("iOS UI tests are already running for {}", dd.display())
        }
        Err(TryLockError::Error(e)) => Err(e).context("lock derived data"),
    }
}

struct SimGuard(String, Vec<(&'static str, String)>);

impl SimGuard {
    fn apply(dest: &str, args: &UiTestArgs) -> Result<Option<Self>> {
        let req = [
            ("appearance", args.appearance.as_deref()),
            ("increase_contrast", args.increase_contrast.as_deref()),
            ("content_size", args.content_size.as_deref()),
        ];
        if req.iter().all(|(_, v)| v.is_none()) {
            return Ok(None);
        }
        let dev = ["id=", "name="]
            .into_iter()
            .find_map(|k| dest.split(',').find_map(|p| p.strip_prefix(k)))
            .context("destination needs id= or name=")?;
        let _ = simctl(&["boot", dev]).status();
        super::ensure_success(
            simctl(&["bootstatus", dev, "-b"]).status()?,
            "boot simulator",
        )?;
        let mut g = Self(dev.into(), Vec::new());
        for (k, v) in req {
            let Some(val) = v else { continue };
            let out = simctl(&["ui", dev, k]).stdout(Stdio::piped()).output()?;
            super::ensure_success(out.status, k)?;
            g.1.push((k, String::from_utf8(out.stdout)?.trim().into()));
            super::ensure_success(simctl(&["ui", dev, k, val]).status()?, k)?;
        }
        Ok(Some(g))
    }
}

impl Drop for SimGuard {
    fn drop(&mut self) {
        for (k, prev) in self.1.drain(..).rev() {
            let _ = simctl(&["ui", &self.0, k, &prev]).status();
        }
    }
}

fn simctl(args: &[&str]) -> Command {
    let mut c = super::command("/usr/bin/xcrun");
    c.arg("simctl").args(args).stdout(Stdio::null());
    c.stderr(Stdio::null());
    c
}

#[cfg(unix)]
fn run_xcodebuild(
    root: &Path,
    args: &[String],
    timeout: Option<Duration>,
    ffi: &File,
    ui: &File,
) -> Result<ExitStatus> {
    use std::os::unix::process::CommandExt;
    struct Pg(Option<Child>);
    impl Drop for Pg {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            let Some(mut ch) = self.0.take() else { return };
            if let Ok(pgid) = i32::try_from(ch.id()) {
                // SAFETY: child leads its own process group (`process_group(0)`).
                unsafe { libc::kill(-pgid, libc::SIGTERM) };
                let end = Instant::now() + Duration::from_secs(1);
                while Instant::now() < end && ch.try_wait().ok().flatten().is_none() {
                    thread::sleep(Duration::from_millis(50));
                }
                if ch.try_wait().ok().flatten().is_none() {
                    // SAFETY: same process group owned by this guard.
                    unsafe { libc::kill(-pgid, libc::SIGKILL) };
                }
            }
            let _ = ch.wait();
        }
    }
    let mut cmd = xcrun_cmd(root, false)?;
    cmd.arg("xcodebuild").args(args).process_group(0);
    super::attach_lock_handle(&mut cmd, ffi)?;
    super::attach_lock_handle(&mut cmd, ui)?;
    let mut pg = Pg(Some(cmd.spawn().context("spawn xcodebuild")?));
    let dl = timeout.map(|d| Instant::now() + d);
    loop {
        if let Some(st) = pg.0.as_mut().context("child")?.try_wait()? {
            pg.0 = None;
            return Ok(st);
        }
        if dl.is_some_and(|l| Instant::now() >= l) {
            let secs = timeout.map_or(0, |d| d.as_secs());
            drop(pg);
            bail!("iOS UI test timed out after {secs}s");
        }
        thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(not(unix))]
fn run_xcodebuild(
    _: &Path,
    _: &[String],
    _: Option<Duration>,
    _: &File,
    _: &File,
) -> Result<ExitStatus> {
    bail!("iOS UI tests require Unix process groups")
}

fn prepare_ffi(root: &Path) -> Result<File> {
    let checker = super::CheckerSnapshot::capture(&env::current_exe()?)?;
    let lock = super::lock_swift_ffi(root)?;
    super::prepare_swift_ffi(root, &lock, &checker)?;
    Ok(lock)
}

fn xcbuild(root: &Path, dest: &str, to_stderr: bool) -> Result<Command> {
    let mut cmd = xcrun_cmd(root, to_stderr)?;
    cmd.args(["xcodebuild", "-project"])
        .arg(root.join(APP_PROJECT));
    cmd.args(["-scheme", APP_SCHEME, "-destination", dest]);
    Ok(cmd)
}

fn xcrun_cmd(root: &Path, to_stderr: bool) -> Result<Command> {
    let mut cmd = super::command("/usr/bin/xcrun");
    cmd.current_dir(root);
    #[cfg(unix)]
    if to_stderr {
        let stderr = std::io::stderr();
        let fd = std::os::fd::AsFd::as_fd(&stderr).try_clone_to_owned()?;
        cmd.stdout(Stdio::from(fd));
    }
    Ok(cmd)
}

fn env_opt(name: &str) -> Option<String> {
    env::var(name).ok().filter(|v| !v.is_empty())
}
fn env_path(name: &str, root: &Path, default: &str) -> PathBuf {
    env_opt(name).map_or_else(|| root.join(default), PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sv(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| (*i).into()).collect()
    }

    #[test]
    fn parses_cli_flags() {
        assert_eq!(parse_build_mac(&[]).unwrap(), BuildConfiguration::Debug);
        let rel = sv(&["--configuration=Release"]);
        assert_eq!(parse_build_mac(&rel).unwrap(), BuildConfiguration::Release);
        let ah = sv(&["--method", "ad-hoc"]);
        assert_eq!(parse_export_ipa(&ah).unwrap(), ExportMethod::AdHoc);
        assert!(parse_ui_test(&[]).is_err() && parse_ui_test(&sv(&["--build-only"])).is_ok());
        let args = sv(&[
            "--clean",
            "--timeout",
            "60",
            "--appearance",
            "dark",
            "-only-testing:T",
        ]);
        let ui = parse_ui_test(&args).unwrap();
        assert!(ui.clean && ui.timeout_secs == Some(60));
        assert_eq!(ui.appearance.as_deref(), Some("dark"));
        assert_eq!(ui.xcode_args, ["-only-testing:T"]);
    }

    #[test]
    fn plist_summary_and_lock() {
        let p = export_options_plist("app-store-connect", "T<1>");
        assert!(p.contains("app-store-connect") && p.contains("T&lt;1&gt;"));
        assert!(!export_options_plist("release-testing", "").contains("teamID"));
        let ok = json!({"totalTestCount": 2, "skippedTests": 0});
        assert_eq!(validate_summary(&ok).unwrap(), 2);
        assert!(validate_summary(&json!({"totalTestCount": 0})).is_err());
        let skip = json!({"totalTestCount": 2, "skippedTests": 1});
        assert!(validate_summary(&skip).is_err());
        let d = tempfile::tempdir().unwrap();
        let lock = acquire_lock(d.path()).unwrap();
        let err = acquire_lock(d.path()).unwrap_err().to_string();
        assert!(err.contains("already running"));
        drop(lock);
        drop(acquire_lock(d.path()).unwrap());
    }
}
