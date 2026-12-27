use crate::{files, Ctx};
use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use std::{path::Path, time::UNIX_EPOCH};

#[derive(Deserialize)]
pub struct Move {
    from: String,
    to: String,
}

pub async fn rename(State(app): State<Ctx>, Json(m): Json<Move>) -> Result<StatusCode, StatusCode> {
    let from = files::safe(&app.files, &m.from)?;
    let to = files::safe(&app.files, &m.to)?;
    if tokio::fs::symlink_metadata(&to).await.is_ok() {
        return Err(StatusCode::CONFLICT);
    }
    crate::mover::move_path(&from, &to).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct Found {
    name: String,
    path: Vec<String>,
    dir: bool,
    size: u64,
    modified: u64,
}

fn walk(dir: &Path, parent: &[String], out: &mut Vec<Found>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(m) = e.metadata() else { continue };
        if name.starts_with('.') {
            continue;
        }
        let mut path = parent.to_vec();
        path.push(name.clone());
        if m.is_dir() {
            walk(&e.path(), &path, out);
        } else {
            let modified = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            out.push(Found { name, path, dir: false, size: m.len(), modified });
        }
    }
}

/// Semua file di semua folder, terbaru lebih dulu
pub async fn all(State(app): State<Ctx>) -> Result<Json<Vec<Found>>, StatusCode> {
    let root = app.files.clone();
    let out = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        walk(&root, &[], &mut out);
        out.sort_by(|a, b| b.modified.cmp(&a.modified));
        out
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(out))
}

pub fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(from)?.is_dir() {
        std::fs::create_dir(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_tree(&e.path(), &to.join(e.file_name()))?;
        }
    } else {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

pub async fn copy(State(app): State<Ctx>, Json(m): Json<Move>) -> Result<StatusCode, StatusCode> {
    let from = files::safe(&app.files, &m.from)?;
    let to = files::safe(&app.files, &m.to)?;
    // folder tidak boleh disalin ke dalam dirinya sendiri
    if to.starts_with(&from) || tokio::fs::symlink_metadata(&to).await.is_ok() {
        return Err(StatusCode::CONFLICT);
    }
    tokio::task::spawn_blocking(move || copy_tree(&from, &to))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    Ok(StatusCode::CREATED)
}

fn zip_tree(zip: &mut zip::ZipWriter<std::fs::File>, dir: &Path, prefix: &str) -> std::io::Result<()> {
    let options = zip::write::SimpleFileOptions::default().large_file(true);
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = format!("{prefix}{}", e.file_name().to_string_lossy());
        let kind = e.file_type()?;
        if kind.is_dir() {
            zip.add_directory(format!("{name}/"), options)?;
            zip_tree(zip, &e.path(), &format!("{name}/"))?;
        } else if kind.is_file() {
            zip.start_file(name, options)?;
            std::io::copy(&mut std::fs::File::open(e.path())?, zip)?;
        }
    }
    Ok(())
}

pub async fn zip_folder(
    State(app): State<Ctx>,
    axum::extract::Path(rel): axum::extract::Path<String>,
) -> Result<axum::response::Response, StatusCode> {
    let dir = files::safe(&app.files, &rel)?;
    let tmp = app.files.with_file_name(format!("zip-{}.tmp", uuid::Uuid::new_v4().simple()));
    let out = tmp.clone();
    let done = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&out)?);
        zip_tree(&mut zip, &dir, "")?;
        zip.finish()?;
        Ok(())
    })
    .await;
    let res = match done {
        Ok(Ok(())) => files::send(&tmp).await,
        _ => Err(StatusCode::INTERNAL_SERVER_ERROR),
    };
    // file yang sudah terbuka tetap terbaca setelah dihapus (Linux)
    let _ = tokio::fs::remove_file(&tmp).await;
    res
}

/// (total, sisa) byte pada disk tempat data disimpan
pub async fn disk(State(app): State<Ctx>) -> Result<Json<(u64, u64)>, StatusCode> {
    let err = |_| StatusCode::INTERNAL_SERVER_ERROR;
    let total = fs2::total_space(&app.files).map_err(err)?;
    let free = fs2::available_space(&app.files).map_err(err)?;
    Ok(Json((total, free)))
}
