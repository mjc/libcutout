mod support;

use std::{net::SocketAddr, process::Command, time::Duration};

use reqwest::{Client, StatusCode, header::HOST};
use serde_json::Value;
use support::{MUSIC_HOST, RIDES_HOST, RunningServer, RuntimeFixture, SITE_HOST};
use tempfile::TempDir;

const TEST_TOKEN: &str = "telemetry-csv-test-token-9f8e7d6c5b4a";

fn start_server(fixture: &RuntimeFixture, token: Option<&str>) -> RunningServer {
    start_server_for_db(
        &fixture.database_path,
        &fixture.ride_database_path,
        &fixture.credentials_directory,
        &fixture.state_path,
        token,
    )
}

fn start_server_for_db(
    database_path: &std::path::Path,
    ride_database_path: &std::path::Path,
    credentials_directory: &std::path::Path,
    state_path: &std::path::Path,
    token: Option<&str>,
) -> RunningServer {
    let address = SocketAddr::from(([127, 0, 0, 1], support::reserve_port()));
    let mut command = support::runtime_server_command(
        address,
        database_path,
        Some(ride_database_path),
        credentials_directory,
        state_path,
    );
    if let Some(token) = token {
        command.env("CUTOUT_TELEMETRY_CSV_TOKEN", token);
    } else {
        command.env_remove("CUTOUT_TELEMETRY_CSV_TOKEN");
    }
    RunningServer::spawn(address, command)
}

fn client() -> Client {
    support::http_client_builder()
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
    let fixture = RuntimeFixture::new("spots.sqlite");
    let client = client();
    let mut server = start_server(&fixture, Some(TEST_TOKEN));
    server.wait_ready(&client, RIDES_HOST).await;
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
    let mut restarted = start_server(&fixture, Some(TEST_TOKEN));
    restarted.wait_ready(&client, RIDES_HOST).await;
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
    let mut restored_server = start_server_for_db(
        &backup_db,
        &fixture.ride_database_path,
        &fixture.credentials_directory,
        &fixture.state_path,
        Some(TEST_TOKEN),
    );
    restored_server.wait_ready(&client, RIDES_HOST).await;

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
    let fixture = RuntimeFixture::new("spots.sqlite");
    let client = client();
    let mut server = start_server(&fixture, None);
    server.wait_ready(&client, RIDES_HOST).await;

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
