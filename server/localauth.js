// Local access control: localhost is NOT trusted by itself. Every UI client needs a session cookie,
// obtained via a one-time pairing code (desktop app gets one automatically). Overlay uses a read-only key.
import { rand, sha256 } from './util.js';

export class LocalAuth {
  constructor(store) {
    this.store = store;
    this.codes = new Map();
    if (!store.getSecret('overlayKey')) store.setSecret('overlayKey', rand(18));
  }
  get sessions() { return this.store.getSecret('sessions') || []; }
  createSession(label) {
    const token = rand(32);
    const list = this.sessions.filter(s => s.label !== label || label === 'paired').slice(-20);
    list.push({ h: sha256(token), label, created: Date.now() });
    this.store.setSecret('sessions', list);
    return token;
  }
  check(token) { if (!token) return false; const h = sha256(token); return this.sessions.some(s => s.h === h); }
  createPairCode(ttlMs = 10 * 60_000) {
    const code = rand(9);
    this.codes.set(code, Date.now() + ttlMs);
    return code;
  }
  redeem(code) {
    const exp = this.codes.get(code);
    this.codes.delete(code);
    return exp && exp > Date.now() ? this.createSession('paired') : null;
  }
  revokeAll() { this.store.setSecret('sessions', []); }
  get overlayKey() { return this.store.getSecret('overlayKey'); }
  checkOverlay(k) { return !!k && k === this.overlayKey; }
  rotateOverlay() { this.store.setSecret('overlayKey', rand(18)); return this.overlayKey; }
}

export const parseCookies = h => Object.fromEntries((h || '').split(';').map(c => c.trim().split('=')).filter(p => p[0]).map(([k, ...v]) => [k, decodeURIComponent(v.join('='))]));
export const sessionCookie = token => `sf_session=${token}; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000`;
