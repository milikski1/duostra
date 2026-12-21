// Central state: one set of platform connections shared by desktop app, OBS dock and overlay clients.
import fs from 'node:fs';
import path from 'node:path';
import { insertSorted, classify } from './util.js';

const PUBLIC_USER = u => ({ name: u.name, color: u.color, badges: u.badges, isMod: u.isMod, isOwner: u.isOwner, isBroadcaster: u.isBroadcaster, isSub: u.isSub, isMember: u.isMember, isVip: u.isVip, isVerified: u.isVerified });

export class Hub {
  constructor(store, history) {
    this.store = store;
    this.history = history;
    this.messages = [];
    this.events = [];
    this.logs = [];
    this.clients = new Set();
    this.selfNames = {};
    this.status = { twitch: { state: 'disconnected' }, youtube: { state: 'disconnected' } };
    this.stats = { twitch: {}, youtube: {} };
    this.counts = { twitch: 0, youtube: 0 };
    this.recent = [];             // receive timestamps for messages/minute
    this.minutes = new Map();     // minute -> {twitch, youtube} for last 3h
    this.sessionStart = Date.now();
    this.trend = [];              // one {m, twitch, youtube} viewer sample per minute while live, last 3h
    this.goalsFile = path.join(store.dir, 'goals.json');
    this.goalCounts = readCounts(this.goalsFile); // real events since the last goal reset, by type; survives restarts
    this.timer = setInterval(() => this.broadcast('stats', this.statsSnapshot()), 5000);
    this.timer.unref?.();
  }

  log(level, source, msg) {
    this.logs.push({ ts: Date.now(), level, source, msg: String(msg).slice(0, 500) });
    if (this.logs.length > 300) this.logs.shift();
    if (level !== 'debug') console.log(`[${source}] ${msg}`);
  }

  addMessage(msg) {
    msg.rx = Date.now();
    const names = Object.values(this.selfNames);
    Object.assign(msg, classify(msg, this.store.settings.highlights, names));
    insertSorted(this.messages, msg, 1000);
    this.counts[msg.platform] = (this.counts[msg.platform] || 0) + 1;
    this.recent.push({ t: msg.rx, p: msg.platform });
    const m = Math.floor(msg.rx / 60000);
    const b = this.minutes.get(m) || { twitch: 0, youtube: 0 };
    b[msg.platform]++; this.minutes.set(m, b);
    if (this.minutes.size > 180) this.minutes.delete(this.minutes.keys().next().value);
    this.history?.add(msg);
    this.broadcast('chat', msg);
  }

  addEvent(ev) {
    ev.id ||= `${ev.platform}:${ev.type}:${Date.now()}:${Math.random().toString(36).slice(2, 7)}`;
    ev.ts ||= Date.now();
    this.events.unshift(ev);
    if (this.events.length > 200) this.events.pop();
    if (!ev.simulated) this.#setGoals({ ...this.goalCounts, [ev.type]: (this.goalCounts[ev.type] || 0) + 1 }); // test alerts never count toward goals
    this.broadcast('event', ev);
  }

  resetGoals() { this.#setGoals({}); }
  #setGoals(counts) {
    this.goalCounts = counts;
    try { fs.writeFileSync(this.goalsFile, JSON.stringify(counts)); } catch (e) { this.log('warn', 'goals', `Could not save goal progress: ${e.message}`); }
    this.broadcast('goals', counts);
  }

  deleteMessage(platform, id) {
    const m = this.messages.find(x => x.platform === platform && x.id === id);
    if (m) m.deleted = true;
    this.history?.delete(platform, id);
    this.broadcast('delete', { platform, id });
  }

  clearUser(platform, userId) {
    const ids = [];
    for (const m of this.messages) if (m.platform === platform && m.user.id === userId) { m.deleted = true; ids.push(m.id); }
    this.history?.deleteUser(platform, userId);
    this.broadcast('clearUser', { platform, ids });
  }

  setStatus(platform, patch) {
    this.status[platform] = { ...this.status[platform], ...patch, at: Date.now() };
    this.broadcast('status', this.status);
  }

  setStats(platform, patch) {
    this.stats[platform] = { ...this.stats[platform], ...patch, at: Date.now() };
    this.broadcast('stats', this.statsSnapshot());
  }

