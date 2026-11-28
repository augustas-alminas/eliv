#[cfg(has_embedded_ui)]
use axum::body::Body;
#[cfg(has_embedded_ui)]
use axum::http::{StatusCode, header};
use axum::http::Uri;
use axum::response::{Html, IntoResponse, Response};

const MISSING_UI_HTML: &str = "<!doctype html><html><body style='font-family:sans-serif;background:#151418;color:#f4f2fa;padding:32px'><h1>eliv daemon running</h1><p>Build the frontend with <code>pnpm --dir web run build</code> (then rebuild <code>eliv</code> to embed it) or pass <code>--ui-dir &lt;path&gt;</code>.</p></body></html>";

#[cfg(has_embedded_ui)]
#[derive(rust_embed::Embed)]
#[folder = "../../web/apps/eliv-web/dist"]
struct EmbeddedAssets;

pub fn is_available() -> bool {
    cfg!(has_embedded_ui)
}

#[cfg(has_embedded_ui)]
pub async fn fallback_handler(uri: Uri) -> Response {
    let raw = uri.path().trim_start_matches('/');
    let target = if raw.is_empty() { "index.html" } else { raw };

    if let Some(asset) = EmbeddedAssets::get(target) {
        return asset_response(target, asset.data.into_owned());
    }

    // Never mask broken API, hashed asset, or explicit file requests with index.html.
    if target.starts_with("api/")
        || target.starts_with("assets/")
        || target.rsplit('/').next().is_some_and(|seg| seg.contains('.'))
    {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    }

    if let Some(index) = EmbeddedAssets::get("index.html") {
        return asset_response("index.html", index.data.into_owned());
    }

    Html(MISSING_UI_HTML).into_response()
}

#[cfg(not(has_embedded_ui))]
pub async fn fallback_handler(_uri: Uri) -> Response {
    Html(MISSING_UI_HTML).into_response()
}

#[cfg(has_embedded_ui)]
fn asset_response(path: &str, bytes: Vec<u8>) -> Response {
    let mime = if path.ends_with(".webmanifest") {
        "application/manifest+json".to_string()
    } else {
        mime_guess::from_path(path)
            .first_or_octet_stream()
            .as_ref()
            .to_string()
    };
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, cache)
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[cfg(all(test, has_embedded_ui))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn serves_embedded_index_manifest_icon_and_404s_missing_assets() {
        let index = fallback_handler(Uri::from_static("/")).await;
        assert_eq!(index.status(), StatusCode::OK);
        assert_eq!(
            index
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/html")
        );

        let manifest = fallback_handler(Uri::from_static("/manifest.webmanifest")).await;
        assert_eq!(manifest.status(), StatusCode::OK);
        assert_eq!(
            manifest
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/manifest+json")
        );

        let icon = fallback_handler(Uri::from_static("/icon-192.png")).await;
        assert_eq!(icon.status(), StatusCode::OK);
        assert_eq!(
            icon.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );

        let missing = fallback_handler(Uri::from_static("/assets/does-not-exist.js")).await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }
}
