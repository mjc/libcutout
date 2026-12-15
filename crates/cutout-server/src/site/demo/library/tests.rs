use super::*;
use axum::{Router, extract::Path, routing::get};
use std::collections::BTreeSet;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const FIRST: &str = "1111111111111111111111111111111111111111";
const SECOND: &str = "2222222222222222222222222222222222222222";
const SOURCE: &str = r#"const demoCatalog = {"collections":[["New","Try it",[["One","new/index.html?test=1#one"],["Two","new/index.html#two"]]]],"assets":["new/theme.css"]};"#;

#[test]
fn only_explicit_demo_files_are_included() {
    assert_eq!(
        file_list(SOURCE),
        Some(BTreeSet::from([
            "new/index.html".into(),
            "new/theme.css".into()
        ]))
    );
    for invalid in [
        "/a.html",
        "../secret.html",
        "https://invalid.example/a.html",
        "dir%2Fname.html",
        "cutout-site/demo/login.html",
        "asset.zip",
        "foo//x.html",
    ] {
        assert!(
            file_list(&SOURCE.replace("new/index.html", invalid)).is_none(),
            "{invalid}"
        );
    }
    assert!(file_list("const demoCatalog = {};").is_none());
    assert!(file_list(&format!("{SOURCE} window.alert('bad');")).is_none());
    let snapshot = Snapshot::bundled();
    let manifest = std::str::from_utf8(&snapshot.files[CATALOG]).expect("catalog UTF-8");
    for path in file_list(manifest).expect("bundled catalog") {
        assert!(
            snapshot.files.contains_key(&path),
            "missing bundled demo {path}"
        );
    }
}

#[tokio::test]
async fn only_complete_commits_replace_the_library_and_open_tabs_keep_their_assets() {
    let step = Arc::new(AtomicUsize::new(0));
    let current = step.clone();
    let progress = step.clone();
    let mock = Router::new()
        .route(
            "/main",
            get(move || async move {
                if current.load(Ordering::SeqCst) == 0 {
                    FIRST
                } else {
                    SECOND
                }
            }),
        )
        .route(
            "/{sha}/docs/mockups/{*file}",
            get(
                move |Path((sha, file)): Path<(String, String)>| async move {
                    match file.as_str() {
                        CATALOG => SOURCE.into_response(),
                        VIEWER => LIBRARY.into_response(),
                        "new/index.html" => format!("<html>{sha}</html>").into_response(),
                        "new/theme.css" if progress.load(Ordering::SeqCst) != 1 => {
                            "body{}".into_response()
                        }
                        _ => StatusCode::NOT_FOUND.into_response(),
                    }
                },
            ),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("local mock");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let task = tokio::spawn(async move { axum::serve(listener, mock).await.expect("mock server") });
    let client = cutout_core::http::client_builder()
        .expect("TLS")
        .no_proxy()
        .build()
        .expect("client");
    let (tx, rx) = watch::channel(Releases {
        current: Snapshot::bundled(),
        previous: None,
    });
    let head = format!("{base}/main");
    refresh(&client, &tx, &head, &base)
        .await
        .expect("first commit");
    assert_eq!(rx.borrow().viewer().headers()[REVISION], FIRST);
    assert!(
        rx.borrow()
            .current
            .viewer
            .windows(FIRST.len())
            .any(|bytes| bytes == FIRST.as_bytes())
    );
    step.store(1, Ordering::SeqCst);
    assert!(refresh(&client, &tx, &head, &base).await.is_err());
    assert_eq!(rx.borrow().current.sha, FIRST);
    step.store(2, Ordering::SeqCst);
    refresh(&client, &tx, &head, &base).await.expect("retry");
    assert_eq!(
        rx.borrow().asset("new/index.html", None).headers()[REVISION],
        SECOND
    );
    let prior = rx
        .borrow()
        .asset(&format!("v/{FIRST}/new/index.html"), None);
    assert_eq!(prior.headers()[REVISION], FIRST);
    assert_eq!(
        axum::body::to_bytes(prior.into_body(), 128)
            .await
            .expect("pinned bytes"),
        format!("<html>{FIRST}</html>")
    );
    assert_eq!(
        rx.borrow().asset("watch/index.html", None).status(),
        StatusCode::NOT_FOUND
    );
    assert!(download(client.get(head), 2).await.is_err());
    task.abort();
}
