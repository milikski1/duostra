// Integration: real Fastify server on a random port, no platform accounts connected.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import WebSocket from 'ws';
import { startServer } from '../server/index.js';

let s, base, cookie;
const port = 40000 + Math.floor(Math.random() * 20000);
before(async () => {
  const webDir = fs.mkdtempSync(path.join(os.tmpdir(), 'sfw-'));
  fs.writeFileSync(path.join(webDir, 'index.html'), '<p>app</p>');
  fs.writeFileSync(path.join(webDir, 'overlay.html'), '<p>overlay</p>');
  s = await startServer({ dataDir: fs.mkdtempSync(path.join(os.tmpdir(), 'sfd-')), port, webDir, fetch: async () => new Response('{}', { status: 500 }) });
  base = `http://localhost:${port}`;
});
after(() => s.close());

test('unpaired requests are rejected', async () => {
  assert.equal((await fetch(`${base}/api/state`)).status, 401);
  const r = await fetch(`${base}/`);
  assert.equal(r.status, 401);
  assert.match(await r.text(), /locked/);
});

test('wrong Host header is rejected (DNS rebinding)', async () => {
  const http = await import('node:http');
  const status = await new Promise(res => http.get({ host: '127.0.0.1', port, path: '/api/state', headers: { host: 'evil.com' } }, r => res(r.statusCode)));
  assert.equal(status, 403);
});

test('pairing sets HttpOnly cookie and grants access', async () => {
  const r = await fetch(`${base}/pair?code=${s.auth.createPairCode()}`, { redirect: 'manual' });
  assert.equal(r.status, 302);
  const sc = r.headers.get('set-cookie');
  assert.match(sc, /HttpOnly/); assert.match(sc, /SameSite=Strict/);
  cookie = sc.split(';')[0];
  const page = await fetch(`${base}/`, { headers: { cookie } });
  assert.equal(page.status, 200);
  assert.match(page.headers.get('content-security-policy'), /default-src 'self'/);
  const st = await (await fetch(`${base}/api/state`, { headers: { cookie } })).json();
  assert.equal(st.accounts.twitch.connected, false);
  assert.equal(JSON.stringify(st).includes('obsPassword"'), false);
});

test('cross-origin POST is blocked (CSRF)', async () => {
  const r = await fetch(`${base}/api/send`, { method: 'POST', headers: { cookie, origin: 'https://evil.com', 'content-type': 'application/json' }, body: '{}' });
  assert.equal(r.status, 403);
});

test('send to disconnected platform reports per-platform failure; duplicates rejected', async () => {
  const post = body => fetch(`${base}/api/send`, { method: 'POST', headers: { cookie, origin: base, 'content-type': 'application/json' }, body: JSON.stringify(body) });
  const r = await (await post({ text: 'hello', target: 'both', clientId: 'c1' })).json();
  assert.equal(r.results.twitch.ok, false);
  assert.equal(r.results.youtube.ok, false);
  assert.equal((await post({ text: 'hello', target: 'both', clientId: 'c1' })).status, 409);
});

test('permanent ban requires confirmation; stop stream requires confirmation', async () => {
  const h = { cookie, origin: base, 'content-type': 'application/json' };
  const r = await fetch(`${base}/api/mod`, { method: 'POST', headers: h, body: JSON.stringify({ platform: 'twitch', action: 'ban', userId: '1' }) });
  assert.equal(r.status, 400);
  const o = await fetch(`${base}/api/obs/action`, { method: 'POST', headers: h, body: JSON.stringify({ action: 'stopStream' }) });
  assert.equal(o.status, 400);
});

