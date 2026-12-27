//! Transfer yang bisa dilanjutkan. id = "ukuran-waktu" file asal
use crate::{files, Ctx};
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use serde::Deserialize;
use std::{path::PathBuf, time::UNIX_EPOCH};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

const ERR: StatusCode = StatusCode::INTERNAL_SERVER_ERROR;

#[derive(Deserialize)]
pub struct Q {
    id: Option<String>,
    offset: Option<u64>,
    total: Option<u64>,
}

fn partial(app: &Ctx, rel: &str, id: &str) -> Result<PathBuf, StatusCode> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return Err(StatusCode::BAD_REQUEST);
    }
    let root = app.files.with_file_name("partial");
    Ok(files::safe(&root, &format!("{rel}~p"))?.join(id))
}

/// Dengan id: jumlah byte yang sudah diterima. Tanpa id: unduh mulai offset
pub async fn get(State(app): State<Ctx>, Path(rel): Path<String>, Query(q): Query<Q>) -> Result<Response, StatusCode> {
    if let Some(id) = q.id {
        let len = tokio::fs::metadata(partial(&app, &rel, &id)?).await.map(|m| m.len()).unwrap_or(0);
        return Ok(len.to_string().into_response());
    }
    let path = files::safe(&app.files, &rel)?;
    let mut f = tokio::fs::File::open(path).await.map_err(|_| StatusCode::NOT_FOUND)?;
    f.seek(std::io::SeekFrom::Start(q.offset.unwrap_or(0))).await.map_err(|_| ERR)?;
    Ok(Body::from_stream(tokio_util::io::ReaderStream::new(f)).into_response())
}

pub async fn put(
    State(app): State<Ctx>,
    Path(rel): Path<String>,
    Query(q): Query<Q>,
    body: Body,
) -> Result<String, StatusCode> {
    let (Some(id), Some(offset), Some(total)) = (q.id, q.offset, q.total) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let dest = files::safe(&app.files, &rel)?;
    let part = partial(&app, &rel, &id)?;
    tokio::fs::create_dir_all(part.parent().ok_or(ERR)?).await.map_err(|_| ERR)?;
    let mut f = tokio::fs::OpenOptions::new().create(true).append(true).open(&part).await.map_err(|_| ERR)?;
    if f.metadata().await.map_err(|_| ERR)?.len() != offset {
        return Err(StatusCode::CONFLICT);
    }
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        f.write_all(&chunk.map_err(|_| StatusCode::BAD_REQUEST)?).await.map_err(|_| ERR)?;
    }
    f.flush().await.map_err(|_| ERR)?;
    if f.metadata().await.map_err(|_| ERR)?.len() < total {
        return Ok(String::new());
    }
    crate::version::snapshot(&app, &rel).await?;
    crate::mover::move_path(&part, &dest).await?;
    let m = tokio::fs::metadata(&dest).await.map_err(|_| ERR)?;
    let modified = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    Ok(format!("{}:{modified}", m.len()))
}
