// Duostra backend: one process, one set of platform connections, shared by desktop app, OBS dock and overlay.
import path from 'node:path';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import Fastify from 'fastify';
import fastifyStatic from '@fastify/static';
import { WebSocketServer } from 'ws';
import { Store } from './store.js';
import { Hub } from './hub.js';
import { History } from './history.js';
import { LocalAuth, parseCookies, sessionCookie } from './localauth.js';
import { Twitch } from './platforms/twitch.js';
import { YouTube } from './platforms/youtube.js';
import { Obs } from './obs.js';
import { rand } from './util.js';
import OVERLAYS from './overlays.json' with { type: 'json' };

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

export async function startServer({ dataDir, secretBox = null, port = Number(process.env.PORT) || 4848, webDir = path.join(ROOT, 'web', 'dist'), fetch, updater = null } = {}) {
  for (const d of [ROOT, dataDir]) { const f = path.join(d, '.env'); if (fs.existsSync(f)) try { process.loadEnvFile(f); } catch {} }

  const store = new Store(dataDir, secretBox);
  const hub = new Hub(store, null);
  hub.history = await History.open(dataDir, store, hub);
  const auth = new LocalAuth(store);
  const base = `http://localhost:${port}`;
  const creds = key => () => {
    const s = store.getSecret('appCreds') || {};
    return key === 'twitch'
      ? { id: process.env.TWITCH_CLIENT_ID || s.twitchId, secret: process.env.TWITCH_CLIENT_SECRET || s.twitchSecret }
      : { id: process.env.GOOGLE_CLIENT_ID || s.googleId, secret: process.env.GOOGLE_CLIENT_SECRET || s.googleSecret };
  };
  const platforms = {
    twitch: new Twitch({ hub, store, creds: creds('twitch'), redirectUri: `${base}/auth/twitch/callback`, fetch }),
    youtube: new YouTube({ hub, store, creds: creds('google'), redirectUri: `${base}/auth/youtube/callback`, fetch })
  };
  const obs = new Obs({ hub, store });
  const oauthStates = new Map(); // state -> {platform, exp}

  const app = Fastify({ bodyLimit: 256 * 1024 });
  const hosts = new Set([`localhost:${port}`, `127.0.0.1:${port}`]);
  const origins = new Set([...hosts].map(h => `http://${h}`));
  const isPublic = url => url.startsWith('/assets/') || url.startsWith('/overlay') || url.startsWith('/pair') || url.startsWith('/api/overlay') || /^\/auth\/\w+\/callback/.test(url) || url === '/favicon.png';
  const authed = req => auth.check(parseCookies(req.headers.cookie).sf_session);

  // ---- Local security: DNS-rebinding (Host), CSRF (Origin), session cookie ----
  app.addHook('onRequest', async (req, reply) => {
    if (!hosts.has(req.headers.host)) return reply.code(403).send('Forbidden host');
    if (req.method !== 'GET' && req.headers.origin && !origins.has(req.headers.origin)) return reply.code(403).send({ error: 'Forbidden origin' });
    if (req.method !== 'GET' && !req.headers.origin && req.headers['sec-fetch-site'] && req.headers['sec-fetch-site'] !== 'same-origin') return reply.code(403).send({ error: 'Forbidden' });
    reply.header('X-Content-Type-Options', 'nosniff').header('Referrer-Policy', 'no-referrer');
    const url = req.url.split('?')[0];
    if (isPublic(url) || authed(req)) return;
    if (url === '/' || url.endsWith('.html')) return reply.code(401).type('text/html').send(LOCKED_PAGE);
    return reply.code(401).send({ error: 'Not paired' });
  });

  app.register(fastifyStatic, { root: webDir, index: ['index.html'] });
  app.addHook('onSend', async (req, reply, payload) => { if (String(reply.getHeader('content-type')).startsWith('text/html')) reply.header('Content-Security-Policy', req.url.startsWith('/overlay.html') ? CSP.replace("frame-ancestors 'none'", "frame-ancestors 'self'") : CSP); return payload; }); // the Overlays page frames live previews

  // ---- pairing ----
  app.get('/pair', async (req, reply) => {
    const next = req.query.next === 'dock' ? '/#/dock' : '/';
    if (authed(req)) return reply.redirect(next);
    const token = auth.redeem(String(req.query.code || ''));
    if (!token) return reply.code(401).type('text/html').send(LOCKED_PAGE.replace('<!--msg-->', '<p style="color:#f87171">That pairing code is invalid or expired.</p>'));
    return reply.header('Set-Cookie', sessionCookie(token)).redirect(next);
  });
  app.post('/api/pair', async () => ({ code: auth.createPairCode(), expiresInMin: 10 }));
  app.post('/api/pair/revoke', async (req, reply) => { auth.revokeAll(); const t = auth.createSession('paired'); return reply.header('Set-Cookie', sessionCookie(t)).send({ ok: true }); });

  // ---- OAuth ----
  app.get('/auth/:platform/start', async (req, reply) => {
    const p = platforms[req.params.platform];
    if (!p) return reply.code(404).send();
    const state = rand(24);
    oauthStates.set(state, { platform: p.id, exp: Date.now() + 10 * 60_000 });
    try { return reply.redirect(p.authUrl(state)); } catch (e) { return reply.type('text/html').send(resultPage(false, e.message)); }
  });
  app.get('/auth/:platform/callback', async (req, reply) => {
    const { state, code, error } = req.query;
    const s = oauthStates.get(state);
    oauthStates.delete(state);
    const p = platforms[req.params.platform];
    if (!p || !s || s.platform !== p.id || s.exp < Date.now()) return reply.code(400).type('text/html').send(resultPage(false, 'Invalid or expired sign-in attempt. Please try again.'));
    if (error || !code) return reply.type('text/html').send(resultPage(false, `Authorization was not granted (${String(error || 'no code').slice(0, 80)}).`));
    try { await p.handleCallback(String(code), state); return reply.type('text/html').send(resultPage(true, `${p.id === 'twitch' ? 'Twitch' : 'YouTube'} connected!`)); }
    catch (e) { hub.log('error', p.id, `OAuth failed: ${e.message}`); return reply.type('text/html').send(resultPage(false, e.message)); }
  });
  app.post('/api/disconnect/:platform', async (req, reply) => { const p = platforms[req.params.platform]; if (!p) return reply.code(404).send(); await p.disconnect(); return { ok: true }; });
  app.post('/api/reconnect/:platform', async (req, reply) => { const p = platforms[req.params.platform]; if (!p) return reply.code(404).send(); p.start(); return { ok: true }; });

  // ---- state & settings ----
  const publicState = () => ({
    ...hub.snapshot('full'),
    settings: store.settings, obs: obs.state,
    accounts: Object.fromEntries(Object.values(platforms).map(p => [p.id, { connected: !!p.tokens, user: p.tokens?.displayName || null, configured: p.configured, capabilities: p.tokens ? p.capabilities() : {} }])),
    security: { tokensEncrypted: store.encrypted, obsPasswordSet: !!store.getSecret('obsPassword') },
    history: { available: !!hub.history, count: hub.history?.count() ?? 0 },
    overlayUrl: `${base}/overlay.html?key=${auth.overlayKey}`,
    limits: { twitch: platforms.twitch.maxLen, youtube: platforms.youtube.maxLen },
    update: updater?.state() ?? null // null when not running as the installed desktop app
  });
  app.get('/api/state', async () => publicState());
  app.post('/api/update/check', async (req, reply) => { if (!updater) return reply.code(404).send({ error: 'Updates only work in the installed desktop app' }); updater.check(); return updater.state(); });
  app.post('/api/update/install', async (req, reply) => {
    if (!updater) return reply.code(404).send({ error: 'Updates only work in the installed desktop app' });
    return updater.install() ? { ok: true } : reply.code(409).send({ error: 'No update is ready yet' });
  });
  app.put('/api/settings', async req => { store.updateSettings(req.body || {}); hub.broadcast('settings', store.settings); hub.broadcast('overlay', hub.overlayConfig()); hub.history?.prune(); return store.settings; });
  app.put('/api/credentials', async req => {
    const b = req.body || {}, cur = store.getSecret('appCreds') || {};
    const clean = v => typeof v === 'string' ? v.trim().slice(0, 200) : undefined;
    for (const k of ['twitchId', 'twitchSecret', 'googleId', 'googleSecret']) if (clean(b[k])) cur[k] = clean(b[k]);
    store.setSecret('appCreds', cur);
    return { ok: true };
  });
  app.get('/api/logs', async () => hub.logs);

  // ---- messaging ----
  const recentSends = new Map(); // clientId / text fingerprint -> time (duplicate guard)
  app.post('/api/send', async (req, reply) => {
    const { text, target, clientId } = req.body || {};
    if (typeof text !== 'string' || !text.trim()) return reply.code(400).send({ error: 'Message is empty' });
    const targets = target === 'both' ? ['twitch', 'youtube'] : target === 'twitch' || target === 'youtube' ? [target] : null;
    if (!targets) return reply.code(400).send({ error: 'Invalid target' });
    const now = Date.now();
    for (const [k, t] of recentSends) if (t < now - 60000) recentSends.delete(k);
    const fp = `${target}|${text}`;
    if (clientId && recentSends.has(clientId)) return reply.code(409).send({ error: 'Duplicate send ignored' });
    if ((recentSends.get(fp) || 0) > now - 2000) return reply.code(409).send({ error: 'Same message sent less than 2s ago' });
    if (clientId) recentSends.set(String(clientId), now);
    recentSends.set(fp, now);
    const results = {};
    await Promise.all(targets.map(async t => {
      try { results[t] = { ok: true, ...(await platforms[t].send(text)) }; }
      catch (e) { results[t] = { ok: false, error: e.message, retryAfterMs: e.retryAfterMs || 0 }; hub.log('warn', t, `Send failed: ${e.message}`); }
    }));
    return { results };
  });

  // ---- moderation ----
  app.post('/api/mod', async (req, reply) => {
    const { platform, action, messageId, userId, duration, reason, confirm } = req.body || {};
    const p = platforms[platform];
    if (!p || !['delete', 'timeout', 'ban', 'unban'].includes(action)) return reply.code(400).send({ error: 'Invalid request' });
    if (action === 'ban' && confirm !== true) return reply.code(400).send({ error: 'Permanent bans require confirmation' });
    try { await p.moderate({ action, messageId, userId, duration: Number(duration) || undefined, reason: typeof reason === 'string' ? reason : '' }); hub.log('info', platform, `Moderation: ${action} ${userId || messageId}`); return { ok: true }; }
    catch (e) { return reply.code(e.status === 403 ? 403 : 502).send({ error: e.message }); }
  });
  app.get('/api/user/:platform/:id', async (req, reply) => {
    const p = platforms[req.params.platform];
    if (!p) return reply.code(404).send();
    try { return (await p.userInfo(req.params.id)) || reply.code(404).send({ error: 'User not found' }); } catch (e) { return reply.code(502).send({ error: e.message }); }
  });
  app.post('/api/feature', async req => { const m = hub.messages.find(x => x.id === req.body?.id); if (m) hub.broadcast('feature', { id: m.id, platform: m.platform, user: { name: m.user.name, color: m.user.color, badges: m.user.badges }, parts: m.parts, paid: m.paid }); return { ok: !!m }; });

  // ---- alerts test mode (clearly labelled simulated events) ----
  const SAMPLE = { follow: ['twitch', 'New follower'], sub: ['twitch', 'Tier 1 subscription'], gift: ['twitch', 'Gifted 5 Tier 1 subs'], raid: ['twitch', 'Raiding with 42 viewers'], cheer: ['twitch', '500 bits'], redeem: ['twitch', 'Hydrate!'], superchat: ['youtube', '$10.00 · "Love the stream!"'], supersticker: ['youtube', '$5.00 · Sticker'], member: ['youtube', 'New member'], giftmember: ['youtube', 'Gifted 3 memberships'] };
  app.post('/api/test-alert', async (req, reply) => {
    const s = SAMPLE[req.body?.type];
    if (!s) return reply.code(400).send({ error: 'Unknown alert type' });
    hub.addEvent({ platform: s[0], type: req.body.type, user: 'TestUser', details: s[1], simulated: true });
    return { ok: true };
  });

  // ---- OBS (password stored server-side, never returned) ----
  app.put('/api/obs/config', async req => {
    const { url, password, autoConnect } = req.body || {};
    if (typeof url === 'string' && /^wss?:\/\/[\w.\-[\]:]+(\/.*)?$/.test(url)) store.updateSettings({ obs: { url } });
    if (typeof autoConnect === 'boolean') store.updateSettings({ obs: { autoConnect } });
    if (typeof password === 'string') store.setSecret('obsPassword', password || null);
    return { ok: true };
  });
  app.post('/api/obs/connect', async () => { await obs.connect(); return obs.state; });
  app.post('/api/obs/disconnect', async () => { await obs.disconnect(); return obs.state; });
  app.post('/api/obs/action', async (req, reply) => {
    const { action, scene, confirm } = req.body || {};
    if (action === 'stopStream' && confirm !== true) return reply.code(400).send({ error: 'Stopping the stream requires confirmation' });
    try { await obs.call(action, scene); return { ok: true }; } catch (e) { return reply.code(400).send({ error: e.message }); }
  });

  app.post('/api/obs/add-overlay', async (req, reply) => {
    const id = String(req.body?.id || '');
    if (!Object.hasOwn(OVERLAYS, id)) return reply.code(400).send({ error: 'Unknown overlay' });
    const [w, s] = id.split(':');
    try { return await obs.addOverlay(OVERLAYS[id], `${base}/overlay.html?key=${auth.overlayKey}&w=${w}${s ? `&s=${s}` : ''}`); }
    catch (e) { return reply.code(400).send({ error: e.message }); }
  });
  app.post('/api/goals/reset', async () => { hub.resetGoals(); return { ok: true }; });

  // ---- history ----
  const needHistory = reply => { if (!hub.history) { reply.code(503).send({ error: 'SQLite unavailable' }); return false; } return true; };
  app.get('/api/history', async (req, reply) => needHistory(reply) && hub.history.search(req.query));
  app.get('/api/history/activity', async (req, reply) => needHistory(reply) && hub.history.activity(Math.min(Number(req.query.hours) || 24, 720)));
  app.get('/api/history/export.csv', async (req, reply) => {
    if (!needHistory(reply)) return;
    reply.header('Content-Type', 'text/csv; charset=utf-8').header('Content-Disposition', `attachment; filename="duostra-chat-${new Date().toISOString().slice(0, 10)}.csv"`);
    return reply.send([...hub.history.csv(req.query)].join(''));
  });
  app.delete('/api/history', async (req, reply) => { if (!needHistory(reply)) return; hub.history.clear(); return { ok: true }; });
  app.post('/api/data/delete-all', async () => {
    hub.history?.clear();
    await Promise.all(Object.values(platforms).map(p => p.disconnect()));
    store.setSecret('appCreds', null); store.setSecret('obsPassword', null);
    return { ok: true };
  });

  // ---- overlay ----
  app.get('/api/overlay/config', async (req, reply) => auth.checkOverlay(req.query.key) ? { overlay: store.settings.overlay } : reply.code(401).send({ error: 'Bad key' }));
  app.post('/api/overlay/rotate', async () => ({ url: `${base}/overlay.html?key=${auth.rotateOverlay()}` }));

  // ---- WebSocket ----
  const wss = new WebSocketServer({ noServer: true, maxPayload: 4096 });
  app.server.on('upgrade', (req, socket, head) => {
    const u = new URL(req.url, base);
    const deny = () => { socket.write('HTTP/1.1 403 Forbidden\r\n\r\n'); socket.destroy(); };
    if (u.pathname !== '/ws' || !hosts.has(req.headers.host) || (req.headers.origin && !origins.has(req.headers.origin))) return deny();
    // An overlay link always gets the read-only overlay feed, even in a browser that also holds a session cookie.
    const ov = u.searchParams.get('overlay');
    const scope = ov !== null ? (auth.checkOverlay(ov) ? 'overlay' : null) : auth.check(parseCookies(req.headers.cookie).sf_session) ? 'full' : null;
    if (!scope) return deny();
    wss.handleUpgrade(req, socket, head, ws => hub.addClient(ws, scope));
  });

  await app.listen({ port, host: '127.0.0.1' });
  Object.values(platforms).forEach(p => p.start());
  if (store.settings.obs.autoConnect) obs.connect();

  return {
    app, hub, store, auth, platforms, obs, url: base,
    async close() { Object.values(platforms).forEach(p => p.stop()); await obs.disconnect(); clearInterval(hub.timer); wss.close(); await app.close(); }
  };
}

