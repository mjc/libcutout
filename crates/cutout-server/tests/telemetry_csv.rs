use std::{
    net::{SocketAddr, TcpListener},
    process::{Child, Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use reqwest::{Client, StatusCode, header::HOST};
use serde_json::Value;
use tempfile::TempDir;
use tokio::time::{Instant, sleep};

const MUSIC_HOST: &str = "music.cutout.lol";
const RIDES_HOST: &str = "rides.cutout.lol";
const SITE_HOST: &str = "cutout.lol";
const TEST_TOKEN: &str = "telemetry-csv-test-token-9f8e7d6c5b4a";

struct TestFixture {
    _directory: TempDir,
    credentials_directory: std::path::PathBuf,
    database_path: std::path::PathBuf,
    ride_database_path: std::path::PathBuf,
    state_path: std::path::PathBuf,
}

impl TestFixture {
    fn new() -> Self {
        let directory = TempDir::new().expect("tempdir");
        let credentials_directory = directory.path().join("credentials");
        std::fs::create_dir(&credentials_directory).expect("credentials dir");
        std::fs::write(
            credentials_directory.join("soundcloud.json"),
            br#"{"client_id":"fixture-client","client_secret":"fixture-secret"}"#,
        )
        .expect("soundcloud credentials");

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_secs();
        let state_path = directory.path().join("tokens.json");
        let cache = serde_json::to_vec(&serde_json::json!({
            "cached": {
                "access_token": "cached-mobile-access-token",
                "refresh_token": "never-return-or-log-this",
                "expires_at": now + 86_400,
            },
            "upstream_attempts": [now - 30],
            "client_token_attempts": [now - 60],
            "next_attempt_at": now + 3_600,
        }))
        .expect("serialize cache");
        std::fs::write(&state_path, cache).expect("write token state");

        Self {
            database_path: directory.path().join("spots.sqlite"),
            ride_database_path: directory.path().join("rides.sqlite"),
            _directory: directory,
            credentials_directory,
            state_path,
        }
    }
}

struct RunningServer {
    child: Child,
    address: SocketAddr,
}

impl RunningServer {
    fn start(fixture: &TestFixture, token: Option<&str>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve port");
        let address = listener.local_addr().expect("local addr");
        drop(listener);

        let mut command = Command::new(env!("CARGO_BIN_EXE_cutout-server"));
        command
            .arg("--database")
            .arg(&fixture.database_path)
            .arg("serve")
            .arg("--listen")
            .arg(address.to_string())
            .arg("--trusted-proxy")
            .arg("127.0.0.1")
            .arg("--ride-database")
            .arg(&fixture.ride_database_path)
            .env("CREDENTIALS_DIRECTORY", &fixture.credentials_directory)
            .env("SOUNDCLOUD_TOKEN_STATE_FILE", &fixture.state_path)
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if let Some(token) = token {
            command.env("CUTOUT_TELEMETRY_CSV_TOKEN", token);
        } else {
            command.env_remove("CUTOUT_TELEMETRY_CSV_TOKEN");
        }
        let child = command.spawn().expect("spawn server");
        Self { child, address }
    }

    async fn wait_ready(&mut self, client: &Client) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                panic!("server exited early with status {status}");
            }
            if let Ok(response) = client
                .get(format!("http://{}/readyz", self.address))
                .header(HOST, RIDES_HOST)
                .send()
                .await
                && response.status() == StatusCode::OK
            {
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
        panic!("server did not become ready in time");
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

fn client() -> Client {
    cutout_core::http::client_builder()
        .expect("platform verifier")
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("client")
}

async fn assert_vhost_isolation(client: &Client, address: SocketAddr) {
    for host in [MUSIC_HOST, SITE_HOST] {
        let res = client
            .get(format!("http://{address}/v1/telemetry-csv"))
            .header(HOST, host)
            .bearer_auth(TEST_TOKEN)
            .send()
            .await
            .expect("vhost check");
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "host {host}");
    }
}

async fn assert_readback_roundtrip(
    client: &Client,
    address: SocketAddr,
    receipt: &Value,
    expected_csv: &str,
) {
    let id = receipt["id"].as_str().expect("id");
    let listed = client
        .get(format!("http://{address}/v1/telemetry-csv"))
        .header(HOST, RIDES_HOST)
        .bearer_auth(TEST_TOKEN)
        .send()
        .await
        .expect("list");
    assert_eq!(listed.status(), StatusCode::OK);
    let list_json: Value = listed.json().await.expect("list json");
    assert_eq!(list_json["uploads"][0], *receipt);

    let fetched_latest = client
        .get(format!("http://{address}/v1/telemetry-csv/latest"))
        .header(HOST, RIDES_HOST)
        .bearer_auth(TEST_TOKEN)
        .send()
        .await
        .expect("latest");
    assert_eq!(fetched_latest.status(), StatusCode::OK);
    assert_eq!(
        fetched_latest.headers()["content-type"],
        "text/csv; charset=utf-8"
    );
    assert_eq!(fetched_latest.headers()["x-telemetry-id"], id);
    assert_eq!(fetched_latest.text().await.expect("csv text"), expected_csv);

    let fetched_id = client
        .get(format!("http://{address}/v1/telemetry-csv/{id}"))
        .header(HOST, RIDES_HOST)
        .bearer_auth(TEST_TOKEN)
        .send()
        .await
        .expect("by id");
    assert_eq!(fetched_id.status(), StatusCode::OK);
    assert_eq!(fetched_id.text().await.expect("csv text"), expected_csv);
}

#[tokio::test]
async fn telemetry_csv_isolated_to_rides_vhost_persists_across_restart_and_backup() {
    let fixture = TestFixture::new();
    let client = client();
    let mut server = RunningServer::start(&fixture, Some(TEST_TOKEN));
    server.wait_ready(&client).await;
    assert_vhost_isolation(&client, server.address).await;

    let empty_latest = client
        .get(format!("http://{}/v1/telemetry-csv/latest", server.address))
        .header(HOST, RIDES_HOST)
        .bearer_auth(TEST_TOKEN)
        .send()
        .await
        .expect("empty latest");
    assert_eq!(empty_latest.status(), StatusCode::NOT_FOUND);

    let mut large_csv = String::from("t_ms,erpm,duty,iq\n");
    while large_csv.len() < 4 * 1024 * 1024 {
        large_csv.push_str("1000,12345,0.42,18.5\n");
    }
    let expected_rows = u64::try_from(large_csv.lines().count()).expect("rows");
    let upload_res = client
        .post(format!(
            "http://{}/v1/telemetry-csv?note=trail%20loop&source=trail-feel-qml",
            server.address
        ))
        .header(HOST, RIDES_HOST)
        .bearer_auth(TEST_TOKEN)
        .header("content-type", "text/csv; charset=utf-8")
        .header("x-board", "float-out-boy")
        .header("x-config-crc", "0xdeadbeef")
        .body(large_csv.clone())
        .send()
        .await
        .expect("upload large csv");
    assert_eq!(upload_res.status(), StatusCode::CREATED);
    let receipt: Value = upload_res.json().await.expect("receipt json");
    let id = receipt["id"].as_str().expect("id").to_owned();
    assert_eq!(receipt["bytes"], large_csv.len());
    assert_eq!(receipt["rows"], expected_rows);
    assert_eq!(receipt["note"], "trail loop");
    assert_eq!(receipt["source"], "trail-feel-qml");
    assert_eq!(receipt["board"], "float-out-boy");
    assert_eq!(receipt["config_crc"], "0xdeadbeef");
    assert!(
        receipt["received_at"]
            .as_str()
            .is_some_and(|s| s.ends_with('Z'))
    );

    drop(server);
    let mut restarted = RunningServer::start(&fixture, Some(TEST_TOKEN));
    restarted.wait_ready(&client).await;
    assert_readback_roundtrip(&client, restarted.address, &receipt, &large_csv).await;

    let traversal = client
        .get(format!(
            "http://{}/v1/telemetry-csv/not-a-valid-id",
            restarted.address
        ))
        .header(HOST, RIDES_HOST)
        .bearer_auth(TEST_TOKEN)
        .send()
        .await
        .expect("invalid id");
    assert_eq!(traversal.status(), StatusCode::UNPROCESSABLE_ENTITY);
    drop(restarted);

    let backup_dir = TempDir::new().expect("backup dir");
    let backup_db = backup_dir.path().join("backup.sqlite");
    let backup_status = Command::new(env!("CARGO_BIN_EXE_cutout-server"))
        .arg("--database")
        .arg(&fixture.database_path)
        .arg("backup")
        .arg("--output")
        .arg(&backup_db)
        .status()
        .expect("backup command");
    assert!(backup_status.success());

    drop(cutout_server::Store::open(&backup_db).expect("open backup"));
    let backup_fixture = TestFixture {
        _directory: backup_dir,
        credentials_directory: fixture.credentials_directory.clone(),
        database_path: backup_db,
        ride_database_path: fixture.ride_database_path.clone(),
        state_path: fixture.state_path.clone(),
    };
    let mut restored_server = RunningServer::start(&backup_fixture, Some(TEST_TOKEN));
    restored_server.wait_ready(&client).await;

    let restored_csv = client
        .get(format!(
            "http://{}/v1/telemetry-csv/{id}",
            restored_server.address
        ))
        .header(HOST, RIDES_HOST)
        .bearer_auth(TEST_TOKEN)
        .send()
        .await
        .expect("restored fetch");
    assert_eq!(restored_csv.status(), StatusCode::OK);
    assert_eq!(restored_csv.text().await.expect("restored text"), large_csv);
}

#[tokio::test]
async fn telemetry_csv_fails_closed_when_env_token_is_unset() {
    let fixture = TestFixture::new();
    let client = client();
    let mut server = RunningServer::start(&fixture, None);
    server.wait_ready(&client).await;

    let no_auth = client
        .post(format!("http://{}/v1/telemetry-csv", server.address))
        .header(HOST, RIDES_HOST)
        .header("content-type", "text/csv")
        .body("a,b\n1,2\n")
        .send()
        .await
        .expect("no auth");
    assert_eq!(no_auth.status(), StatusCode::UNAUTHORIZED);

    let with_auth = client
        .post(format!("http://{}/v1/telemetry-csv", server.address))
        .header(HOST, RIDES_HOST)
        .bearer_auth(TEST_TOKEN)
        .header("content-type", "text/csv")
        .body("a,b\n1,2\n")
        .send()
        .await
        .expect("with auth");
    assert_eq!(with_auth.status(), StatusCode::SERVICE_UNAVAILABLE);
}
