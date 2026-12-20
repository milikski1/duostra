// Twitch: OAuth (authorization code, server-side secret), EventSub WebSocket for chat + events, Helix for send/mod/stats.
import WebSocket from 'ws';
import { TokenBucket, ApiError, backoff, sleep } from '../util.js';

const AUTH = 'https://id.twitch.tv/oauth2';
const API = 'https://api.twitch.tv/helix';
const ES_URL = 'wss://eventsub.wss.twitch.tv/ws';

// Minimal scopes for enabled features.
export const TWITCH_SCOPES = [
  'user:read:chat', 'user:write:chat',                                    // chat receive / send
  'moderator:read:followers',                                             // follow alerts
  'channel:read:subscriptions', 'bits:read', 'channel:read:redemptions', // sub / cheer / channel points alerts
  'moderator:manage:banned_users', 'moderator:manage:chat_messages'       // moderation
];

const SUBS = (b) => [
  ['channel.chat.message', '1', { broadcaster_user_id: b, user_id: b }, 'user:read:chat'],
  ['channel.chat.message_delete', '1', { broadcaster_user_id: b, user_id: b }, 'user:read:chat'],
  ['channel.chat.clear_user_messages', '1', { broadcaster_user_id: b, user_id: b }, 'user:read:chat'],
  ['channel.follow', '2', { broadcaster_user_id: b, moderator_user_id: b }, 'moderator:read:followers'],
  ['channel.subscribe', '1', { broadcaster_user_id: b }, 'channel:read:subscriptions'],
  ['channel.subscription.message', '1', { broadcaster_user_id: b }, 'channel:read:subscriptions'],
  ['channel.subscription.gift', '1', { broadcaster_user_id: b }, 'channel:read:subscriptions'],
  ['channel.cheer', '1', { broadcaster_user_id: b }, 'bits:read'],
  ['channel.raid', '1', { to_broadcaster_user_id: b }, null],
  ['channel.channel_points_custom_reward_redemption.add', '1', { broadcaster_user_id: b }, 'channel:read:redemptions'],
  ['stream.online', '1', { broadcaster_user_id: b }, null],
  ['stream.offline', '1', { broadcaster_user_id: b }, null]
];

export class Twitch {
  id = 'twitch';
  maxLen = 500;

  constructor({ hub, store, creds, redirectUri, fetch = globalThis.fetch }) {
    Object.assign(this, { hub, store, creds, redirectUri, fetch });
    this.bucket = new TokenBucket(20, 30000); // Twitch: 20 msgs / 30s for regular users (higher for broadcaster/mods)
    this.badges = new Map();
    this.attempt = 0;
    this.stopped = true;
  }

  get tokens() { return this.store.getSecret('twitch'); }
  get configured() { const c = this.creds(); return !!(c.id && c.secret); }
  #log(level, m) { this.hub.log(level, 'twitch', m); }

  authUrl(state) {
    const c = this.creds();
    if (!c.id) throw new ApiError('Twitch Client ID not configured');
    return `${AUTH}/authorize?` + new URLSearchParams({ client_id: c.id, redirect_uri: this.redirectUri, response_type: 'code', scope: TWITCH_SCOPES.join(' '), state, force_verify: 'true' });
  }

  async handleCallback(code) {
    const t = await this.#token({ grant_type: 'authorization_code', code, redirect_uri: this.redirectUri });
    const v = await this.#validate(t.access_token);
    if (!v) throw new ApiError('Twitch returned an invalid token');
    this.store.setSecret('twitch', { access: t.access_token, refresh: t.refresh_token, userId: v.user_id, login: v.login, scopes: v.scopes || [] });
    const u = await this.api('GET', `users?id=${v.user_id}`);
    this.store.setSecret('twitch', { ...this.tokens, displayName: u.data[0]?.display_name || v.login });
    await this.start();
  }

  async #token(params) {
    const c = this.creds();
    const r = await this.fetch(`${AUTH}/token`, { method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded' }, body: new URLSearchParams({ client_id: c.id, client_secret: c.secret, ...params }) });
    const j = await r.json().catch(() => ({}));
    if (!r.ok) throw new ApiError(`Twitch token error: ${j.message || r.status}`, { status: r.status });
    return j;
  }

  async #validate(access) {
    const r = await this.fetch(`${AUTH}/validate`, { headers: { Authorization: `OAuth ${access}` } });
    return r.ok ? r.json() : null;
  }

