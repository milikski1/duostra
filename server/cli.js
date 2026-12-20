// Standalone (no desktop app) entry: `npm start`. Tokens stored unencrypted here; the desktop app encrypts them with Windows DPAPI.
import path from 'node:path';
import os from 'node:os';
import { startServer } from './index.js';
import { migrateLegacy } from './migrate.js';

const base = process.env.APPDATA || os.homedir();
const dataDir = process.env.DUOSTRA_DATA || path.join(base, 'Duostra');
if (!process.env.DUOSTRA_DATA) migrateLegacy(path.join(base, 'StreamFusion'), dataDir); // one-time copy of pre-rename data
const s = await startServer({ dataDir });
console.log(`\nDuostra running at ${s.url}`);
console.log(`Open this one-time pairing link (valid 10 min):\n  ${s.url}/pair?code=${s.auth.createPairCode()}\n`);
const stop = async () => { await s.close(); process.exit(0); };
process.on('SIGINT', stop); process.on('SIGTERM', stop);
