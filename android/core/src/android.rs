use jni::{
    objects::{JObject, JString},
    sys::jstring,
    JNIEnv,
};
use std::sync::atomic::{AtomicBool, Ordering};

static STOP: AtomicBool = AtomicBool::new(false);

#[no_mangle]
pub extern "system" fn Java_id_awankita_sync_Core_sync<'l>(
    mut env: JNIEnv<'l>,
    _this: JObject<'l>,
    config: JString<'l>,
) -> jstring {
    STOP.store(false, Ordering::Relaxed);
    let json = env.get_string(&config).map(String::from).unwrap_or_default();
    let result = serde_json::from_str(&json)
        .map_err(|e| e.to_string())
        .and_then(|cfg| crate::sync_once(cfg, &STOP));
    let message = match result {
        Ok(n) => format!("Tersinkron ({n} file dipindahkan)"),
        Err(e) => format!("Gagal, dicoba lagi: {e}"),
    };
    env.new_string(message).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_id_awankita_sync_Core_stop<'l>(_env: JNIEnv<'l>, _this: JObject<'l>) {
    STOP.store(true, Ordering::Relaxed);
}
