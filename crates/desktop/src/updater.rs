//! In-app updates from GitHub Releases (needs latest.yml uploaded with each release).
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use duostra_server::{App, Updater, store::read_json, util::now};
use serde_json::{Value, json};
use sha2::{Digest, Sha512};
use std::{
    env, fs,
    io::Write,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::runtime::Handle;

const GRACE_MS: i64 = 48 * 3_600_000; // a downloaded update installs itself after 2 days if the user hasn't restarted
const RELEASE: &str = "https://github.com/milikski1/duostra/releases/latest/download";

pub struct Updates {
    state: Mutex<Value>,
    ready: Mutex<Option<(PathBuf, Vec<u8>)>>, // setup file and its expected hash
    pub app: OnceLock<Arc<App>>,
    data_dir: PathBuf,
    cache: PathBuf,
    rt: Handle,
    quit: Box<dyn Fn() + Send + Sync>,
    this: std::sync::Weak<Updates>,
}

/// Only an installed copy updates itself.
pub fn installed() -> bool {
    env::current_exe().is_ok_and(|e| e.with_file_name("Uninstall Duostra.exe").exists())
}

impl Updates {
    pub fn new(data_dir: PathBuf, cache: PathBuf, rt: Handle, quit: impl Fn() + Send + Sync + 'static) -> Arc<Updates> {
        let state = json!({ "state": if installed() { "idle" } else { "dev" }, "current": env!("CARGO_PKG_VERSION"), "version": null, "percent": 0, "deadline": null, "error": null });
        Arc::new_cyclic(|this| Updates { state: Mutex::new(state), ready: Default::default(), app: OnceLock::new(), data_dir, cache, rt, quit: Box::new(quit), this: this.clone() })
    }
    fn set(&self, patch: Value) {
        let mut s = self.state.lock().unwrap();
        for (k, v) in patch.as_object().into_iter().flatten() {
            s[k] = v.clone();
        }
        let s = s.clone();
        if let Some(a) = self.app.get() {
            a.hub.broadcast("update", &s);
        }
    }
    fn is(&self, states: &[&str]) -> bool {
        states.iter().any(|s| self.state.lock().unwrap()["state"] == *s)
    }

    /// Checks now, then every 4 hours; past the deadline installs, but never while live or recording.
    pub fn start(self: &Arc<Self>) {
        if !installed() {
            return;
        }
        self.check();
        let u = self.clone();
        self.rt.spawn(async move {
            for n in 1u64.. {
                tokio::time::sleep(Duration::from_secs(600)).await;
                if n.is_multiple_of(24) {
                    u.check();
                }
                let deadline = u.state.lock().unwrap()["deadline"].as_i64();
                if deadline.is_some_and(|d| now() > d) && !u.app.get().is_some_and(|a| is_live(a)) {
                    u.install();
                }
            }
        });
    }

    async fn run(&self) -> Result<()> {
        let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(30)).read_timeout(Duration::from_secs(60)).build()?;
        let yml = http.get(format!("{RELEASE}/latest.yml")).send().await?.error_for_status()?.text().await?;
        let (version, hash) = parse_yml(&yml).context("latest.yml is not readable")?;
        if !newer(&version, env!("CARGO_PKG_VERSION")) {
            self.set(json!({ "state": "current" }));
            return Ok(());
        }
        self.set(json!({ "state": "downloading", "version": version, "percent": 0 }));
        let file = self.cache.join("Duostra-Setup.exe");
        if !fs::read(&file).is_ok_and(|b| Sha512::digest(b)[..] == hash[..]) {
            let part = self.cache.join("Duostra-Setup.part");
            fs::create_dir_all(&self.cache)?;
            let mut res = http.get(format!("{RELEASE}/Duostra-Setup.exe")).send().await?.error_for_status()?;
            let total = res.content_length().unwrap_or(0).max(1);
            let (mut out, mut sha, mut got, mut shown) = (fs::File::create(&part)?, Sha512::new(), 0u64, 0u64);
            while let Some(chunk) = res.chunk().await? {
                out.write_all(&chunk)?;
                sha.update(&chunk);
                got += chunk.len() as u64;
                let percent = (got * 100 / total).min(100);
                if percent != shown {
                    shown = percent;
                    self.set(json!({ "percent": percent }));
                }
            }
            drop(out);
            ensure!(sha.finalize()[..] == hash[..], "The downloaded update is damaged (checksum mismatch)");
            fs::rename(part, &file)?;
        }
        // Remember when this version was first ready, so restarting the app doesn't reset the 2-day clock.
        let f = self.data_dir.join("update.json");
        let rec = read_json(&f);
        let first = rec["firstReady"].as_f64().map(|t| t as i64).filter(|_| rec["version"] == version.as_str()).unwrap_or_else(now);
        fs::write(f, json!({ "version": version, "firstReady": first }).to_string())?;
        *self.ready.lock().unwrap() = Some((file, hash));
        self.set(json!({ "state": "ready", "percent": 100, "deadline": first + GRACE_MS }));
        Ok(())
    }

    /// Starts the downloaded setup, if there is one. The setup waits for this process to end.
    pub fn run_setup(&self, restart: bool) {
        let Some((file, hash)) = self.ready.lock().unwrap().take() else { return };
        if fs::read(&file).is_ok_and(|b| Sha512::digest(b)[..] == hash[..]) {
            let _ = Command::new(file).raw_arg(if restart { "--updated /S --force-run" } else { "--updated /S" }).spawn();
        }
    }
}

