// Public OBS browser-source overlay. Uses a read-only key; receives only public chat/alert data.
import { createRoot } from 'react-dom/client';
import { useEffect, useState } from 'react';
import type { Msg, Ev } from './api';

const key = new URLSearchParams(location.search).get('key') || '';
const LABEL: Record<string, string> = { follow: 'followed!', sub: 'subscribed!', gift: 'gifted subs!', raid: 'is raiding!', cheer: 'cheered!', redeem: 'redeemed', superchat: 'Super Chat!', supersticker: 'Super Sticker!', member: 'became a member!', giftmember: 'gifted memberships!' };
const TW = '<path fill="#9146FF" d="M4.3 2L3 5.4V20h5v3h2.8l3-3h4.1L22 14.8V2H4.3zm15.8 11.9l-3.2 3.2h-5l-2.8 2.8v-2.8H5V3.9h15.1v10z"/><path fill="#9146FF" d="M16.2 7.2h1.9v5.6h-1.9zM11.1 7.2H13v5.6h-1.9z"/>';
const YT = '<path fill="#FF0033" d="M23.5 6.2a3 3 0 00-2.1-2.1C19.5 3.6 12 3.6 12 3.6s-7.5 0-9.4.5A3 3 0 00.5 6.2 31 31 0 000 12a31 31 0 00.5 5.8 3 3 0 002.1 2.1c1.9.5 9.4.5 9.4.5s7.5 0 9.4-.5a3 3 0 002.1-2.1A31 31 0 0024 12a31 31 0 00-.5-5.8z"/><path fill="#fff" d="M9.6 15.6V8.4l6.3 3.6z"/>';
const PIcon = ({ p }: { p: string }) => <svg viewBox="0 0 24 24" width="1em" height="1em" style={{ verticalAlign: '-0.12em', marginRight: 6 }} dangerouslySetInnerHTML={{ __html: p === 'twitch' ? TW : YT }} />; // static constant markup only

