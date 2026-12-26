//! One-time move of data from the pre-rename folder (%APPDATA%\StreamFusion) into the Duostra folder.
//! After it runs, a marker file stops it from ever running again, so updates and reinstalls keep using
//! the Duostra folder. Nothing is deleted: the old folder stays, and anything it replaces is kept as .bak.
use std::{fs, io, path::Path};

// 'Local State' holds the key the desktop app's encrypted secrets.bin needs: they must move together.
const FILES: [&str; 7] = ["secrets.bin", "Local State", "settings.json", "history.db", "history.db-wal", "history.db-shm", "window.json"];
// v2: the first version (v1.0.3) missed 'Local State' and settings.json, so it runs once more where only v1 ran.
pub const MARKER: &str = ".migrated-from-streamfusion-v2";

/// Returns true if data was copied.
pub fn migrate_legacy(legacy: &Path, data: &Path) -> io::Result<bool> {
    let marker = data.join(MARKER);
    if marker.exists() || !legacy.join("secrets.bin").exists() {
        return Ok(false);
    }
    fs::create_dir_all(data)?;
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let stamp = now.replace([':', '.'], "-");
    for f in FILES {
        let (src, dst) = (legacy.join(f), data.join(f));
        if dst.exists() {
            fs::rename(&dst, data.join(format!("{f}.before-migration-{stamp}.bak")))?;
        }
        if src.exists() {
            fs::copy(src, dst)?;
        }
    }
    fs::write(marker, format!("Copied from {} on {now}\n", legacy.display()))?;
    Ok(true)
}
