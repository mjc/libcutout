//! Authenticated telemetry CSV drop receiver and readback endpoints.

use crate::{
    Error, Store,
    store::telemetry_csv::{
        MAX_TELEMETRY_CSV_BYTES, TelemetryCsvId, TelemetryCsvMetadata, TelemetryCsvRecord,
        TelemetryCsvTarget,
    },
};
use axum::{
    Json, Router,
    body::{Body, HttpBody},
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fmt, future::poll_fn, pin::Pin, time::Duration};

pub(crate) const TOKEN_ENV: &str = "CUTOUT_TELEMETRY_CSV_TOKEN";
const DEFAULT_LIST_LIMIT: u32 = 20;
const MAX_LIST_LIMIT: u32 = 100;

#[derive(Clone)]
pub(crate) struct TelemetryCsvAuth {
    expected_sha256: Option<[u8; 32]>,
}

impl fmt::Debug for TelemetryCsvAuth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TelemetryCsvAuth")
            .field("configured", &self.expected_sha256.is_some())
            .finish()
    }
}

impl TelemetryCsvAuth {
    pub(crate) fn from_env() -> Self {
        let token = std::env::var(TOKEN_ENV).ok();
        match token.as_deref().and_then(Self::from_token) {
            Some(auth) => auth,
            None => Self {
                expected_sha256: None,
            },
        }
    }

    pub(crate) fn from_token(token: &str) -> Option<Self> {
        if token.is_empty()
            || token.len() > 4096
            || !token.bytes().all(|byte| (33..=126).contains(&byte))
        {
            return None;
        }
        Some(Self {
            expected_sha256: Some(sha256_bytes(token.as_bytes())),
        })
    }

    fn verify(&self, headers: &HeaderMap) -> Result<(), Error> {
        let mut auth_headers = headers.get_all(header::AUTHORIZATION).iter();
        let value = auth_headers
            .next()
            .ok_or(Error::Unauthorized)?
            .to_str()
            .map_err(|_| Error::Unauthorized)?;
        if auth_headers.next().is_some() {
            return Err(Error::Unauthorized);
        }
        let presented = value
            .strip_prefix("Bearer ")
            .filter(|token| !token.is_empty())
            .ok_or(Error::Unauthorized)?;
        let Some(expected) = self.expected_sha256 else {
            return Err(Error::Unavailable);
        };
        let actual = sha256_bytes(presented.as_bytes());
        if !constant_time_eq(&expected, &actual) {
            return Err(Error::Unauthorized);
        }
        Ok(())
    }
}

#[derive(Clone)]
struct TelemetryState {
    store: Store,
    auth: TelemetryCsvAuth,
}

enum TelemetryError {
    Server(Error),
    UnsupportedMediaType,
}

impl From<Error> for TelemetryError {
    fn from(error: Error) -> Self {
        Self::Server(error)
    }
}

impl IntoResponse for TelemetryError {
    fn into_response(self) -> Response {
        match self {
            Self::Server(error) => error.into_response(),
            Self::UnsupportedMediaType => {
                #[derive(Serialize)]
                struct Body {
                    error: &'static str,
                }
                (
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    Json(Body {
                        error: "unsupported_media_type",
                    }),
                )
                    .into_response()
            }
        }
    }
}

pub(super) fn router(store: Store, auth: TelemetryCsvAuth) -> Router {
    Router::new()
        .route("/v1/telemetry-csv", get(list).post(upload))
        .route("/v1/telemetry-csv/latest", get(fetch_latest))
        .route("/v1/telemetry-csv/{id}", get(fetch_by_id))
        .layer(DefaultBodyLimit::max(MAX_TELEMETRY_CSV_BYTES))
        .layer(axum::middleware::from_fn(deadline))
        .with_state(TelemetryState { store, auth })
}