  /** Single-flight refresh. */
  refresh() {
    this.refreshing ||= (async () => {
      const t = this.tokens;
      if (!t?.refresh) throw new ApiError('Not authenticated', { status: 401 });
      try {
        const n = await this.#token({ grant_type: 'refresh_token', refresh_token: t.refresh });
        this.store.setSecret('twitch', { ...this.tokens, access: n.access_token, refresh: n.refresh_token || t.refresh });
        this.#log('info', 'Access token refreshed');
      } catch (e) {
        if (e.status === 400 || e.status === 401) { this.hub.setStatus('twitch', { state: 'auth_error', error: 'Session expired – reconnect Twitch' }); }
        throw e;
      }
    })().finally(() => { this.refreshing = null; });
    return this.refreshing;
  }

  async api(method, path, body, retry = true) {
    const t = this.tokens;
    if (!t) throw new ApiError('Twitch not connected', { status: 401 });
    const r = await this.fetch(`${API}/${path}`, {
      method, headers: { 'Client-Id': this.creds().id, Authorization: `Bearer ${t.access}`, ...(body ? { 'Content-Type': 'application/json' } : {}) },
      body: body ? JSON.stringify(body) : undefined
    });
    if (r.status === 401 && retry) { await this.refresh(); return this.api(method, path, body, false); }
    if (r.status === 429) {
      const reset = Number(r.headers.get('ratelimit-reset')) * 1000;
      throw new ApiError('Twitch rate limit reached', { status: 429, retryAfterMs: reset ? Math.max(1000, reset - Date.now()) : 5000 });
    }
    if (r.status === 204) return null;
    const j = await r.json().catch(() => ({}));
    if (!r.ok) throw new ApiError(j.message || `Twitch API ${r.status}`, { status: r.status });
    return j;
  }

  hasScope(s) { return !s || (this.tokens?.scopes || []).includes(s); }

