import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { TokenBucket, insertSorted, classify, csvCell } from '../server/util.js';
import { Store, DEFAULTS, merge } from '../server/store.js';
import { LocalAuth } from '../server/localauth.js';
import { Hub } from '../server/hub.js';
import { Twitch } from '../server/platforms/twitch.js';
import { YouTube } from '../server/platforms/youtube.js';

const tmp = () => fs.mkdtempSync(path.join(os.tmpdir(), 'sf-'));

test('message ordering: late (delayed) messages are inserted chronologically, buffer capped', () => {
  const a = [];
  for (const ts of [10, 30, 20, 5, 40]) insertSorted(a, { ts }, 4);
  assert.deepEqual(a.map(x => x.ts), [10, 20, 30, 40]);
});

test('rate limit: token bucket blocks after capacity and refills', () => {
  let t = 0; const b = new TokenBucket(2, 1000, () => t);
  assert.equal(b.take(), 0); assert.equal(b.take(), 0);
  assert.ok(b.take() > 0);
  t = 600; assert.equal(b.take(), 0);
});

test('highlights + suspicious detection', () => {
  const hl = { ...DEFAULTS.highlights, keywords: ['giveaway'] };
  const r = classify({ text: 'hey @Streamer giveaway when?', user: { name: 'a', isMod: true } }, hl, ['streamer']);
  assert.deepEqual(r.hl, ['mention', 'mod', 'keyword']);
  assert.equal(classify({ text: 'buy followers at cheap-site.xyz', user: {} }, hl).sus, 'link');
  assert.equal(classify({ text: 'THIS IS ALL CAPS SHOUTING', user: {} }, hl).sus, 'caps');
});

test('csv escaping guards against formula injection', () => {
  assert.equal(csvCell('=HYPERLINK("x")'), `"'=HYPERLINK(""x"")"`);
  assert.equal(csvCell('a,b'), '"a,b"');
});

test('settings merge drops unknown keys and wrong types', () => {
  const m = merge(DEFAULTS, structuredClone(DEFAULTS), { evil: 1, appearance: { fontSize: '99', compact: true }, highlights: { keywords: ['x', 5] } });
  assert.equal(m.evil, undefined);
  assert.equal(m.appearance.fontSize, 14);
  assert.equal(m.appearance.compact, true);
  assert.deepEqual(m.highlights.keywords, ['x']);
});

test('store encrypts secrets with secretBox and survives restart', () => {
  const dir = tmp();
  const box = { encrypt: s => Buffer.from(s).reverse(), decrypt: b => Buffer.from(b).reverse().toString() };
  new Store(dir, box).setSecret('twitch', { access: 'abc' });
  assert.ok(!fs.readFileSync(path.join(dir, 'secrets.bin'), 'utf8').includes('abc'));
  assert.equal(new Store(dir, box).getSecret('twitch').access, 'abc');
});

test('local auth: pairing code is one-time and expires', () => {
  const a = new LocalAuth(new Store(tmp()));
  const c = a.createPairCode();
  const tok = a.redeem(c);
  assert.ok(a.check(tok));
  assert.equal(a.redeem(c), null);
  assert.equal(a.redeem(a.createPairCode(-1)), null);
  assert.equal(a.check('nope'), false);
});

function mockFetch(routes) {
  const calls = [];
  const f = async (url, opts = {}) => {
    calls.push({ url, opts });
    for (const [re, fn] of routes) if (re.test(url)) { const [status, body] = fn(url, opts, calls); return new Response(body == null ? null : JSON.stringify(body), { status }); }
    return new Response('{}', { status: 404 });
  };
  f.calls = calls;
  return f;
}

test('twitch: 401 triggers single token refresh and retries', async () => {
  const store = new Store(tmp());
  const hub = new Hub(store); clearInterval(hub.timer);
  store.setSecret('twitch', { access: 'old', refresh: 'r1', userId: '1', scopes: [] });
  const fetch = mockFetch([
    [/oauth2\/token/, () => [200, { access_token: 'new', refresh_token: 'r2' }]],
    [/helix\/users/, (u, o) => o.headers.Authorization === 'Bearer new' ? [200, { data: [{ id: '1' }] }] : [401, {}]]
  ]);
  const t = new Twitch({ hub, store, creds: () => ({ id: 'cid', secret: 'sec' }), redirectUri: 'x', fetch });
  const [a, b] = await Promise.all([t.api('GET', 'users?id=1'), t.api('GET', 'users?id=1')]);
  assert.equal(a.data[0].id, '1'); assert.equal(b.data[0].id, '1');
  assert.equal(fetch.calls.filter(c => /token/.test(c.url)).length, 1);
  assert.equal(store.getSecret('twitch').refresh, 'r2');
});

test('twitch: failed refresh marks auth_error (account must reconnect)', async () => {
  const store = new Store(tmp());
  const hub = new Hub(store); clearInterval(hub.timer);
  store.setSecret('twitch', { access: 'old', refresh: 'bad', userId: '1', scopes: [] });
  const fetch = mockFetch([[/oauth2\/token/, () => [400, { message: 'Invalid refresh token' }]], [/helix/, () => [401, {}]]]);
  const t = new Twitch({ hub, store, creds: () => ({ id: 'c', secret: 's' }), redirectUri: 'x', fetch });
  await assert.rejects(t.api('GET', 'users'));
  assert.equal(hub.status.twitch.state, 'auth_error');
});