async fn deadline(request: Request, next: axum::middleware::Next) -> Response {
    let mut response = match tokio::time::timeout(Duration::from_secs(60), next.run(request)).await
    {
        Ok(response) => response,
        Err(_) => Error::Unavailable.into_response(),
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct UploadQuery {
    note: Option<String>,
    source: Option<String>,
    board: Option<String>,
    config_crc: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListQuery {
    limit: Option<u32>,
}

#[derive(Serialize)]
struct TelemetryCsvList {
    uploads: Vec<TelemetryCsvRecord>,
}

async fn upload(
    State(state): State<TelemetryState>,
    headers: HeaderMap,
    query: Result<Query<UploadQuery>, axum::extract::rejection::QueryRejection>,
    mut body: Body,
) -> Result<(StatusCode, Json<TelemetryCsvRecord>), TelemetryError> {
    state.auth.verify(&headers)?;
    validate_content_type(&headers)?;
    let query = query.map_err(|_| Error::Invalid)?.0;
    let metadata = extract_metadata(query, &headers)?;
    let declared_length = validate_content_length(&headers)?;

    let initial_capacity = declared_length
        .and_then(|len| usize::try_from(len).ok())
        .map_or(0, |len| len.min(64 * 1024));
    let mut payload = Vec::with_capacity(initial_capacity);

    while let Some(frame) = tokio::time::timeout(
        Duration::from_secs(15),
        poll_fn(|context| Pin::new(&mut body).poll_frame(context)),
    )
    .await
    .map_err(|_| Error::Unavailable)?
    {
        let frame = frame.map_err(|_| Error::Invalid)?;
        if let Ok(data) = frame.into_data() {
            let next_len = payload
                .len()
                .checked_add(data.len())
                .ok_or(Error::CaptureTooLarge)?;
            if next_len > MAX_TELEMETRY_CSV_BYTES {
                return Err(Error::CaptureTooLarge.into());
            }
            payload.extend_from_slice(&data);
        }
    }

    if payload.is_empty() {
        return Err(Error::Invalid.into());
    }
    let text = std::str::from_utf8(&payload).map_err(|_| Error::Invalid)?;
    if text.contains('\0') {
        return Err(Error::Invalid.into());
    }
    let rows = u64::try_from(text.lines().filter(|line| !line.trim().is_empty()).count())
        .map_err(|_| Error::Invalid)?;
    if rows == 0 {
        return Err(Error::Invalid.into());
    }

    let record = state
        .store
        .insert_telemetry_csv(payload, rows, metadata)
        .await?;
    Ok((StatusCode::CREATED, Json(record)))
}

async fn list(
    State(state): State<TelemetryState>,
    headers: HeaderMap,
    query: Result<Query<ListQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<Json<TelemetryCsvList>, TelemetryError> {
    state.auth.verify(&headers)?;
    let query = query.map_err(|_| Error::Invalid)?.0;
    let limit = query.limit.unwrap_or(DEFAULT_LIST_LIMIT);
    if !(1..=MAX_LIST_LIMIT).contains(&limit) {
        return Err(Error::Invalid.into());
    }
    let uploads = state.store.list_telemetry_csv(limit).await?;
    Ok(Json(TelemetryCsvList { uploads }))
}

async fn fetch_latest(
    State(state): State<TelemetryState>,
    headers: HeaderMap,
) -> Result<Response, TelemetryError> {
    state.auth.verify(&headers)?;
    let (record, bytes) = state
        .store
        .fetch_telemetry_csv(TelemetryCsvTarget::Latest)
        .await?;
    csv_response(&record, bytes)
}

async fn fetch_by_id(
    State(state): State<TelemetryState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, TelemetryError> {
    state.auth.verify(&headers)?;
    let id = TelemetryCsvId::parse(&id)?;
    let (record, bytes) = state
        .store
        .fetch_telemetry_csv(TelemetryCsvTarget::Id(id))
        .await?;
    csv_response(&record, bytes)
}

fn csv_response(record: &TelemetryCsvRecord, bytes: Vec<u8>) -> Result<Response, TelemetryError> {
    let disposition = HeaderValue::from_str(&format!(
        "attachment; filename=\"telemetry-{}.csv\"",
        record.id
    ))
    .map_err(|_| Error::Unavailable)?;
    let id_header = HeaderValue::from_str(&record.id).map_err(|_| Error::Unavailable)?;
    let received_header =
        HeaderValue::from_str(&record.received_at).map_err(|_| Error::Unavailable)?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            ),
            (header::CONTENT_DISPOSITION, disposition),
            (header::HeaderName::from_static("x-telemetry-id"), id_header),
            (
                header::HeaderName::from_static("x-telemetry-received-at"),
                received_header,
            ),
        ],
        bytes,
    )
        .into_response())
}

fn validate_content_type(headers: &HeaderMap) -> Result<(), TelemetryError> {
    let mut values = headers.get_all(header::CONTENT_TYPE).iter();
    let raw = values
        .next()
        .ok_or(TelemetryError::UnsupportedMediaType)?
        .to_str()
        .map_err(|_| TelemetryError::UnsupportedMediaType)?;
    if values.next().is_some() {
        return Err(TelemetryError::UnsupportedMediaType);
    }
    let mut parts = raw.split(';');
    let media_type = parts.next().unwrap_or_default().trim();
    if !media_type.eq_ignore_ascii_case("text/csv")
        && !media_type.eq_ignore_ascii_case("text/plain")
    {
        return Err(TelemetryError::UnsupportedMediaType);
    }
    for param in parts {
        let param = param.trim();
        if param.is_empty() {
            continue;
        }
        if let Some((key, value)) = param.split_once('=')
            && key.trim().eq_ignore_ascii_case("charset")
        {
            let charset = value.trim().trim_matches('"');
            if !charset.eq_ignore_ascii_case("utf-8") && !charset.eq_ignore_ascii_case("utf8") {
                return Err(TelemetryError::UnsupportedMediaType);
            }
        }
    }
    Ok(())
}

fn validate_content_length(headers: &HeaderMap) -> Result<Option<u64>, Error> {
    let mut values = headers.get_all(header::CONTENT_LENGTH).iter();
    let Some(first) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(Error::Invalid);
    }
    let length: u64 = first
        .to_str()
        .map_err(|_| Error::Invalid)?
        .trim()
        .parse()
        .map_err(|_| Error::Invalid)?;
    if length == 0 {
        return Err(Error::Invalid);
    }
    let max_bytes = u64::try_from(MAX_TELEMETRY_CSV_BYTES).map_err(|_| Error::Unavailable)?;
    if length > max_bytes {
        return Err(Error::CaptureTooLarge);
    }
    Ok(Some(length))
}

