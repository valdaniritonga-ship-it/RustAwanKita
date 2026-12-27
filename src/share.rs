use crate::{basic, challenge, files, Ctx};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone)]
pub struct Share {
    path: String,
    drop: bool,
    hash: Option<String>,
    expires: Option<u64>,
}

#[derive(Deserialize)]
pub struct NewShare {
    path: String,
    #[serde(default)]
    drop: bool,
    password: Option<String>,
    days: Option<u64>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

pub async fn create(State(app): State<Ctx>, Json(n): Json<NewShare>) -> Result<String, StatusCode> {
    let err = StatusCode::INTERNAL_SERVER_ERROR;
    let target = files::safe(&app.files, &n.path)?;
    if !target.exists() || (n.drop && !target.is_dir()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let hash = match n.password.filter(|p| !p.is_empty()) {
        Some(p) => Some(
            Argon2::default()
                .hash_password(p.as_bytes(), &SaltString::generate(&mut OsRng))
                .map_err(|_| err)?
                .to_string(),
        ),
        None => None,
    };
    let token = uuid::Uuid::new_v4().simple().to_string();
    let expires = n.days.map(|d| now().saturating_add(d.saturating_mul(86400)));
    let mut all = app.shares.write().await;
    all.insert(token.clone(), Share { path: n.path, drop: n.drop, hash, expires });
    let tmp = app.db.with_extension("tmp");
    tokio::fs::write(&tmp, serde_json::to_vec(&*all).map_err(|_| err)?)
        .await
        .map_err(|_| err)?;
    tokio::fs::rename(&tmp, &app.db).await.map_err(|_| err)?;
    Ok(format!("/s/{token}"))
}

/// Cek ada, belum kedaluwarsa, dan password benar
async fn check(app: &Ctx, token: &str, h: &HeaderMap) -> Result<Share, Response> {
    let s = app.shares.read().await.get(token).cloned();
    let s = s
        .filter(|s| s.expires.map_or(true, |e| now() < e))
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Link tidak ada atau kedaluwarsa").into_response())?;
    if let Some(hash) = &s.hash {
        let given = basic(h).map(|(_, p)| p).unwrap_or_default();
        let ok = PasswordHash::new(hash)
            .map(|p| Argon2::default().verify_password(given.as_bytes(), &p).is_ok())
            .unwrap_or(false);
        if !ok {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            return Err(challenge(&format!("Link {token}")));
        }
    }
    Ok(s)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub async fn open(
    State(app): State<Ctx>,
    Path(token): Path<String>,
    h: HeaderMap,
) -> Result<Response, Response> {
    let s = check(&app, &token, &h).await?;
    if s.drop {
        let body = format!(
            "<p><label class=btn>Pilih file<input type=file multiple id=f hidden></label></p><p id=m>File yang dikirim tidak bisa dilihat pengirim lain.</p><script>f.onchange=async()=>{{for(const x of f.files){{m.textContent='Mengunggah '+x.name;const r=await fetch('/s/{token}/'+encodeURIComponent(x.name),{{method:'PUT',body:x}});if(!r.ok){{m.textContent='Gagal ('+r.status+'): '+x.name;return}}}}m.textContent='Terkirim'}}</script>"
        );
        return Ok(page("Kirim file", &body));
    }
    let target = files::safe(&app.files, &s.path).map_err(|e| e.into_response())?;
    let list: Vec<(String, u64)> = if target.is_dir() {
        let all = files::entries(&target).await.map_err(|e| e.into_response())?;
        all.into_iter().filter(|e| !e.dir && !e.name.starts_with('.')).map(|e| (e.name, e.size)).collect()
    } else {
        let size = tokio::fs::metadata(&target).await.map(|m| m.len()).unwrap_or(0);
        target.file_name().map(|n| (n.to_string_lossy().into_owned(), size)).into_iter().collect()
    };
    let rows: String = list
        .iter()
        .map(|(n, size)| {
            format!(
                "<tr><td class=n><span class=ic></span><a href='/s/{token}/{}'>{}</a><td>{:.1} KB<td><a class=btn href='/s/{token}/{}'>Unduh</a>",
                enc(n), esc(n), *size as f64 / 1024.0, enc(n)
            )
        })
        .collect();
    Ok(page("File dibagikan", &format!("<table><tr><th>Nama<th>Ukuran<th>{rows}</table>")))
}

const STYLE: &str = "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><title>AwanKita</title><style>body{margin:0;background:#0c2a22;color:#e8eeeb;font:14px 'Segoe UI',system-ui,sans-serif}header{padding:.8rem 1.2rem;font-size:1.4rem;font-weight:700;color:#2fbf8a}main{margin:0 .4rem;background:#171a19;border-radius:14px;padding:1rem;min-height:80vh}table{width:100%;border-collapse:collapse}th,td{border-bottom:1px solid #2c3330;padding:.7rem .4rem;text-align:left;white-space:nowrap}th{color:#8f9c96;font-weight:400}.n{width:99%;white-space:normal;overflow-wrap:anywhere}a{color:inherit;text-decoration:none}.btn{display:inline-block;background:#2fbf8a;color:#05221a;font-weight:600;border-radius:8px;padding:.45rem .8rem;cursor:pointer}.ic{display:inline-block;width:14px;height:18px;background:#8f9c96;border-radius:2px;margin-right:.7rem;vertical-align:middle}</style>";

fn page(title: &str, body: &str) -> Response {
    Html(format!("{STYLE}<header>AwanKita</header><main><h3>{title}</h3>{body}</main>")).into_response()
}

pub async fn get_file(
    State(app): State<Ctx>,
    Path((token, name)): Path<(String, String)>,
    h: HeaderMap,
) -> Result<Response, Response> {
    let s = check(&app, &token, &h).await?;
    if s.drop || name.contains('/') || name.starts_with('.') {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    let mut p = files::safe(&app.files, &s.path).map_err(|e| e.into_response())?;
    if p.is_dir() {
        p = files::safe(&p, &name).map_err(|e| e.into_response())?;
    } else if p.file_name().and_then(|n| n.to_str()) != Some(name.as_str()) {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    files::send(&p).await.map_err(|e| e.into_response())
}

pub async fn drop_file(
    State(app): State<Ctx>,
    Path((token, name)): Path<(String, String)>,
    h: HeaderMap,
    body: Body,
) -> Result<StatusCode, Response> {
    let s = check(&app, &token, &h).await?;
    if !s.drop || name.contains('/') || name.starts_with('.') {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    let dir = files::safe(&app.files, &s.path).map_err(|e| e.into_response())?;
    let dest = files::safe(&dir, &name).map_err(|e| e.into_response())?;
    let done = files::save(&dest, body, false).await.map_err(|e| e.into_response())?;
    crate::notify::send(format!("AwanKita: file baru di File Drop {}: {name}", s.path));
    Ok(done)
}
