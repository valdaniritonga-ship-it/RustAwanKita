//! Inti sinkron dua arah, bisa dipakai ulang untuk desktop.
//! Penghapusan sengaja tidak diteruskan ke sisi lain.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, UNIX_EPOCH},
};

#[cfg(target_os = "android")]
mod android;

type Res<T> = Result<T, String>;
const CHUNK: u64 = 4 * 1024 * 1024;

#[derive(Deserialize)]
pub struct Config {
    url: String,
    user: String,
    token: String,
    folder: PathBuf,
    remote: String,
    state: PathBuf,
}

#[derive(Deserialize)]
struct Remote {
    name: String,
    dir: bool,
    size: u64,
    modified: u64,
}

fn text<E: ToString>(e: E) -> String {
    e.to_string()
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// "ukuran:waktu" sebuah file lokal
fn mark(path: &Path) -> Res<(u64, u64, String)> {
    let m = fs::metadata(path).map_err(text)?;
    let t = m.modified().map_err(text)?.duration_since(UNIX_EPOCH).map_err(text)?.as_secs();
    Ok((m.len(), t, format!("{}:{t}", m.len())))
}

struct Sync<'a> {
    cfg: Config,
    agent: ureq::Agent,
    seen: HashMap<String, (String, String)>,
    stop: &'a AtomicBool,
    moved: u32,
}