  // ---------- lifecycle ----------
  async start() {
    this.stop();
    if (!this.tokens) { this.hub.setStatus('twitch', { state: 'disconnected' }); return; }
    if (!this.configured) { this.hub.setStatus('twitch', { state: 'error', error: 'Twitch app credentials missing (Settings → Accounts)' }); return; }
    this.stopped = false;
    this.hub.selfNames.twitch = this.tokens.login;
    this.hub.setStatus('twitch', { state: 'connecting', user: this.tokens.displayName, error: null });
    try {
      if (!(await this.#validate(this.tokens.access))) await this.refresh();
      await this.#loadBadges();
    } catch (e) {
      this.#log('error', `Startup failed: ${e.message}`);
      if (this.tokens && !this.stopped && e.status !== 400 && e.status !== 401) return this.#scheduleReconnect();
      return;
    }
    this.#connect(ES_URL);
    this.#pollStats();
    this.statsTimer = setInterval(() => this.#pollStats(), 60000);
    // Twitch requires hourly token validation for long-running apps.
    this.validateTimer = setInterval(async () => { if (this.tokens && !(await this.#validate(this.tokens.access).catch(() => null))) this.refresh().catch(() => {}); }, 3600_000);
  }

  stop() {
    this.stopped = true;
    clearInterval(this.statsTimer); clearInterval(this.validateTimer); clearTimeout(this.reconnectTimer); clearTimeout(this.keepaliveTimer);
    const ws = this.ws; this.ws = null; ws?.close();
  }

  async disconnect() {
    const t = this.tokens;
    this.stop();
    if (t) await this.fetch(`${AUTH}/revoke`, { method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded' }, body: new URLSearchParams({ client_id: this.creds().id, token: t.access }) }).catch(() => {});
    this.store.setSecret('twitch', null);
    this.hub.setStatus('twitch', { state: 'disconnected', user: null, error: null });
    this.hub.setStats('twitch', { live: false, viewers: 0 });
  }

  #scheduleReconnect() {
    if (this.stopped) return;
    const d = backoff(this.attempt++, this.store.settings.reconnect.maxDelayMs);
    this.hub.setStatus('twitch', { state: 'reconnecting', retryIn: d });
    clearTimeout(this.reconnectTimer);
    this.reconnectTimer = setTimeout(() => this.start(), d);
  }

  #connect(url, migrating = false) {
    const ws = new WebSocket(url);
    const prev = this.ws;
    this.ws = ws;
    if (migrating) this.migratingFrom = prev; // keep reading the old socket until the new one says welcome
    ws.on('message', raw => {
      if (ws === this.ws) this.#onMessage(raw, migrating ? prev : null);
      else if (ws === this.migratingFrom) this.#onMessage(raw, null, true);
    });
    ws.on('close', () => {
      if (ws !== this.ws || this.stopped) return;
      this.#log('warn', 'EventSub socket closed, reconnecting');
      clearInterval(this.statsTimer); clearInterval(this.validateTimer);
      this.#scheduleReconnect();
    });
    ws.on('error', e => this.#log('warn', `EventSub error: ${e.message}`));
  }

  #armKeepalive(sec) {
    clearTimeout(this.keepaliveTimer);
    this.keepaliveTimer = setTimeout(() => { this.#log('warn', 'Keepalive timeout'); this.ws?.terminate(); }, (sec + 5) * 1000);
  }

  async #onMessage(raw, oldWs, fromOld = false) {
    let m; try { m = JSON.parse(raw); } catch { return; }
    const type = m.metadata?.message_type;
    if (fromOld) { if (type === 'notification') this.#onEvent(m.payload.subscription.type, m.payload.event, m.metadata.message_timestamp); return; }
    if (type === 'session_welcome') {
      this.migratingFrom = null;
      this.keepaliveSec = m.payload.session.keepalive_timeout_seconds || 10;
      this.#armKeepalive(this.keepaliveSec);
      this.attempt = 0;
      if (oldWs) { oldWs.close(); this.#log('info', 'Migrated EventSub session'); }
      else await this.#subscribe(m.payload.session.id);
      this.hub.setStatus('twitch', { state: 'connected', user: this.tokens?.displayName, error: null });
      return;
    }
    this.#armKeepalive(this.keepaliveSec || 10);
    if (type === 'session_reconnect') this.#connect(m.payload.session.reconnect_url, true);
    else if (type === 'revocation') this.#log('warn', `Subscription revoked: ${m.payload.subscription.type} (${m.payload.subscription.status})`);
    else if (type === 'notification') this.#onEvent(m.payload.subscription.type, m.payload.event, m.metadata.message_timestamp);
  }

  async #subscribe(sessionId) {
    const unavailable = [];
    for (const [type, version, condition, scope] of SUBS(this.tokens.userId)) {
      if (!this.hasScope(scope)) { unavailable.push(type); continue; }
      try { await this.api('POST', 'eventsub/subscriptions', { type, version, condition, transport: { method: 'websocket', session_id: sessionId } }); }
      catch (e) { unavailable.push(type); this.#log('warn', `Subscribe ${type} failed: ${e.message}`); }
    }
    this.hub.setStatus('twitch', { unavailable });
  }

  normalizeChat(e, ts) {
    const badgeIds = new Set((e.badges || []).map(b => b.set_id));
    return {
      id: e.message_id, platform: 'twitch', ts: Date.parse(ts) || Date.now(),
      user: {
        id: e.chatter_user_id, login: e.chatter_user_login, name: e.chatter_user_name, color: e.color || null,
        badges: (e.badges || []).map(b => this.badges.get(`${b.set_id}/${b.id}`) || { id: b.set_id, title: b.set_id }),
        isMod: badgeIds.has('moderator'), isBroadcaster: badgeIds.has('broadcaster'), isVip: badgeIds.has('vip'),
        isSub: badgeIds.has('subscriber') || badgeIds.has('founder')
      },
      text: e.message?.text || '',
      parts: (e.message?.fragments || []).map(f =>
        f.type === 'emote' && f.emote && /^[\w-]+$/.test(f.emote.id) ? { t: 'emote', url: `https://static-cdn.jtvnw.net/emoticons/v2/${f.emote.id}/default/dark/1.0`, alt: f.text }
          : f.type === 'mention' ? { t: 'mention', v: f.text } : { t: 'text', v: f.text }),
      reply: e.reply ? { user: e.reply.parent_user_name, text: e.reply.parent_message_body } : null,
      paid: e.cheer ? { amount: `${e.cheer.bits} bits` } : null,
      highlighted: e.message_type === 'channel_points_highlighted'
    };
  }

  #onEvent(type, e, ts) {
    const ev = (t, user, details) => this.hub.addEvent({ platform: 'twitch', type: t, user, details, ts: Date.parse(ts) || Date.now() });
    switch (type) {
      case 'channel.chat.message': return this.hub.addMessage(this.normalizeChat(e, ts));
      case 'channel.chat.message_delete': return this.hub.deleteMessage('twitch', e.message_id);
      case 'channel.chat.clear_user_messages': return this.hub.clearUser('twitch', e.target_user_id);
      case 'channel.follow': return ev('follow', e.user_name, 'New follower');
      case 'channel.subscribe': return e.is_gift ? null : ev('sub', e.user_name, `Tier ${Number(e.tier) / 1000} subscription`);
      case 'channel.subscription.message': return ev('sub', e.user_name, `Resubscribed · ${e.cumulative_months} months${e.message?.text ? ` · "${e.message.text}"` : ''}`);
      case 'channel.subscription.gift': return ev('gift', e.is_anonymous ? 'Anonymous' : e.user_name, `Gifted ${e.total} Tier ${Number(e.tier) / 1000} sub${e.total > 1 ? 's' : ''}`);
      case 'channel.cheer': return ev('cheer', e.is_anonymous ? 'Anonymous' : e.user_name, `${e.bits} bits${e.message ? ` · "${e.message}"` : ''}`);
      case 'channel.raid': return ev('raid', e.from_broadcaster_user_name, `Raiding with ${e.viewers} viewers`);
      case 'channel.channel_points_custom_reward_redemption.add': return ev('redeem', e.user_name, `${e.reward.title}${e.user_input ? ` · "${e.user_input}"` : ''}`);
      case 'stream.online': case 'stream.offline': return this.#pollStats();
    }
  }

  async #loadBadges() {
    for (const path of ['chat/badges/global', `chat/badges?broadcaster_id=${this.tokens.userId}`]) {
      const j = await this.api('GET', path).catch(() => ({ data: [] }));
      for (const set of j.data || []) for (const v of set.versions) this.badges.set(`${set.set_id}/${v.id}`, { id: set.set_id, title: v.title, url: v.image_url_1x });
    }
  }

  async #pollStats() {
    if (!this.tokens) return;
    try {
      const s = (await this.api('GET', `streams?user_id=${this.tokens.userId}`)).data[0];
      if (s) this.hub.setStats('twitch', { live: true, viewers: s.viewer_count, title: s.title, category: s.game_name, startedAt: s.started_at });
      else {
        const c = (await this.api('GET', `channels?broadcaster_id=${this.tokens.userId}`)).data[0];
        this.hub.setStats('twitch', { live: false, viewers: 0, title: c?.title, category: c?.game_name, startedAt: null });
      }
    } catch (e) { this.#log('warn', `Stats poll failed: ${e.message}`); }
  }

  // ---------- actions ----------
  async send(text) {
    if (!text.trim()) throw new ApiError('Empty message');
    if (text.length > this.maxLen) throw new ApiError(`Twitch messages are limited to ${this.maxLen} characters`);
    if (!this.hasScope('user:write:chat')) throw new ApiError('Missing permission user:write:chat – reconnect Twitch');
    const wait = this.bucket.take();
    if (wait > 0) { if (wait > 5000) throw new ApiError('Twitch rate limit – try again shortly', { status: 429, retryAfterMs: wait }); await sleep(wait); }
    const id = this.tokens.userId;
    const j = await this.api('POST', 'chat/messages', { broadcaster_id: id, sender_id: id, message: text });
    const d = j?.data?.[0];
    if (!d?.is_sent) throw new ApiError(`Twitch dropped the message: ${d?.drop_reason?.message || 'unknown reason'}`);
    return { id: d.message_id };
  }

  capabilities() {
    return { delete: this.hasScope('moderator:manage:chat_messages'), timeout: this.hasScope('moderator:manage:banned_users'), ban: this.hasScope('moderator:manage:banned_users'), unban: this.hasScope('moderator:manage:banned_users'), userInfo: true };
  }

  async moderate({ action, messageId, userId, duration = 600, reason = '' }) {
    if (!this.capabilities()[action]) throw new ApiError(`Not authorized to ${action} on Twitch`);
    const b = this.tokens.userId;
    const q = `broadcaster_id=${b}&moderator_id=${b}`;
    if (action === 'delete') return this.api('DELETE', `moderation/chat?${q}&message_id=${encodeURIComponent(messageId)}`);
    if (action === 'unban') return this.api('DELETE', `moderation/bans?${q}&user_id=${encodeURIComponent(userId)}`);
    const data = { user_id: userId, reason: reason.slice(0, 500) };
    if (action === 'timeout') data.duration = Math.max(1, Math.min(1209600, duration | 0));
    return this.api('POST', `moderation/bans?${q}`, { data });
  }

  async userInfo(userId) {
    const u = (await this.api('GET', `users?id=${encodeURIComponent(userId)}`)).data[0];
    return u && { name: u.display_name, login: u.login, created: u.created_at, avatar: u.profile_image_url, description: u.description, url: `https://twitch.tv/${u.login}` };
  }
}
