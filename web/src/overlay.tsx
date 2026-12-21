// Public OBS browser-source overlays. Uses a read-only key; receives only public chat/alert data.
// One page, many widgets: overlay.html?key=…&w=<widget>[&s=<scene>]. No `w` = the classic combined overlay.
import { createRoot } from 'react-dom/client';
import { useEffect, useState, type CSSProperties, type ReactNode } from 'react';
import type { Msg, Ev, Platform } from './api';
import { Icon, PlatformIcon } from './ui';
import { play } from './sound';
import './overlay.css';

const q = new URLSearchParams(location.search);
const key = q.get('key') || '';
const W = q.get('w') || 'all';
const SCENE = q.get('s') || 'starting';
// Sample data is only for the framed previews inside the app. A top-level page (OBS) can never show it.
const DEMO = q.get('demo') === '1' && window.top !== window;
const THEME = DEMO && q.get('theme');

const LABEL: Record<string, string> = { follow: 'just followed', sub: 'just subscribed', gift: 'gifted subs', raid: 'is raiding', cheer: 'cheered', redeem: 'redeemed', superchat: 'sent a Super Chat', supersticker: 'sent a Super Sticker', member: 'became a member', giftmember: 'gifted memberships' };
const ICON: Record<string, string> = { follow: 'heart', raid: 'users', redeem: 'check', superchat: 'chat', member: 'users' };
const GOAL_TYPES: Record<string, string[]> = { follow: ['follow'], sub: ['sub', 'gift', 'member', 'giftmember'], superchat: ['superchat', 'supersticker', 'cheer'] };
// Font used when the streamer hasn't picked their own (all ship with Windows).
const THEME_FONT: Record<string, string> = { neon: 'Bahnschrift', broadcast: 'Bahnschrift', block: 'Cascadia Mono", "Consolas' };

const pad = (n: number) => String(n).padStart(2, '0');
const hms = (ms: number) => { const s = Math.max(0, Math.floor(ms / 1000)), h = Math.floor(s / 3600); return `${h ? h + ':' : ''}${h ? pad(Math.floor(s / 60) % 60) : Math.floor(s / 60)}:${pad(s % 60)}`; };
const P = ({ p }: { p: Platform }) => <PlatformIcon p={p} className="ic" />;
const Test = ({ ev }: { ev: Ev }) => ev.simulated && !DEMO ? <span className="test">TEST</span> : null;
const vars = (v: Record<string, string | number>) => v as CSSProperties;

type Row = Msg & { at: number };
const S = (platform: Platform, name: string, color: string, text: string, amount?: string): Row => ({ id: name + Math.random(), platform, ts: Date.now(), at: Date.now(), user: { name, color, badges: [] }, parts: [{ t: 'text', v: text }], paid: amount ? { amount } : null });
const DEMO_CHAT: [Platform, string, string, string, string?][] = [['twitch', 'pixelpanda', '#c4b5fd', 'that clutch was insane'], ['youtube', 'Maya R.', '#fda4af', 'hi from YouTube!'], ['twitch', 'nightowl_gg', '#93c5fd', 'gg everyone'], ['youtube', 'Leo S.', '#fdba74', 'love the stream, keep it up', '$5.00'], ['twitch', 'kitsune', '#6ee7b7', 'first time here, the vibes are great'], ['twitch', 'lunarfox', '#fcd34d', 'can you try hard mode next?'], ['youtube', 'Priya', '#f9a8d4', 'what game is after this?']];
const DEMO_EVENTS: Ev[] = ([['twitch', 'follow', 'kitsune', 'New follower'], ['youtube', 'superchat', 'Leo S.', '$5.00 · "love the stream"'], ['twitch', 'raid', 'nightowl_gg', 'Raiding with 42 viewers'], ['twitch', 'sub', 'pixelpanda', 'Tier 1 subscription'], ['youtube', 'member', 'Priya', 'New member']] as const).map(([platform, type, user, details], i) => ({ id: 'd' + i, platform, type, user, details, ts: 0, simulated: true }));

