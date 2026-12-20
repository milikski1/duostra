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

test('store: an unreadable secrets file is set aside as .bak, never overwritten', async () => {
  const { Store } = await import('../server/store.js');
  const dir = tmp();
  fs.writeFileSync(path.join(dir, 'secrets.bin'), 'v10-encrypted-with-another-key');
  const box = { encrypt: s => Buffer.from('ENC:' + s), decrypt: b => { const t = b.toString(); if (!t.startsWith('ENC:')) throw new Error('bad key'); return t.slice(4); } };
  const s = new Store(dir, box);
  s.setSecret('x', 1);
  const bak = fs.readdirSync(dir).find(f => f.startsWith('secrets.bin.unreadable-'));
  assert.ok(bak, 'backup kept');
  assert.equal(fs.readFileSync(path.join(dir, bak), 'utf8'), 'v10-encrypted-with-another-key');
});

test('migrate: copies Local State and settings with the secrets', () => {
  const legacy = tmp(), data = tmp();
  for (const f of ['secrets.bin', 'Local State', 'settings.json']) fs.writeFileSync(path.join(legacy, f), f);
  migrateLegacy(legacy, data);
  for (const f of ['secrets.bin', 'Local State', 'settings.json']) assert.equal(fs.readFileSync(path.join(data, f), 'utf8'), f);
});

test('migrate: does nothing without old data', () => {
  const data = tmp();
  assert.equal(migrateLegacy(path.join(data, 'missing'), data), false);
  assert.ok(!fs.existsSync(path.join(data, MARKER)));
});