  statsSnapshot() {
    const now = Date.now();
    while (this.recent.length && this.recent[0].t < now - 60000) this.recent.shift();
    const mpm = { twitch: 0, youtube: 0 };
    for (const r of this.recent) mpm[r.p]++;
    const tv = this.stats.twitch.live ? this.stats.twitch.viewers || 0 : 0;
    const yv = this.stats.youtube.live ? this.stats.youtube.viewers || 0 : 0;
    if (this.stats.twitch.live || this.stats.youtube.live) {
      const m = Math.floor(now / 60000) * 60000, s = { m, twitch: this.stats.twitch.live ? this.stats.twitch.viewers || 0 : 0, youtube: this.stats.youtube.live ? this.stats.youtube.viewers || 0 : 0 };
      if (this.trend.at(-1)?.m === m) this.trend[this.trend.length - 1] = s; else this.trend.push(s);
      if (this.trend.length > 180) this.trend.shift();
    }
    const starts = [this.stats.twitch, this.stats.youtube].filter(s => s.live && s.startedAt).map(s => Date.parse(s.startedAt));
    return {
      twitch: this.stats.twitch, youtube: this.stats.youtube,
      combinedViewers: tv + yv, counts: this.counts, total: this.counts.twitch + this.counts.youtube,
      mpm, streamStart: starts.length ? Math.min(...starts) : null, sessionStart: this.sessionStart,
      trend: this.trend,
      minutes: [...this.minutes].slice(-60).map(([m, v]) => ({ m: m * 60000, ...v }))
    };
  }

  // ---- clients ----
  addClient(ws, scope) {
    const c = { ws, scope };
    this.clients.add(c);
    ws.on('close', () => this.clients.delete(c));
    ws.on('error', () => this.clients.delete(c));
    this.#send(c, 'hello', this.snapshot(scope));
  }

  snapshot(scope) {
    if (scope === 'overlay') return {
      messages: this.messages.slice(-50).map(m => this.#publicMsg(m)), events: this.events.slice(0, 20).map(e => this.#publicEvent(e)),
      stats: this.#publicStats(this.statsSnapshot()), goalCounts: this.goalCounts,
      overlay: this.overlayConfig(), appearance: { twitchColor: this.store.settings.appearance.twitchColor, youtubeColor: this.store.settings.appearance.youtubeColor }
    };
    return { messages: this.messages, events: this.events, status: this.status, stats: this.statsSnapshot() };
  }

  broadcast(type, data) {
    for (const c of this.clients) {
      if (c.scope === 'overlay') {
        if (type === 'chat') this.#send(c, type, this.#publicMsg(data));
        else if (type === 'event') this.#send(c, type, this.#publicEvent(data));
        else if (type === 'delete' || type === 'clearUser' || type === 'feature' || type === 'overlay' || type === 'goals') this.#send(c, type, data);
        else if (type === 'stats') this.#send(c, type, this.#publicStats(data));
      } else this.#send(c, type, data);
    }
  }

  /** Overlay settings plus per-widget options, as sent to overlay clients. */
  overlayConfig() {
    const { enabled, duration, sound, volume } = this.store.settings.alerts;
    return { ...this.store.settings.overlay, widgets: this.store.settings.widgets, alerts: { enabled, duration, sound, volume } };
  }
  #publicStats(d) { return { combinedViewers: d.combinedViewers, streamStart: d.streamStart, twitch: { viewers: d.twitch.viewers, live: d.twitch.live }, youtube: { viewers: d.youtube.viewers, live: d.youtube.live } }; }

  // Overlay gets only public fields: no user ids, no internal flags.
  #publicMsg(m) { return { id: m.id, platform: m.platform, ts: m.ts, user: PUBLIC_USER(m.user), parts: m.parts, paid: m.paid, deleted: m.deleted }; }
  #publicEvent(e) { return { id: e.id, platform: e.platform, type: e.type, user: e.user, details: e.details, ts: e.ts, simulated: !!e.simulated }; }
  #send(c, type, data) { if (c.ws.readyState === 1) c.ws.send(JSON.stringify({ type, data })); }
}

function readCounts(f) {
  try { return Object.fromEntries(Object.entries(JSON.parse(fs.readFileSync(f, 'utf8'))).filter(([, n]) => Number.isInteger(n) && n > 0)); } catch { return {}; }
}
