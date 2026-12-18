//! Read-only HTTP: Host check (DNS rebinding), `/api/v1/*`, static files from `http.web_root`.
//!
//! Assets (`/api/v1/assets/{hash}`, M2.9): the hash must be 64 lowercase hex (`400`) before
//! anything else happens; the writer looks up the band's asset metadata (`404` if unknown);
//! the file `<data_dir>/assets/<hash>` is verified (size + SHA-256) on a blocking thread
//! (`404` if missing, `500` if it fails), then streamed in 64 KiB chunks from the same open
//! file through a 4-chunk channel (≈ 256 KiB per request, never the whole file in memory) while
//! it is hashed again; the last chunk is only sent after the second hash matched, otherwise
//! the connection is aborted (`Content-Length` is never reached).
//!
//! Static files: `/` → `index.html`; `/admin` → `admin.html` if it exists, else `index.html`;
//! any other path → that file below `web_root`. Path segments that are empty, `.`, `..`, start
//! with a dot, or contain `\`, `:` or NUL are refused (`404`), and the resolved file must stay
//! inside the canonical `web_root` (no escape through links). `Cache-Control: no-cache`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Path as UrlPath, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use cs_domain::asset::AssetHash;
use cs_store::is_snapshot_id;
use tokio::sync::{mpsc, oneshot, watch};

use super::writer::Work;
use super::ws;
use crate::assets::{self, AssetFileError};
use crate::log::log;
use crate::snapshots::{self, SnapshotFileError};

/// Shared by every handler.
#[derive(Clone)]
pub(crate) struct AppContext {
    pub work: mpsc::UnboundedSender<Work>,
    /// The bound port (Host/Origin checks).
    pub port: u16,
    pub web_root: Option<Arc<PathBuf>>,
    pub snapshot_dir: Arc<PathBuf>,
    pub asset_dir: Arc<PathBuf>,
    /// Becomes `true` at shutdown: WebSocket connections close.
    pub stop: watch::Receiver<bool>,
}

/// The router (all routes and the static fallback behind the Host check).
pub(crate) fn router(ctx: AppContext) -> Router {
    Router::new()
        .route("/api/v1/status", get(status))
        .route("/api/v1/shows", get(shows))
        .route("/api/v1/snapshots/{snapshot_id}", get(snapshot))
        .route("/api/v1/assets/{hash}", get(asset))
        .route("/ws", get(ws::upgrade))
        .fallback(static_files)
        .layer(middleware::from_fn_with_state(ctx.clone(), host_check))
        .with_state(ctx)
}

/// `Host` must be exactly one header naming `127.0.0.1:<port>` or `localhost:<port>`.
#[must_use]
pub fn host_allowed(headers: &HeaderMap, port: u16) -> bool {
    let mut hosts = headers.get_all(header::HOST).iter();
    let (Some(host), None) = (hosts.next(), hosts.next()) else {
        return false;
    };
    host.to_str().is_ok_and(|h| {
        let h = h.to_ascii_lowercase();
        h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}")
    })
}

/// A WebSocket upgrade may carry no `Origin` (non-browser tool) or exactly
/// `http://127.0.0.1:<port>` / `http://localhost:<port>`.
#[must_use]
pub fn origin_allowed(headers: &HeaderMap, port: u16) -> bool {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    match (origins.next(), origins.next()) {
        (None, _) => true,
        (Some(o), None) => o.to_str().is_ok_and(|o| {
            let o = o.to_ascii_lowercase();
            o == format!("http://127.0.0.1:{port}") || o == format!("http://localhost:{port}")
        }),
        (Some(_), Some(_)) => false,
    }
}

async fn host_check(State(ctx): State<AppContext>, req: Request, next: Next) -> Response {
    if host_allowed(req.headers(), ctx.port) {
        next.run(req).await
    } else {
        text(
            StatusCode::FORBIDDEN,
            "forbidden: Host must be 127.0.0.1:<port> or localhost:<port>\n",
        )
    }
}

fn text(status: StatusCode, body: &'static str) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        body,
    )
        .into_response()
}

fn json(status: StatusCode, body: String) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

fn unavailable() -> Response {
    text(
        StatusCode::SERVICE_UNAVAILABLE,
        "stage server is shutting down\n",
    )
}

async fn ask<T>(ctx: &AppContext, make: impl FnOnce(oneshot::Sender<T>) -> Work) -> Option<T> {
    let (tx, rx) = oneshot::channel();
    ctx.work.send(make(tx)).ok()?;
    rx.await.ok()
}

async fn status(State(ctx): State<AppContext>) -> Response {
    match ask(&ctx, |reply| Work::Status { reply }).await {
        Some(state) => json(
            StatusCode::OK,
            serde_json::to_string(&state).unwrap_or_default(),
        ),
        None => unavailable(),
    }
}

