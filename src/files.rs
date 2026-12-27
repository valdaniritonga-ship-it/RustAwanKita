use crate::Ctx;
use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use futures_util::StreamExt;
use serde::Serialize;
use std::path::{Component, Path as FsPath, PathBuf};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

/// Menolak "..", path absolut, dan path kosong
pub fn safe(root: &FsPath, rel: &str) -> Result<PathBuf, StatusCode> {
    let p = FsPath::new(rel);
    if rel.is_empty() || !p.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(root.join(p))
}

#[derive(Serialize)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub modified: u64,
}

/// Total ukuran isi folder; symlink tidak diikuti
pub fn folder_size(dir: &FsPath) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => folder_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

pub async fn entries(dir: &FsPath) -> Result<Vec<Entry>, StatusCode> {
    let mut rd = tokio::fs::read_dir(dir).await.map_err(|_| StatusCode::NOT_FOUND)?;
    let mut out = Vec::new();
    while let Ok(Some(e)) = rd.next_entry().await {
        if let Ok(m) = e.metadata().await {
            out.push(Entry {
                name: e.file_name().to_string_lossy().into_owned(),
                dir: m.is_dir(),
                size: if m.is_dir() && std::env::var("FOLDER_SIZE").as_deref() != Ok("off") {
                    let p = e.path();
                    tokio::task::spawn_blocking(move || folder_size(&p)).await.unwrap_or(0)
                } else if m.is_dir() {
                    0
                } else {
                    m.len()
                },
                modified: m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs()),
            });
        }
    }
    out.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.name.cmp(&b.name)));
    Ok(out)
}

pub async fn list_root(State(app): State<Ctx>) -> Result<Json<Vec<Entry>>, StatusCode> {
    Ok(Json(entries(&app.files).await?))
}

pub async fn list(
    State(app): State<Ctx>,
    Path(rel): Path<String>,
) -> Result<Json<Vec<Entry>>, StatusCode> {
    Ok(Json(entries(&safe(&app.files, &rel)?).await?))
}

pub async fn send(path: &FsPath) -> Result<Response, StatusCode> {
    let f = tokio::fs::File::open(path).await.map_err(|_| StatusCode::NOT_FOUND)?;
    let meta = f.metadata().await.map_err(|_| StatusCode::NOT_FOUND)?;
    if !meta.is_file() {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_DISPOSITION, "attachment".to_string()),
            (header::CONTENT_LENGTH, meta.len().to_string()),
        ],
        Body::from_stream(ReaderStream::new(f)),
    )
        .into_response())
}

/// Tulis ke file sementara dulu; `overwrite = false` tidak pernah menimpa
pub async fn save(dest: &FsPath, body: Body, overwrite: bool) -> Result<StatusCode, StatusCode> {
    let err = |_| StatusCode::INTERNAL_SERVER_ERROR;
    let tmp = dest.with_file_name(format!(".upload-{}", uuid::Uuid::new_v4().simple()));
    let mut f = tokio::fs::File::create(&tmp).await.map_err(err)?;
    let result = async {
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| StatusCode::BAD_REQUEST)?;
            f.write_all(&chunk).await.map_err(err)?;
        }
        f.flush().await.map_err(err)?;
        if overwrite {
            tokio::fs::rename(&tmp, dest).await.map_err(err)?;
        } else {
            // hard_link gagal jika tujuan sudah ada
            tokio::fs::hard_link(&tmp, dest).await.map_err(|_| StatusCode::CONFLICT)?;
        }
        Ok(StatusCode::CREATED)
    }
    .await;
    let _ = tokio::fs::remove_file(&tmp).await;
    result
}

pub async fn download(State(app): State<Ctx>, Path(rel): Path<String>) -> Result<Response, StatusCode> {
    send(&safe(&app.files, &rel)?).await
}

pub async fn upload(
    State(app): State<Ctx>,
    Path(rel): Path<String>,
    body: Body,
) -> Result<StatusCode, StatusCode> {
    let dest = safe(&app.files, &rel)?;
    crate::version::snapshot(&app, &rel).await?;
    save(&dest, body, true).await
}

pub async fn mkdir(State(app): State<Ctx>, Path(rel): Path<String>, h: axum::http::HeaderMap) -> Result<StatusCode, StatusCode> {
    // header khusus mencegah CSRF dari situs lain
    if !h.contains_key("x-awankita") {
        return Err(StatusCode::FORBIDDEN);
    }
    tokio::fs::create_dir(safe(&app.files, &rel)?)
        .await
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(StatusCode::CREATED)
}