/** Shows alerts one at a time, each for its full duration, so a burst never drops any. */
function AlertQueue({ queue, done, cfg, colors }: { queue: Ev[]; done: () => void; cfg: any; colors: Record<string, string> }) {
  const ev = queue[0];
  const [out, setOut] = useState(false);
  const secs = Math.max(2, Number(cfg.alerts?.duration) || 6);
  useEffect(() => {
    if (!ev) return;
    setOut(false);
    if (cfg.widgets?.alerts?.sound && !DEMO) play(cfg.alerts.sound, cfg.alerts.volume);
    const a = setTimeout(() => setOut(true), secs * 1000), b = setTimeout(done, secs * 1000 + 400);
    return () => { clearTimeout(a); clearTimeout(b); };
  }, [ev?.id]);
  if (!ev) return null;
  return (
    <div key={ev.id} className={`alert ${out ? 'out' : ''}`} style={vars({ '--ep': colors[ev.platform], '--d': `${secs}s` })}>
      {!out && cfg.theme !== 'minimal' && Array.from({ length: 18 }, (_, i) => <span key={i} className="spark" style={vars({ '--c': ['var(--tw)', 'var(--yt)', '#fde68a'][i % 3], '--x': `${Math.cos(i * 0.35) * (230 + i * 9)}px`, '--y': `${Math.sin(i * 0.35) * 120}px` })} />)}
      <div className="card">
        <div className="medal"><Icon name={ICON[ev.type] || 'star'} /></div>
        <div>
          <div className="who">{ev.user}<Test ev={ev} /></div>
          <div className="what"><P p={ev.platform} />{LABEL[ev.type] || ev.type}</div>
          {ev.details && !/^New /.test(ev.details) && <div className="more">{ev.details}</div>}
        </div>
        <div className="life" />
      </div>
    </div>
  );
}

