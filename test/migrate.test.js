import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { migrateLegacy, MARKER } from '../server/migrate.js';

const tmp = () => fs.mkdtempSync(path.join(os.tmpdir(), 'mig-'));

test('migrate: copies old data over an empty new store once, keeps backups, never repeats', () => {
  const legacy = tmp(), data = tmp();
  fs.writeFileSync(path.join(legacy, 'secrets.bin'), 'REAL-ACCOUNTS');
  fs.writeFileSync(path.join(legacy, 'window.json'), '{"width":1000}');
  fs.writeFileSync(path.join(data, 'secrets.bin'), 'EMPTY');

  assert.equal(migrateLegacy(legacy, data), true);
  assert.equal(fs.readFileSync(path.join(data, 'secrets.bin'), 'utf8'), 'REAL-ACCOUNTS');
  assert.equal(fs.readFileSync(path.join(data, 'window.json'), 'utf8'), '{"width":1000}');
  assert.ok(fs.existsSync(path.join(data, MARKER)));
  const bak = fs.readdirSync(data).find(f => f.startsWith('secrets.bin.before-migration-'));
  assert.equal(fs.readFileSync(path.join(data, bak), 'utf8'), 'EMPTY');
  assert.ok(fs.existsSync(path.join(legacy, 'secrets.bin')), 'old folder is left in place');

  // Later starts (updates) must not overwrite data created in the new folder.
  fs.writeFileSync(path.join(data, 'secrets.bin'), 'NEWER');
  assert.equal(migrateLegacy(legacy, data), false);
  assert.equal(fs.readFileSync(path.join(data, 'secrets.bin'), 'utf8'), 'NEWER');
});

test('migrate: does nothing without old data', () => {
  const data = tmp();
  assert.equal(migrateLegacy(path.join(data, 'missing'), data), false);
  assert.ok(!fs.existsSync(path.join(data, MARKER)));
});