impl Sync<'_> {
    fn req(&self, method: &str, path: &str) -> ureq::Request {
        let login = STANDARD.encode(format!("{}:{}", self.cfg.user, self.cfg.token));
        self.agent
            .request(method, &format!("{}{path}", self.cfg.url))
            .set("Authorization", &format!("Basic {login}"))
            .set("x-awankita", "1")
    }

    fn fail(path: &str, e: ureq::Error) -> String {
        let path = path.split('?').next().unwrap_or(path);
        match e {
            ureq::Error::Status(401, _) => "login ditolak, masuk ulang (401)".into(),
            ureq::Error::Status(code, _) => format!("server menolak ({code}) di {path}"),
            e => e.to_string(),
        }
    }

    fn get(&self, path: &str) -> Res<ureq::Response> {
        self.req("GET", path).call().map_err(|e| Self::fail(path, e))
    }

    fn make_dir(&self, path: &str) -> Res<()> {
        let url = format!("/api/file{path}");
        match self.req("POST", &url).call() {
            Ok(_) | Err(ureq::Error::Status(409, _)) => Ok(()),
            Err(e) => Err(Self::fail(&url, e)),
        }
    }

    fn check_stop(&self) -> Res<()> {
        if self.stop.load(Ordering::Relaxed) {
            return Err("dihentikan".into());
        }
        Ok(())
    }

    fn save_state(&self) -> Res<()> {
        let tmp = self.cfg.state.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(&self.seen).map_err(text)?).map_err(text)?;
        fs::rename(tmp, &self.cfg.state).map_err(text)
    }

    fn remember(&mut self, key: &str, local: String, remote: String) -> Res<()> {
        self.seen.insert(key.into(), (local, remote));
        self.save_state()
    }

    fn upload(&mut self, file: &Path, path: &str) -> Res<()> {
        let (total, time, local) = mark(file)?;
        let base = format!("/api/chunk{path}?id={total}-{time}");
        let mut offset: u64 = self.get(&base)?.into_string().map_err(text)?.parse().map_err(text)?;
        let mut f = fs::File::open(file).map_err(text)?;
        f.seek(SeekFrom::Start(offset)).map_err(text)?;
        loop {
            self.check_stop()?;
            let mut buf = vec![0; CHUNK.min(total.saturating_sub(offset)) as usize];
            f.read_exact(&mut buf).map_err(text)?;
            let url = format!("{base}&offset={offset}&total={total}");
            let reply = self
                .req("PUT", &url)
                .send_bytes(&buf)
                .map_err(|e| Self::fail(&url, e))?
                .into_string()
                .map_err(text)?;
            offset += buf.len() as u64;
            if offset >= total {
                if reply.is_empty() {
                    return Err("server belum menyelesaikan file".into());
                }
                self.moved += 1;
                return self.remember(path, local, reply);
            }
        }
    }

    fn download(&mut self, dest: &Path, path: &str, r: &Remote) -> Res<()> {
        let name = dest.file_name().and_then(|n| n.to_str()).ok_or("nama file tidak valid")?;
        let part = dest.with_file_name(format!(".part-{}-{}-{name}", r.size, r.modified));
        let mut out = fs::OpenOptions::new().create(true).append(true).open(&part).map_err(text)?;
        let have = out.metadata().map_err(text)?.len();
        if have < r.size {
            self.check_stop()?;
            let body = self.get(&format!("/api/chunk{path}?offset={have}"))?.into_reader();
            std::io::copy(&mut body.take(r.size - have), &mut out).map_err(text)?;
        }
        if out.metadata().map_err(text)?.len() != r.size {
            return Err(format!("unduhan {name} belum lengkap"));
        }
        fs::rename(part, dest).map_err(text)?;
        self.moved += 1;
        Ok(())
    }

    fn walk(&mut self, dir: &Path, path: &str) -> Res<()> {
        let list: Vec<Remote> =
            serde_json::from_reader(self.get(&format!("/api/list{path}"))?.into_reader()).map_err(text)?;
        // nama dari server tidak boleh keluar dari folder sinkron
        let remote: HashMap<String, Remote> = list
            .into_iter()
            .filter(|r| !r.name.starts_with('.') && !r.name.contains('/'))
            .map(|r| (r.name.clone(), r))
            .collect();
        let mut names: BTreeSet<String> = remote.keys().cloned().collect();
        for e in fs::read_dir(dir).map_err(text)? {
            if let Ok(name) = e.map_err(text)?.file_name().into_string() {
                if !name.starts_with('.') {
                    names.insert(name);
                }
            }
        }
        for name in names {
            self.check_stop()?;
            let local = dir.join(&name);
            let meta = fs::metadata(&local).ok();
            let r = remote.get(&name);
            let target = format!("{path}/{}", enc(&name));
            let local_dir = meta.as_ref().map(|m| m.is_dir());
            if local_dir == Some(true) || r.map_or(false, |r| r.dir) {
                // jangan campur file dan folder bernama sama
                if local_dir == Some(false) || r.map_or(false, |r| !r.dir) {
                    continue;
                }
                let key = format!("dir:{target}");
                if (meta.is_none() || r.is_none()) && self.seen.contains_key(&key) {
                    continue;
                }
                if r.is_none() {
                    self.make_dir(&target)?;
                }
                fs::create_dir_all(&local).map_err(text)?;
                self.walk(&local, &target)?;
                self.remember(&key, String::new(), String::new())?;
                continue;
            }
            // file yang masih ditulis (misalnya sedang merekam) ditunda
            let fresh = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .map_or(false, |age| age < Duration::from_secs(10));
            if fresh {
                continue;
            }
            let lm = match meta {
                Some(_) => Some(mark(&local)?),
                None => None,
            };
            let rm = r.map(|r| format!("{}:{}", r.size, r.modified));
            let old = self.seen.get(&target).cloned();
            let l_new = lm.as_ref().map_or(false, |l| Some(&l.2) != old.as_ref().map(|o| &o.0));
            let r_new = rm.as_ref().map_or(false, |m| Some(m) != old.as_ref().map(|o| &o.1));
            match (lm, r) {
                (Some(l), Some(r)) if old.is_none() && l.0 == r.size => {
                    self.remember(&target, l.2, format!("{}:{}", r.size, r.modified))?;
                }
                (Some(_), Some(r)) if l_new && r_new => {
                    // bentrok: simpan dua-duanya
                    let dot = name.rfind('.').filter(|&i| i > 0).unwrap_or(name.len());
                    let copy = format!("{} (server {}){}", &name[..dot], r.modified, &name[dot..]);
                    self.download(&dir.join(copy), &target, r)?;
                    self.upload(&local, &target)?;
                }
                (Some(_), _) if l_new => self.upload(&local, &target)?,
                (_, Some(r)) if r_new => {
                    self.download(&local, &target, r)?;
                    let done = mark(&local)?.2;
                    self.remember(&target, done, format!("{}:{}", r.size, r.modified))?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Satu putaran sinkron. Mengembalikan jumlah file yang dipindahkan.
pub fn sync_once(cfg: Config, stop: &AtomicBool) -> Res<u32> {
    // folder hilang (kartu SD dicabut) tidak boleh dianggap kosong
    if !cfg.folder.is_dir() {
        return Err("folder di HP tidak ditemukan".into());
    }
    let seen = fs::read(&cfg.state).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .timeout_write(Duration::from_secs(60))
        .build();
    let folder = cfg.folder.clone();
    let parts: Vec<String> = cfg.remote.split('/').filter(|p| !p.is_empty()).map(enc).collect();
    let mut s = Sync { cfg, agent, seen, stop, moved: 0 };
    let mut path = String::new();
    for part in parts {
        path = format!("{path}/{part}");
        s.make_dir(&path)?;
    }
    s.walk(&folder, &path)?;
    Ok(s.moved)
}
