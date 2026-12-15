//! The build and the GitHub updater share a single manifest and path policy.
use serde::Deserialize;
use std::collections::BTreeSet;

pub(super) const VIEWER: &str = "cutout-site/demo/index.html";
pub(super) const CATALOG: &str = "catalog.js";
pub(super) const HTML: &str = "text/html; charset=utf-8";

type Collection = (String, String, Vec<(String, String)>);

#[derive(Deserialize)]
struct Catalog {
    collections: Vec<Collection>,
    assets: Vec<String>,
}

pub(super) fn mime(path: &str) -> Option<&'static str> {
    match path.rsplit_once('.')?.1 {
        "html" => Some(HTML),
        "js" => Some("text/javascript; charset=utf-8"),
        "css" => Some("text/css; charset=utf-8"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        "json" => Some("application/json"),
        _ => None,
    }
}

// A JSON literal keeps file:// previews working without evaluating repository JS on the server.
pub(super) fn file_list(source: &str) -> Option<BTreeSet<String>> {
    let json = source
        .trim()
        .strip_prefix("const demoCatalog = ")?
        .strip_suffix(';')?;
    let catalog: Catalog = serde_json::from_str(json).ok()?;
    if catalog.collections.is_empty() {
        return None;
    }
    let mut files: BTreeSet<_> = catalog.assets.into_iter().collect();
    for (title, _, entries) in catalog.collections {
        if title.trim().is_empty() || entries.is_empty() {
            return None;
        }
        for (label, url) in entries {
            let path = url.split(['?', '#']).next()?;
            if label.trim().is_empty() || mime(path) != Some(HTML) {
                return None;
            }
            files.insert(path.to_owned());
        }
    }
    if files.len() > 64
        || files.iter().any(|path| {
            path.len() > 240
                || [CATALOG, VIEWER, "cutout-site/demo/login.html"].contains(&path.as_str())
                || mime(path).is_none()
                || path.split('/').any(|part| {
                    part.is_empty()
                        || part.starts_with('.')
                        || !part
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
                })
        })
    {
        return None;
    }
    Some(files)
}
