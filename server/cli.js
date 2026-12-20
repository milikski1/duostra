// Standalone (no desktop app) entry: `npm start`. Tokens stored unencrypted here; the desktop app encrypts them with Windows DPAPI.
import path from 'node:path';
import os from 'node:os';
import fs from 'node:fs';
import { startServer } from './index.js';

const base = process.env.APPDATA || os.homedir();
const legacy = path.join(base, 'StreamFusion'); // pre-rename data folder
const dataDir = process.env.DUOSTRA_DATA || (fs.existsSync(path.join(legacy, 'secrets.bin')) && !fs.existsSync(path.join(base, 'Duostra', 'secrets.bin')) ? legacy : path.join(base, 'Duostra'));
const s = await startServer({ dataDir });
console.log(`\nDuostra running at ${s.url}`);
console.log(`Open this one-time pairing link (valid 10 min):\n  ${s.url}/pair?code=${s.auth.createPairCode()}\n`);
const stop = async () => { await s.close(); process.exit(0); };
process.on('SIGINT', stop); process.on('SIGTERM', stop);
