//! Settings (plain JSON) + secrets (encrypted when a SecretBox is provided, i.e. in the desktop app).
use crate::util::{now, truncate};
use serde_json::{Map, Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

pub trait SecretBox: Send + Sync {
    fn encrypt(&self, s: &str) -> io::Result<Vec<u8>>;
    fn decrypt(&self, b: &[u8]) -> io::Result<String>;
}

pub static DEFAULTS: LazyLock<Value> = LazyLock::new(|| {
    json!({
        "appearance": { "theme": "dark", "fontSize": 14, "spacing": "normal", "compact": false, "showTimestamps": true, "showBadges": true, "twitchColor": "#9146FF", "youtubeColor": "#FF0033", "accent": "#8B5CF6" },
        "highlights": { "mentions": true, "mods": true, "subs": false, "members": false, "paid": true, "first": true, "keywords": [], "users": [], "sound": false },
        "alerts": {
            "enabled": { "follow": true, "sub": true, "gift": true, "raid": true, "cheer": true, "redeem": true, "superchat": true, "supersticker": true, "member": true, "giftmember": true },
            "sound": "chime", "volume": 0.6, "duration": 6, "desktop": false, "twitchColor": "#9146FF", "youtubeColor": "#FF0033"
        },
        "history": { "enabled": false, "retentionDays": 30 },
        "obs": { "url": "ws://127.0.0.1:4455", "autoConnect": false },
        "overlay": { "theme": "glass", "chatStyle": "box", "boxOpacity": 0.55, "boxTitle": "Live chat", "showChat": true, "showAlerts": true, "showViewers": false, "selectedOnly": false, "font": "Segoe UI", "fontSize": 22, "animation": "slide", "duration": 30, "showNames": true, "showBadges": true, "customCss": "" },
        // Per-widget overlay options (each widget is its own OBS browser source: overlay.html?key=…&w=<id>).
        "widgets": {
            "alerts": { "sound": false },
            "goal": { "type": "follow", "start": 0, "target": 50, "title": "Follower goal" },
            "webcam": { "name": "", "radius": 24, "thickness": 6, "glow": true },
            "lowerthird": { "title": "", "subtitle": "" },
            "socials": { "items": "", "seconds": 6 },
            "scenes": { "starting": "Starting soon", "brb": "Be right back", "ending": "Thanks for watching!", "subtitle": "", "countdown": 5, "showChat": true }
        },
        "youtube": { "minPollMs": 8000 },
        "reconnect": { "maxDelayMs": 30000 },
        "quickReplies": ["Thanks for the follow! 💜", "Be right back!", "GG everyone!"],
        "layout": { "rightSidebar": true, "importantPanel": true }
    })
});

/// Deep-merge `patch` into `base`, keeping only keys and types that exist in `shape` (trust-boundary validation).
pub fn merge(shape: &Value, base: &Value, patch: &Value) -> Value {
    match (shape, patch) {
        (Value::Array(_), Value::Array(p)) => p.iter().filter_map(Value::as_str).take(200).map(|s| truncate(s, 500)).collect(),
        (Value::Object(sh), Value::Object(p)) => {
            let mut out = base.as_object().cloned().unwrap_or_default();
            for (k, s) in sh {
                let b = base.get(k).filter(|v| !v.is_null()).unwrap_or(s);
                let v = p.get(k).map_or_else(|| b.clone(), |p| merge(s, b, p));
                out.insert(k.clone(), v);
            }
            Value::Object(out)
        }
        (Value::String(_), Value::String(p)) => truncate(p, 20000).into(),
        (Value::Number(_), Value::Number(_)) | (Value::Bool(_), Value::Bool(_)) => patch.clone(),
        _ => base.clone(),
    }
}

pub struct Store {
    pub dir: PathBuf,
    sbox: Option<Box<dyn SecretBox>>,
    settings: Mutex<Value>,
    secrets: Mutex<Map<String, Value>>,
}

impl Store {
    pub fn new(dir: &Path, sbox: Option<Box<dyn SecretBox>>) -> io::Result<Store> {
        fs::create_dir_all(dir)?;
        let s = Store {
            settings: Mutex::new(merge(&DEFAULTS, &DEFAULTS, &read_json(&dir.join("settings.json")))),
            dir: dir.to_path_buf(),
            sbox,
            secrets: Default::default(),
        };
        s.load_secrets();
        Ok(s)
    }
    pub fn encrypted(&self) -> bool {
        self.sbox.is_some()
    }
    fn secrets_file(&self) -> PathBuf {
        self.dir.join("secrets.bin")
    }
    fn load_secrets(&self) {
        let Ok(raw) = fs::read(self.secrets_file()) else { return };
        let parse = |b: &[u8]| serde_json::from_slice::<Map<String, Value>>(b).ok();
        let decrypted = self.sbox.as_ref().and_then(|b| b.decrypt(&raw).ok()).and_then(|s| parse(s.as_bytes()));
        if let Some(s) = decrypted {
            *self.secrets.lock().unwrap() = s;
        } else if let Some(s) = parse(&raw) {
            *self.secrets.lock().unwrap() = s;
            // Plaintext file written by standalone mode: migrate to encrypted storage.
            if self.sbox.is_some() {
                self.set_secret("_migrated", json!(true));
            }
        } else {
            // Unreadable (e.g. encrypted with another folder's key): set it aside instead of overwriting it later.
            let _ = fs::rename(self.secrets_file(), self.dir.join(format!("secrets.bin.unreadable-{}.bak", now())));
        }
    }
    pub fn settings(&self) -> Value {
        self.settings.lock().unwrap().clone()
    }
    /// One setting by JSON pointer, e.g. "/obs/url".
    pub fn setting(&self, ptr: &str) -> Value {
        self.settings.lock().unwrap().pointer(ptr).cloned().unwrap_or_default()
    }
    pub fn update_settings(&self, patch: &Value) -> io::Result<Value> {
        let mut s = self.settings.lock().unwrap();
        let next = merge(&DEFAULTS, &s, patch);
        atomic_write(&self.dir.join("settings.json"), serde_json::to_string_pretty(&next)?.as_bytes())?;
        *s = next.clone();
        Ok(next)
    }
    pub fn secret(&self, k: &str) -> Value {
        self.secrets.lock().unwrap().get(k).cloned().unwrap_or_default()
    }
    /// Null removes the secret.
    pub fn set_secret(&self, k: &str, v: Value) {
        self.update_secret(k, |cur| *cur = v);
    }
    pub fn update_secret(&self, k: &str, f: impl FnOnce(&mut Value)) {
        let mut m = self.secrets.lock().unwrap();
        let mut v = m.remove(k).unwrap_or_default();
        f(&mut v);
        if !v.is_null() {
            m.insert(k.into(), v);
        }
        let txt = serde_json::to_string(&*m).unwrap();
        let data = match &self.sbox {
            Some(b) => b.encrypt(&txt),
            None => Ok(txt.into_bytes()),
        };
        if let Err(e) = data.and_then(|d| atomic_write(&self.secrets_file(), &d)) {
            eprintln!("[store] Could not save secrets: {e}");
        }
    }
}

pub fn read_json(f: &Path) -> Value {
    fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn atomic_write(f: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = f.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(tmp, f)
}