function Overlay() {
  const [cfg, setCfg] = useState<any>(null);
  const [colors, setColors] = useState({ twitch: '#9146FF', youtube: '#FF0033' });
  const [msgs, setMsgs] = useState<Row[]>(() => DEMO ? DEMO_CHAT.map(d => S(...d)) : []);
  const [featured, setFeatured] = useState<Row[]>(() => DEMO ? [S(...DEMO_CHAT[4])] : []);
  const [queue, setQueue] = useState<Ev[]>(DEMO ? [DEMO_EVENTS[0]] : []);
  const [events, setEvents] = useState<Ev[]>(DEMO ? DEMO_EVENTS : []);
  const [goals, setGoals] = useState<Record<string, number>>({});
  const [stats, setStats] = useState<any>(null);
  const [now, setNow] = useState(Date.now());
  const [loadedAt] = useState(Date.now());
  useEffect(() => { const t = setInterval(() => setNow(Date.now()), 1000); return () => clearInterval(t); }, []);
  useEffect(() => {
    if (!DEMO) return;
    let i = 0;
    const t = setInterval(() => { i++; setMsgs(m => [...m.slice(-20), S(...DEMO_CHAT[i % DEMO_CHAT.length])]); setQueue(a => a.length ? a : [{ ...DEMO_EVENTS[i % DEMO_EVENTS.length], id: 'q' + i }]); }, 2600);
    return () => clearInterval(t);
  }, []);
  useEffect(() => {
    let ws: WebSocket, dead = false, retry = 0, conf: any;
    const open = () => {
      ws = new WebSocket(`ws://${location.host}/ws?overlay=${encodeURIComponent(key)}`);
      ws.onopen = () => { retry = 0; };
      ws.onclose = () => { if (!dead) setTimeout(open, Math.min(10000, 500 * 2 ** retry++)); };
      ws.onmessage = e => {
        const { type, data } = JSON.parse(e.data);
        const wanted = (ev: Ev) => conf?.alerts?.enabled?.[ev.type] !== false;
        if (type === 'hello') { setCfg(conf = data.overlay); setColors({ twitch: data.appearance.twitchColor, youtube: data.appearance.youtubeColor }); }
        else if (type === 'overlay') setCfg(conf = data);
        if (DEMO) return; // previews use live settings but sample activity
        if (type === 'hello') { setStats(data.stats); setEvents((data.events || []).filter(wanted)); setGoals(data.goalCounts || {}); }
        else if (type === 'chat') setMsgs(m => [...m.slice(-40), { ...data, at: Date.now() }]);
        else if (type === 'feature') setFeatured(m => [...m.slice(-14), { ...data, ts: Date.now(), at: Date.now() }]);
        else if (type === 'delete' || type === 'clearUser') {
          const gone = (x: Row) => x.platform === data.platform && (type === 'delete' ? x.id === data.id : data.ids.includes(x.id));
          setMsgs(m => m.filter(x => !gone(x))); setFeatured(m => m.filter(x => !gone(x)));
        }
        else if (type === 'stats') setStats(data);
        else if (type === 'goals') setGoals(data);
        else if (type === 'event' && wanted(data)) { setQueue(a => [...a, data].slice(-50)); setEvents(ev => [data, ...ev].slice(0, 30)); }
      };
    };
    open();
    return () => { dead = true; ws?.close(); };
  }, []);
  if (!key) return <p style={{ color: '#fff', font: '16px sans-serif' }}>Missing overlay key. Copy the overlay link from Duostra again.</p>;
  if (!cfg) return null;

  const wg = cfg.widgets || {};
  const theme = THEME || cfg.theme || 'glass';
  const font = cfg.font && cfg.font !== 'Segoe UI' ? cfg.font : THEME_FONT[theme] || 'Segoe UI Variable Display';
  const st = DEMO ? { streamStart: loadedAt - 5025000, twitch: { live: true, viewers: 128 }, youtube: { live: true, viewers: 74 } } : stats;

  const recent = (list: Row[], max = 15) => list.filter(m => DEMO || !cfg.duration || now - m.at < cfg.duration * 1000).slice(-max);
  const row = (m: Row) => (
    <div key={m.platform + m.id + m.at} className={`msg ${m.paid ? 'paid' : ''}`} style={vars({ '--mp': colors[m.platform] })}>
      {cfg.showBadges && <P p={m.platform} />}
      {cfg.showBadges && m.user.badges?.filter(b => b.url).map((b, i) => <img key={i} className="badge" src={b.url} alt="" />)}
      {m.paid && <span className="amount">{m.paid.amount}</span>}
      {cfg.showNames && <span className="name" style={{ color: m.user.color || undefined }}>{m.user.name}</span>}
      {m.parts.map((p, i) => p.t === 'emote' ? <img key={i} className="emote" src={p.url} alt={p.alt} /> : <span key={i}>{p.v}</span>)}
    </div>
  );
  const counts = st && (['twitch', 'youtube'] as const).filter(p => st[p]?.live).map(p => <span key={p}><P p={p} />{st[p].viewers ?? '—'}</span>);
  // OBS can't blur the game behind a browser source, so glass is a tint only.
  const chatBox = (list: Row[], title = cfg.boxTitle) => (
    <div className="box panel">
      {title && <div className="head"><img src="/favicon.png" alt="" />{title}</div>}
      <div className="list">{list.map(row)}</div>
    </div>
  );
  const alert = <AlertQueue queue={queue} done={() => setQueue(a => a.slice(1))} cfg={{ ...cfg, theme }} colors={colors} />;
  const viewerPill = st && <div className="viewers pill panel">{counts.length ? counts : <span className="off">Offline</span>}</div>;
  const chat = cfg.selectedOnly ? featured : msgs;

  let body: ReactNode;
  switch (W) {
    case 'chat': body = chatBox(recent(chat)); break;
    case 'featured': { const m = recent(featured, 1)[0]; body = m && <div key={m.id + m.at} className="featured panel">{row(m)}</div>; break; }
    case 'alerts': body = alert; break;
    case 'feed': body = <div className="stack">{events.slice(0, 6).map(ev => (
      <div key={ev.id} className="row panel" style={vars({ '--ep': colors[ev.platform] })}><span className="chip"><Icon name={ICON[ev.type] || 'star'} /></span><span className="clip"><b>{ev.user}</b><Test ev={ev} /> <span style={{ opacity: .85 }}>{LABEL[ev.type] || ev.type}</span></span></div>))}</div>; break;
    case 'supporters': {
      const tiles: [string, string[]][] = [['Latest follower', ['follow']], ['Latest subscriber', GOAL_TYPES.sub], ['Latest tip', GOAL_TYPES.superchat]];
      body = <div className="tiles panel">{tiles.map(([t, types]) => { const ev = events.find(e => types.includes(e.type)); return <div key={t} className="tile"><div className="cap">{t}</div><div key={ev?.id} className="big clip">{ev ? <><P p={ev.platform} />{ev.user}<Test ev={ev} /></> : 'Could be you'}</div></div>; })}</div>; break;
    }
    case 'viewers': body = viewerPill; break;
    case 'uptime': body = <div className="pill panel">{st?.streamStart ? <><span className="live"><i />LIVE</span>{hms(now - st.streamStart)}</> : <span className="off">Offline</span>}</div>; break;
    case 'goal': {
      const g = wg.goal || {}, target = Math.max(1, Number(g.target) || 1);
      const count = DEMO ? Math.round(target * 0.64) : (Number(g.start) || 0) + (GOAL_TYPES[g.type] || [g.type]).reduce((n, t) => n + (goals[t] || 0), 0);
      const done = count >= target;
      body = <div className={`goal panel ${done ? 'done' : ''}`}><div className="top"><span className="clip">{done ? `${g.title} reached!` : g.title}</span><span>{count} / {target}</span></div><div className="bar"><i style={vars({ '--pct': `${Math.min(100, count / target * 100)}%` })} /></div></div>; break;
    }
    case 'webcam': {
      const c = wg.webcam || {}, name = c.name || (DEMO ? 'Your name' : '');
      // The mask cuts the middle out so the camera shows through; the name tag must sit outside it.
      body = <><div className="cam" style={vars({ '--t': `${Math.max(0, Number(c.thickness) || 0)}px`, '--cr': `${Math.max(0, Number(c.radius) || 0)}px`, '--glow': c.glow ? '9px' : '0px' })}><i /></div>
        {name && <div className="camtag">{name}</div>}</>; break;
    }
    case 'lowerthird': { const l = wg.lowerthird || {}, title = l.title || (DEMO && !l.subtitle ? 'Your name' : ''), sub = l.subtitle || (DEMO && !l.title ? 'Live on Twitch and YouTube' : ''); body = (title || sub) && <div key={title + sub} className="lower panel"><div className="big">{title}</div>{sub && <div style={{ opacity: .85 }}>{sub}</div>}</div>; break; }
    case 'socials': {
      const s = wg.socials || {}, items = String(s.items || (DEMO ? 'twitch.tv/yourname\nyoutube.com/@yourname' : '')).split('\n').map(x => x.trim()).filter(Boolean);
      const i = Math.floor(now / 1000 / Math.max(2, Number(s.seconds) || 6)) % (items.length || 1);
      body = items.length > 0 && <div key={i} className="pill panel social"><span>{/twitch/i.test(items[i]) ? <P p="twitch" /> : /youtu/i.test(items[i]) ? <P p="youtube" /> : null}{items[i]}</span></div>; break;
    }
    case 'scene': {
      const sc = wg.scenes || {}, left = SCENE === 'starting' && sc.countdown > 0 ? sc.countdown * 60000 - (now - loadedAt) : 0;
      const names = SCENE === 'ending' ? [...new Set(events.filter(e => DEMO || !e.simulated).map(e => e.user))].slice(0, 12) : [];
      const handles = String(wg.socials?.items || '').split('\n').map(x => x.trim()).filter(Boolean).slice(0, 4);
      body = <div className="scene">
        <div className="beam l" /><div className="beam r" /><div className="dots" />
        <div className="copy">
          <img src="/favicon.png" alt="" />
          <h1>{sc[SCENE] || sc.starting}</h1>
          {sc.subtitle && <div className="sub">{sc.subtitle}</div>}
          {left > 0 && <div className="count">{hms(left)}</div>}
          {names.length > 0 && <div className="thanks"><b>Thank you</b><br />{names.join(', ')}</div>}
        </div>
        {sc.showChat && <div className="side">{chatBox(recent(msgs, 14), 'Live chat')}</div>}
        {handles.length > 0 && <div className="foot">{handles.map(h => <span key={h}>{h}</span>)}</div>}
      </div>; break;
    }
    default: body = <>{cfg.showViewers && <div style={{ position: 'absolute', top: 0, right: 0, zIndex: 1 }}>{viewerPill}</div>}
      {cfg.showChat && (cfg.chatStyle === 'box' ? chatBox(recent(chat)) : <div className="bubbles">{recent(chat).map(row)}</div>)}
      {cfg.showAlerts && alert}</>;
  }

  const anim = cfg.animation === 'none' ? 'none' : `${cfg.animation === 'fade' ? 'fade' : 'slide'} .38s cubic-bezier(.2, .9, .3, 1) both`;
  return (
    <div className="sf" data-theme={theme} style={{ fontFamily: `"${font}", "Segoe UI", sans-serif`, fontSize: cfg.fontSize, ...vars({ '--a': Math.min(1, Math.max(0, Number(cfg.boxOpacity ?? 0.55))), '--tw': colors.twitch, '--yt': colors.youtube, '--anim': anim }) }}>
      {cfg.customCss && <style>{cfg.customCss.replace(/<\/?style/gi, '')}</style>}
      {body}
      {DEMO && !q.has('clean') && <span className="sample">Sample</span>}
    </div>
  );
}

createRoot(document.getElementById('overlay')!).render(<Overlay />);