fn extract_metadata(
    query: UploadQuery,
    headers: &HeaderMap,
) -> Result<TelemetryCsvMetadata, Error> {
    let note = merge_field(query.note, headers, "x-ride-note")?;
    let source = merge_field(query.source, headers, "x-telemetry-source")?;
    let board = merge_field(query.board, headers, "x-board")?;
    let config_crc = merge_field(query.config_crc, headers, "x-config-crc")?;
    TelemetryCsvMetadata::validate(note, source, board, config_crc)
}

fn merge_field(
    query_value: Option<String>,
    headers: &HeaderMap,
    header_name: &str,
) -> Result<Option<String>, Error> {
    let query_value = query_value.and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    });
    let mut header_values = headers.get_all(header_name).iter();
    let header_value = match header_values.next() {
        Some(value) => {
            if header_values.next().is_some() {
                return Err(Error::Invalid);
            }
            let text = value.to_str().map_err(|_| Error::Invalid)?.trim();
            (!text.is_empty()).then(|| text.to_owned())
        }
        None => None,
    };
    match (query_value, header_value) {
        (Some(query_val), Some(header_val)) if query_val != header_val => Err(Error::Invalid),
        (Some(query_val), _) => Ok(Some(query_val)),
        (None, header_val) => Ok(header_val),
    }
}

