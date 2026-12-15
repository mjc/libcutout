//! Serve complete demo snapshots. Only the updater contacts GitHub, never a visitor's request.
mod catalog;
use super::LIBRARY;
use axum::{
    body::Bytes,
    http::{StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use catalog::{CATALOG, HTML, VIEWER, file_list, mime};

use std::{collections::BTreeMap, time::Duration};
use tokio::sync::watch;

const HEAD: &str = "https://api.github.com/repos/mjc/libcutout/commits/main";
const RAW: &str = "https://raw.githubusercontent.com/mjc/libcutout";
const MAX_FILE: usize = 4 * 1024 * 1024;
const MAX_TOTAL: usize = 16 * 1024 * 1024;
const INTERVAL: Duration = Duration::from_secs(180);
const REVISION: &str = "x-cutout-demo-revision";

struct Snapshot {
    sha: String,
    viewer: Bytes,
    files: BTreeMap<String, Bytes>,
}

impl Snapshot {
    fn new(sha: &str, viewer: &str, files: BTreeMap<String, Bytes>) -> Self {
        Self {
            sha: sha.to_owned(),
            viewer: viewer
                .replace("/demo/catalog.js", &format!("/demo/v/{sha}/catalog.js"))
                .into(),
            files,
        }
    }

    fn bundled() -> Self {
        let assets: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/demo_files.rs"));
        let files = assets
            .iter()
            .map(|&(path, bytes)| (path.to_owned(), Bytes::from_static(bytes)))
            .collect();
        Self::new("bundled", LIBRARY, files)
    }

    fn response(&self, path: &str) -> Response {
        let bytes = if path == VIEWER {
            &self.viewer
        } else if let Some(bytes) = self.files.get(path) {
            bytes
        } else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let Some(kind) = mime(path) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        (
            [
                (header::CONTENT_TYPE.as_str(), kind),
                (REVISION, self.sha.as_str()),
            ],
            bytes.clone(),
        )
            .into_response()
    }
}

pub(super) struct Releases {
    current: Snapshot,
    previous: Option<Snapshot>,
}

impl Releases {
    pub(super) fn viewer(&self) -> Response {
        self.current.response(VIEWER)
    }

    pub(super) fn asset(&self, path: &str, query: Option<&str>) -> Response {
        let (snapshot, path) = if let Some(versioned) = path.strip_prefix("v/") {
            let Some((sha, name)) = versioned.split_once('/') else {
                return StatusCode::NOT_FOUND.into_response();
            };
            let Some(release) = std::iter::once(&self.current)
                .chain(&self.previous)
                .find(|s| s.sha == sha)
            else {
                return StatusCode::NOT_FOUND.into_response();
            };
            (release, name)
        } else {
            (&self.current, path)
        };
        if path == "cutout-site/index.html" {
            return Redirect::temporary(&format!("/?{}", query.unwrap_or_default()))
                .into_response();
        }
        snapshot.response(path)
    }
}

pub(super) type Library = watch::Receiver<Releases>;

pub(super) fn start() -> Library {
    let (tx, rx) = watch::channel(Releases {
        current: Snapshot::bundled(),
        previous: None,
    });
    if std::env::var("CUTOUT_DEMO_GITHUB_MAIN").as_deref() == Ok("1") {
        tokio::spawn(async move {
            let Ok(builder) = cutout_core::http::client_builder() else {
                tracing::warn!("Demo refresh could not initialize TLS");
                return;
            };
            let Ok(client) = builder
                .user_agent("cutout-server-demo")
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(15))
                .build()
            else {
                tracing::warn!("Demo refresh could not initialize HTTP");
                return;
            };
            loop {
                if let Err(error) = refresh(&client, &tx, HEAD, RAW).await {
                    tracing::warn!(%error,"Keeping current demo library");
                }
                tokio::select! {
                    () = tx.closed() => break,
                    () = tokio::time::sleep(INTERVAL) => {}
                }
            }
        });
    }
    rx
}

type Error = Box<dyn std::error::Error + Send + Sync>;

async fn download(request: reqwest::RequestBuilder, limit: usize) -> Result<Bytes, Error> {
    let mut response = request.send().await?.error_for_status()?;
    if response.status() != StatusCode::OK
        || response
            .content_length()
            .is_some_and(|len| len > limit as u64)
    {
        return Err("unexpected demo response status or length".into());
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if data.len() + chunk.len() > limit {
            return Err("demo response exceeds limit".into());
        }
        data.extend_from_slice(&chunk);
    }
    if data.is_empty() {
        return Err("empty demo file".into());
    }
    Ok(data.into())
}

async fn refresh(
    client: &reqwest::Client,
    tx: &watch::Sender<Releases>,
    head: &str,
    raw: &str,
) -> Result<(), Error> {
    let commit = download(
        client
            .get(head)
            .header(header::ACCEPT, "application/vnd.github.sha"),
        128,
    )
    .await?;
    let sha = std::str::from_utf8(&commit)?.trim();
    if sha.len() != 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid GitHub revision".into());
    }
    if tx.borrow().current.sha == sha {
        return Ok(());
    }
    let base = format!("{raw}/{sha}/docs/mockups");
    let catalog = download(client.get(format!("{base}/{CATALOG}")), 128 * 1024).await?;
    let paths = file_list(std::str::from_utf8(&catalog)?).ok_or("invalid demo catalog")?;
    let viewer = download(client.get(format!("{base}/{VIEWER}")), MAX_FILE).await?;
    let html = std::str::from_utf8(&viewer)?;
    if !html.contains("/demo/catalog.js") || !html.contains("<iframe") {
        return Err("invalid demo viewer".into());
    }
    let mut remaining = MAX_TOTAL - viewer.len() - catalog.len();
    let mut files = BTreeMap::new();
    for path in paths {
        let data = download(
            client.get(format!("{base}/{path}")),
            remaining.min(MAX_FILE),
        )
        .await?;
        if mime(&path) == Some(HTML) && !std::str::from_utf8(&data)?.contains("<html") {
            return Err("invalid demo HTML".into());
        }
        remaining -= data.len();
        files.insert(path, data);
    }
    files.insert(CATALOG.to_owned(), catalog);
    let next = Snapshot::new(sha, html, files);
    tx.send_modify(|state| {
        state.previous = Some(std::mem::replace(&mut state.current, next));
    });
    tracing::info!(sha, "Published demo library from GitHub main");
    Ok(())
}

#[cfg(test)]
mod tests;
