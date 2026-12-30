#![allow(dead_code)]

use std::{
    io::Read,
    net::{IpAddr, SocketAddr, TcpListener},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use cutout_server::{Store, TrustedProxy, router};
use reqwest::{Client, ClientBuilder, Method, Response, StatusCode, header::HOST};
use serde_json::Value;
use tempfile::TempDir;
use tokio::{
    task::JoinHandle,
    time::{Instant, sleep},
};

pub(crate) const MUSIC_HOST: &str = "music.cutout.lol";
pub(crate) const RIDES_HOST: &str = "rides.cutout.lol";
pub(crate) const SITE_HOST: &str = "cutout.lol";
pub(crate) const ACCESS_TOKEN: &str = "cached-mobile-access-token";

pub(crate) fn http_client_builder() -> ClientBuilder {
    cutout_core::http::client_builder()
        .expect("platform verifier")
        .no_proxy()
}

pub(crate) fn http_client() -> Client {
    http_client_builder().build().expect("client")
}

pub(crate) fn temp_db(filename: &str) -> (TempDir, PathBuf) {
    let directory = TempDir::new().expect("temporary directory");
    let path = directory.path().join(filename);
    (directory, path)
}

pub(crate) struct TestServer {
    pub(crate) address: String,
    pub(crate) client: Client,
    task: JoinHandle<()>,
}

impl TestServer {
    pub(crate) async fn start(path: &Path) -> Self {
        Self::start_on(path, "127.0.0.1:0").await
    }

    pub(crate) async fn start_on(path: &Path, listen: &str) -> Self {
        Self::start_configured(path, listen, None).await
    }

    pub(crate) async fn start_configured(path: &Path, listen: &str, proxy: Option<IpAddr>) -> Self {
        let store = Store::open(path).expect("open database");
        let listener = tokio::net::TcpListener::bind(listen)
            .await
            .expect("bind listener");
        let address = format!("http://{}", listener.local_addr().expect("local address"));
        let app = match proxy {
            Some(proxy) => router(store).layer(axum::Extension(TrustedProxy(proxy))),
            None => router(store),
        };
        let task = tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .expect("serve requests");
        });
        Self {
            address,
            client: http_client(),
            task,
        }
    }

    pub(crate) async fn identity(&self) -> String {
        let response = self
            .client
            .post(format!("{}/v1/identities", self.address))
            .send()
            .await
            .expect("identity request");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body: Value = response.json().await.expect("identity response");
        body["token"].as_str().expect("token").to_owned()
    }

    pub(crate) async fn get(&self, path: &str) -> Response {
        self.client
            .get(format!("{}{path}", self.address))
            .send()
            .await
            .expect("GET request")
    }

    pub(crate) async fn request(&self, method: Method, suffix: &str, token: &str) -> Response {
        self.client
            .request(method, format!("{}{suffix}", self.address))
            .bearer_auth(token)
            .send()
            .await
            .expect("request")
    }

    pub(crate) async fn write(
        &self,
        method: Method,
        suffix: &str,
        token: &str,
        body: &Value,
    ) -> Response {
        self.client
            .request(method, format!("{}{suffix}", self.address))
            .bearer_auth(token)
            .json(body)
            .send()
            .await
            .expect("write request")
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(crate) struct RuntimeFixture {
    _directory: TempDir,
    pub(crate) credentials_directory: PathBuf,
    pub(crate) database_path: PathBuf,
    pub(crate) ride_database_path: PathBuf,
    pub(crate) initial_cache: Vec<u8>,
    pub(crate) state_path: PathBuf,
}

impl RuntimeFixture {
    pub(crate) fn new(database_name: &str) -> Self {
        let directory = TempDir::new().expect("test directory");
        let credentials_directory = directory.path().join("credentials");
        std::fs::create_dir(&credentials_directory).expect("credential directory");
        std::fs::write(
            credentials_directory.join("soundcloud.json"),
            br#"{"client_id":"fixture-client","client_secret":"fixture-secret"}"#,
        )
        .expect("credentials");

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_secs();
        let state_path = directory.path().join("tokens.json");
        let initial_cache = serde_json::to_vec(&serde_json::json!({
            "cached": {
                "access_token": ACCESS_TOKEN,
                "refresh_token": "never-return-or-log-this",
                "expires_at": now + 86_400,
            },
            "upstream_attempts": [now - 30],
            "client_token_attempts": [now - 60],
            "next_attempt_at": now + 3_600,
        }))
        .expect("serialize fixture cache");
        std::fs::write(&state_path, &initial_cache).expect("cached token state");

        Self {
            database_path: directory.path().join(database_name),
            ride_database_path: directory.path().join("rides.sqlite"),
            _directory: directory,
            credentials_directory,
            initial_cache,
            state_path,
        }
    }
}

pub(crate) fn reserve_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve local port");
    listener.local_addr().expect("reserved address").port()
}

pub(crate) fn runtime_server_command(
    address: SocketAddr,
    database_path: &Path,
    ride_database_path: Option<&Path>,
    credentials_directory: &Path,
    state_path: &Path,
) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cutout-server"));
    command
        .arg("--database")
        .arg(database_path)
        .arg("serve")
        .arg("--listen")
        .arg(address.to_string())
        .arg("--trusted-proxy")
        .arg("127.0.0.1");
    if let Some(ride_database_path) = ride_database_path {
        command.arg("--ride-database").arg(ride_database_path);
    }
    command
        .env("CREDENTIALS_DIRECTORY", credentials_directory)
        .env("SOUNDCLOUD_TOKEN_STATE_FILE", state_path)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    command
}

pub(crate) struct RunningServer {
    pub(crate) child: Child,
    pub(crate) address: SocketAddr,
}

impl RunningServer {
    pub(crate) fn spawn(address: SocketAddr, mut command: Command) -> Self {
        let child = command.spawn().expect("spawn server");
        Self { child, address }
    }

    pub(crate) async fn wait_ready(&mut self, client: &Client, host: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait().expect("check server process") {
                let output = self.take_output(status);
                panic!(
                    "server exited before readiness ({status}): {}",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            if let Ok(response) = client
                .get(format!("http://{}/readyz", self.address))
                .header(HOST, host)
                .send()
                .await
                && response.status() == StatusCode::OK
            {
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
        panic!("server did not become ready before the deadline");
    }

    pub(crate) fn send_terminate(&self) {
        let signal = Command::new("kill")
            .arg("-TERM")
            .arg(self.child.id().to_string())
            .status()
            .expect("send SIGTERM");
        assert!(signal.success(), "could not send SIGTERM to server");
    }

    pub(crate) async fn wait_for_exit(&mut self) -> Output {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().expect("wait for server shutdown") {
                return self.take_output(status);
            }
            assert!(
                Instant::now() < deadline,
                "server did not stop after SIGTERM"
            );
            sleep(Duration::from_millis(50)).await;
        }
    }

    pub(crate) fn take_output(&mut self, status: ExitStatus) -> Output {
        let mut stderr = Vec::new();
        if let Some(mut pipe) = self.child.stderr.take() {
            let _ = pipe.read_to_end(&mut stderr);
        }
        Output {
            status,
            stdout: Vec::new(),
            stderr,
        }
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