fn sha256_bytes(value: &[u8]) -> [u8; 32] {
    Sha256::digest(value).into()
}

fn constant_time_eq(left: &[u8; 32], right: &[u8; 32]) -> bool {
    let mut diff = 0_u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= std::hint::black_box(a ^ b);
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;

    fn test_app(store: Store, token: Option<&str>) -> Router {
        let auth = match token {
            Some(token) => TelemetryCsvAuth::from_token(token).expect("valid test token"),
            None => TelemetryCsvAuth {
                expected_sha256: None,
            },
        };
        router(store, auth)
    }

    #[test]
    fn debug_representation_never_exposes_token() {
        let secret = "super-secret-ingest-token-value-123456";
        let auth = TelemetryCsvAuth::from_token(secret).expect("auth");
        let debug = format!("{auth:?}");
        assert!(!debug.contains(secret));
        assert!(debug.contains("configured: true"));
    }

    #[tokio::test]
    async fn unconfigured_or_bad_auth_always_fails_closed() {
        let directory = tempfile::TempDir::new().expect("tempdir");
        let store = Store::open(&directory.path().join("server.sqlite")).expect("store");

        let unconfigured = test_app(store.clone(), None);
        let no_auth = unconfigured
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/telemetry-csv")
                    .header(header::CONTENT_TYPE, "text/csv")
                    .body(Body::from("t,erpm\n0,1\n"))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(no_auth.status(), StatusCode::UNAUTHORIZED);

        let with_auth_unconfigured = unconfigured
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/telemetry-csv")
                    .header(header::AUTHORIZATION, "Bearer any-token")
                    .header(header::CONTENT_TYPE, "text/csv")
                    .body(Body::from("t,erpm\n0,1\n"))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(
            with_auth_unconfigured.status(),
            StatusCode::SERVICE_UNAVAILABLE
        );

        let configured = test_app(store, Some("expected-secret-token"));
        for auth_header in [
            None,
            Some("Basic abc"),
            Some("Bearer "),
            Some("Bearer wrong"),
        ] {
            let mut builder = Request::builder().method("GET").uri("/v1/telemetry-csv");
            if let Some(value) = auth_header {
                builder = builder.header(header::AUTHORIZATION, value);
            }
            let response = configured
                .clone()
                .oneshot(builder.body(Body::empty()).expect("request"))
                .await
                .expect("response");
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }
    }

    async fn send_request(app: &Router, request: Request) -> Response {
        app.clone().oneshot(request).await.expect("response")
    }

    async fn get_authed(app: &Router, token: &str, uri: &str) -> Response {
        send_request(
            app,
            Request::builder()
                .method("GET")
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .expect("request"),
        )
        .await
    }

    async fn read_json(response: Response) -> serde_json::Value {
        serde_json::from_slice(
            &axum::body::to_bytes(response.into_body(), 10_000)
                .await
                .expect("body"),
        )
        .expect("json")
    }

    #[tokio::test]
    async fn upload_list_and_readback_work_for_query_and_header_metadata() {
        let directory = tempfile::TempDir::new().expect("tempdir");
        let store = Store::open(&directory.path().join("server.sqlite")).expect("store");
        let token = "test-ingest-token-0123456789";
        let app = test_app(store, Some(token));

        let csv_one = "t_ms,erpm,duty\r\n0,100,0.10\r\n100,200,0.20\r\n";
        let res_one = send_request(
            &app,
            Request::builder()
                .method("POST")
                .uri("/v1/telemetry-csv?note=park%20run&board=float-out-boy")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "text/csv; charset=UTF-8")
                .header("x-telemetry-source", "trail-feel-qml")
                .header("x-config-crc", "0x1a2b3c4d")
                .body(Body::from(csv_one))
                .expect("request"),
        )
        .await;
        assert_eq!(res_one.status(), StatusCode::CREATED);
        assert_eq!(res_one.headers()[header::CACHE_CONTROL], "no-store");
        let receipt_one = read_json(res_one).await;
        assert_eq!(receipt_one["bytes"], csv_one.len());
        assert_eq!(receipt_one["rows"], 3);
        assert_eq!(receipt_one["note"], "park run");
        assert_eq!(receipt_one["source"], "trail-feel-qml");
        assert_eq!(receipt_one["board"], "float-out-boy");
        assert_eq!(receipt_one["config_crc"], "0x1a2b3c4d");
        let id_one = receipt_one["id"].as_str().expect("id").to_owned();

        let csv_two = "t_ms,erpm\n0,500\n";
        let res_two = send_request(
            &app,
            Request::builder()
                .method("POST")
                .uri("/v1/telemetry-csv")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "text/plain")
                .header("x-ride-note", "second")
                .body(Body::from(csv_two))
                .expect("request"),
        )
        .await;
        assert_eq!(res_two.status(), StatusCode::CREATED);
        let id_two = read_json(res_two).await["id"]
            .as_str()
            .expect("id")
            .to_owned();

        let list_res = get_authed(&app, token, "/v1/telemetry-csv?limit=1").await;
        assert_eq!(list_res.status(), StatusCode::OK);
        let list_json = read_json(list_res).await;
        assert_eq!(list_json["uploads"].as_array().expect("array").len(), 1);
        assert_eq!(list_json["uploads"][0]["id"], id_two);

        let latest_res = get_authed(&app, token, "/v1/telemetry-csv/latest").await;
        assert_eq!(latest_res.status(), StatusCode::OK);
        assert_eq!(
            latest_res.headers()[header::CONTENT_TYPE],
            "text/csv; charset=utf-8"
        );
        assert_eq!(latest_res.headers()["x-telemetry-id"], id_two.as_str());
        assert_eq!(
            axum::body::to_bytes(latest_res.into_body(), 10_000)
                .await
                .expect("body")
                .as_ref(),
            csv_two.as_bytes()
        );

        let by_id_res = get_authed(&app, token, &format!("/v1/telemetry-csv/{id_one}")).await;
        assert_eq!(by_id_res.status(), StatusCode::OK);
        assert_eq!(
            axum::body::to_bytes(by_id_res.into_body(), 10_000)
                .await
                .expect("body")
                .as_ref(),
            csv_one.as_bytes()
        );
    }

    #[tokio::test]
    async fn upload_rejects_empty_oversized_wrong_type_and_bad_metadata() {
        let directory = tempfile::TempDir::new().expect("tempdir");
        let store = Store::open(&directory.path().join("server.sqlite")).expect("store");
        let token = "test-ingest-token-0123456789";
        let app = test_app(store, Some(token));

        let wrong_type = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/telemetry-csv")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("a,b\n1,2\n"))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(wrong_type.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

        for empty in ["", "   \r\n  "] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/v1/telemetry-csv")
                        .header(header::AUTHORIZATION, format!("Bearer {token}"))
                        .header(header::CONTENT_TYPE, "text/csv")
                        .body(Body::from(empty))
                        .expect("request"),
                )
                .await
                .expect("response");
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        let oversized = vec![b'a'; MAX_TELEMETRY_CSV_BYTES + 1];
        let oversized_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/telemetry-csv")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "text/csv")
                    .body(Body::from(oversized))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(oversized_res.status(), StatusCode::PAYLOAD_TOO_LARGE);

        let conflict_meta = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/telemetry-csv?note=from-query")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "text/csv")
                    .header("x-ride-note", "from-header")
                    .body(Body::from("a,b\n1,2\n"))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(conflict_meta.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}
