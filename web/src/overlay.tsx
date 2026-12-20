// Public OBS browser-source overlays. Uses a read-only key; receives only public chat/alert data.
// One page, many widgets: overlay.html?key=…&w=<widget>[&s=<scene>]. No `w` = the classic combined overlay.
import { createRoot } from 'react-dom/client';
import { useEffect, useState, type ReactNode } from 'react';
import type { Msg, Ev } from './api';

const q = new URLSearchParams(location.search);
const key = q.get('key') || '';
const W = q.get('w') || 'all';
const SCENE = q.get('s') || 'starting';
const LABEL: Record<string, string> = { follow: 'followed!', sub: 'subscribed!', gift: 'gifted subs!', raid: 'is raiding!', cheer: 'cheered!', redeem: 'redeemed', superchat: 'Super Chat!', supersticker: 'Super Sticker!', member: 'became a member!', giftmember: 'gifted memberships!' };
const SHORT: Record<string, string> = { follow: 'Follow', sub: 'Sub', gift: 'Gift subs', raid: 'Raid', cheer: 'Cheer', redeem: 'Redeem', superchat: 'Super Chat', supersticker: 'Sticker', member: 'Member', giftmember: 'Gift members' };
const GOAL_TYPES: Record<string, string[]> = { follow: ['follow'], sub: ['sub', 'gift', 'member', 'giftmember'], superchat: ['superchat', 'supersticker', 'cheer'] };
const TW = '<path fill="#9146FF" d="M4.3 2L3 5.4V20h5v3h2.8l3-3h4.1L22 14.8V2H4.3zm15.8 11.9l-3.2 3.2h-5l-2.8 2.8v-2.8H5V3.9h15.1v10z"/><path fill="#9146FF" d="M16.2 7.2h1.9v5.6h-1.9zM11.1 7.2H13v5.6h-1.9z"/>';
const YT = '<path fill="#FF0033" d="M23.5 6.2a3 3 0 00-2.1-2.1C19.5 3.6 12 3.6 12 3.6s-7.5 0-9.4.5A3 3 0 00.5 6.2 31 31 0 000 12a31 31 0 00.5 5.8 3 3 0 002.1 2.1c1.9.5 9.4.5 9.4.5s7.5 0 9.4-.5a3 3 0 002.1-2.1A31 31 0 0024 12a31 31 0 00-.5-5.8z"/><path fill="#fff" d="M9.6 15.6V8.4l6.3 3.6z"/>';
const PIcon = ({ p }: { p: string }) => <svg viewBox="0 0 24 24" width="1em" height="1em" style={{ verticalAlign: '-0.12em', marginRight: 6 }} dangerouslySetInnerHTML={{ __html: p === 'twitch' ? TW : YT }} />; // static constant markup only
const GRAD = 'linear-gradient(135deg,#9146FF,#FF0033)';
const pad = (n: number) => String(n).padStart(2, '0');
const hms = (ms: number) => { const s = Math.max(0, Math.floor(ms / 1000)); return `${Math.floor(s / 3600)}:${pad(Math.floor(s / 60) % 60)}:${pad(s % 60)}`; };
const Test = () => <span style={{ marginLeft: 6, fontSize: '0.6em', color: '#fbbf24', letterSpacing: 2 }}>TEST</span>;