async fn shows(State(ctx): State<AppContext>) -> Response {
    match ask(&ctx, |reply| Work::Shows { reply }).await {
        Some(Ok(shows)) => json(
            StatusCode::OK,
            serde_json::to_string(&shows).unwrap_or_default(),
        ),
        Some(Err(e)) => {
            log("WARN", &format!("GET /api/v1/shows: {e}"));
            text(
                StatusCode::INTERNAL_SERVER_ERROR,
                "cannot read the shows from the stage DB\n",
            )
        }
        None => unavailable(),
    }
}

async fn snapshot(State(ctx): State<AppContext>, UrlPath(id): UrlPath<String>) -> Response {
    if !is_snapshot_id(&id) {
        return text(
            StatusCode::BAD_REQUEST,
            "snapshot id must be 64 lowercase hex characters\n",
        );
    }
    let dir = Arc::clone(&ctx.snapshot_dir);
    let read = {
        let id = id.clone();
        tokio::task::spawn_blocking(move || snapshots::read_verified_bytes(&dir, &id)).await
    };
    match read {
        Ok(Ok(bytes)) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            bytes,
        )
            .into_response(),
        Ok(Err(SnapshotFileError::Missing(_) | SnapshotFileError::InvalidId)) => {
            text(StatusCode::NOT_FOUND, "unknown snapshot\n")
        }
        Ok(Err(e)) => {
            log("WARN", &format!("GET snapshot {id}: {e}"));
            text(
                StatusCode::INTERNAL_SERVER_ERROR,
                "snapshot file cannot be served (damaged)\n",
            )
        }
        Err(_) => text(StatusCode::INTERNAL_SERVER_ERROR, "snapshot read failed\n"),
    }
}

/// Chunks buffered between the reading thread and the connection.
const ASSET_STREAM_CHUNKS: usize = 4;

async fn asset(State(ctx): State<AppContext>, UrlPath(hash): UrlPath<String>) -> Response {
    let Ok(hash) = hash.parse::<AssetHash>() else {
        return text(
            StatusCode::BAD_REQUEST,
            "asset hash must be 64 lowercase hex characters\n",
        );
    };
    let meta = {
        let key = hash.clone();
        match ask(&ctx, |reply| Work::Asset { hash: key, reply }).await {
            Some(Ok(Some(meta))) => meta,
            Some(Ok(None)) => return text(StatusCode::NOT_FOUND, "unknown asset\n"),
            Some(Err(e)) => {
                log("WARN", &format!("GET asset {hash}: {e}"));
                return text(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "cannot read the asset from the stage DB\n",
                );
            }
            None => return unavailable(),
        }
    };
    let size = meta.size_bytes;
    let dir = Arc::clone(&ctx.asset_dir);
    let opened = {
        let hash = hash.clone();
        tokio::task::spawn_blocking(move || assets::open_verified(&dir, &hash, size)).await
    };
    let file = match opened {
        Ok(Ok(file)) => file,
        Ok(Err(AssetFileError::Missing(_))) => {
            log(
                "WARN",
                &format!(
                    "GET asset {hash}: known to the stage DB, but its bytes are not stored (import the repository again)"
                ),
            );
            return text(StatusCode::NOT_FOUND, "asset bytes not on this stage box\n");
        }
        Ok(Err(e)) => {
            log("WARN", &format!("GET asset {hash}: {e}"));
            return text(
                StatusCode::INTERNAL_SERVER_ERROR,
                "asset file cannot be served (damaged)\n",
            );
        }
        Err(_) => return text(StatusCode::INTERNAL_SERVER_ERROR, "asset read failed\n"),
    };
    let (tx, rx) = mpsc::channel::<std::io::Result<Bytes>>(ASSET_STREAM_CHUNKS);
    tokio::task::spawn_blocking(move || {
        assets::stream_verified(file, &hash, size, |chunk| {
            if let Err(e) = &chunk {
                log("WARN", &format!("GET asset {hash}: {e}; response aborted"));
            }
            tx.blocking_send(chunk.map(Bytes::from)).is_ok()
        });
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    let mut res = Response::new(Body::from_stream(stream));
    let headers = res.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(meta.mime.mime_type()),
    );
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    res
}

async fn static_files(State(ctx): State<AppContext>, method: Method, uri: Uri) -> Response {
    if method != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "read-only: GET only\n");
    }
    let path = uri.path().to_owned();
    if path == "/api" || path.starts_with("/api/") {
        return text(StatusCode::NOT_FOUND, "unknown API path\n");
    }
    let Some(root) = ctx.web_root.clone() else {
        return text(
            StatusCode::NOT_FOUND,
            "no stage view configured: set \"http.web_root\" in the stage-server config\n",
        );
    };
    let found = tokio::task::spawn_blocking(move || {
        let file = resolve(&root, &path)?;
        let bytes = std::fs::read(&file).ok()?;
        Some((file, bytes))
    })
    .await
    .ok()
    .flatten();
    let Some((file, bytes)) = found else {
        return text(StatusCode::NOT_FOUND, "not found\n");
    };
    let mut res = Response::new(Body::from(bytes));
    let headers = res.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(&file)),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
}