impl Updater for Updates {
    fn state(&self) -> Value {
        self.state.lock().unwrap().clone()
    }
    fn check(&self) {
        if !installed() || self.is(&["ready", "downloading", "checking"]) {
            return;
        }
        self.set(json!({ "state": "checking", "error": null }));
        let Some(u) = self.this.upgrade() else { return };
        self.rt.spawn(async move {
            if let Err(e) = u.run().await {
                let e: String = e.to_string().chars().take(200).collect();
                u.set(json!({ "state": "error", "error": e }));
            }
        });
    }
    fn install(&self) -> bool {
        let ok = self.is(&["ready"]);
        if ok {
            (self.quit)();
        }
        ok
    }
}

fn is_live(a: &App) -> bool {
    let (obs, stats) = (a.obs.state(), a.hub.snapshot(duostra_server::hub::Scope::Full)["stats"].clone());
    [&obs["streaming"], &obs["recording"], &stats["twitch"]["live"], &stats["youtube"]["live"]].iter().any(|v| **v == true)
}

fn parse_yml(y: &str) -> Option<(String, Vec<u8>)> {
    let get = |k: &str| y.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().trim_matches(['\'', '"']).to_string());
    let hash = STANDARD.decode(get("sha512:")?).ok().filter(|h| h.len() == 64)?;
    Some((get("version:")?, hash))
}
fn newer(a: &str, b: &str) -> bool {
    let v = |s: &str| s.split('.').map(|n| n.parse::<u32>().ok()).collect::<Option<Vec<_>>>();
    matches!((v(a), v(b)), (Some(a), Some(b)) if a > b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("1.0.10", "1.0.9") && newer("1.1.0", "1.0.6"));
        assert!(!newer("1.1.0", "1.1.0") && !newer("1.0.9", "1.1.0") && !newer("junk", "1.1.0"));
    }
    #[test]
    fn reads_electron_builder_and_own_yml() {
        let h = STANDARD.encode([7u8; 64]);
        let y = format!("version: 1.2.3\nfiles:\n  - url: Duostra-Setup.exe\n    sha512: other\n    size: 5\npath: Duostra-Setup.exe\nsha512: {h}\nreleaseDate: '2026-01-01T00:00:00.000Z'\n");
        assert_eq!(parse_yml(&y), Some(("1.2.3".into(), vec![7; 64])));
        assert_eq!(parse_yml("version: 1.2.3\n"), None);
    }
}
