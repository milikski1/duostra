// One-time move of data from the pre-rename folder (%APPDATA%\StreamFusion) into the Duostra folder.
// After it runs, a marker file stops it from ever running again, so updates and reinstalls keep using
// the Duostra folder. Nothing is deleted: the old folder stays, and anything it replaces is kept as .bak.
import fs from 'node:fs';
import path from 'node:path';

const FILES = ['secrets.bin', 'history.db', 'history.db-wal', 'history.db-shm', 'window.json'];
export const MARKER = '.migrated-from-streamfusion';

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
