use axum::http::StatusCode;
use std::{io::ErrorKind, path::Path};

/// Apakah path ini titik mount, atau berisi titik mount
fn has_mount(path: &Path) -> bool {
    let info = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    info.lines()
        .filter_map(|l| l.split(' ').nth(4))
        .any(|m| Path::new(&m.replace("\\040", " ")).starts_with(path))
}

/// Pindah, termasuk antar disk (salin dulu, baru hapus sumbernya)
pub async fn move_path(from: &Path, to: &Path) -> Result<(), StatusCode> {
    // memindahkan folder external storage bisa menghapus isi aslinya
    if has_mount(from) {
        return Err(StatusCode::FORBIDDEN);
    }
    match tokio::fs::rename(from, to).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::CrossesDevices => {
            let (from, to) = (from.to_owned(), to.to_owned());
            tokio::task::spawn_blocking(move || {
                if let Err(e) = crate::extra::copy_tree(&from, &to) {
                    let _ = if to.is_dir() { std::fs::remove_dir_all(&to) } else { std::fs::remove_file(&to) };
                    return Err(e);
                }
                if from.is_dir() { std::fs::remove_dir_all(&from) } else { std::fs::remove_file(&from) }
            })
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
        }
        Err(_) => Err(StatusCode::BAD_REQUEST),
    }
}
