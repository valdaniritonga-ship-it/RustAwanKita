//! Token per perangkat: yang disimpan hanya hash-nya
use crate::{basic, Ctx};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Kelola perangkat hanya boleh dengan password asli, bukan token
fn admin(app: &Ctx, h: &HeaderMap) -> Result<(), StatusCode> {
    match basic(h) {
        Some((_, p)) if p == app.pass && h.contains_key("x-awankita") => Ok(()),
        _ => Err(StatusCode::FORBIDDEN),
    }
}

async fn save(app: &Ctx, all: &HashMap<String, String>) -> Result<(), StatusCode> {
    let data = serde_json::to_vec(all).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tokio::fs::write(app.files.with_file_name("devices.json"), data)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[derive(Deserialize)]
pub struct Login {
    device: String,
}

pub async fn login(State(app): State<Ctx>, h: HeaderMap, Json(l): Json<Login>) -> Result<String, StatusCode> {
    admin(&app, &h)?;
    let token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let mut all = app.devices.write().await;
    all.insert(hash(&token), l.device.chars().take(60).collect());
    save(&app, &all).await?;
    Ok(token)
}

#[derive(Serialize)]
pub struct Device {
    id: String,
    name: String,
}

pub async fn list(State(app): State<Ctx>, h: HeaderMap) -> Result<Json<Vec<Device>>, StatusCode> {
    admin(&app, &h)?;
    let all = app.devices.read().await;
    Ok(Json(all.iter().map(|(id, name)| Device { id: id.clone(), name: name.clone() }).collect()))
}

pub async fn revoke(State(app): State<Ctx>, Path(id): Path<String>, h: HeaderMap) -> Result<StatusCode, StatusCode> {
    admin(&app, &h)?;
    let mut all = app.devices.write().await;
    all.remove(&id);
    save(&app, &all).await?;
    Ok(StatusCode::NO_CONTENT)
}