function Overlay() {
  const [cfg, setCfg] = useState<any>(null);
  const [colors, setColors] = useState({ twitchColor: '#9146FF', youtubeColor: '#FF0033' });
  const [msgs, setMsgs] = useState<(Msg & { at: number })[]>([]);
  const [alerts, setAlerts] = useState<Ev[]>([]);
  const [events, setEvents] = useState<Ev[]>([]);
  const [goals, setGoals] = useState<Record<string, number>>({});
  const [viewers, setViewers] = useState<any>(null);
  const [now, setNow] = useState(Date.now());
  const [loadedAt] = useState(Date.now());
  useEffect(() => { const t = setInterval(() => setNow(Date.now()), 1000); return () => clearInterval(t); }, []);
  useEffect(() => {
    let ws: WebSocket, dead = false, retry = 0;
    const open = () => {
      ws = new WebSocket(`ws://${location.host}/ws?overlay=${encodeURIComponent(key)}`);
      ws.onopen = () => { retry = 0; };
      ws.onclose = () => { if (!dead) setTimeout(open, Math.min(10000, 500 * 2 ** retry++)); };
      ws.onmessage = e => {
        const { type, data } = JSON.parse(e.data);
        if (type === 'hello') { setCfg(data.overlay); setColors(data.appearance); setViewers(data.stats); setEvents(data.events || []); setGoals(data.goalCounts || {}); }
        else if (type === 'overlay') setCfg(data);
        else if (type === 'chat') setMsgs(m => [...m.slice(-40), { ...data, at: Date.now(), selected: false }]);
        else if (type === 'feature') setMsgs(m => [...m.slice(-40), { ...data, ts: Date.now(), at: Date.now(), selected: true }]);
        else if (type === 'delete') setMsgs(m => m.filter(x => !(x.platform === data.platform && x.id === data.id)));
        else if (type === 'clearUser') setMsgs(m => m.filter(x => !(x.platform === data.platform && data.ids.includes(x.id))));
        else if (type === 'stats') setViewers(data);
        else if (type === 'event') {
          setAlerts(a => [...a, data]); setTimeout(() => setAlerts(a => a.filter(x => x.id !== data.id)), 7000);
          setEvents(ev => [data, ...ev].slice(0, 30));
          if (!data.simulated) setGoals(g => ({ ...g, [data.type]: (g[data.type] || 0) + 1 }));
        }
      };
    };
    open();
    return () => { dead = true; ws?.close(); };
  }, []);
  if (!key) return <p style={{ color: '#fff', font: '16px sans-serif' }}>Missing overlay key – copy the overlay URL from Duostra.</p>;
  if (!cfg) return null;
  const wg = cfg.widgets || {};
  const pc = (p: string) => p === 'twitch' ? colors.twitchColor : colors.youtubeColor;
  const anim = cfg.animation === 'slide' ? 'sfIn .35s ease-out both' : cfg.animation === 'fade' ? 'sfFade .4s ease-out both' : 'none';
  const a = Math.min(1, Math.max(0, Number(cfg.boxOpacity ?? 0.55)));
  const tint = (k = a) => `linear-gradient(160deg, rgba(145,70,255,${k * 0.35}), rgba(11,11,15,${k}) 40%, rgba(255,0,51,${k * 0.25}))`;

  const chatMsgs = (selectedOnly: boolean, max = 15) => msgs.filter(m => (!selectedOnly || (m as any).selected) && (!cfg.duration || now - m.at < cfg.duration * 1000)).slice(-max);
  const msgRow = (m: Msg & { at: number }) => (
    <div key={m.platform + m.id + m.at} className="msg" style={{ borderLeft: `3px solid ${pc(m.platform)}`, ...(m.paid ? { background: `${pc(m.platform)}55` } : {}) }}>
      {cfg.showBadges && <PIcon p={m.platform} />}
      {cfg.showBadges && m.user.badges?.filter(b => b.url).map((b, i) => <img key={i} src={b.url} alt="" style={{ height: '1em', marginRight: 4, verticalAlign: '-0.1em' }} />)}
      {cfg.showNames && <b className="name" style={{ color: m.user.color || pc(m.platform) }}>{m.user.name}: </b>}
      {m.paid && <b style={{ color: '#fde68a' }}>{m.paid.amount} </b>}
      {m.parts.map((p, i) => p.t === 'emote' ? <img key={i} src={p.url} alt={p.alt} style={{ height: '1.5em', verticalAlign: 'middle' }} /> : <span key={i}>{p.v}</span>)}
    </div>
  );
  // Same tint as the desktop pop-out. OBS can't blur the game behind a browser source, so this is tint only.
  const chatBox = (list: ReactNode, title = cfg.boxTitle) => (
    <div className="box" style={{ background: tint() }}>
      {title && <div className="head"><img src="/favicon.png" alt="" style={{ height: '1.4em' }} />{title}</div>}
      <div className="list">{list}</div>
    </div>
  );
  const alertPopup = alerts.slice(0, 1).map(ev => (
    <div key={ev.id} className="alert" style={{ border: `2px solid ${pc(ev.platform)}`, boxShadow: `0 0 40px ${pc(ev.platform)}88` }}>
      <div style={{ fontSize: '1.4em', fontWeight: 800 }}><PIcon p={ev.platform} />{ev.user} <span style={{ color: pc(ev.platform) }}>{LABEL[ev.type] || ''}</span></div>
      <div style={{ opacity: .85, marginTop: 4 }}>{ev.details}</div>
      {ev.simulated && <div style={{ marginTop: 6, fontSize: '0.6em', color: '#fbbf24', letterSpacing: 2 }}>TEST ALERT</div>}
    </div>
  ));
  const viewerPill = viewers && <div className="viewers pill">{viewers.twitch?.live && <span><PIcon p="twitch" />{viewers.twitch.viewers ?? '—'}</span>}{viewers.youtube?.live && <span><PIcon p="youtube" />{viewers.youtube.viewers ?? '—'}</span>}{!viewers.twitch?.live && !viewers.youtube?.live && <span style={{ opacity: .7 }}>Offline</span>}</div>;

  let body: ReactNode;
  switch (W) {
    case 'chat': body = chatBox(chatMsgs(cfg.selectedOnly).map(msgRow)); break;
    case 'featured': { const m = chatMsgs(true, 1)[0]; body = m && <div className="featured" style={{ background: tint(Math.max(a, .7)) }}>{msgRow(m)}</div>; break; }
    case 'alerts': body = alertPopup; break;
    case 'feed': body = <div className="stack">{events.slice(0, 6).map(ev => (
      <div key={ev.id} className="row" style={{ background: tint(), borderLeft: `3px solid ${pc(ev.platform)}` }}><PIcon p={ev.platform} /><b>{ev.user}</b><span style={{ opacity: .8, marginLeft: 8 }}>{SHORT[ev.type] || ev.type}{ev.details ? ` · ${ev.details}` : ''}</span>{ev.simulated && <Test />}</div>))}</div>; break;
    case 'supporters': {
      const latest = (types: string[]) => events.find(ev => types.includes(ev.type));
      const tiles: [string, Ev | undefined][] = [['Latest follower', latest(['follow'])], ['Latest sub / member', latest(GOAL_TYPES.sub)], ['Latest Super Chat / cheer', latest(GOAL_TYPES.superchat)]];
      body = <div className="tiles">{tiles.map(([t, ev]) => <div key={t} className="tile" style={{ background: tint() }}><div className="cap">{t}</div><div className="big">{ev ? <><PIcon p={ev.platform} />{ev.user}{ev.simulated && <Test />}</> : '—'}</div></div>)}</div>; break;
    }
    case 'viewers': body = viewerPill; break;
    case 'uptime': body = <div className="pill">{viewers?.streamStart ? <><span className="dot" />LIVE {hms(now - viewers.streamStart)}</> : <span style={{ opacity: .7 }}>Offline</span>}</div>; break;
    case 'goal': {
      const g = wg.goal || {}; const count = (GOAL_TYPES[g.type] || [g.type]).reduce((n, t) => n + (goals[t] || 0), 0);
      const target = Math.max(1, Number(g.target) || 1), pct = Math.min(100, count / target * 100);
      body = <div className="goal" style={{ background: tint() }}><div className="goalhead"><span>{g.title}</span><b>{count} / {target}</b></div><div className="bar"><div style={{ width: `${pct}%`, background: GRAD }} /></div></div>; break;
    }
    case 'webcam': {
      const c = wg.webcam || {}; const t = Math.max(0, Number(c.thickness) || 0), r = Math.max(0, Number(c.radius) || 0);
      // The mask cuts the middle out so the camera shows through; the name tag must sit outside it.
      body = <>
        <div className="cam" style={{ padding: t, borderRadius: r, background: GRAD, filter: c.glow ? 'drop-shadow(0 0 12px #9146FFaa) drop-shadow(0 0 12px #FF003366)' : 'none' }} />
        {c.name && <div className="camtag" style={{ background: tint(.8) }}><img src="/favicon.png" alt="" style={{ height: '1.1em' }} />{c.name}</div>}
      </>; break;
    }
    case 'lowerthird': { const l = wg.lowerthird || {}; body = (l.title || l.subtitle) && <div className="lower" style={{ background: tint(.8) }}><div className="accent" style={{ background: GRAD }} /><div><div style={{ fontSize: '1.3em', fontWeight: 800 }}>{l.title}</div>{l.subtitle && <div style={{ opacity: .8 }}>{l.subtitle}</div>}</div></div>; break; }
    case 'socials': {
      const s = wg.socials || {}; const items = String(s.items || '').split(/\n|\|/).map((x: string) => x.trim()).filter(Boolean);
      const i = items.length ? Math.floor(now / 1000 / Math.max(2, Number(s.seconds) || 6)) % items.length : 0;
      body = items.length > 0 && <div key={i} className="pill social" style={{ background: tint(.8) }}>{/twitch/i.test(items[i]) ? <PIcon p="twitch" /> : /youtu/i.test(items[i]) ? <PIcon p="youtube" /> : '🔗 '}{items[i]}</div>; break;
    }
    case 'scene': {
      const sc = wg.scenes || {}; const title = sc[SCENE] || sc.starting;
      const left = SCENE === 'starting' && sc.countdown > 0 ? sc.countdown * 60000 - (now - loadedAt) : 0;
      body = <div className="scene">
        <img src="/favicon.png" alt="" style={{ height: '5em', marginBottom: '0.6em' }} />
        <div className="stitle">{title}</div>
        {sc.subtitle && <div style={{ opacity: .8, fontSize: '1.1em', marginTop: 8 }}>{sc.subtitle}</div>}
        {left > 0 && <div className="count">{hms(left).replace(/^0:/, '')}</div>}
        {sc.showChat && <div style={{ position: 'relative', width: 'min(520px, 80vw)', height: '38vh', marginTop: '1.5em' }}>{chatBox(chatMsgs(false, 8).map(msgRow), 'Live chat')}</div>}
      </div>; break;
    }
    default: body = <>{cfg.showViewers && <div style={{ position: 'absolute', top: 12, right: 12 }}>{viewerPill}</div>}
      {cfg.showChat && (cfg.chatStyle === 'box' ? chatBox(chatMsgs(cfg.selectedOnly).map(msgRow)) : <div style={{ position: 'absolute', bottom: 0, left: 0, right: 0 }}>{chatMsgs(cfg.selectedOnly).map(msgRow)}</div>)}
      {cfg.showAlerts && alertPopup}</>;
  }

  return (
    <div style={{ fontFamily: `"${cfg.font}", "Segoe UI", sans-serif`, fontSize: cfg.fontSize, color: '#fff', height: '100vh', position: 'relative', overflow: 'hidden' }}>
      <style>{`@keyframes sfIn{from{opacity:0;transform:translateX(-24px)}to{opacity:1;transform:none}}@keyframes sfFade{from{opacity:0}to{opacity:1}}@keyframes sfPop{0%{opacity:0;transform:translate(-50%,-20px) scale(.9)}100%{opacity:1;transform:translate(-50%,0) scale(1)}}@keyframes sfUp{from{opacity:0;transform:translateY(16px)}to{opacity:1;transform:none}}@keyframes sfPulse{50%{opacity:.35}}
        .msg{animation:${anim};margin:6px 12px;padding:6px 12px;border-radius:12px;background:rgba(14,14,18,.55);backdrop-filter:blur(4px);text-shadow:0 1px 2px rgba(0,0,0,.6);line-height:1.35;word-wrap:break-word}
        .alert{position:absolute;top:24px;left:50%;transform:translateX(-50%);animation:sfPop .45s cubic-bezier(.2,1.4,.4,1) both;padding:16px 28px;border-radius:18px;background:rgba(14,14,18,.85);text-align:center;min-width:320px}
        .box{position:absolute;inset:8px;display:flex;flex-direction:column;overflow:hidden;border-radius:22px;border:1px solid rgba(255,255,255,.15);box-shadow:0 10px 40px rgba(0,0,0,.35)}
        .box .head{display:flex;align-items:center;gap:8px;padding:8px 14px;font-size:.62em;font-weight:700;letter-spacing:.08em;text-transform:uppercase;opacity:.85}
        .box .list{flex:1;display:flex;flex-direction:column;justify-content:flex-end;overflow:hidden;padding:2px 0 8px}
        .box .msg,.featured .msg{background:none;backdrop-filter:none;margin:2px 10px;padding:3px 8px;border-radius:8px}
        .featured{position:absolute;left:8px;right:8px;bottom:8px;padding:12px 8px;border-radius:20px;border:1px solid rgba(255,255,255,.15);font-size:1.2em;animation:sfUp .4s ease-out both}
        .pill{display:inline-flex;align-items:center;gap:14px;margin:8px;padding:8px 16px;border-radius:999px;background:rgba(14,14,18,.6);border:1px solid rgba(255,255,255,.12);font-weight:700;font-variant-numeric:tabular-nums}
        .dot{width:.55em;height:.55em;border-radius:50%;background:#FF0033;animation:sfPulse 1.4s infinite}
        .stack{position:absolute;inset:8px;display:flex;flex-direction:column;gap:6px}
        .row{padding:8px 12px;border-radius:12px;border:1px solid rgba(255,255,255,.1);animation:sfIn .35s ease-out both;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
        .tiles{position:absolute;inset:8px;display:flex;gap:8px}
        .tile{flex:1;padding:10px 14px;border-radius:16px;border:1px solid rgba(255,255,255,.12);min-width:0}
        .tile .cap{font-size:.55em;text-transform:uppercase;letter-spacing:.1em;opacity:.7}
        .tile .big{font-weight:800;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;margin-top:2px}
        .goal{position:absolute;inset:8px;padding:10px 16px;border-radius:18px;border:1px solid rgba(255,255,255,.12);display:flex;flex-direction:column;justify-content:center;gap:8px}
        .goalhead{display:flex;justify-content:space-between;font-weight:700}
        .bar{height:.8em;border-radius:999px;background:rgba(255,255,255,.12);overflow:hidden}.bar div{height:100%;border-radius:999px;transition:width .6s}
        .cam{position:absolute;inset:16px;box-sizing:border-box;-webkit-mask:linear-gradient(#000 0 0) content-box,linear-gradient(#000 0 0);-webkit-mask-composite:xor;mask-composite:exclude}
        .camtag{position:absolute;left:28px;bottom:28px;display:flex;align-items:center;gap:8px;padding:6px 14px;border-radius:12px;font-weight:700;font-size:.8em;border:1px solid rgba(255,255,255,.15)}
        .lower{position:absolute;left:16px;bottom:16px;display:flex;gap:14px;align-items:stretch;padding:12px 22px 12px 12px;border-radius:16px;border:1px solid rgba(255,255,255,.15);animation:sfIn .5s ease-out both}
        .lower .accent{width:6px;border-radius:6px}
        .social{animation:sfUp .4s ease-out both}
        .scene{position:absolute;inset:0;display:flex;flex-direction:column;align-items:center;justify-content:center;text-align:center;background:radial-gradient(ellipse at 20% 10%,#9146FF55,transparent 55%),radial-gradient(ellipse at 85% 90%,#FF003344,transparent 55%),#0b0b0f}
        .stitle{font-size:2.6em;font-weight:900;letter-spacing:-.02em;background:${GRAD};-webkit-background-clip:text;background-clip:text;color:transparent}
        .count{font-size:2em;font-weight:800;margin-top:.4em;font-variant-numeric:tabular-nums}
        ${(cfg.customCss || '').replace(/<\/?style/gi, '')}`}</style>
      {body}
    </div>
  );
}

createRoot(document.getElementById('overlay')!).render(<Overlay />);
