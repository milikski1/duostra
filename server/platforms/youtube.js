// YouTube: Google OAuth (code + PKCE), YouTube Data API v3 live chat polling (honours pollingIntervalMillis + quota).
import crypto from 'node:crypto';
import { ApiError, backoff, rand, TokenBucket, sleep } from '../util.js';

const AUTH = 'https://accounts.google.com/o/oauth2/v2/auth';
const TOKEN = 'https://oauth2.googleapis.com/token';
const API = 'https://www.googleapis.com/youtube/v3';
// youtube.force-ssl is the single scope Google requires for reading AND sending/moderating live chat.
export const YOUTUBE_SCOPES = ['https://www.googleapis.com/auth/youtube.force-ssl'];

export class YouTube {
  id = 'youtube';
  maxLen = 200;

  constructor({ hub, store, creds, redirectUri, fetch = globalThis.fetch }) {
    Object.assign(this, { hub, store, creds, redirectUri, fetch });
    this.pkce = new Map();
    this.bucket = new TokenBucket(10, 30000);
    this.attempt = 0;
    this.stopped = true;
  }

  get tokens() { return this.store.getSecret('youtube'); }
  get configured() { const c = this.creds(); return !!(c.id && c.secret); }
  #log(level, m) { this.hub.log(level, 'youtube', m); }

  authUrl(state) {
    const c = this.creds();
    if (!c.id) throw new ApiError('Google Client ID not configured');
    const verifier = rand(48);
    this.pkce.set(state, verifier);
    const challenge = crypto.createHash('sha256').update(verifier).digest('base64url');
    return `${AUTH}?` + new URLSearchParams({ client_id: c.id, redirect_uri: this.redirectUri, response_type: 'code', scope: YOUTUBE_SCOPES.join(' '), state, access_type: 'offline', prompt: 'consent', code_challenge: challenge, code_challenge_method: 'S256' });
  }

  async handleCallback(code, state) {
    const verifier = this.pkce.get(state);
    this.pkce.delete(state);
    if (!verifier) throw new ApiError('OAuth session expired, try again');
    const t = await this.#token({ grant_type: 'authorization_code', code, redirect_uri: this.redirectUri, code_verifier: verifier });
    this.store.setSecret('youtube', { access: t.access_token, refresh: t.refresh_token, exp: Date.now() + t.expires_in * 1000 });
    const ch = (await this.api('GET', 'channels', { part: 'snippet', mine: 'true' })).items?.[0];
    if (!ch) { this.store.setSecret('youtube', null); throw new ApiError('This Google account has no YouTube channel'); }
    this.store.setSecret('youtube', { ...this.tokens, channelId: ch.id, displayName: ch.snippet.title });
    await this.start();
  }