test('overlay websocket: key required, receives public data only; test alerts labelled simulated', async () => {
  const bad = new WebSocket(`ws://localhost:${port}/ws?overlay=wrong`);
  await new Promise(r => bad.on('error', r));
  const ws = new WebSocket(`ws://localhost:${port}/ws?overlay=${s.auth.overlayKey}`);
  const msgs = [];
  ws.on('message', d => msgs.push(JSON.parse(d)));
  await new Promise(r => ws.on('open', r));
  await fetch(`${base}/api/test-alert`, { method: 'POST', headers: { cookie, origin: base, 'content-type': 'application/json' }, body: JSON.stringify({ type: 'follow' }) });
  s.hub.addMessage({ id: 'x', platform: 'twitch', ts: Date.now(), user: { id: 'secret-id', name: 'Bob', badges: [] }, text: 'hi', parts: [{ t: 'text', v: 'hi' }] });
  await new Promise(r => setTimeout(r, 100));
  ws.close();
  assert.equal(msgs[0].type, 'hello');
  assert.equal(msgs.find(m => m.type === 'event').data.simulated, true);
  assert.ok(!JSON.stringify(msgs).includes('secret-id'));
  assert.ok(!msgs.some(m => m.type === 'status' || m.type === 'obs'));
});

test('overlay widgets: settings saved and sent to overlays; goals count real events only', async () => {
  const h = { cookie, origin: base, 'content-type': 'application/json' };
  await fetch(`${base}/api/settings`, { method: 'PUT', headers: h, body: JSON.stringify({ widgets: { goal: { target: 10, title: 'Subs!' } } }) });
  const ws = new WebSocket(`ws://localhost:${port}/ws?overlay=${s.auth.overlayKey}`);
  const hello = await new Promise(r => ws.on('message', d => r(JSON.parse(d))));
  ws.close();
  assert.equal(hello.data.overlay.widgets.goal.target, 10);
  assert.equal(hello.data.overlay.widgets.goal.type, 'follow');
  const before = s.hub.goalCounts.follow || 0;
  s.hub.addEvent({ platform: 'twitch', type: 'follow', user: 'Real' });
  s.hub.addEvent({ platform: 'twitch', type: 'follow', user: 'Fake', simulated: true });
  assert.equal(s.hub.goalCounts.follow, before + 1);
});

test('overlay link gets overlay feed even with a session cookie; bad key with cookie is refused', async () => {
  const ws = new WebSocket(`ws://localhost:${port}/ws?overlay=${s.auth.overlayKey}`, { headers: { cookie } });
  const hello = await new Promise(r => ws.on('message', d => r(JSON.parse(d))));
  ws.close();
  assert.equal(hello.data.overlay.chatStyle, 'box');
  assert.ok(!('settings' in hello.data));
  const bad = new WebSocket(`ws://localhost:${port}/ws?overlay=wrong`, { headers: { cookie } });
  await new Promise(r => bad.on('error', r));
});

test('update routes: 404 without the desktop updater; 409 until ready; install when ready', async () => {
  const h = { cookie, origin: base };
  assert.equal((await fetch(`${base}/api/update/install`, { method: 'POST', headers: h })).status, 404);
  assert.equal((await (await fetch(`${base}/api/state`, { headers: { cookie } })).json()).update, null);
  const p2 = port + 1, b2 = `http://localhost:${p2}`, webDir = fs.mkdtempSync(path.join(os.tmpdir(), 'sfw-'));
  fs.writeFileSync(path.join(webDir, 'index.html'), '<p>app</p>');
  let st = { state: 'downloading' }, installed = 0;
  const s2 = await startServer({ dataDir: fs.mkdtempSync(path.join(os.tmpdir(), 'sfd-')), port: p2, webDir, fetch: async () => new Response('{}', { status: 500 }),
    updater: { state: () => st, check() {}, install: () => st.state === 'ready' && ++installed > 0 } });
  try {
    const c2 = `sf_session=${s2.auth.createSession('test')}`, h2 = { cookie: c2, origin: b2 };
    assert.equal((await fetch(`${b2}/api/update/install`, { method: 'POST', headers: h2 })).status, 409);
    st = { state: 'ready', version: '9.9.9' };
    assert.equal((await (await fetch(`${b2}/api/state`, { headers: { cookie: c2 } })).json()).update.version, '9.9.9');
    assert.equal((await fetch(`${b2}/api/update/install`, { method: 'POST', headers: h2 })).status, 200);
    assert.equal(installed, 1);
    assert.equal((await fetch(`${b2}/api/update/install`, { method: 'POST', headers: { cookie: c2, origin: 'https://evil.example' } })).status, 403); // CSRF guard
  } finally { await s2.close(); }
});