test('twitch: send enforces length + scope, surfaces drop reasons, 429 → rate-limit error', async () => {
  const store = new Store(tmp());
  const hub = new Hub(store); clearInterval(hub.timer);
  store.setSecret('twitch', { access: 'a', refresh: 'r', userId: '1', scopes: ['user:write:chat'] });
  let mode = 'drop';
  const fetch = mockFetch([[/chat\/messages/, () => mode === 'drop' ? [200, { data: [{ is_sent: false, drop_reason: { message: 'msg_duplicate' } }] }] : [429, {}]]]);
  const t = new Twitch({ hub, store, creds: () => ({ id: 'c', secret: 's' }), redirectUri: 'x', fetch });
  await assert.rejects(t.send('x'.repeat(501)), /500/);
  await assert.rejects(t.send('hi'), /msg_duplicate/);
  mode = '429';
  await assert.rejects(t.send('hi'), e => e.status === 429);
});

test('twitch: EventSub chat payload normalizes emotes, badges, replies', () => {
  const store = new Store(tmp()); const hub = new Hub(store); clearInterval(hub.timer);
  const t = new Twitch({ hub, store, creds: () => ({}), redirectUri: 'x' });
  const m = t.normalizeChat({ message_id: 'm1', chatter_user_id: '9', chatter_user_name: 'Bob', color: '#f00', badges: [{ set_id: 'moderator', id: '1' }],
    message: { text: 'hi Kappa', fragments: [{ type: 'text', text: 'hi ' }, { type: 'emote', text: 'Kappa', emote: { id: '25' } }, { type: 'emote', text: 'x', emote: { id: '../evil' } }] },
    reply: { parent_user_name: 'Amy', parent_message_body: 'yo' } }, '2026-01-01T00:00:00Z');
  assert.equal(m.user.isMod, true);
  assert.equal(m.parts[1].url, 'https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/1.0');
  assert.equal(m.parts[2].t, 'text'); // invalid emote id never becomes a URL
  assert.equal(m.reply.user, 'Amy');
});

test('youtube: super chat produces paid message + alert; deletions propagate', async () => {
  const store = new Store(tmp()); const hub = new Hub(store); clearInterval(hub.timer);
  store.setSecret('youtube', { access: 'a', refresh: 'r', exp: Date.now() + 3600_000, displayName: 'Me' });
  let n = 0;
  const fetch = mockFetch([
    [/liveBroadcasts/, () => [200, { items: [{ id: 'v1', snippet: { liveChatId: 'c1', title: 'Live!', actualStartTime: '2026-01-01T00:00:00Z' }, status: { lifeCycleStatus: 'live' } }] }]],
    [/videos/, () => [200, { items: [{ snippet: { title: 'Live!' }, liveStreamingDetails: { concurrentViewers: '12' } }] }]],
    [/liveChat\/messages/, () => {
      n++;
      const items = n === 1 ? [] : [
        { id: 'y1', snippet: { type: 'superChatEvent', publishedAt: '2026-01-01T00:01:00Z', superChatDetails: { amountDisplayString: '$5.00', userComment: 'gg', tier: 2 } }, authorDetails: { channelId: 'u1', displayName: 'Ann', isChatSponsor: true } },
        { id: 'y2', snippet: { type: 'messageDeletedEvent', publishedAt: '2026-01-01T00:02:00Z', messageDeletedDetails: { deletedMessageId: 'y1' } }, authorDetails: {} }
      ];
      return [200, { items, nextPageToken: 'p' + n, pollingIntervalMillis: 1 }];
    }]
  ]);
  store.updateSettings({ youtube: { minPollMs: 10 } });
  const y = new YouTube({ hub, store, creds: () => ({ id: 'c', secret: 's' }), redirectUri: 'x', fetch });
  await y.start();
  await new Promise(r => setTimeout(r, 150));
  y.stop();
  const m = hub.messages.find(x => x.id === 'y1');
  assert.equal(m.paid.amount, '$5.00');
  assert.ok(m.hl.includes('paid'));
  assert.equal(m.deleted, true);
  assert.equal(hub.events[0].type, 'superchat');
  assert.equal(hub.stats.youtube.viewers, 12);
});

test('youtube: quota exceeded backs off without crashing', async () => {
  const store = new Store(tmp()); const hub = new Hub(store); clearInterval(hub.timer);
  store.setSecret('youtube', { access: 'a', refresh: 'r', exp: Date.now() + 3600_000 });
  const fetch = mockFetch([[/liveBroadcasts/, () => [403, { error: { message: 'quota', errors: [{ reason: 'quotaExceeded' }] } }]]]);
  const y = new YouTube({ hub, store, creds: () => ({ id: 'c', secret: 's' }), redirectUri: 'x', fetch });
  await y.start(); await new Promise(r => setTimeout(r, 50)); y.stop();
  assert.equal(hub.status.youtube.state, 'error');
  assert.match(hub.status.youtube.error, /quota/);
});