const CSP = "default-src 'self'; img-src 'self' https: data:; style-src 'self' 'unsafe-inline'; connect-src 'self' ws://localhost:* ws://127.0.0.1:*; script-src 'self'; frame-ancestors 'none'";

const LOCKED_PAGE = `<!doctype html><meta charset="utf-8"><title>Duostra – locked</title>
<body style="font-family:Segoe UI,sans-serif;background:#0e0e12;color:#e5e5ea;display:grid;place-items:center;height:100vh;margin:0">
<div style="max-width:440px;text-align:center"><h2>🔒 Duostra is locked</h2><!--msg-->
<p>This local dashboard needs to be paired before it can be used.</p>
<p>Use the pairing link printed in the Duostra console, or in the desktop app open <b>Settings → OBS</b> and copy the <b>OBS dock URL</b>.</p></div>`;

const resultPage = (ok, msg) => `<!doctype html><meta charset="utf-8"><title>Duostra</title>
<body style="font-family:Segoe UI,sans-serif;background:#0e0e12;color:#e5e5ea;display:grid;place-items:center;height:100vh;margin:0">
<div style="text-align:center"><div style="font-size:48px">${ok ? '✅' : '⚠️'}</div><h2>${escapeHtml(msg)}</h2><p>You can close this window.</p></div>
${ok ? '<script>setTimeout(()=>window.close(),1500)</script>' : ''}`;
const escapeHtml = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