test('history: opt-in, search, CSV export, delete', async () => {
  const h = { cookie, origin: base, 'content-type': 'application/json' };
  await fetch(`${base}/api/settings`, { method: 'PUT', headers: h, body: JSON.stringify({ history: { enabled: true } }) });
  s.hub.addMessage({ id: 'h1', platform: 'youtube', ts: Date.now(), user: { id: 'u', name: 'Ann', badges: [] }, text: '=cmd findme', parts: [] });
  const rows = await (await fetch(`${base}/api/history?q=findme`, { headers: { cookie } })).json();
  assert.equal(rows.length, 1);
  const csv = await (await fetch(`${base}/api/history/export.csv`, { headers: { cookie } })).text();
  assert.match(csv, /'=cmd findme/);
  await fetch(`${base}/api/history`, { method: 'DELETE', headers: { cookie, origin: base } });
  assert.equal((await (await fetch(`${base}/api/history?q=findme`, { headers: { cookie } })).json()).length, 0);
});

test('overlays can be framed by the app only; the app itself never', async () => {
  assert.match((await fetch(`${base}/overlay.html?key=x`)).headers.get('content-security-policy'), /frame-ancestors 'self'/);
  const page = await fetch(`${base}/`, { headers: { cookie } });
  assert.match(page.headers.get('content-security-policy'), /frame-ancestors 'none'/);
});

test('overlay feed carries alert rules; goal progress survives a restart and can be reset', async () => {
  const { Hub } = await import('../server/hub.js');
  assert.equal(s.hub.overlayConfig().alerts.enabled.follow, true);
  s.hub.addEvent({ platform: 'twitch', type: 'raid', user: 'Real' });
  const again = new Hub(s.store, null); clearInterval(again.timer);
  assert.equal(again.goalCounts.raid, s.hub.goalCounts.raid);
  await fetch(`${base}/api/goals/reset`, { method: 'POST', headers: { cookie, origin: base } });
  assert.deepEqual(s.hub.goalCounts, {});
});

test('add overlay to OBS: creates once, then only refreshes the link and keeps placement', async () => {
  const add = id => fetch(`${base}/api/obs/add-overlay`, { method: 'POST', headers: { cookie, origin: base, 'content-type': 'application/json' }, body: JSON.stringify({ id }) });
  assert.equal((await add('chat')).status, 400); // OBS not connected
  const calls = [], inputs = [], scenes = [{ sceneName: 'Game' }], items = { Game: [] };
  const real = s.obs.obs.call;
  s.obs.obs.call = async (name, a = {}) => {
    calls.push(name);
    if (name === 'GetCurrentProgramScene') return { currentProgramSceneName: 'Game' };
    if (name === 'GetSceneList') return { scenes };
    if (name === 'CreateScene') { scenes.push({ sceneName: a.sceneName }); items[a.sceneName] = []; }
    if (name === 'GetSceneItemList') return { sceneItems: items[a.sceneName] };
    if (name === 'GetInputList') return { inputs };
    if (name === 'CreateInput') { inputs.push(a); items[a.sceneName].push({ sourceName: a.inputName }); return { sceneItemId: 7 }; }
    if (name === 'GetVideoSettings') return { baseWidth: 1280, baseHeight: 720 };
    return {};
  };
  s.obs.state.connected = true;
  try {
    assert.deepEqual(await (await add('chat')).json(), { scene: 'Game', updated: false });
    assert.match(inputs[0].inputSettings.url, /&w=chat$/);
    calls.length = 0;
    assert.deepEqual(await (await add('chat')).json(), { scene: 'Game', updated: true });
    assert.ok(!calls.includes('CreateInput') && !calls.includes('SetSceneItemTransform'));
    assert.equal((await (await add('scene:brb')).json()).scene, 'Duostra Be right back scene');
    assert.match(inputs[1].inputSettings.url, /&w=scene&s=brb$/);
    assert.equal((await add('constructor')).status, 400);
  } finally { s.obs.obs.call = real; s.obs.state.connected = false; }
});