function Overlay() {
  const [cfg, setCfg] = useState<any>(null);
  const [colors, setColors] = useState({ twitchColor: '#9146FF', youtubeColor: '#FF0033' });
  const [msgs, setMsgs] = useState<(Msg & { at: number })[]>([]);
  const [alerts, setAlerts] = useState<Ev[]>([]);
  const [viewers, setViewers] = useState<any>(null);
  const [now, setNow] = useState(Date.now());
  useEffect(() => { const t = setInterval(() => setNow(Date.now()), 1000); return () => clearInterval(t); }, []);
  useEffect(() => {
    let ws: WebSocket, dead = false, retry = 0;
    const open = () => {
      ws = new WebSocket(`ws://${location.host}/ws?overlay=${encodeURIComponent(key)}`);
      ws.onopen = () => { retry = 0; };
      ws.onclose = () => { if (!dead) setTimeout(open, Math.min(10000, 500 * 2 ** retry++)); };
      ws.onmessage = e => {
        const { type, data } = JSON.parse(e.data);
        if (type === 'hello') { setCfg(data.overlay); setColors(data.appearance); setViewers(data.stats); }
        else if (type === 'overlay') setCfg(data);
        else if (type === 'chat') setMsgs(m => [...m.slice(-40), { ...data, at: Date.now(), selected: false }]);
        else if (type === 'feature') setMsgs(m => [...m.slice(-40), { ...data, ts: Date.now(), at: Date.now(), selected: true }]);
        else if (type === 'delete') setMsgs(m => m.filter(x => !(x.platform === data.platform && x.id === data.id)));
        else if (type === 'clearUser') setMsgs(m => m.filter(x => !(x.platform === data.platform && data.ids.includes(x.id))));
        else if (type === 'stats') setViewers(data);
        else if (type === 'event') { setAlerts(a => [...a, data]); setTimeout(() => setAlerts(a => a.filter(x => x.id !== data.id)), 7000); }
      };
    };
    open();
    return () => { dead = true; ws?.close(); };
  }, []);
  if (!key) return <p style={{ color: '#fff', font: '16px sans-serif' }}>Missing overlay key – copy the overlay URL from Duostra.</p>;
  if (!cfg) return null;
  const visible = msgs.filter(m => (!cfg.selectedOnly || (m as any).selected) && (!cfg.duration || now - m.at < cfg.duration * 1000)).slice(-15);
  const anim = cfg.animation === 'slide' ? 'sfIn .35s ease-out both' : cfg.animation === 'fade' ? 'sfFade .4s ease-out both' : 'none';
  const pc = (p: string) => p === 'twitch' ? colors.twitchColor : colors.youtubeColor;
  const box = cfg.chatStyle === 'box';
  const a = Math.min(1, Math.max(0, Number(cfg.boxOpacity ?? 0.55)));
  const list = visible.map(m => (
    <div key={m.platform + m.id + m.at} className="msg" style={{ borderLeft: `3px solid ${pc(m.platform)}`, ...(m.paid ? { background: `${pc(m.platform)}55` } : {}) }}>
      {cfg.showBadges && <PIcon p={m.platform} />}
      {cfg.showBadges && m.user.badges?.filter(b => b.url).map((b, i) => <img key={i} src={b.url} alt="" style={{ height: '1em', marginRight: 4, verticalAlign: '-0.1em' }} />)}
      {cfg.showNames && <b className="name" style={{ color: m.user.color || pc(m.platform) }}>{m.user.name}: </b>}
      {m.paid && <b style={{ color: '#fde68a' }}>{m.paid.amount} </b>}
      {m.parts.map((p, i) => p.t === 'emote' ? <img key={i} src={p.url} alt={p.alt} style={{ height: '1.5em', verticalAlign: 'middle' }} /> : <span key={i}>{p.v}</span>)}
    </div>
  ));
  return (
    <div style={{ fontFamily: `"${cfg.font}", "Segoe UI", sans-serif`, fontSize: cfg.fontSize, color: '#fff', height: '100vh', position: 'relative' }}>
      <style>{`@keyframes sfIn{from{opacity:0;transform:translateX(-24px)}to{opacity:1;transform:none}}@keyframes sfFade{from{opacity:0}to{opacity:1}}@keyframes sfPop{0%{opacity:0;transform:translate(-50%,-20px) scale(.9)}100%{opacity:1;transform:translate(-50%,0) scale(1)}}
        .msg{animation:${anim};margin:6px 12px;padding:6px 12px;border-radius:12px;background:rgba(14,14,18,.55);backdrop-filter:blur(4px);text-shadow:0 1px 2px rgba(0,0,0,.6);line-height:1.35;word-wrap:break-word}
        .box{position:absolute;inset:8px;display:flex;flex-direction:column;overflow:hidden;border-radius:22px;border:1px solid rgba(255,255,255,.15);box-shadow:0 10px 40px rgba(0,0,0,.35)}
        .box .head{display:flex;align-items:center;gap:8px;padding:8px 14px;font-size:.62em;font-weight:700;letter-spacing:.08em;text-transform:uppercase;opacity:.85}
        .box .list{flex:1;display:flex;flex-direction:column;justify-content:flex-end;overflow:hidden;padding:2px 0 8px}
        .box .msg{background:none;backdrop-filter:none;margin:2px 10px;padding:3px 8px;border-radius:8px}
        .alert{position:absolute;top:24px;left:50%;transform:translateX(-50%);animation:sfPop .45s cubic-bezier(.2,1.4,.4,1) both;padding:16px 28px;border-radius:18px;background:rgba(14,14,18,.85);text-align:center;min-width:320px}
        ${(cfg.customCss || '').replace(/<\/?style/gi, '')}`}</style>
      {cfg.showViewers && viewers && <div className="viewers" style={{ position: 'absolute', top: 12, right: 12, display: 'flex', gap: 14, padding: '6px 14px', borderRadius: 12, background: 'rgba(14,14,18,.6)', fontSize: '0.8em' }}>
        {viewers.twitch?.live && <span><PIcon p="twitch" />{viewers.twitch.viewers ?? '—'}</span>}{viewers.youtube?.live && <span><PIcon p="youtube" />{viewers.youtube.viewers ?? '—'}</span>}</div>}
      {cfg.showChat && !box && <div style={{ position: 'absolute', bottom: 0, left: 0, right: 0 }}>{list}</div>}
      {cfg.showChat && box && (
        // Same tint as the desktop pop-out. OBS can't blur the game behind a browser source, so this is tint only.
        <div className="box" style={{ background: `linear-gradient(160deg, rgba(145,70,255,${a * 0.35}), rgba(11,11,15,${a}) 40%, rgba(255,0,51,${a * 0.25}))` }}>
          {cfg.boxTitle && <div className="head"><img src="/favicon.png" alt="" style={{ height: '1.4em' }} />{cfg.boxTitle}</div>}
          <div className="list">{list}</div>
        </div>
      )}
      {cfg.showAlerts && alerts.slice(0, 1).map(a => (
        <div key={a.id} className="alert" style={{ border: `2px solid ${pc(a.platform)}`, boxShadow: `0 0 40px ${pc(a.platform)}88` }}>
          <div style={{ fontSize: '1.4em', fontWeight: 800 }}><PIcon p={a.platform} />{a.user} <span style={{ color: pc(a.platform) }}>{LABEL[a.type] || ''}</span></div>
          <div style={{ opacity: .85, marginTop: 4 }}>{a.details}</div>
          {a.simulated && <div style={{ marginTop: 6, fontSize: '0.6em', color: '#fbbf24', letterSpacing: 2 }}>TEST ALERT</div>}
        </div>
      ))}
    </div>
  );
}

createRoot(document.getElementById('overlay')!).render(<Overlay />);