  async #token(params) {
    const c = this.creds();
    const r = await this.fetch(TOKEN, { method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded' }, body: new URLSearchParams({ client_id: c.id, client_secret: c.secret, ...params }) });
    const j = await r.json().catch(() => ({}));
    if (!r.ok) throw new ApiError(`Google token error: ${j.error_description || j.error || r.status}`, { status: r.status });
    return j;
  }

  refresh() {
    this.refreshing ||= (async () => {
      const t = this.tokens;
      if (!t?.refresh) throw new ApiError('Not authenticated', { status: 401 });
      try {
        const n = await this.#token({ grant_type: 'refresh_token', refresh_token: t.refresh });
        this.store.setSecret('youtube', { ...this.tokens, access: n.access_token, exp: Date.now() + n.expires_in * 1000 });
        this.#log('info', 'Access token refreshed');
      } catch (e) {
        if (e.status === 400 || e.status === 401) this.hub.setStatus('youtube', { state: 'auth_error', error: 'Session expired – reconnect YouTube' });
        throw e;
      }
    })().finally(() => { this.refreshing = null; });
    return this.refreshing;
  }

  async api(method, path, query = {}, body, retry = true) {
    if (!this.tokens) throw new ApiError('YouTube not connected', { status: 401 });
    if (this.tokens.exp && this.tokens.exp < Date.now() + 60000 && retry) await this.refresh();
    const r = await this.fetch(`${API}/${path}?${new URLSearchParams(query)}`, {
      method, headers: { Authorization: `Bearer ${this.tokens.access}`, ...(body ? { 'Content-Type': 'application/json' } : {}) }, body: body ? JSON.stringify(body) : undefined
    });
    if (r.status === 401 && retry) { await this.refresh(); return this.api(method, path, query, body, false); }
    if (r.status === 204) return null;
    const j = await r.json().catch(() => ({}));
    if (!r.ok) {
      const reason = j.error?.errors?.[0]?.reason || '';
      throw new ApiError(reason === 'quotaExceeded' ? 'YouTube API daily quota exceeded' : (j.error?.message || `YouTube API ${r.status}`), { status: r.status, code: reason });
    }
    return j;
  }

  // ---------- lifecycle ----------
  async start() {
    this.stop();
    if (!this.tokens) { this.hub.setStatus('youtube', { state: 'disconnected' }); return; }
    if (!this.configured) { this.hub.setStatus('youtube', { state: 'error', error: 'Google app credentials missing (Settings → Accounts)' }); return; }
    this.stopped = false;
    this.hub.selfNames.youtube = this.tokens.displayName;
    this.hub.setStatus('youtube', { state: 'connecting', user: this.tokens.displayName, error: null });
    this.#loop();
  }

  stop() {
    this.stopped = true;
    clearTimeout(this.timer); clearInterval(this.viewerTimer);
    this.liveChatId = null; this.broadcastId = null; this.pageToken = null;
  }

  async disconnect() {
    const t = this.tokens;
    this.stop();
    if (t) await this.fetch(`https://oauth2.googleapis.com/revoke?token=${encodeURIComponent(t.refresh || t.access)}`, { method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded' } }).catch(() => {});
    this.store.setSecret('youtube', null);
    this.hub.setStatus('youtube', { state: 'disconnected', user: null, error: null });
    this.hub.setStats('youtube', { live: false, viewers: 0 });
  }

  #next(ms) { if (!this.stopped) { clearTimeout(this.timer); this.timer = setTimeout(() => this.#loop(), ms); } }

  async #loop() {
    if (this.stopped) return;
    try {
      if (!this.liveChatId) {
        const found = await this.#findBroadcast();
        if (!found) {
          this.hub.setStatus('youtube', { state: 'connected', live: false, error: null, note: 'No active livestream – checking every 60s' });
          return this.#next(60000); // liveBroadcasts.list costs 1 quota unit
        }
      }
      await this.#poll();
      this.attempt = 0;
    } catch (e) {
      if (e.code === 'quotaExceeded') { this.hub.setStatus('youtube', { state: 'error', error: e.message + ' – retrying in 15 min' }); return this.#next(15 * 60000); }
      if (e.code === 'liveChatEnded' || e.code === 'liveChatNotFound' || e.code === 'liveChatDisabled' || e.status === 404) { this.#log('info', `Chat ended: ${e.message}`); this.#endChat(); return this.#next(5000); }
      if (e.status === 401 || e.status === 400 && this.hub.status.youtube.state === 'auth_error') return;
      const d = backoff(this.attempt++, this.store.settings.reconnect.maxDelayMs);
      this.#log('warn', `Poll failed: ${e.message}; retry in ${Math.round(d / 1000)}s`);
      this.hub.setStatus('youtube', { state: 'reconnecting', error: e.message, retryIn: d });
      return this.#next(d);
    }
  }

  #endChat() {
    this.liveChatId = null; this.pageToken = null; this.broadcastId = null;
    clearInterval(this.viewerTimer);
    this.hub.setStats('youtube', { live: false, viewers: 0, status: 'offline' });
  }

  async #findBroadcast() {
    const b = (await this.api('GET', 'liveBroadcasts', { part: 'snippet,status', broadcastStatus: 'active', broadcastType: 'all', maxResults: '5' })).items?.find(i => i.snippet.liveChatId);
    if (!b) return false;
    this.broadcastId = b.id;
    this.liveChatId = b.snippet.liveChatId;
    this.pageToken = null;
    this.#log('info', `Found live broadcast "${b.snippet.title}"`);
    this.hub.setStats('youtube', { live: true, title: b.snippet.title, startedAt: b.snippet.actualStartTime, status: b.status.lifeCycleStatus, url: `https://youtu.be/${b.id}` });
    this.#pollViewers();
    this.viewerTimer = setInterval(() => this.#pollViewers(), 60000);
    return true;
  }

  async #pollViewers() {
    try {
      const v = (await this.api('GET', 'videos', { part: 'liveStreamingDetails,snippet', id: this.broadcastId })).items?.[0];
      const d = v?.liveStreamingDetails || {};
      this.hub.setStats('youtube', { live: !d.actualEndTime, viewers: d.concurrentViewers != null ? Number(d.concurrentViewers) : null, title: v?.snippet?.title, startedAt: d.actualStartTime });
    } catch (e) { this.#log('warn', `Viewer poll failed: ${e.message}`); }
  }

  async #poll() {
    const q = { liveChatId: this.liveChatId, part: 'snippet,authorDetails', maxResults: '200' };
    if (this.pageToken) q.pageToken = this.pageToken;
    const j = await this.api('GET', 'liveChat/messages', q);
    const first = !this.pageToken;
    this.pageToken = j.nextPageToken;
    this.hub.setStatus('youtube', { state: 'connected', live: true, error: null, note: null });
    for (const it of j.items || []) this.#onItem(it, first);
    if (j.offlineAt) { this.#endChat(); return this.#next(60000); }
    this.#next(Math.max(j.pollingIntervalMillis || 5000, this.store.settings.youtube.minPollMs));
  }

  normalize(it) {
    const s = it.snippet, a = it.authorDetails || {};
    const badges = [];
    if (a.isChatOwner) badges.push({ id: 'owner', title: 'Owner' });
    if (a.isChatModerator) badges.push({ id: 'moderator', title: 'Moderator' });
    if (a.isChatSponsor) badges.push({ id: 'member', title: 'Member' });
    if (a.isVerified) badges.push({ id: 'verified', title: 'Verified' });
    return {
      id: it.id, platform: 'youtube', ts: Date.parse(s.publishedAt) || Date.now(),
      user: { id: a.channelId, name: a.displayName, avatar: a.profileImageUrl, badges, isMod: a.isChatModerator, isOwner: a.isChatOwner, isMember: a.isChatSponsor, isVerified: a.isVerified },
      text: s.displayMessage || '', parts: [{ t: 'text', v: s.displayMessage || '' }]
    };
  }

  #onItem(it, backlog) {
    const s = it.snippet;
    const ev = (type, details) => !backlog && this.hub.addEvent({ platform: 'youtube', type, user: it.authorDetails?.displayName, details, ts: Date.parse(s.publishedAt) });
    switch (s.type) {
      case 'textMessageEvent': return this.hub.addMessage(this.normalize(it));
      case 'superChatEvent': {
        const d = s.superChatDetails; const m = this.normalize(it);
        m.text = d.userComment || ''; m.parts = [{ t: 'text', v: m.text }]; m.paid = { amount: d.amountDisplayString, tier: d.tier };
        this.hub.addMessage(m); return ev('superchat', `${d.amountDisplayString}${d.userComment ? ` · "${d.userComment}"` : ''}`);
      }
      case 'superStickerEvent': {
        const d = s.superStickerDetails; const m = this.normalize(it);
        m.text = `[Super Sticker: ${d.superStickerMetadata?.altText || ''}]`; m.parts = [{ t: 'text', v: m.text }]; m.paid = { amount: d.amountDisplayString, tier: d.tier };
        this.hub.addMessage(m); return ev('supersticker', `${d.amountDisplayString} · ${d.superStickerMetadata?.altText || 'Sticker'}`);
      }
      case 'newSponsorEvent': return ev('member', `${s.newSponsorDetails?.isUpgrade ? 'Upgraded to' : 'New member'}${s.newSponsorDetails?.memberLevelName ? ` · ${s.newSponsorDetails.memberLevelName}` : ''}`);
      case 'memberMilestoneChatEvent': {
        const d = s.memberMilestoneChatDetails; const m = this.normalize(it);
        if (d.userComment) { m.text = d.userComment; m.parts = [{ t: 'text', v: m.text }]; this.hub.addMessage(m); }
        return ev('member', `Member for ${d.memberMonth} months`);
      }
      case 'membershipGiftingEvent': return ev('giftmember', `Gifted ${s.membershipGiftingDetails.giftMembershipsCount} memberships`);
      case 'messageDeletedEvent': return this.hub.deleteMessage('youtube', s.messageDeletedDetails.deletedMessageId);
      case 'userBannedEvent': return this.hub.clearUser('youtube', s.userBannedDetails.bannedUserDetails.channelId);
      case 'chatEndedEvent': return this.#endChat();
    }
  }

  // ---------- actions ----------
  async send(text) {
    if (!text.trim()) throw new ApiError('Empty message');
    if (text.length > this.maxLen) throw new ApiError(`YouTube messages are limited to ${this.maxLen} characters`);
    if (!this.liveChatId) throw new ApiError('No active YouTube livestream chat');
    const wait = this.bucket.take();
    if (wait > 0) { if (wait > 5000) throw new ApiError('YouTube rate limit – try again shortly', { status: 429, retryAfterMs: wait }); await sleep(wait); }
    const j = await this.api('POST', 'liveChat/messages', { part: 'snippet' }, { snippet: { liveChatId: this.liveChatId, type: 'textMessageEvent', textMessageDetails: { messageText: text } } });
    return { id: j.id };
  }

  // You are the channel owner, so delete/ban are allowed while a chat is active. (No VIP concept on YouTube.)
  capabilities() { const live = !!this.liveChatId; return { delete: live, timeout: live, ban: live, unban: false, userInfo: true }; }

  async moderate({ action, messageId, userId, duration = 300 }) {
    if (!this.capabilities()[action]) throw new ApiError(`Cannot ${action} on YouTube right now (no active chat or unsupported)`);
    if (action === 'delete') return this.api('DELETE', 'liveChat/messages', { id: messageId });
    const snippet = { liveChatId: this.liveChatId, type: action === 'ban' ? 'permanent' : 'temporary', bannedUserDetails: { channelId: userId } };
    if (action === 'timeout') snippet.banDurationSeconds = Math.max(1, duration | 0);
    return this.api('POST', 'liveChat/bans', { part: 'snippet' }, { snippet });
  }

  async userInfo(channelId) {
    const c = (await this.api('GET', 'channels', { part: 'snippet,statistics', id: channelId })).items?.[0];
    return c && { name: c.snippet.title, created: c.snippet.publishedAt, avatar: c.snippet.thumbnails?.default?.url, description: c.snippet.description, subscribers: c.statistics?.hiddenSubscriberCount ? 'hidden' : c.statistics?.subscriberCount, url: `https://youtube.com/channel/${c.id}` };
  }
}