/// Maps a request path to a file inside `root`, or `None` (→ 404).
#[must_use]
pub fn resolve(root: &Path, path: &str) -> Option<PathBuf> {
    let rel = match path {
        "/" => "index.html".to_owned(),
        "/admin" | "/admin/" => {
            if root.join("admin.html").is_file() {
                "admin.html".to_owned()
            } else {
                "index.html".to_owned()
            }
        }
        p => percent_decode(p.strip_prefix('/')?)?,
    };
    let mut candidate = root.to_path_buf();
    for seg in rel.split('/') {
        if seg.is_empty()
            || seg.starts_with('.')
            || seg.contains(['\\', ':', '\0'])
            || seg.chars().any(char::is_control)
        {
            return None;
        }
        candidate.push(seg);
    }
    let canon_root = root.canonicalize().ok()?;
    let canon = candidate.canonicalize().ok()?;
    (canon.starts_with(&canon_root) && canon.is_file()).then_some(canon)
}

/// `%XX` decoding; `None` for a malformed escape or invalid UTF-8.
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            let hex = std::str::from_utf8(hex).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn content_type(file: &Path) -> &'static str {
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("wasm") => "application/wasm",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(header::HeaderName, &str)]) -> HeaderMap {
        let mut m = HeaderMap::new();
        for (k, v) in pairs {
            m.append(k.clone(), HeaderValue::from_str(v).expect("value"));
        }
        m
    }

    #[test]
    fn host_rules() {
        let ok = |h: &str| host_allowed(&headers(&[(header::HOST, h)]), 8710);
        assert!(ok("127.0.0.1:8710"));
        assert!(ok("localhost:8710"));
        assert!(ok("LOCALHOST:8710"));
        assert!(!ok("127.0.0.1"));
        assert!(!ok("localhost:8711"));
        assert!(!ok("evil.example:8710"));
        assert!(!ok("192.168.1.5:8710"));
        assert!(!ok("[::1]:8710"));
        assert!(!host_allowed(&HeaderMap::new(), 8710));
        assert!(!host_allowed(
            &headers(&[
                (header::HOST, "127.0.0.1:8710"),
                (header::HOST, "evil.example")
            ]),
            8710
        ));
    }

    #[test]
    fn origin_rules() {
        let ok = |o: &str| origin_allowed(&headers(&[(header::ORIGIN, o)]), 8710);
        assert!(origin_allowed(&HeaderMap::new(), 8710));
        assert!(ok("http://127.0.0.1:8710"));
        assert!(ok("http://localhost:8710"));
        assert!(!ok("https://localhost:8710"));
        assert!(!ok("http://localhost:8711"));
        assert!(!ok("http://evil.example"));
        assert!(!ok("null"));
    }

    #[test]
    fn paths_resolve_inside_the_web_root_only() {
        let tmp = tempfile::tempdir().expect("tmp");
        let root = tmp.path().join("web");
        std::fs::create_dir_all(root.join("assets")).expect("dirs");
        std::fs::write(root.join("index.html"), "i").expect("index");
        std::fs::write(root.join("assets").join("a b.js"), "a").expect("asset");
        std::fs::write(root.join(".env"), "x").expect("hidden");
        std::fs::write(tmp.path().join("secret.txt"), "s").expect("secret");
        let canon = |p: PathBuf| p.canonicalize().expect("canon");
        assert_eq!(resolve(&root, "/"), Some(canon(root.join("index.html"))));
        assert_eq!(
            resolve(&root, "/admin"),
            Some(canon(root.join("index.html")))
        );
        assert_eq!(
            resolve(&root, "/assets/a%20b.js"),
            Some(canon(root.join("assets").join("a b.js")))
        );
        for bad in [
            "/../secret.txt",
            "/assets/../../secret.txt",
            "/%2e%2e/secret.txt",
            "/assets/..%2f..%2fsecret.txt",
            "/..%5csecret.txt",
            "/.env",
            "/assets/",
            "/assets",
            "/C:/Windows/win.ini",
            "/%zz",
            "/%ff",
            "//etc/passwd",
            "/missing.js",
        ] {
            assert_eq!(resolve(&root, bad), None, "{bad}");
        }
        std::fs::write(root.join("admin.html"), "a").expect("admin");
        assert_eq!(
            resolve(&root, "/admin"),
            Some(canon(root.join("admin.html")))
        );
    }
}
