// Settings (plain JSON) + secrets (encrypted when a secretBox is provided, e.g. Electron safeStorage / Windows DPAPI).
import fs from 'node:fs';
import path from 'node:path';

export const DEFAULTS = {
  appearance: { theme: 'dark', fontSize: 14, spacing: 'normal', compact: false, showTimestamps: true, showBadges: true, twitchColor: '#9146FF', youtubeColor: '#FF0033', accent: '#8B5CF6' },
  highlights: { mentions: true, mods: true, subs: false, members: false, paid: true, first: true, keywords: [], users: [], sound: false },
  alerts: {
    enabled: { follow: true, sub: true, gift: true, raid: true, cheer: true, redeem: true, superchat: true, supersticker: true, member: true, giftmember: true },
    sound: 'chime', volume: 0.6, duration: 6, desktop: false, twitchColor: '#9146FF', youtubeColor: '#FF0033'
  },
  history: { enabled: false, retentionDays: 30 },
  obs: { url: 'ws://127.0.0.1:4455', autoConnect: false },
  overlay: { theme: 'glass', chatStyle: 'box', boxOpacity: 0.55, boxTitle: 'Live chat', showChat: true, showAlerts: true, showViewers: false, selectedOnly: false, font: 'Segoe UI', fontSize: 22, animation: 'slide', duration: 30, showNames: true, showBadges: true, customCss: '' },
  // Per-widget overlay options (each widget is its own OBS browser source: overlay.html?key=…&w=<id>).
  widgets: {
    alerts: { sound: false },
    goal: { type: 'follow', start: 0, target: 50, title: 'Follower goal' },
    webcam: { name: '', radius: 24, thickness: 6, glow: true },
    lowerthird: { title: '', subtitle: '' },
    socials: { items: '', seconds: 6 },
    scenes: { starting: 'Starting soon', brb: 'Be right back', ending: 'Thanks for watching!', subtitle: '', countdown: 5, showChat: true }
  },
  youtube: { minPollMs: 8000 },
  reconnect: { maxDelayMs: 30000 },
  quickReplies: ['Thanks for the follow! 💜', 'Be right back!', 'GG everyone!'],
  layout: { rightSidebar: true, importantPanel: true }
};

/** Deep-merge `patch` into `base`, keeping only keys and types that exist in `shape` (trust-boundary validation). */
export function merge(shape, base, patch) {
  if (patch === undefined) return base;
  if (Array.isArray(shape)) return Array.isArray(patch) ? patch.filter(x => typeof x === 'string').slice(0, 200).map(s => s.slice(0, 500)) : base;
  if (shape === null || typeof shape !== 'object') {
    if (typeof patch !== typeof shape) return base;
    return typeof patch === 'string' ? patch.slice(0, 20000) : patch;
  }
  if (typeof patch !== 'object' || patch === null) return base;
  const out = { ...base };
  for (const k of Object.keys(shape)) out[k] = merge(shape[k], base?.[k] ?? shape[k], patch[k]);
  return out;
}

export class Store {
  constructor(dir, secretBox = null) {
    this.dir = dir;
    this.box = secretBox;
    fs.mkdirSync(dir, { recursive: true });
    this.settingsFile = path.join(dir, 'settings.json');
    this.secretsFile = path.join(dir, 'secrets.bin');
    this.settings = merge(DEFAULTS, structuredClone(DEFAULTS), readJson(this.settingsFile));
    this.secrets = this.#loadSecrets();
  }
  get encrypted() { return !!this.box; }
  #loadSecrets() {
    let raw;
    try { raw = fs.readFileSync(this.secretsFile); } catch { return {}; }
    try { return JSON.parse(this.box ? this.box.decrypt(raw) : raw.toString('utf8')); } catch {}
    // Plaintext file written by standalone mode: migrate to encrypted storage.
    try { const s = JSON.parse(raw.toString('utf8')); if (this.box) { this.secrets = s; this.setSecret('_migrated', true); } return s; } catch {}
    // Unreadable (e.g. encrypted with another folder's key): set it aside instead of overwriting it later.
    try { fs.renameSync(this.secretsFile, `${this.secretsFile}.unreadable-${Date.now()}.bak`); } catch {}
    return {};
  }
  updateSettings(patch) {
    this.settings = merge(DEFAULTS, this.settings, patch);
    atomicWrite(this.settingsFile, JSON.stringify(this.settings, null, 2));
    return this.settings;
  }
  getSecret(k) { return this.secrets[k]; }
  setSecret(k, v) {
    if (v == null) delete this.secrets[k]; else this.secrets[k] = v;
    const txt = JSON.stringify(this.secrets);
    atomicWrite(this.secretsFile, this.box ? this.box.encrypt(txt) : txt);
  }
}

function readJson(f) { try { return JSON.parse(fs.readFileSync(f, 'utf8')); } catch { return {}; } }
function atomicWrite(f, data) { fs.writeFileSync(f + '.tmp', data); fs.renameSync(f + '.tmp', f); }
