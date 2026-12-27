use crate::{files, Ctx};
use axum::{
    body::Body,
    extract::{Path, Request, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use std::{path::PathBuf, time::{SystemTime, UNIX_EPOCH}};
use tower::ServiceExt;
use tower_http::services::ServeFile;

const ERR: StatusCode = StatusCode::INTERNAL_SERVER_ERROR;
const KEEP: usize = 10;

fn folder(app: &Ctx, rel: &str) -> Result<PathBuf, StatusCode> {
    let root = app.files.with_file_name("versions");
    files::safe(&root, &format!("{}~v", rel.trim_end_matches('/')))
}

async fn ids(dir: &PathBuf) -> Vec<u64> {
    let mut out: Vec<u64> = Vec::new();
    if let Ok(mut rd) = tokio::fs::read_dir(dir).await {
        while let Ok(Some(e)) = rd.next_entry().await {
            if let Some(id) = e.file_name().to_str().and_then(|n| n.parse().ok()) {
                out.push(id);
            }
        }
    }
    out.sort_unstable_by(|a, b| b.cmp(a));
    out
}

/// Simpan salinan isi lama sebelum ditimpa
pub async fn snapshot(app: &Ctx, rel: &str) -> Result<(), StatusCode> {
    let src = files::safe(&app.files, rel)?;
    match tokio::fs::metadata(&src).await {
        Ok(m) if m.is_file() && m.len() > 0 => {}
        _ => return Ok(()),
    }
    let dir = folder(app, rel)?;
    tokio::fs::create_dir_all(&dir).await.map_err(|_| ERR)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| ERR)?.as_millis() as u64;
    tokio::fs::copy(&src, dir.join(now.to_string())).await.map_err(|_| ERR)?;
    for old in ids(&dir).await.into_iter().skip(KEEP) {
        let _ = tokio::fs::remove_file(dir.join(old.to_string())).await;
    }
    Ok(())
}

pub async fn list(State(app): State<Ctx>, Path(rel): Path<String>) -> Result<Json<Vec<u64>>, StatusCode> {
    Ok(Json(ids(&folder(&app, &rel)?).await))
}

#[derive(Deserialize)]
pub struct Pick {
    id: u64,
}

pub async fn restore(
    State(app): State<Ctx>,
    Path(rel): Path<String>,
    Json(p): Json<Pick>,
) -> Result<StatusCode, StatusCode> {
    let old = folder(&app, &rel)?.join(p.id.to_string());
    let data = tokio::fs::File::open(old).await.map_err(|_| StatusCode::NOT_FOUND)?;
    // buka dulu versinya, supaya tetap terbaca walau ikut terpangkas
    snapshot(&app, &rel).await?;
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(data));
    files::save(&files::safe(&app.files, &rel)?, body, true).await
}

/// Tampilkan di browser; hanya jenis yang tidak bisa menjalankan skrip
pub async fn view(
    State(app): State<Ctx>,
    Path(rel): Path<String>,
    req: Request,
) -> Result<Response, StatusCode> {
    let path = files::safe(&app.files, &rel)?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" | "csv" => "text/plain; charset=utf-8",
        _ => return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE),
    };
    let mut res = ServeFile::new(path).oneshot(req).await.map_err(|_| ERR)?.into_response();
    if res.status().is_success() {
        res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    }
    res.headers_mut()
        .insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(res)
}
