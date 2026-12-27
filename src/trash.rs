use crate::{files, Ctx};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Serialize;
use std::path::PathBuf;

const ERR: StatusCode = StatusCode::INTERNAL_SERVER_ERROR;

// Tiap item: trash/<id>/item (isinya) dan trash/<id>/from (lokasi asal)
fn root(app: &Ctx) -> PathBuf {
    app.files.with_file_name("trash")
}

fn slot(app: &Ctx, id: &str) -> Result<PathBuf, StatusCode> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(root(app).join(id))
}

pub async fn remove(State(app): State<Ctx>, Path(rel): Path<String>) -> Result<StatusCode, StatusCode> {
    let src = files::safe(&app.files, &rel)?;
    tokio::fs::symlink_metadata(&src).await.map_err(|_| StatusCode::NOT_FOUND)?;
    let dir = root(&app).join(uuid::Uuid::new_v4().simple().to_string());
    tokio::fs::create_dir_all(&dir).await.map_err(|_| ERR)?;
    tokio::fs::write(dir.join("from"), &rel).await.map_err(|_| ERR)?;
    if let Err(code) = crate::mover::move_path(&src, &dir.join("item")).await {
        let _ = tokio::fs::remove_dir_all(&dir).await;
        return Err(code);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct Trashed {
    id: String,
    from: String,
    dir: bool,
    size: u64,
    deleted: u64,
}

pub async fn list(State(app): State<Ctx>) -> Result<Json<Vec<Trashed>>, StatusCode> {
    let mut out = Vec::new();
    let Ok(mut rd) = tokio::fs::read_dir(root(&app)).await else {
        return Ok(Json(out));
    };
    while let Ok(Some(e)) = rd.next_entry().await {
        if let Ok(from) = tokio::fs::read_to_string(e.path().join("from")).await {
            let item = e.path().join("item");
            let Ok(m) = tokio::fs::metadata(&item).await else { continue };
            let size = if m.is_dir() {
                tokio::task::spawn_blocking(move || files::folder_size(&item)).await.unwrap_or(0)
            } else {
                m.len()
            };
            let deleted = tokio::fs::metadata(e.path().join("from"))
                .await
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            out.push(Trashed { id: e.file_name().to_string_lossy().into_owned(), from, dir: m.is_dir(), size, deleted });
        }
    }
    Ok(Json(out))
}

pub async fn restore(
    State(app): State<Ctx>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    if !h.contains_key("x-awankita") {
        return Err(StatusCode::FORBIDDEN);
    }
    let dir = slot(&app, &id)?;
    let from = tokio::fs::read_to_string(dir.join("from")).await.map_err(|_| StatusCode::NOT_FOUND)?;
    let dest = files::safe(&app.files, &from)?;
    // jangan menimpa file yang sudah ada
    if tokio::fs::symlink_metadata(&dest).await.is_ok() {
        return Err(StatusCode::CONFLICT);
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|_| ERR)?;
    }
    crate::mover::move_path(&dir.join("item"), &dest).await?;
    let _ = tokio::fs::remove_dir_all(dir).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn purge(State(app): State<Ctx>, Path(id): Path<String>) -> Result<StatusCode, StatusCode> {
    tokio::fs::remove_dir_all(slot(&app, &id)?).await.map_err(|_| StatusCode::NOT_FOUND)?;
    Ok(StatusCode::NO_CONTENT)
}
