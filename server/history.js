// Optional local chat history (SQLite via Node's built-in node:sqlite). Off by default; user opts in.
import path from 'node:path';
import { csvCell } from './util.js';

export class History {
  static async open(dir, store, hub) {
    try {
      const { DatabaseSync } = await import('node:sqlite');
      return new History(new DatabaseSync(path.join(dir, 'history.db')), store);
    } catch (e) { hub?.log('warn', 'history', `SQLite unavailable, history disabled: ${e.message}`); return null; }
  }

  constructor(db, store) {
    this.db = db; this.store = store;
    db.exec(`CREATE TABLE IF NOT EXISTS messages(key TEXT PRIMARY KEY, platform TEXT NOT NULL, ts INTEGER NOT NULL, user_id TEXT, user_name TEXT, text TEXT, paid TEXT);
      CREATE INDEX IF NOT EXISTS ix_ts ON messages(ts); CREATE INDEX IF NOT EXISTS ix_user ON messages(user_name COLLATE NOCASE);`);
    this.ins = db.prepare('INSERT OR IGNORE INTO messages VALUES (?,?,?,?,?,?,?)');
    this.prune();
    this.pruneTimer = setInterval(() => this.prune(), 3600_000); this.pruneTimer.unref?.();
  }

  get enabled() { return this.store.settings.history.enabled; }
  add(m) { if (this.enabled) this.ins.run(`${m.platform}:${m.id}`, m.platform, m.ts, m.user.id ?? null, m.user.name ?? null, m.text, m.paid?.amount ?? null); }
  // Respect platform deletions: deleted/banned content is removed from local history.
  delete(platform, id) { this.db.prepare('DELETE FROM messages WHERE key = ?').run(`${platform}:${id}`); }
  deleteUser(platform, userId) { this.db.prepare('DELETE FROM messages WHERE platform = ? AND user_id = ?').run(platform, userId); }
  clear() { this.db.exec('DELETE FROM messages'); this.db.exec('VACUUM'); }
  prune() { this.db.prepare('DELETE FROM messages WHERE ts < ?').run(Date.now() - this.store.settings.history.retentionDays * 86400_000); }
  count() { return this.db.prepare('SELECT COUNT(*) AS n FROM messages').get().n; }

  #where({ q, platform, user, from, to }) {
    const w = [], p = [];
    if (q) { w.push("text LIKE ? ESCAPE '\\'"); p.push(`%${String(q).replace(/[\\%_]/g, '\\$&')}%`); }
    if (platform === 'twitch' || platform === 'youtube') { w.push('platform = ?'); p.push(platform); }
    if (user) { w.push('user_name = ? COLLATE NOCASE'); p.push(String(user)); }
    if (from) { w.push('ts >= ?'); p.push(Number(from)); }
    if (to) { w.push('ts <= ?'); p.push(Number(to)); }
    return [w.length ? 'WHERE ' + w.join(' AND ') : '', p];
  }

  search(f = {}) {
    const [where, p] = this.#where(f);
    const limit = Math.min(Number(f.limit) || 200, 1000);
    return this.db.prepare(`SELECT platform, ts, user_name AS user, text, paid FROM messages ${where} ORDER BY ts DESC LIMIT ${limit}`).all(...p);
  }

  /** Messages per bucket (default 5 min) for the last `hours`. */
  activity(hours = 24, bucketMin = 5) {
    const b = bucketMin * 60000;
    return this.db.prepare(`SELECT (ts / ${b}) * ${b} AS t, SUM(platform='twitch') AS twitch, SUM(platform='youtube') AS youtube FROM messages WHERE ts >= ? GROUP BY t ORDER BY t`).all(Date.now() - hours * 3600_000);
  }

  *csv(f = {}) {
    const [where, p] = this.#where(f);
    yield 'timestamp,platform,user,message,paid\n';
    for (const r of this.db.prepare(`SELECT * FROM messages ${where} ORDER BY ts`).iterate(...p))
      yield [new Date(r.ts).toISOString(), r.platform, r.user_name, r.text, r.paid].map(csvCell).join(',') + '\n';
  }
}
