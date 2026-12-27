use serde_json::json;

/// Kirim ke Discord dan/atau Telegram sesuai variabel lingkungan
pub fn send(text: String) {
    tokio::spawn(async move {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let http = reqwest::Client::new();
        if let Some(url) = env("DISCORD_WEBHOOK") {
            // nama file berasal dari orang lain: matikan mention
            let body = json!({"content": text, "allowed_mentions": {"parse": []}});
            if http.post(url).json(&body).send().await.and_then(|r| r.error_for_status()).is_err() {
                eprintln!("notifikasi Discord gagal");
            }
        }
        if let (Some(token), Some(chat)) = (env("TELEGRAM_TOKEN"), env("TELEGRAM_CHAT_ID")) {
            let url = format!("https://api.telegram.org/bot{token}/sendMessage");
            let body = json!({"chat_id": chat, "text": text});
            if http.post(url).json(&body).send().await.and_then(|r| r.error_for_status()).is_err() {
                eprintln!("notifikasi Telegram gagal");
            }
        }
    });
}

/// Cek tiap jam; beri tahu sekali saat disk lewat 90%
pub async fn watch_disk(dir: std::path::PathBuf) {
    let mut warned = false;
    loop {
        if let (Ok(total), Ok(free)) = (fs2::total_space(&dir), fs2::available_space(&dir)) {
            let full = total > 0 && free < total / 10;
            if full && !warned {
                send(format!("AwanKita: disk hampir penuh, sisa {} GB", free >> 30));
            }
            warned = full;
        }
        tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
    }
}
