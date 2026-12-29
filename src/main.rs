mod extra;
mod chunk;
mod device;
mod files;
mod mover;
mod notify;
mod share;
mod trash;
mod version;

use axum::{
    body::Body,
    extract::{Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{any, get, post},
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use dav_server::{fakels::FakeLs, localfs::LocalFs, DavHandler};
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use tokio::sync::RwLock;

pub struct App {
    pub files: PathBuf,
    pub db: PathBuf,
    pub shares: RwLock<HashMap<String, share::Share>>,
    pub devices: RwLock<HashMap<String, String>>,
    user: String,
    pass: String,
    dav: DavHandler,
}
pub type Ctx = Arc<App>;

/// (user, password) dari header Basic
pub fn basic(req_headers: &axum::http::HeaderMap) -> Option<(String, String)> {
    let v = req_headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let raw = STANDARD.decode(v.strip_prefix("Basic ")?).ok()?;
    let s = String::from_utf8(raw).ok()?;
    let (u, p) = s.split_once(':')?;
    Some((u.into(), p.into()))
}

pub fn challenge(realm: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, format!("Basic realm=\"{realm}\""))],
        "Perlu login",
    )
        .into_response()
}

async fn auth(State(app): State<Ctx>, req: Request, next: Next) -> Response {
    match basic(req.headers()) {
        Some((u, p)) if u == app.user && p == app.pass => next.run(req).await,
        Some((u, p)) if u == app.user && app.devices.read().await.contains_key(&device::hash(&p)) => {
            next.run(req).await
        }
        other => {
            if other.is_some() {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
            challenge("AwanKita")
        }
    }
}

async fn dav(State(app): State<Ctx>, req: Request) -> Response {
    let mut res = app.dav.handle(req).await.map(Body::new);
    // file unggahan tidak boleh menjalankan skrip di origin ini
    res.headers_mut()
        .insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"));
    res
}

async fn dav_put(
    State(app): State<Ctx>,
    axum::extract::Path(rel): axum::extract::Path<String>,
    req: Request,
) -> Response {
    if let Err(code) = version::snapshot(&app, &rel).await {
        return code.into_response();
    }
    dav(State(app), req).await
}

#[tokio::main]
async fn main() {
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let data = PathBuf::from(env("DATA_DIR", "/data"));
    let files_dir = data.join("files");
    std::fs::create_dir_all(&files_dir).expect("tidak bisa membuat folder data");
    let db = data.join("shares.json");
    let shares = match std::fs::read(&db) {
        Ok(b) => serde_json::from_slice(&b).expect("shares.json rusak"),
        Err(_) => HashMap::new(),
    };
    let devices: HashMap<String, String> = match std::fs::read(data.join("devices.json")) {
        Ok(b) => serde_json::from_slice(&b).expect("devices.json rusak"),
        Err(_) => HashMap::new(),
    };
    let pass = std::env::var("ADMIN_PASS").expect("ADMIN_PASS wajib diisi");
    assert!(pass.len() >= 8, "ADMIN_PASS minimal 8 karakter");

    tokio::spawn(notify::watch_disk(files_dir.clone()));

    let handler = DavHandler::builder()
        .filesystem(LocalFs::new(&files_dir, false, false, false))
        .locksystem(FakeLs::new())
        .strip_prefix("/dav")
        .build_handler();

    let app: Ctx = Arc::new(App {
        files: files_dir,
        db,
        shares: RwLock::new(shares),
        devices: RwLock::new(devices),
        user: env("ADMIN_USER", "admin"),
        pass,
        dav: handler,
    });

    let private = Router::new()
        .route("/", get(|| async { Html(include_str!("../web/index.html")) }))
        .route("/api/list", get(files::list_root))
        .route("/api/list/*path", get(files::list))
        .route(
            "/api/file/*path",
            get(files::download)
                .put(files::upload)
                .post(files::mkdir)
                .delete(trash::remove),
        )
        .route("/api/share", post(share::create))
        .route("/api/trash", get(trash::list))
        .route("/api/trash/:id", post(trash::restore).delete(trash::purge))
        .route("/dav", any(dav))
        .route("/dav/", any(dav))
        .route("/dav/*path", any(dav).put(dav_put).delete(trash::remove))
        .route("/api/view/*path", get(version::view))
        .route("/api/versions/*path", get(version::list).post(version::restore))
        .route("/api/copy", post(extra::copy))
        .route("/api/zip/*path", get(extra::zip_folder))
        .route("/api/disk", get(extra::disk))
        .route("/api/chunk/*path", get(chunk::get).put(chunk::put))
        .route("/api/login", post(device::login))
        .route("/api/devices", get(device::list))
        .route("/api/devices/:id", axum::routing::delete(device::revoke))
        .route("/api/move", post(extra::rename))
        .route("/api/all", get(extra::all))
        .route_layer(middleware::from_fn_with_state(app.clone(), auth));

    let router = Router::new()
        .route("/s/:token", get(share::open))
        .route("/s/:token/:name", get(share::get_file).put(share::drop_file))
        .merge(private)
        .with_state(app);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await.unwrap();
    println!("AwanKita jalan di :8080");
    axum::serve(listener, router).await.unwrap();
}
