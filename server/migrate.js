// One-time move of data from the pre-rename folder (%APPDATA%\StreamFusion) into the Duostra folder.
// After it runs, a marker file stops it from ever running again, so updates and reinstalls keep using
// the Duostra folder. Nothing is deleted: the old folder stays, and anything it replaces is kept as .bak.
import fs from 'node:fs';
import path from 'node:path';

// 'Local State' holds the key the desktop app's encrypted secrets.bin needs: they must move together.
// It has to be copied before Chromium reads it, i.e. before app 'ready' (main.js runs this at top level).
const FILES = ['secrets.bin', 'Local State', 'settings.json', 'history.db', 'history.db-wal', 'history.db-shm', 'window.json'];
// v2: the first version (v1.0.3) missed 'Local State' and settings.json, so it runs once more where only v1 ran.
export const MARKER = '.migrated-from-streamfusion-v2';

/** @returns {boolean} true if data was copied */
export function migrateLegacy(legacyDir, dataDir) {
  const marker = path.join(dataDir, MARKER);
  if (fs.existsSync(marker) || !fs.existsSync(path.join(legacyDir, 'secrets.bin'))) return false;
  fs.mkdirSync(dataDir, { recursive: true });
  const stamp = new Date().toISOString().replace(/[:.]/g, '-');
  for (const f of FILES) {
    const src = path.join(legacyDir, f), dst = path.join(dataDir, f);
    if (fs.existsSync(dst)) fs.renameSync(dst, `${dst}.before-migration-${stamp}.bak`);
    if (fs.existsSync(src)) fs.copyFileSync(src, dst);
  }
  fs.writeFileSync(marker, `Copied from ${legacyDir} on ${new Date().toISOString()}\n`);
  return true;
}
