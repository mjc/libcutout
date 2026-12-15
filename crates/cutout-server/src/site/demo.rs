//! Shared access to a fixed set of interactive examples on the website host.
use super::{Asset, serve};
use crate::{
    TrustedProxy,
    http::{constant_time_eq, deadline, registration::registration_source, sha256_bytes},
};
use axum::{
    Form, Router,
    extract::{ConnectInfo, DefaultBodyLimit, Extension, RawQuery, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::Instant;
use uuid::Uuid;

const SESSION_LIFETIME: Duration = Duration::from_hours(8);
const COOKIE: &str = "__Secure-cutout-demo";
const MAX_SESSIONS: usize = 1024;
const MAX_SOURCES: usize = 4096;
const LOGIN_PAGE: &str = include_str!("../../../../docs/mockups/cutout-site/demo/login.html");
const LIBRARY: &str = include_str!("../../../../docs/mockups/cutout-site/demo/index.html");

macro_rules! demo_asset {
    ($path:literal, $kind:literal) => {
        Asset {
            path: concat!("/demo/", $path),
            body: include_bytes!(concat!("../../../../docs/mockups/", $path)),
            content_type: concat!($kind, "; charset=utf-8"),
        }
    };
}

// Never expose the mockup directory as a static file tree. Only these live
// examples and their dependencies may be embedded by the library.
const FILES: &[Asset] = &[
    demo_asset!("catalog.js", "text/javascript"),
    demo_asset!("ride-cockpit/horizon-drive.html", "text/html"),
    demo_asset!("ride-cockpit/horizon-app.html", "text/html"),
    demo_asset!("watch/index.html", "text/html"),
    demo_asset!("charging-spots/index.html", "text/html"),
    demo_asset!("ride-competition/index.html", "text/html"),
    demo_asset!("ride-competition/refined.css", "text/css"),
    demo_asset!("cutout-site/testflight.html", "text/html"),
    demo_asset!("cutout-site/testflight.js", "text/javascript"),
    demo_asset!("cutout-site/testflight.css", "text/css"),
    demo_asset!("cutout-site/site.css", "text/css"),
    Asset {
        path: "/demo/cutout-site/assets/app-icon.png",
        body: include_bytes!("../../../../docs/mockups/cutout-site/assets/app-icon.png"),
        content_type: "image/png",
    },
];

struct Access {
    password_digest: [u8; 32],
    visitors: Mutex<Visitors>,
}

#[derive(Default)]
struct Visitors {
    sessions: HashMap<Uuid, Instant>,
    failures: HashMap<String, (Instant, u8)>,
}

impl Access {
    fn new(value: &str) -> Option<Self> {
        let password = value.trim_end_matches(['\n', '\r']);
        if !(12..=256).contains(&password.len())
            || password.trim() != password
            || password.chars().any(char::is_control)
        {
            return None;
        }
        Some(Self {
            password_digest: sha256_bytes(password.as_bytes()),
            visitors: Mutex::default(),
        })
    }

    fn sign_in(&self, source: &str, password: &str) -> Result<Uuid, StatusCode> {
        let mut visitors = self
            .visitors
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let now = Instant::now();
        visitors.failures.retain(|_, (expires, _)| *expires > now);
        if visitors.failures.len() >= MAX_SOURCES && !visitors.failures.contains_key(source) {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        let (_, count) = visitors
            .failures
            .entry(source.to_owned())
            .or_insert((now + Duration::from_secs(60), 0));
        if *count >= 8 {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        if !constant_time_eq(&self.password_digest, &sha256_bytes(password.as_bytes())) {
            *count += 1;
            return Err(StatusCode::UNAUTHORIZED);
        }
        visitors.failures.remove(source);
        visitors.sessions.retain(|_, expires| *expires > now);
        if visitors.sessions.len() >= MAX_SESSIONS {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        let session = Uuid::new_v4();
        visitors.sessions.insert(session, now + SESSION_LIFETIME);
        Ok(session)
    }

    fn signed_in(&self, headers: &HeaderMap) -> bool {
        let Some(id) = session_id(headers) else {
            return false;
        };
        self.visitors.lock().is_ok_and(|v| {
            v.sessions
                .get(&id)
                .is_some_and(|expires| *expires > Instant::now())
        })
    }
}

fn session_id(headers: &HeaderMap) -> Option<Uuid> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| {
            if key == COOKIE {
                Uuid::try_parse(value).ok()
            } else {
                None
            }
        })
}

pub(super) fn router() -> Router {
    let Some(directory) = std::env::var_os("CREDENTIALS_DIRECTORY").filter(|v| !v.is_empty())
    else {
        return Router::new();
    };
    let path = PathBuf::from(directory).join("demo-password");
    match std::fs::read_to_string(path) {
        Ok(value) => {
            if let Some(access) = Access::new(&value) {
                return routes(Arc::new(access));
            }
            tracing::warn!("Invalid demo-password credential. Demo library disabled.");
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => tracing::warn!("Cannot read demo-password credential. Demo library disabled."),
    }
    Router::new()
}

fn routes(access: Arc<Access>) -> Router {
    let mut protected = Router::new();
    for &asset in FILES {
        protected = protected.route(asset.path, get(move || async move { serve(asset) }));
    }
    // Preserve the public page and language selected in the simulated signup.
    let protected = protected
        .route(
            "/demo/cutout-site/index.html",
            get(|RawQuery(query): RawQuery| async move {
                Redirect::temporary(&format!("/?{}", query.unwrap_or_default()))
            }),
        )
        .route_layer(middleware::from_fn_with_state(
            access.clone(),
            require_access,
        ));
    Router::new()
        .route("/demo", get(index).post(login))
        .route("/demo/", get(|| async { Redirect::temporary("/demo") }))
        .route("/demo/logout", post(logout))
        .merge(protected)
        .layer(DefaultBodyLimit::max(2048))
        .layer(middleware::from_fn(deadline))
        .layer(middleware::from_fn(private_response))
        .with_state(access)
}

async fn private_response(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(
        "default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-src 'self'; frame-ancestors 'self'; form-action 'self'; base-uri 'none'"
    ));
    response
}

async fn require_access(
    State(access): State<Arc<Access>>,
    request: Request,
    next: Next,
) -> Response {
    if access.signed_in(request.headers()) {
        next.run(request).await
    } else {
        (StatusCode::UNAUTHORIZED, Html(r#"<p style="color-scheme:dark;font:16px system-ui"><a href="/demo" target="_top">Sign in to view CutOut demos</a></p>"#)).into_response()
    }
}

async fn index(State(access): State<Arc<Access>>, headers: HeaderMap) -> Html<&'static str> {
    Html(if access.signed_in(&headers) {
        LIBRARY
    } else {
        LOGIN_PAGE
    })
}

#[derive(serde::Deserialize)]
struct Login {
    password: String,
}

async fn login(
    State(access): State<Arc<Access>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    proxy: Option<Extension<TrustedProxy>>,
    headers: HeaderMap,
    Form(form): Form<Login>,
) -> Response {
    let Ok(source) = registration_source(peer.ip(), proxy.map(|p| p.0), &headers) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match access.sign_in(&crate::signup::source_key(source), &form.password) {
        Ok(session) => session_redirect(&session.to_string(), SESSION_LIFETIME.as_secs()),
        Err(status) => {
            let message = match status {
                StatusCode::UNAUTHORIZED => "That password didn’t match. Try again.",
                StatusCode::TOO_MANY_REQUESTS => "Too many attempts. Try again in a minute.",
                _ => "The demos are temporarily unavailable. Please try again later.",
            };
            (status, Html(LOGIN_PAGE.replace("<!-- error -->", message))).into_response()
        }
    }
}

async fn logout(State(access): State<Arc<Access>>, headers: HeaderMap) -> Response {
    if let Some(id) = session_id(&headers)
        && let Ok(mut visitors) = access.visitors.lock()
    {
        visitors.sessions.remove(&id);
    }
    session_redirect("", 0)
}

fn session_redirect(value: &str, seconds: u64) -> Response {
    let cookie =
        format!("{COOKIE}={value}; Path=/demo; Secure; HttpOnly; SameSite=Lax; Max-Age={seconds}");
    ([(header::SET_COOKIE, cookie)], Redirect::to("/demo")).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn sessions_and_attempt_limits_expire_independently() {
        let password = "demo fixture password";
        for invalid in ["", "   ", "too short", "multiple\nlines here"] {
            assert!(Access::new(invalid).is_none());
        }
        let access = Access::new(password).expect("fixture access");
        let visitor = "192.0.2.1";
        for _ in 0..8 {
            assert_eq!(
                access.sign_in(visitor, "incorrect"),
                Err(StatusCode::UNAUTHORIZED)
            );
        }
        assert_eq!(
            access.sign_in(visitor, password),
            Err(StatusCode::TOO_MANY_REQUESTS)
        );
        assert!(access.sign_in("192.0.2.2", password).is_ok());
        tokio::time::advance(Duration::from_secs(61)).await;
        let session = access.sign_in(visitor, password).expect("signed in");
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            format!("language=en; {COOKIE}={session}")
                .parse()
                .expect("cookie"),
        );
        assert!(access.signed_in(&headers));
        tokio::time::advance(SESSION_LIFETIME).await;
        assert!(!access.signed_in(&headers));
    }
}
