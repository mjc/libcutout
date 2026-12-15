mod demo;

use axum::{
    Router,
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
    routing::get,
};

#[derive(Clone, Copy)]
struct Asset {
    path: &'static str,
    body: &'static [u8],
    content_type: &'static str,
}

macro_rules! product_screen {
    ($name:literal) => {
        Asset {
            path: concat!("/assets/screens/", $name, ".jpg"),
            body: include_bytes!(concat!(
                "../../../docs/mockups/cutout-site/assets/screens/",
                $name,
                ".jpg"
            )),
            content_type: "image/jpeg",
        }
    };
}

const ASSETS: &[Asset] = &[
    product_screen!("euc"),
    product_screen!("onewheel"),
    product_screen!("eskate"),
    product_screen!("scooter"),
    product_screen!("ebike"),
    product_screen!("emoto"),
    product_screen!("map"),
    product_screen!("charging"),
    product_screen!("tune"),
    product_screen!("pack"),
    product_screen!("lighting"),
    product_screen!("camera"),
    product_screen!("detail"),
    product_screen!("community"),
    product_screen!("music"),
    product_screen!("groups"),
    product_screen!("progress"),
    product_screen!("reputation"),
    Asset {
        path: "/",
        body: include_bytes!("../../../docs/mockups/cutout-site/index.html"),
        content_type: "text/html; charset=utf-8",
    },
    Asset {
        path: "/site.css",
        body: include_bytes!("../../../docs/mockups/cutout-site/site.css"),
        content_type: "text/css; charset=utf-8",
    },
    Asset {
        path: "/site.js",
        body: include_bytes!("../../../docs/mockups/cutout-site/site.js"),
        content_type: "text/javascript; charset=utf-8",
    },
    Asset {
        path: "/signup-contract.js",
        body: include_bytes!("../../../docs/mockups/cutout-site/signup-contract.js"),
        content_type: "text/javascript; charset=utf-8",
    },
    Asset {
        path: "/assets/app-icon.png",
        body: include_bytes!("../../../docs/mockups/cutout-site/assets/app-icon.png"),
        content_type: "image/png",
    },
    Asset {
        path: "/assets/screenshots/en/euc-main.png",
        body: include_bytes!(
            "../../../docs/mockups/cutout-site/assets/screenshots/en/euc-main.png"
        ),
        content_type: "image/png",
    },
    Asset {
        path: "/assets/screenshots/en/ride-tracking.png",
        body: include_bytes!(
            "../../../docs/mockups/cutout-site/assets/screenshots/en/ride-tracking.png"
        ),
        content_type: "image/png",
    },
    Asset {
        path: "/assets/screenshots/en/ride-music-history.png",
        body: include_bytes!(
            "../../../docs/mockups/cutout-site/assets/screenshots/en/ride-music-history.png"
        ),
        content_type: "image/png",
    },
    Asset {
        path: "/assets/screenshots/en/charging-map.png",
        body: include_bytes!(
            "../../../docs/mockups/cutout-site/assets/screenshots/en/charging-map.png"
        ),
        content_type: "image/png",
    },
    Asset {
        path: "/assets/screenshots/en/tune.png",
        body: include_bytes!("../../../docs/mockups/cutout-site/assets/screenshots/en/tune.png"),
        content_type: "image/png",
    },
    Asset {
        path: "/assets/screenshots/en/rgb.jpg",
        body: include_bytes!("../../../docs/mockups/cutout-site/assets/screenshots/en/rgb.jpg"),
        content_type: "image/jpeg",
    },
    Asset {
        path: "/locales/en.json",
        body: include_bytes!("../../../docs/mockups/cutout-site/locales/en.json"),
        content_type: "application/json; charset=utf-8",
    },
    Asset {
        path: "/locales/es.json",
        body: include_bytes!("../../../docs/mockups/cutout-site/locales/es.json"),
        content_type: "application/json; charset=utf-8",
    },
];

pub(crate) fn router() -> Router {
    let mut router = Router::new();
    for asset in ASSETS {
        let asset = *asset;
        // Keep shared links from the original website working.
        if let Some(image) = asset.path.strip_prefix("/assets/screens/") {
            router = router.route(
                &format!("/assets/horizon/{image}"),
                get(move || async move { serve(asset) }),
            );
        }
        router = router.route(asset.path, get(move || async move { serve(asset) }));
    }
    router.merge(demo::router())
}

fn serve(asset: Asset) -> Response {
    let mut response = asset.body.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(asset.content_type),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
