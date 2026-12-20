import crypto from 'node:crypto';

export const rand = (n = 32) => crypto.randomBytes(n).toString('base64url');
export const sha256 = s => crypto.createHash('sha256').update(s).digest('base64url');
export const sleep = ms => new Promise(r => setTimeout(r, ms));

/** Token bucket: `capacity` sends per `windowMs`. take() returns 0 when allowed, else ms to wait. */
export class TokenBucket {
  constructor(capacity, windowMs, now = Date.now) {
    Object.assign(this, { capacity, rate: capacity / windowMs, now, tokens: capacity, last: now() });
  }
  take() {
    const t = this.now();
    this.tokens = Math.min(this.capacity, this.tokens + (t - this.last) * this.rate);
    this.last = t;
    if (this.tokens >= 1) { this.tokens -= 1; return 0; }
    return Math.ceil((1 - this.tokens) / this.rate);
  }
}

/** Insert keeping chronological order by platform timestamp (network/poll delay safe), cap length. */
export function insertSorted(arr, item, cap = 1000) {
  let i = arr.length;
  while (i > 0 && arr[i - 1].ts > item.ts) i--;
  arr.splice(i, 0, item);
  if (arr.length > cap) arr.splice(0, arr.length - cap);
  return i;
}

/** Exponential backoff with jitter. */
export const backoff = (attempt, max = 30000) => Math.min(max, 1000 * 2 ** attempt) + Math.floor(Math.random() * 500);

export class ApiError extends Error {
  constructor(message, { status = 0, code = '', retryAfterMs = 0 } = {}) {
    super(message); Object.assign(this, { status, code, retryAfterMs });
  }
}

/** Highlight reasons + suspicious heuristics for a normalized message. */
export function classify(msg, hl, selfNames = []) {
  const reasons = [];
  const text = msg.text || '';
  const lower = text.toLowerCase();
  const u = msg.user;
  if (hl.mentions && selfNames.some(n => n && new RegExp(`(^|\\W)@?${escapeRe(n.toLowerCase())}(\\W|$)`).test(lower))) reasons.push('mention');
  if (hl.mods && (u.isMod || u.isOwner || u.isBroadcaster)) reasons.push('mod');
  if (hl.subs && u.isSub) reasons.push('sub');
  if (hl.members && u.isMember) reasons.push('member');
  if (hl.paid && msg.paid) reasons.push('paid');
  if (hl.first && msg.first) reasons.push('first');
  if (hl.keywords?.some(k => k && lower.includes(k.toLowerCase()))) reasons.push('keyword');
  if (hl.users?.some(n => n && n.toLowerCase() === (u.name || '').toLowerCase())) reasons.push('user');
  let sus = null;
  const letters = text.replace(/[^a-zA-Z]/g, '');
  if (/https?:\/\/|www\.|\b[a-z0-9-]+\.(ru|xyz|tk|top|gg|ly)\b/i.test(text)) sus = 'link';
  else if (letters.length >= 15 && letters.replace(/[^A-Z]/g, '').length / letters.length > 0.8) sus = 'caps';
  else if (/(.)\1{14,}/.test(text)) sus = 'repeat';
  else if (/(follow|viewers?|primes?)\b.*\b(cheap|buy|best)\b|\bbuy\b.*\bfollowers\b/i.test(text)) sus = 'spam';
  return { hl: reasons, sus };
}
const escapeRe = s => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** CSV cell escaping incl. spreadsheet formula-injection guard. */
export function csvCell(v) {
  let s = v == null ? '' : String(v);
  if (/^[=+\-@\t\r]/.test(s)) s = "'" + s;
  return /[",\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}
