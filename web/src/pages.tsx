import { useEffect, useMemo, useRef, useState, ReactNode } from 'react';
import OVERLAYS from '../../server/overlays.json';
import { api, useStore, saveSettings, refresh, openAuth, fmtNum, fmtDur, fmtTime, uptime, Platform, Ev } from './api';
import { Card, Icon, PlatformIcon, Toggle, Segmented, StatusDot, confirmDialog, toast, useNow, copy } from './ui';
import { ChatFeed, Composer, MessageRow, modLog } from './Chat';
import { play, SOUNDS } from './sound';

const PNAME = { twitch: 'Twitch', youtube: 'YouTube' };
const EV_LABEL: Record<string, string> = { follow: 'Follow', sub: 'Subscription', gift: 'Gifted subs', raid: 'Raid', cheer: 'Cheer', redeem: 'Channel points', superchat: 'Super Chat', supersticker: 'Super Sticker', member: 'Membership', giftmember: 'Gifted memberships' };
export const EV_ICON: Record<string, string> = { follow: 'heart', sub: 'star', gift: 'star', raid: 'users', cheer: 'star', redeem: 'star', superchat: 'star', supersticker: 'star', member: 'star', giftmember: 'star' };

// ================= Welcome / account connection =================
export function Welcome({ onDone }: { onDone: () => void }) {
  const acc = useStore(s => s.accounts);
  return (
    <div className="bg-mesh grid min-h-full place-items-center p-6">
      <div className="w-full max-w-xl animate-in">
        <div className="mb-8 text-center">
          <img src="/favicon.png" className="mx-auto mb-5 h-16 w-16" alt="" />
          <h1 className="text-3xl font-bold tracking-tight">Welcome to <span className="bg-gradient-to-r from-violet-400 to-rose-400 bg-clip-text text-transparent">Duostra</span></h1>
          <p className="mt-2 text-ink-300">Connect your streaming accounts to get started.</p>
        </div>
        <div className="panel p-5 space-y-3">
          {(['twitch', 'youtube'] as Platform[]).map(p => <AccountRow key={p} p={p} big />)}
          {(!acc.twitch.configured || !acc.youtube.configured) && <CredentialsForm />}
        </div>
        <div className="mt-6 text-center">
          <button className="btn-primary px-6 py-3 text-base" onClick={onDone}>Open Streaming Dashboard →</button>
          {!acc.twitch.connected && !acc.youtube.connected && <p className="mt-2 text-xs text-ink-500">You can connect accounts later in Settings → Accounts.</p>}
        </div>
      </div>
    </div>
  );
}

export function AccountRow({ p, big }: { p: Platform; big?: boolean }) {
  const a = useStore(s => s.accounts[p]);
  const st = useStore(s => s.status[p]);
  const disconnect = async () => { if (await confirmDialog(`Disconnect ${PNAME[p]}?`, `Duostra will revoke its access token and stop reading ${PNAME[p]} chat.`, 'Disconnect')) { await api(`/api/disconnect/${p}`, { method: 'POST' }); refresh(); } };
  return (
    <div className={`flex items-center gap-4 rounded-xl border p-4 ${p === 'twitch' ? 'border-tw/25 bg-tw/[0.06]' : 'border-yt/25 bg-yt/[0.05]'}`}>
      <PlatformIcon p={p} className={big ? 'w-9 h-9' : 'w-7 h-7'} />
      <div className="min-w-0 flex-1">
        <div className="font-semibold">{a.connected ? `${PNAME[p]} Connected` : PNAME[p]}</div>
        <div className="flex items-center gap-1.5 text-xs text-ink-300"><StatusDot state={a.connected ? st.state : undefined} />
          {a.connected ? <>{a.user} · {st.state}{st.error ? ` · ${st.error}` : ''}</> : a.configured ? 'Not connected' : 'App credentials needed (see below)'}
        </div>
      </div>
      {a.connected ? <div className="flex gap-2"><button className="btn-ghost !py-1.5 text-xs" onClick={() => api(`/api/reconnect/${p}`, { method: 'POST' })}>Reconnect</button><button className="btn-danger !py-1.5 text-xs" onClick={disconnect}>Disconnect</button></div>
        : <button disabled={!a.configured} onClick={() => openAuth(p)} className={`btn text-white ${p === 'twitch' ? 'bg-tw hover:brightness-110' : 'bg-yt hover:brightness-110'}`}>{p === 'twitch' ? 'Connect Twitch' : 'Connect YouTube'}</button>}
    </div>
  );
}

function CredentialsForm() {
  const acc = useStore(s => s.accounts);
  const [f, setF] = useState({ twitchId: '', twitchSecret: '', googleId: '', googleSecret: '' });
  const base = location.origin.replace('127.0.0.1', 'localhost');
  const save = async () => { await api('/api/credentials', { method: 'PUT', body: f }); setF({ twitchId: '', twitchSecret: '', googleId: '', googleSecret: '' }); await refresh(); toast('Credentials saved securely', 'ok'); };
  return (
    <details className="rounded-xl border border-white/[0.06] bg-ink-900/60 p-4 text-sm" open={!acc.twitch.configured && !acc.youtube.configured}>
      <summary className="cursor-pointer font-medium">Developer app credentials {acc.twitch.configured && acc.youtube.configured ? '✓' : '(one-time setup)'}</summary>
      <div className="mt-3 space-y-4 text-ink-300">
        <div>
          <p className="mb-1 font-medium text-ink-100 flex items-center gap-2"><PlatformIcon p="twitch" />Twitch {acc.twitch.configured && <span className="chip bg-emerald-500/15 text-emerald-300">configured</span>}</p>
          <ol className="list-decimal pl-5 space-y-0.5 text-xs">
            <li>Open <a className="text-violet-300 underline" href="https://dev.twitch.tv/console/apps/create" target="_blank" rel="noreferrer">dev.twitch.tv/console/apps/create</a></li>
            <li>OAuth Redirect URL: <code className="cursor-pointer rounded bg-white/10 px-1" onClick={() => copy(`${base}/auth/twitch/callback`)}>{base}/auth/twitch/callback</code> (click to copy)</li>
            <li>Category: Application Integration · Client type: <b>Confidential</b> → Create → Manage → copy Client ID, click New Secret</li>
          </ol>
          <div className="mt-2 grid grid-cols-2 gap-2"><input className="input" placeholder="Twitch Client ID" value={f.twitchId} onChange={e => setF({ ...f, twitchId: e.target.value })} /><input className="input" type="password" placeholder="Twitch Client Secret" value={f.twitchSecret} onChange={e => setF({ ...f, twitchSecret: e.target.value })} /></div>
        </div>
        <div>
          <p className="mb-1 font-medium text-ink-100 flex items-center gap-2"><PlatformIcon p="youtube" />YouTube (Google Cloud) {acc.youtube.configured && <span className="chip bg-emerald-500/15 text-emerald-300">configured</span>}</p>
          <ol className="list-decimal pl-5 space-y-0.5 text-xs">
            <li>Create a project at <a className="text-violet-300 underline" href="https://console.cloud.google.com/projectcreate" target="_blank" rel="noreferrer">console.cloud.google.com</a>, enable <b>YouTube Data API v3</b></li>
            <li>OAuth consent screen: External, add yourself as a <b>Test user</b>, scope <code>youtube.force-ssl</code></li>
            <li>Credentials → Create OAuth client ID → <b>Web application</b>, redirect URI <code className="cursor-pointer rounded bg-white/10 px-1" onClick={() => copy(`${base}/auth/youtube/callback`)}>{base}/auth/youtube/callback</code></li>
          </ol>
          <div className="mt-2 grid grid-cols-2 gap-2"><input className="input" placeholder="Google Client ID" value={f.googleId} onChange={e => setF({ ...f, googleId: e.target.value })} /><input className="input" type="password" placeholder="Google Client Secret" value={f.googleSecret} onChange={e => setF({ ...f, googleSecret: e.target.value })} /></div>
        </div>
        <button className="btn-primary" onClick={save} disabled={!Object.values(f).some(Boolean)}>Save credentials</button>
        <p className="text-xs text-ink-500">Secrets are stored only on this PC (encrypted with Windows DPAPI in the desktop app) and never sent to the browser UI.</p>
      </div>
    </details>
  );
}

// ================= Dashboard =================
export function PlatformCard({ p }: { p: Platform }) {
  const s = useStore(st => st.stats[p]);
  const mpm = useStore(st => st.stats.mpm[p]);
  const a = useStore(st => st.accounts[p]);
  const status = useStore(st => st.status[p]);
  const now = useNow();
  return (
    <Card glow={p === 'twitch' ? 'tw' : 'yt'} title={<span className="flex items-center gap-2"><PlatformIcon p={p} />{PNAME[p]}</span>}
      right={s.live ? <span className="chip bg-red-500/20 text-red-300"><span className="live-dot h-1.5 w-1.5 rounded-full bg-red-400" />LIVE</span> : <span className="chip bg-white/5 text-ink-300">{a.connected ? 'Offline' : 'Not connected'}</span>}>
      <div className="flex h-10 items-end gap-2">{s.live ? <><span className="text-4xl font-bold tabular-nums tracking-tight">{fmtNum(s.viewers)}</span><span className="mb-1 text-xs text-ink-300">viewers</span></> : <span className="text-xl font-semibold text-ink-300">{a.connected ? 'Ready when you go live' : 'Connect in Settings'}</span>}</div>
      {p === 'youtube' && s.live && s.viewers == null && <p className="text-[11px] text-ink-500">YouTube hides the count for this stream.</p>}
      <div className="mt-3 grid grid-cols-2 gap-2 text-xs">
        <Mini label="Uptime" value={uptime(s, now)} />
        <Mini label="Msgs / min" value={String(mpm || 0)} />
      </div>
      <p className="mt-3 truncate text-sm font-medium" title={s.title}>{s.title || <span className="text-ink-500">No title</span>}</p>
      <p className="truncate text-xs text-ink-300">{p === 'twitch' ? s.category || '—' : status.note || s.status || '—'}</p>
    </Card>
  );
}
const Mini = ({ label, value }: { label: string; value: ReactNode }) => <div className="rounded-lg bg-white/[0.03] px-2.5 py-1.5"><div className="text-[10px] uppercase tracking-wider text-ink-500">{label}</div><div className="font-semibold tabular-nums">{value}</div></div>;

export function CombinedCard() {
  const st = useStore(s => s.stats);
  const now = useNow();
  const tot = st.counts.twitch + st.counts.youtube || 1;
  return (
    <Card title="Combined" className="bg-gradient-to-br from-violet-500/[0.08] via-transparent to-rose-500/[0.06]">
      <div className="flex items-end gap-2"><span className="text-4xl font-bold tabular-nums tracking-tight">{fmtNum(st.combinedViewers)}</span><span className="mb-1 text-xs text-ink-300">total reported viewers</span></div>
      <p className="text-[11px] text-ink-500">Sum of platform-reported counts – not unique viewers.</p>
      <div className="mt-3 grid grid-cols-3 gap-2 text-xs">
        <Mini label="Stream time" value={st.streamStart ? fmtDur(now - st.streamStart) : '—'} />
        <Mini label="Messages" value={fmtNum(st.total)} />
        <Mini label="Msgs / min" value={st.mpm.twitch + st.mpm.youtube} />
      </div>
      <div className="mt-3">
        <div className="mb-1 flex justify-between text-[11px] text-ink-300"><span>Twitch {Math.round(st.counts.twitch / tot * 100)}%</span><span>YouTube {Math.round(st.counts.youtube / tot * 100)}%</span></div>
        <div className="flex h-2 overflow-hidden rounded-full bg-white/5"><div className="bg-tw transition-all" style={{ width: `${st.counts.twitch / tot * 100}%` }} /><div className="bg-yt transition-all" style={{ width: `${st.counts.youtube / tot * 100}%` }} /></div>
      </div>
    </Card>
  );
}

export function ActivityBars({ data, height = 80 }: { data: { m: number; twitch: number; youtube: number }[]; height?: number }) {
  const max = Math.max(1, ...data.map(d => d.twitch + d.youtube));
  if (!data.length) return <div className="grid place-items-center text-xs text-ink-500" style={{ height }}>No activity yet</div>;
  return (
    <div className="flex items-end gap-[2px]" style={{ height }} role="img" aria-label="Messages per minute">
      {data.map(d => (
        <div key={d.m} className="group relative flex flex-1 flex-col justify-end" style={{ height: '100%' }} title={`${fmtTime(d.m)} · Twitch ${d.twitch} · YouTube ${d.youtube}`}>
          <div className="rounded-t-sm bg-yt/80" style={{ height: `${d.youtube / max * 100}%` }} />
          <div className="bg-tw/90" style={{ height: `${d.twitch / max * 100}%` }} />
        </div>
      ))}
    </div>
  );
}

export function EventList({ events, limit = 30, compact }: { events: Ev[]; limit?: number; compact?: boolean }) {
  if (!events.length) return <p className="py-4 text-center text-xs text-ink-500">No alerts yet</p>;
  return (
    <ul className="space-y-1.5">
      {events.slice(0, limit).map(e => (
        <li key={e.id} className="flex items-center gap-2.5 rounded-lg bg-white/[0.025] px-2.5 py-2 animate-in">
          <div className={`grid h-7 w-7 shrink-0 place-items-center rounded-lg ${e.platform === 'twitch' ? 'bg-tw/20 text-violet-300' : 'bg-yt/20 text-rose-300'}`}><Icon name={EV_ICON[e.type] || 'star'} className="w-3.5 h-3.5" /></div>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5 text-sm"><b className="truncate">{e.user}</b>{e.simulated && <span className="chip bg-amber-500/20 text-amber-300 !text-[10px]">TEST</span>}</div>
            {!compact && <div className="truncate text-xs text-ink-300">{EV_LABEL[e.type]} · {e.details}</div>}
          </div>
          <span className="text-[10px] text-ink-500 tabular-nums">{fmtTime(e.ts)}</span>
        </li>
      ))}
    </ul>
  );
}

/** Viewers over time as two stacked areas. */
export function ViewerTrend({ data, height = 80 }: { data: { m: number; twitch: number; youtube: number }[]; height?: number }) {
  if (data.length < 2) return <div className="grid place-items-center text-center text-xs text-ink-300" style={{ height }}>Fills in while you're live</div>;
  const max = Math.max(1, ...data.map(d => d.twitch + d.youtube)), peak = data.reduce((p, d) => d.twitch + d.youtube > p.twitch + p.youtube ? d : p);
  const x = (i: number) => (i / (data.length - 1) * 100).toFixed(2), y = (v: number) => (100 - v / max * 96).toFixed(2);
  const area = (top: (d: typeof data[0]) => number, base: (d: typeof data[0]) => number) => 'M' + data.map((d, i) => `${x(i)} ${y(top(d))}`).join('L') + 'L' + data.map((d, i) => `${x(i)} ${y(base(d))}`).reverse().join('L') + 'Z';
  return (
    <figure>
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" className="w-full" style={{ height }} role="img" aria-label={`Viewers over the last ${data.length} minutes, peak ${peak.twitch + peak.youtube}`}>
        <path d={area(d => d.twitch, () => 0)} fill="#9146ff" fillOpacity=".75" /><path d={area(d => d.twitch + d.youtube, d => d.twitch)} fill="#ff0033" fillOpacity=".7" />
      </svg>
      <figcaption className="mt-1.5 flex justify-between text-xs text-ink-300"><span>Peak {fmtNum(peak.twitch + peak.youtube)} at {fmtTime(peak.m)}</span><span>{fmtTime(data[0].m)} to {fmtTime(data[data.length - 1].m)}</span></figcaption>
    </figure>
  );
}

/** Shown on the dashboard until a stream starts: what is ready and what still needs a click. */
function GoLiveChecklist() {
  const acc = useStore(s => s.accounts), obs = useStore(s => s.obs.connected);
  const items: [boolean, string, string][] = [[acc.twitch.connected, 'Twitch account', '#/settings'], [acc.youtube.connected, 'YouTube account', '#/settings'], [obs, 'OBS connection', '#/obs']];
  const left = items.filter(i => !i[0]).length;
  return (
    <Card title="Before you go live" right={<span className="text-xs text-ink-300">{left ? `${left} to do` : 'All set'}</span>}>
      <ul className="space-y-1">{items.map(([ok, label, href]) => <li key={label} className="flex items-center gap-2.5 py-1 text-sm">
        <span className={`grid h-5 w-5 place-items-center rounded-full ${ok ? 'bg-emerald-500/20 text-emerald-300' : 'border border-white/20'}`}>{ok && <Icon name="check" className="w-3 h-3" />}</span>
        <span className={ok ? 'text-ink-300' : ''}>{label}</span>{!ok && <a className="ml-auto text-xs font-semibold text-violet-300 hover:text-violet-200" href={href}>Connect</a>}</li>)}</ul>
      <a className="btn-ghost mt-3 w-full text-xs" href="#/overlays"><Icon name="layers" />Set up overlays</a>
    </Card>
  );
}

export function Dashboard() {
  const trend = useStore(s => s.stats.trend);
  const live = useStore(s => !!(s.stats.twitch.live || s.stats.youtube.live));
  const minutes = useStore(s => s.stats.minutes);
  const events = useStore(s => s.events);
  return (
    <div className="flex h-full min-h-0 flex-col gap-4 p-4">
      <div className="grid gap-4 md:grid-cols-3">
        <PlatformCard p="twitch" /><PlatformCard p="youtube" /><CombinedCard />
      </div>
      <div className="grid min-h-0 flex-1 gap-4 lg:grid-cols-[1fr_320px]">
        <div className="panel flex min-h-[320px] flex-col overflow-hidden"><ChatFeed /><Composer /></div>
        <div className="hidden min-h-0 flex-col gap-4 lg:flex">
          {live ? <Card title="Viewers"><ViewerTrend data={trend} /></Card> : <GoLiveChecklist />}
          <Card title="Chat activity, last 60 min"><ActivityBars data={minutes} height={live ? 80 : 56} /></Card>
          <Card title="Recent alerts" className="min-h-0 flex-1 overflow-auto"><EventList events={events} /></Card>
        </div>
      </div>
    </div>
  );
}

export function ChatPage() {
  const messages = useStore(s => s.messages);
  const important = useMemo(() => messages.filter(m => m.hl?.length).slice(-100).reverse(), [messages]);
  const showImportant = useStore(s => s.settings?.layout?.importantPanel ?? true);
  return (
    <div className="grid h-full min-h-0 gap-4 p-4 xl:grid-cols-[1fr_340px]">
      <div className="panel flex min-h-0 flex-col overflow-hidden"><ChatFeed /><Composer /></div>
      {showImportant && (
        <div className="panel hidden min-h-0 flex-col overflow-hidden xl:flex">
          <header className="flex items-center justify-between border-b border-white/5 px-4 py-3"><h3 className="panel-title">Important messages</h3><span className="chip bg-violet-500/15 text-violet-200">{important.length}</span></header>
          <div className="min-h-0 flex-1 overflow-auto py-1">{important.length ? important.map(m => <MessageRow key={m.platform + m.id} m={m} />) : <p className="p-6 text-center text-xs text-ink-500">Mentions, mods, paid messages, keywords and watched users show up here. Configure in Settings → Notifications.</p>}</div>
        </div>
      )}
    </div>
  );
}

// ================= Alerts =================
export function AlertsPage() {
  const events = useStore(s => s.events);
  const a = useStore(s => s.settings.alerts);
  const [f, setF] = useState<'all' | Platform>('all');
  const set = (p: any) => saveSettings({ alerts: p });
  const types = Object.keys(EV_LABEL);
  return (
    <div className="grid gap-4 p-4 lg:grid-cols-[1fr_380px]">
      <Card title="Alert feed" right={<Segmented size="sm" value={f} onChange={setF} options={[{ v: 'all', label: 'All' }, { v: 'twitch', label: <PlatformIcon p="twitch" className="w-3.5 h-3.5" /> }, { v: 'youtube', label: <PlatformIcon p="youtube" className="w-3.5 h-3.5" /> }]} />}>
        <EventList events={events.filter(e => f === 'all' || e.platform === f)} limit={200} />
      </Card>
      <div className="space-y-4">
        <Card title="Test mode">
          <p className="mb-3 text-xs text-ink-300">Fires clearly labelled <span className="chip bg-amber-500/20 text-amber-300">TEST</span> events. They are never counted or stored as real activity.</p>
          <div className="flex flex-wrap gap-1.5">{types.map(t => <button key={t} className="btn-ghost !px-2.5 !py-1 text-xs" onClick={() => api('/api/test-alert', { method: 'POST', body: { type: t } })}>{EV_LABEL[t]}</button>)}</div>
        </Card>
        <Card title="Alert types">
          {types.map(t => <Toggle key={t} label={<span className="flex items-center gap-2"><PlatformIcon p={['superchat', 'supersticker', 'member', 'giftmember'].includes(t) ? 'youtube' : 'twitch'} className="w-3.5 h-3.5" />{EV_LABEL[t]}</span>} on={a.enabled[t]} onChange={v => set({ enabled: { ...a.enabled, [t]: v } })} />)}
        </Card>
        <Card title="Sound & display">
          <label className="text-xs text-ink-300">Sound</label>
          <div className="mt-1 mb-3 flex gap-2"><select className="input" value={a.sound} onChange={e => { set({ sound: e.target.value }); play(e.target.value, a.volume); }}>{SOUNDS.map(s => <option key={s}>{s}</option>)}</select><button className="btn-ghost" onClick={() => play(a.sound, a.volume)}>▶</button></div>
          <label className="text-xs text-ink-300">Volume {Math.round(a.volume * 100)}%</label>
          <input type="range" min={0} max={1} step={0.05} value={a.volume} onChange={e => set({ volume: +e.target.value })} className="w-full accent-violet-500" />
          <label className="text-xs text-ink-300">Duration {a.duration}s</label>
          <input type="range" min={2} max={20} value={a.duration} onChange={e => set({ duration: +e.target.value })} className="w-full accent-violet-500" />
          <div className="mt-2 flex gap-4 text-xs text-ink-300">
            <label className="flex items-center gap-2">Twitch color <input type="color" value={a.twitchColor} onChange={e => set({ twitchColor: e.target.value })} /></label>
            <label className="flex items-center gap-2">YouTube color <input type="color" value={a.youtubeColor} onChange={e => set({ youtubeColor: e.target.value })} /></label>
          </div>
          <Toggle label="Desktop notifications" hint="Windows toast notifications for alerts" on={a.desktop} onChange={async v => { if (v && 'Notification' in window && Notification.permission !== 'granted') await Notification.requestPermission(); set({ desktop: v }); }} />
        </Card>
        <Card title="OBS alert overlay">
          <p className="mb-2 text-xs text-ink-300">Alert types and duration here also apply to the Alert box on stream.</p>
          <a className="btn-ghost w-full text-xs" href="#/overlays"><Icon name="layers" />Open Overlays</a>
        </Card>
      </div>
    </div>
  );
}

// ================= Analytics =================
export function AnalyticsPage() {
  const st = useStore(s => s.stats);
  const hist = useStore(s => s.history);
  const enabled = useStore(s => s.settings.history.enabled);
  const [q, setQ] = useState({ q: '', platform: '', user: '' });
  const [rows, setRows] = useState<any[]>([]);
  const [act, setAct] = useState<any[]>([]);
  const search = () => api(`/api/history?${new URLSearchParams(q)}`).then(setRows).catch(e => toast(e.message, 'err'));
  useEffect(() => { if (hist.available) { api('/api/history/activity?hours=24').then(d => setAct(d.map((x: any) => ({ m: x.t, twitch: x.twitch, youtube: x.youtube })))).catch(() => {}); search(); } }, [hist.available, enabled]);
  const peak = Math.max(0, ...st.minutes.map(m => m.twitch + m.youtube));
  return (
    <div className="space-y-4 p-4">
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {[['Messages this session', fmtNum(st.total)], ['Messages / min', st.mpm.twitch + st.mpm.youtube], ['Peak / min (60m)', peak], ['Total reported viewers', fmtNum(st.combinedViewers)]].map(([l, v]) => <Card key={l as string} title={l}><div className="text-3xl font-bold tabular-nums">{v}</div></Card>)}
      </div>
      <Card title="Viewers while live"><ViewerTrend data={st.trend} height={140} /></Card>
      <Card title="Messages per minute, this session" right={<span className="flex gap-3 text-xs text-ink-300"><span className="flex items-center gap-1"><i className="h-2 w-2 rounded-sm bg-tw" />Twitch</span><span className="flex items-center gap-1"><i className="h-2 w-2 rounded-sm bg-yt" />YouTube</span></span>}>
        <ActivityBars data={st.minutes} height={140} />
      </Card>
      <Card title="Chat history" right={hist.available && <span className="text-xs text-ink-300">{fmtNum(hist.count)} stored</span>}>
        {!hist.available ? <p className="text-sm text-ink-300">SQLite is unavailable in this runtime, so history is disabled.</p> : !enabled ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-white/[0.03] p-4">
            <p className="text-sm text-ink-300">Chat history is <b>off</b>. When on, messages are saved <b>only on this PC</b> (SQLite) for search & analytics; deleted/banned messages are removed automatically.</p>
            <button className="btn-primary" onClick={() => saveSettings({ history: { enabled: true } })}>Enable history</button>
          </div>
        ) : <>
          <div className="mb-3"><div className="mb-1 text-xs text-ink-300">Activity · last 24h (5 min buckets)</div><ActivityBars data={act} height={90} /></div>
          <div className="mb-3 flex flex-wrap gap-2">
            <input className="input max-w-xs" placeholder="Search text" value={q.q} onChange={e => setQ({ ...q, q: e.target.value })} onKeyDown={e => e.key === 'Enter' && search()} />
            <input className="input max-w-[180px]" placeholder="Username" value={q.user} onChange={e => setQ({ ...q, user: e.target.value })} onKeyDown={e => e.key === 'Enter' && search()} />
            <select className="input max-w-[140px]" value={q.platform} onChange={e => setQ({ ...q, platform: e.target.value })}><option value="">All platforms</option><option value="twitch">Twitch</option><option value="youtube">YouTube</option></select>
            <button className="btn-primary" onClick={search}><Icon name="search" />Search</button>
            <a className="btn-ghost ml-auto" href={`/api/history/export.csv?${new URLSearchParams(q)}`}>Export CSV</a>
          </div>
          <div className="max-h-[420px] overflow-auto rounded-xl border border-white/5">
            <table className="w-full text-sm"><thead className="sticky top-0 bg-ink-800 text-left text-xs text-ink-300"><tr><th className="p-2">Time</th><th className="p-2"></th><th className="p-2">User</th><th className="p-2">Message</th></tr></thead>
              <tbody>{rows.map((r, i) => <tr key={i} className="border-t border-white/5"><td className="p-2 text-xs text-ink-500 whitespace-nowrap">{new Date(r.ts).toLocaleString()}</td><td className="p-2"><PlatformIcon p={r.platform} className="w-3.5 h-3.5" /></td><td className="p-2 font-medium">{r.user}</td><td className="p-2 break-all">{r.paid && <span className="chip mr-1 bg-amber-500/15 text-amber-300">{r.paid}</span>}{r.text}</td></tr>)}</tbody></table>
            {!rows.length && <p className="p-6 text-center text-xs text-ink-500">No results</p>}
          </div>
        </>}
      </Card>
    </div>
  );
}

// ================= Moderation =================
export function ModerationPage() {
  const messages = useStore(s => s.messages);
  const acc = useStore(s => s.accounts);
  const sus = useMemo(() => messages.filter(m => m.sus && !m.deleted).slice(-50).reverse(), [messages]);
  const [, force] = useState(0);
  useEffect(() => { const t = setInterval(() => force(x => x + 1), 2000); return () => clearInterval(t); }, []);
  const cap = (v?: boolean) => v ? <span className="text-emerald-300">✓</span> : <span className="text-ink-500">—</span>;
  return (
    <div className="grid gap-4 p-4 lg:grid-cols-2">
      <Card title="Permissions">
        <table className="w-full text-sm"><thead className="text-xs text-ink-300"><tr><th className="py-1 text-left">Action</th><th><PlatformIcon p="twitch" className="mx-auto" /></th><th><PlatformIcon p="youtube" className="mx-auto" /></th></tr></thead>
          <tbody>{(['delete', 'timeout', 'ban', 'unban', 'userInfo'] as const).map(k => <tr key={k} className="border-t border-white/5"><td className="py-1.5 capitalize">{k === 'userInfo' ? 'User info' : k}</td><td className="text-center">{cap(acc.twitch.capabilities[k])}</td><td className="text-center">{cap(acc.youtube.capabilities[k])}</td></tr>)}</tbody></table>
        <p className="mt-3 text-xs text-ink-500">Actions are checked per platform before being shown. YouTube moderation is only possible while your livestream chat is active. YouTube has no VIP role; Twitch unbans are available here, YouTube unbans must be done in YouTube Studio.</p>
        <p className="mt-2 text-xs text-ink-500">Tip: click any username in chat to open its moderation menu.</p>
      </Card>
      <Card title="Recent moderation actions (this session)">
        {modLog.length ? <ul className="space-y-1 text-sm">{modLog.slice(0, 30).map((l, i) => <li key={i} className="flex items-center gap-2"><PlatformIcon p={l.platform} className="w-3.5 h-3.5" /><b>{l.user}</b><span className="text-ink-300">{l.action}</span><span className="ml-auto text-xs text-ink-500">{fmtTime(l.ts)}</span></li>)}</ul> : <p className="text-xs text-ink-500">None yet</p>}
      </Card>
      <Card title={`Suspicious messages (${sus.length})`} className="lg:col-span-2">
        <p className="mb-2 text-xs text-ink-500">Heuristics: links, excessive caps, repeated characters, follower-selling spam. Review before acting – these are hints, not verdicts.</p>
        {sus.length ? sus.map(m => <MessageRow key={m.platform + m.id} m={m} />) : <p className="py-6 text-center text-xs text-ink-500">Nothing suspicious right now 🎉</p>}
      </Card>
    </div>
  );
}

// ================= OBS =================
export function ObsPage() {
  const o = useStore(s => s.obs);
  const cfg = useStore(s => s.settings.obs);
  const pwSet = useStore(s => s.security.obsPasswordSet);
  const [url, setUrl] = useState(cfg.url);
  const [pw, setPw] = useState('');
  const act = async (action: string, scene?: string) => {
    if (action === 'stopStream' && !(await confirmDialog('Stop the OBS stream?', 'This ends your live broadcast on every output OBS is streaming to.', 'Stop stream'))) return;
    try { await api('/api/obs/action', { method: 'POST', body: { action, scene, confirm: action === 'stopStream' } }); } catch (e: any) { toast(e.message, 'err'); }
  };
  const connect = async () => { await api('/api/obs/config', { method: 'PUT', body: { url, ...(pw ? { password: pw } : {}) } }); setPw(''); await api('/api/obs/connect', { method: 'POST' }); refresh(); };
  const drop = o.stats && o.stats.totalFrames ? (o.stats.droppedFrames / o.stats.totalFrames * 100) : 0;
  return (
    <div className="grid gap-4 p-4 lg:grid-cols-[1fr_360px]">
      <div className="space-y-4">
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <Card title="Stream"><div className={`text-2xl font-bold ${o.streaming ? 'text-red-400' : 'text-ink-300'}`}>{o.streaming ? '● LIVE' : 'Offline'}</div><div className="text-xs text-ink-500">{o.stats && o.streaming ? fmtDur(o.stats.durationMs) : '—'}{o.stats?.reconnecting && ' · reconnecting'}</div></Card>
          <Card title="Recording"><div className={`text-2xl font-bold ${o.recording ? 'text-rose-300' : 'text-ink-300'}`}>{o.recording ? '● REC' : 'Stopped'}</div></Card>
          <Card title="Bitrate"><div className="text-2xl font-bold tabular-nums">{o.streaming ? `${fmtNum(o.bitrateKbps)}` : '—'}<span className="text-sm text-ink-300"> kb/s</span></div></Card>
          <Card title="Dropped frames"><div className={`text-2xl font-bold tabular-nums ${drop > 1 ? 'text-amber-300' : ''}`}>{o.stats ? `${drop.toFixed(2)}%` : '—'}</div><div className="text-xs text-ink-500">{o.stats ? `${o.stats.droppedFrames} net · ${o.stats.renderSkipped} render · ${o.stats.fps} fps · CPU ${o.stats.cpu}%` : ''}</div></Card>
        </div>
        <Card title={`Scenes${o.scene ? ` · active: ${o.scene}` : ''}`}>
          {o.connected ? <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-4">{o.scenes.map(s => <button key={s} onClick={() => act('scene', s)} className={`rounded-xl border px-3 py-4 text-sm font-medium transition ${s === o.scene ? 'border-violet-400/60 bg-violet-500/15 text-white shadow-lg shadow-violet-900/30' : 'border-white/5 bg-white/[0.03] text-ink-300 hover:bg-white/[0.06] hover:text-white'}`}>{s}</button>)}</div> : <p className="text-sm text-ink-500">Connect to OBS to control scenes.</p>}
        </Card>
        <Card title="Controls">
          <div className="flex flex-wrap gap-2">
            {o.recording ? <button className="btn-danger" disabled={!o.connected} onClick={() => act('stopRecord')}>■ Stop recording</button> : <button className="btn-ghost" disabled={!o.connected} onClick={() => act('startRecord')}>● Start recording</button>}
            {o.streaming ? <button className="btn-danger" disabled={!o.connected} onClick={() => act('stopStream')}>■ Stop stream…</button> : <button className="btn-primary" disabled={!o.connected} onClick={() => act('startStream')}>▶ Start stream</button>}
          </div>
          <p className="mt-3 text-xs text-ink-500">Start/Stop Stream controls OBS's main stream output. Multiple RTMP Outputs plugin targets are controlled from the plugin's own dock; Duostra never changes your OBS output configuration.</p>
        </Card>
        {o.outputs.length > 0 && <Card title="OBS outputs (incl. plugin outputs when exposed)">
          <ul className="grid gap-1 text-sm sm:grid-cols-2">{o.outputs.map(x => <li key={x.name} className="flex items-center gap-2 rounded-lg bg-white/[0.03] px-3 py-1.5"><StatusDot state={x.active ? 'connected' : undefined} /><span className="truncate">{x.name}</span><span className="ml-auto text-[10px] text-ink-500">{x.kind}</span></li>)}</ul>
        </Card>}
      </div>
      <div className="space-y-4">
        <Card title="OBS WebSocket" right={<span className="flex items-center gap-1.5 text-xs"><StatusDot state={o.connected ? 'connected' : o.error ? 'error' : undefined} />{o.connected ? 'Connected' : 'Disconnected'}</span>}>
          <p className="mb-3 text-xs text-ink-300">In OBS: <b>Tools → WebSocket Server Settings</b> → Enable, then copy the password.</p>
          <label className="text-xs text-ink-300">Server URL</label><input className="input mb-2" value={url} onChange={e => setUrl(e.target.value)} />
          <label className="text-xs text-ink-300">Password {pwSet && <span className="text-emerald-300">(saved)</span>}</label><input className="input mb-2" type="password" placeholder={pwSet ? '••••••••  (leave blank to keep)' : 'Password'} value={pw} onChange={e => setPw(e.target.value)} />
          <Toggle label="Connect automatically" on={cfg.autoConnect} onChange={v => api('/api/obs/config', { method: 'PUT', body: { autoConnect: v } }).then(refresh)} />
          {o.error && <p className="mb-2 text-xs text-red-300">{o.error}</p>}
          <div className="flex gap-2">{o.connected ? <button className="btn-ghost flex-1" onClick={() => api('/api/obs/disconnect', { method: 'POST' })}>Disconnect</button> : <button className="btn-primary flex-1" onClick={connect}>Connect</button>}</div>
          <p className="mt-2 text-[11px] text-ink-500">The password is stored by the local backend only and never sent back to any UI.</p>
        </Card>
        <DockOverlayLinks />
      </div>
    </div>
  );
}

export function DockOverlayLinks() {
  const overlayUrl = useStore(s => s.overlayUrl);
  const [dock, setDock] = useState('');
  const genDock = async () => { const { code } = await api('/api/pair', { method: 'POST' }); setDock(`${location.origin.replace('127.0.0.1', 'localhost')}/pair?code=${code}&next=dock`); };
  return (
    <Card title="OBS dock & overlay">
      <p className="text-xs text-ink-300 mb-1"><b>Dock</b>: OBS → Docks → Custom Browser Docks. Paste this one-time link (valid 10 min); OBS remembers the pairing.</p>
      {dock ? <button className="btn-ghost mb-3 w-full !justify-start truncate text-xs" onClick={() => copy(dock)}><Icon name="copy" />{dock}</button> : <button className="btn-ghost mb-3 w-full text-xs" onClick={genDock}>Generate dock URL</button>}
      <p className="text-xs text-ink-300 mb-1"><b>Overlay</b>: OBS → Sources → + → Browser. Read-only, contains no account tokens.</p>
      <button className="btn-ghost w-full !justify-start truncate text-xs" onClick={() => copy(overlayUrl)}><Icon name="copy" />{overlayUrl}</button>
      <button className="mt-2 text-[11px] text-ink-500 hover:text-ink-300" onClick={async () => { if (await confirmDialog('Regenerate overlay URL?', 'The old overlay URL stops working; you will need to update the OBS browser source.', 'Regenerate')) { await api('/api/overlay/rotate', { method: 'POST' }); refresh(); } }}>Regenerate overlay URL</button>
    </Card>
  );
}

// ================= Overlays (one OBS browser source per widget) =================
type Edit = (w: any, set: (p: any) => void) => ReactNode;
type Widget = { id: keyof typeof OVERLAYS; desc: string; edit?: Edit };
const THEMES = [
  { v: 'glass', label: 'Glass', desc: 'See-through purple to red tint' },
  { v: 'neon', label: 'Neon', desc: 'Dark with glowing edges' },
  { v: 'broadcast', label: 'Broadcast', desc: 'Flat, sharp, TV-style' },
  { v: 'block', label: 'Block', desc: 'Chunky pixel edges' },
  { v: 'minimal', label: 'Minimal', desc: 'Text only, no boxes' }
];
const range = (label: string, v: number, min: number, max: number, on: (v: number) => void, step = 1) => <label className="text-xs text-ink-300">{label}<input type="range" min={min} max={max} step={step} value={v} onChange={e => on(+e.target.value)} className="mt-3 w-full accent-violet-500" /></label>;
const txt = (label: string, v: string, on: (v: string) => void, max = 60) => <label className="text-xs text-ink-300">{label}<input className="input mt-1" maxLength={max} value={v ?? ''} onChange={e => on(e.target.value)} /></label>;
const num = (label: string, v: number, min: number, on: (v: number) => void) => <label className="text-xs text-ink-300">{label}<input type="number" min={min} max={1000000} className="input mt-1" value={v} onChange={e => on(Math.max(min, Math.floor(+e.target.value) || min))} /></label>;
const resetGoal = async () => { if (await confirmDialog('Reset goal progress?', 'Counted follows, subs, Super Chats and raids go back to zero. The starting number you typed stays.', 'Reset')) { await api('/api/goals/reset', { method: 'POST' }); toast('Goal progress reset', 'ok'); } };
const sceneEdit: Edit = (w, set) => <div className="grid gap-3 sm:grid-cols-2">
  {txt('Starting soon text', w.starting, v => set({ starting: v }))}{txt('Be right back text', w.brb, v => set({ brb: v }))}{txt('Ending text', w.ending, v => set({ ending: v }))}{txt('Subtitle on all scenes', w.subtitle, v => set({ subtitle: v }))}
  {range(`Countdown: ${w.countdown ? `${w.countdown} min` : 'off'}`, w.countdown, 0, 30, v => set({ countdown: v }))}
  <Toggle label="Show live chat" on={w.showChat} onChange={v => set({ showChat: v })} /></div>;
const OVERLAY_GROUPS: { title: string; hint: string; items: Widget[] }[] = [
  { title: 'Scenes', hint: 'Full-screen, 1920 × 1080. Each one gets its own OBS scene. Your social handles appear along the bottom.', items: [
    { id: 'scene:starting', desc: 'Countdown and live chat while people arrive.', edit: sceneEdit },
    { id: 'scene:brb', desc: 'For breaks. Uses the scene texts.' },
    { id: 'scene:ending', desc: 'Thanks the people behind your recent alerts by name.' }] },
  { title: 'Alerts and events', hint: 'Follows, subs, raids, Super Chats and more. Choose which types show, and for how long, on the Alerts page.', items: [
    { id: 'alerts', desc: 'One alert at a time. A burst waits its turn, so nobody is skipped.', edit: (w, set) => <><Toggle label="Play the alert sound in OBS" hint="Leave off if OBS already captures your desktop audio, or viewers hear it twice" on={w.sound} onChange={v => set({ sound: v })} /><button className="btn-ghost mt-1 text-xs" onClick={() => api('/api/test-alert', { method: 'POST', body: { type: 'follow' } })}>Send a test alert</button></> },
    { id: 'feed', desc: 'The last 6 events, newest first.' },
    { id: 'supporters', desc: 'Latest follower, subscriber or member, and tip.' },
    { id: 'goal', desc: 'Counts up as people follow or sub, and keeps its progress when Duostra restarts.', edit: (w, set) => <><div className="grid gap-3 sm:grid-cols-2">
      <label className="text-xs text-ink-300">Counts<select className="input mt-1" value={w.type} onChange={e => set({ type: e.target.value })}><option value="follow">Follows</option><option value="sub">Subs and members</option><option value="superchat">Super Chats and cheers</option><option value="raid">Raids</option></select></label>
      {txt('Title', w.title, v => set({ title: v }), 40)}{num('Starting number', w.start, 0, v => set({ start: v }))}{num('Target', w.target, 1, v => set({ target: v }))}</div>
      <button className="btn-ghost mt-3 text-xs" onClick={resetGoal}>Reset progress</button></> }] },
  { title: 'Chat', hint: 'Twitch and YouTube chat together. Font, names and message time are in Settings → OBS.', items: [
    { id: 'chat', desc: 'Your live chat in a box.' },
    { id: 'featured', desc: "Only the message you pick with 'Show on overlay' in chat." }] },
  { title: 'Camera and branding', hint: 'Frames and names around you.', items: [
    { id: 'webcam', desc: 'Put it above your camera in OBS and match its size.', edit: (w, set) => <div className="grid gap-3 sm:grid-cols-2">
      {txt('Name tag (empty for none)', w.name, v => set({ name: v }), 30)}{range(`Corners: ${w.radius}px`, w.radius, 0, 80, v => set({ radius: v }))}{range(`Border: ${w.thickness}px`, w.thickness, 0, 24, v => set({ thickness: v }))}
      <Toggle label="Glow" on={w.glow} onChange={v => set({ glow: v })} /></div> },
    { id: 'lowerthird', desc: 'Name and tagline bar.', edit: (w, set) => <div className="grid gap-3 sm:grid-cols-2">{txt('Name', w.title, v => set({ title: v }))}{txt('Tagline', w.subtitle, v => set({ subtitle: v }))}</div> },
    { id: 'socials', desc: 'Rotates through your handles.', edit: (w, set) => <div className="grid gap-3 sm:grid-cols-[1fr_160px]">
      <label className="text-xs text-ink-300">One per line<textarea className="input mt-1 h-20" maxLength={500} value={w.items} onChange={e => set({ items: e.target.value })} placeholder={'twitch.tv/yourname\nyoutube.com/@yourname'} /></label>
      {range(`Each for ${w.seconds}s`, w.seconds, 2, 30, v => set({ seconds: v }))}</div> }] },
  { title: 'Stream info', hint: 'Live numbers from Twitch and YouTube.', items: [
    { id: 'viewers', desc: 'Viewers on each platform.' },
    { id: 'uptime', desc: 'Time since you went live.' }] }
];
const WIDGET_KEY: Record<string, string> = { alerts: 'alerts', goal: 'goal', webcam: 'webcam', lowerthird: 'lowerthird', socials: 'socials', scene: 'scenes' };

/** The real overlay page in a frame, scaled to fit, showing sample activity. Runs only while on screen. */
function Preview({ src, w, h, title }: { src: string; w: number; h: number; title: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState([0, 0]);
  const [seen, setSeen] = useState(false);
  useEffect(() => { const o = new ResizeObserver(([e]) => setBox([e.contentRect.width, e.contentRect.height])); const v = new IntersectionObserver(([e]) => setSeen(e.isIntersecting), { rootMargin: '150px' }); o.observe(ref.current!); v.observe(ref.current!); return () => { o.disconnect(); v.disconnect(); }; }, []);
  const k = Math.min(box[0] / w, box[1] / h, 1);
  return (
    <div ref={ref} className={`stage relative overflow-hidden rounded-t-2xl ${w === 1920 ? 'aspect-video' : 'h-52'}`}>
      {seen && k > 0 && <iframe src={src} title={`${title} preview`} tabIndex={-1} className="pointer-events-none absolute border-0" style={{ width: w, height: h, left: (box[0] - w * k) / 2, top: (box[1] - h * k) / 2, transform: `scale(${k})`, transformOrigin: '0 0', colorScheme: 'normal' }} />}
    </div>
  );
}

export function OverlaysPage() {
  const overlayUrl = useStore(s => s.overlayUrl);
  const settings = useStore(s => s.settings);
  const obs = useStore(s => s.obs.connected);
  const [open, setOpen] = useState<string | null>(null);
  const [busy, setBusy] = useState('');
  const url = (id: string) => { const [w, s] = id.split(':'); return `${overlayUrl}&w=${w}${s ? `&s=${s}` : ''}`; };
  const add = async (id: string) => {
    setBusy(id);
    try { const r = await api('/api/obs/add-overlay', { method: 'POST', body: { id } }); toast(r.updated ? `Already in "${r.scene}", link refreshed` : `Added to "${r.scene}" in OBS`, 'ok'); } catch (e: any) { toast(e.message, 'err'); }
    setBusy('');
  };
  return (
    <div className="mx-auto max-w-[1500px] space-y-8 p-5">
      <section aria-labelledby="ov-theme">
        <div className="mb-3 flex flex-wrap items-end justify-between gap-3">
          <div><h2 id="ov-theme" className="text-xl font-bold tracking-tight">Pick a look</h2><p className="text-sm text-ink-300">Every overlay follows it, including the ones already in OBS.</p></div>
          {settings.overlay.theme !== 'minimal' && <div className="w-56">{range(`Background strength: ${Math.round(settings.overlay.boxOpacity * 100)}%`, settings.overlay.boxOpacity, 0, 0.95, v => saveSettings({ overlay: { boxOpacity: v } }), 0.05)}</div>}
        </div>
        <div className="grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-5" role="radiogroup" aria-labelledby="ov-theme">
          {THEMES.map(t => { const on = settings.overlay.theme === t.v; return (
            <button key={t.v} role="radio" aria-checked={on} onClick={() => saveSettings({ overlay: { theme: t.v } })} className={`overflow-hidden rounded-2xl border text-left transition focus-visible:outline-2 focus-visible:outline-violet-300 ${on ? 'border-violet-400 bg-violet-500/15' : 'border-white/[0.08] bg-ink-850 hover:border-white/25'}`}>
              <div className="[&>.stage]:h-36"><Preview src={`${overlayUrl}&w=chat&demo=1&clean&theme=${t.v}`} w={440} h={300} title={t.label} /></div>
              <div className="px-3.5 py-2.5"><div className="flex items-center gap-2 text-sm font-semibold">{t.label}{on && <Icon name="check" className="w-3.5 h-3.5 text-violet-300" />}</div><div className="text-xs text-ink-300">{t.desc}</div></div>
            </button>); })}
        </div>
      </section>
      <div className="flex flex-wrap items-center gap-3 rounded-2xl border border-white/[0.08] bg-ink-850 px-4 py-3 text-sm">
        <StatusDot state={obs ? 'connected' : undefined} />
        {obs ? <span><b>OBS is connected.</b> <span className="text-ink-300">Add to OBS puts an overlay in the scene that is live now, sized and placed. Move it wherever you like.</span></span>
          : <><span className="flex-1"><b>Connect OBS to add overlays with one click.</b> <span className="text-ink-300">Or copy a link and paste it into a Browser source at the size shown.</span></span><a className="btn-primary text-xs" href="#/obs">Connect OBS</a></>}
      </div>
      {OVERLAY_GROUPS.map(g => (
        <section key={g.title}>
          <h2 className="text-lg font-bold tracking-tight">{g.title}</h2>
          <p className="mb-3 text-sm text-ink-300">{g.hint}</p>
          <div className={`grid items-start gap-4 md:grid-cols-2 ${g.title === 'Scenes' ? 'lg:grid-cols-3' : '2xl:grid-cols-3'}`}>
            {g.items.map(w => { const o = OVERLAYS[w.id], wk = WIDGET_KEY[w.id.split(':')[0]]; return (
              <article key={w.id} className="panel">
                <Preview src={`${url(w.id)}&demo=1`} w={o.w} h={o.h} title={o.name} />
                <div className="p-4">
                  <div className="flex items-baseline justify-between gap-3"><h3 className="font-semibold">{o.name}</h3><span className="shrink-0 text-xs tabular-nums text-ink-300">{o.w} × {o.h}</span></div>
                  <p className="mt-0.5 text-sm text-ink-300">{w.desc}</p>
                  <div className="mt-3 flex flex-wrap items-center gap-2">
                    {obs && <button className="btn-primary text-xs" disabled={busy === w.id} onClick={() => add(w.id)}>{busy === w.id ? 'Adding…' : 'Add to OBS'}</button>}
                    <button className={`${obs ? 'btn-ghost' : 'btn-primary'} text-xs`} onClick={() => copy(url(w.id))}><Icon name="copy" />Copy link</button>
                    {w.edit && <button className="btn-ghost text-xs" aria-expanded={open === w.id} onClick={() => setOpen(open === w.id ? null : w.id)}>{open === w.id ? 'Close' : 'Customize'}</button>}
                  </div>
                  {w.edit && open === w.id && <div className="mt-4 border-t border-white/[0.08] pt-3">{w.edit(settings.widgets[wk], p => saveSettings({ widgets: { [wk]: p } }))}</div>}
                </div>
              </article>); })}
          </div>
        </section>
      ))}
    </div>
  );
}

// ================= Settings =================
const TABS = ['Accounts', 'Appearance', 'Notifications', 'OBS', 'Privacy', 'Advanced'] as const;
export function SettingsPage() {
  const [tab, setTab] = useState<(typeof TABS)[number]>('Accounts');
  const s = useStore(st => st.settings);
  return (
    <div className="mx-auto max-w-4xl p-4">
      <div className="mb-4 flex flex-wrap gap-1">{TABS.map(t => <button key={t} onClick={() => setTab(t)} className={`rounded-xl px-4 py-2 text-sm font-medium transition ${tab === t ? 'bg-white/[0.08] text-white' : 'text-ink-300 hover:text-white'}`}>{t}</button>)}</div>
      <div className="space-y-4 animate-in" key={tab}>
        {tab === 'Accounts' && <><Card title="Connected accounts"><div className="space-y-3"><AccountRow p="twitch" /><AccountRow p="youtube" /></div></Card><CredentialsForm /></>}
        {tab === 'Appearance' && <Appearance s={s} />}
        {tab === 'Notifications' && <Notifications s={s} />}
        {tab === 'OBS' && <><DockOverlayLinks /><OverlaySettings s={s} /></>}
        {tab === 'Privacy' && <Privacy s={s} />}
        {tab === 'Advanced' && <Advanced s={s} />}
      </div>
    </div>
  );
}

function Appearance({ s }: { s: any }) {
  const a = s.appearance;
  const set = (p: any) => saveSettings({ appearance: p });
  return (
    <Card title="Appearance">
      <label className="text-xs text-ink-300">Chat font size · {a.fontSize}px</label>
      <input type="range" min={11} max={28} value={a.fontSize} onChange={e => set({ fontSize: +e.target.value })} className="mb-3 w-full accent-violet-500" />
      <div className="mb-3 flex flex-wrap items-center gap-3"><span className="text-sm">Message spacing</span><Segmented size="sm" value={a.spacing} onChange={v => set({ spacing: v })} options={[{ v: 'compact', label: 'Compact' }, { v: 'normal', label: 'Normal' }, { v: 'cozy', label: 'Cozy' }]} />
        <button className="btn-ghost !py-1 text-xs" onClick={() => set({ fontSize: 20, spacing: 'cozy' })}>Large text mode</button></div>
      <Toggle label="Compact mode" hint="Denser layout for small monitors" on={a.compact} onChange={v => set({ compact: v })} />
      <Toggle label="Show timestamps" on={a.showTimestamps} onChange={v => set({ showTimestamps: v })} />
      <Toggle label="Show badges" on={a.showBadges} onChange={v => set({ showBadges: v })} />
      <Toggle label="Right stats sidebar" on={s.layout.rightSidebar} onChange={v => saveSettings({ layout: { rightSidebar: v } })} />
      <Toggle label="Important messages panel" on={s.layout.importantPanel} onChange={v => saveSettings({ layout: { importantPanel: v } })} />
      <div className="mt-2 flex flex-wrap gap-4 text-sm">
        <label className="flex items-center gap-2">Twitch name color <input type="color" value={a.twitchColor} onChange={e => set({ twitchColor: e.target.value })} /></label>
        <label className="flex items-center gap-2">YouTube name color <input type="color" value={a.youtubeColor} onChange={e => set({ youtubeColor: e.target.value })} /></label>
      </div>
      <p className="mt-2 text-xs text-ink-500">Twitch users' own chosen colors are used when set. Theme: dark (optimized for streaming).</p>
    </Card>
  );
}

function ListEditor({ label, items, onChange, placeholder }: { label: string; items: string[]; onChange: (v: string[]) => void; placeholder: string }) {
  const [v, setV] = useState('');
  const add = () => { const t = v.trim(); if (t && !items.includes(t)) onChange([...items, t]); setV(''); };
  return (
    <div className="py-2">
      <div className="mb-1 text-sm">{label}</div>
      <div className="mb-2 flex flex-wrap gap-1.5">{items.map(k => <span key={k} className="chip bg-violet-500/15 text-violet-200 !py-1">{k}<button onClick={() => onChange(items.filter(x => x !== k))} aria-label={`Remove ${k}`}><Icon name="x" className="w-3 h-3" /></button></span>)}</div>
      <div className="flex gap-2"><input className="input" value={v} placeholder={placeholder} onChange={e => setV(e.target.value)} onKeyDown={e => e.key === 'Enter' && add()} /><button className="btn-ghost" onClick={add}>Add</button></div>
    </div>
  );
}

function Notifications({ s }: { s: any }) {
  const h = s.highlights;
  const set = (p: any) => saveSettings({ highlights: p });
  return (
    <>
      <Card title="Highlight & Important messages">
        <Toggle label="Mentions of my username" on={h.mentions} onChange={v => set({ mentions: v })} />
        <Toggle label="Moderator / owner messages" on={h.mods} onChange={v => set({ mods: v })} />
        <Toggle label="Twitch subscribers" on={h.subs} onChange={v => set({ subs: v })} />
        <Toggle label="YouTube members" on={h.members} onChange={v => set({ members: v })} />
        <Toggle label="Paid messages (Super Chats, cheers)" on={h.paid} onChange={v => set({ paid: v })} />
        <Toggle label="First-time chatters" hint="Not exposed by current Twitch EventSub or YouTube APIs – kept for future support" on={h.first} onChange={v => set({ first: v })} />
        <Toggle label="Sound on highlighted messages" on={h.sound} onChange={v => set({ sound: v })} />
        <ListEditor label="Keywords" items={h.keywords} onChange={v => set({ keywords: v })} placeholder="e.g. giveaway" />
        <ListEditor label="Watched usernames" items={h.users} onChange={v => set({ users: v })} placeholder="username" />
      </Card>
      <Card title="Quick replies"><ListEditor label="Shown above the message composer" items={s.quickReplies} onChange={v => saveSettings({ quickReplies: v })} placeholder="e.g. Thanks for the raid!" /></Card>
      <p className="text-xs text-ink-500">Alert sounds, volume, desktop notifications and per-alert toggles live on the Alerts page.</p>
    </>
  );
}

function OverlaySettings({ s }: { s: any }) {
  const o = s.overlay;
  const set = (p: any) => saveSettings({ overlay: p });
  return (
    <Card title="Overlay customization">
      <Toggle label="Show chat" on={o.showChat} onChange={v => set({ showChat: v })} />
      <Toggle label="Only selected messages" hint="Show only messages you push with 'Show on overlay'" on={o.selectedOnly} onChange={v => set({ selectedOnly: v })} />
      <Toggle label="Show alerts" on={o.showAlerts} onChange={v => set({ showAlerts: v })} />
      <Toggle label="Show viewer counts" on={o.showViewers} onChange={v => set({ showViewers: v })} />
      <Toggle label="Show usernames" on={o.showNames} onChange={v => set({ showNames: v })} />
      <Toggle label="Show badges" on={o.showBadges} onChange={v => set({ showBadges: v })} />
      <div className="grid gap-3 py-2 sm:grid-cols-2">
        <label className="text-xs text-ink-300">Chat style<select className="input mt-1" value={o.chatStyle} onChange={e => set({ chatStyle: e.target.value })}><option value="box">Tinted chat box (like the pop-out)</option><option value="bubbles">Floating bubbles</option></select></label>
        {o.chatStyle === 'box' && <label className="text-xs text-ink-300">Box tint · {Math.round(o.boxOpacity * 100)}%<input type="range" min={0} max={0.95} step={0.05} value={o.boxOpacity} onChange={e => set({ boxOpacity: +e.target.value })} className="mt-3 w-full accent-violet-500" /></label>}
        {o.chatStyle === 'box' && <label className="text-xs text-ink-300">Box title (empty = no header)<input className="input mt-1" maxLength={40} value={o.boxTitle} onChange={e => set({ boxTitle: e.target.value })} /></label>}
        <label className="text-xs text-ink-300">Font<input className="input mt-1" value={o.font} onChange={e => set({ font: e.target.value })} /></label>
        <label className="text-xs text-ink-300">Font size · {o.fontSize}px<input type="range" min={12} max={48} value={o.fontSize} onChange={e => set({ fontSize: +e.target.value })} className="mt-3 w-full accent-violet-500" /></label>
        <label className="text-xs text-ink-300">Animation<select className="input mt-1" value={o.animation} onChange={e => set({ animation: e.target.value })}><option value="slide">Slide</option><option value="fade">Fade</option><option value="none">None</option></select></label>
        <label className="text-xs text-ink-300">Message duration · {o.duration ? `${o.duration}s` : 'forever'}<input type="range" min={0} max={120} step={5} value={o.duration} onChange={e => set({ duration: +e.target.value })} className="mt-3 w-full accent-violet-500" /></label>
      </div>
      <label className="text-xs text-ink-300">Custom CSS</label>
      <textarea className="input mt-1 h-28 font-mono text-xs" value={o.customCss} onChange={e => set({ customCss: e.target.value })} placeholder=".msg { text-shadow: 0 2px 4px #000; }  /* classes: .msg .name .alert .viewers */" />
      <p className="mt-1 text-xs text-ink-500">Changes apply to open overlays instantly.</p>
    </Card>
  );
}

function Privacy({ s }: { s: any }) {
  const sec = useStore(st => st.security);
  const hist = useStore(st => st.history);
  return (
    <>
      <Card title="Chat history">
        <Toggle label="Store chat history on this PC" hint="Off by default. Messages deleted or removed by moderation on the platform are also removed locally." on={s.history.enabled} onChange={v => saveSettings({ history: { enabled: v } })} />
        <label className="text-xs text-ink-300">Retention · {s.history.retentionDays} days</label>
        <input type="range" min={1} max={365} value={s.history.retentionDays} onChange={e => saveSettings({ history: { retentionDays: +e.target.value } })} className="w-full accent-violet-500" />
        <div className="mt-2 flex items-center gap-2"><span className="text-xs text-ink-300">{fmtNum(hist.count)} messages stored</span>
          <button className="btn-danger ml-auto !py-1.5 text-xs" disabled={!hist.available} onClick={async () => { if (await confirmDialog('Delete chat history?', 'All locally stored chat messages will be permanently deleted.', 'Delete history')) { await api('/api/history', { method: 'DELETE' }); refresh(); toast('History deleted', 'ok'); } }}>Delete history</button></div>
      </Card>
      <Card title="Authentication security">
        <p className="text-sm">{sec.tokensEncrypted ? '🔒 Tokens and secrets are encrypted with Windows DPAPI (desktop app).' : '⚠️ Running in standalone mode: tokens are stored unencrypted in your user profile. Use the desktop app for encrypted storage.'}</p>
        <p className="mt-2 text-xs text-ink-500">The local server only accepts paired clients on localhost, validates Host/Origin headers, and never sends tokens to the UI or overlay.</p>
        <button className="btn-ghost mt-3 text-xs" onClick={async () => { if (await confirmDialog('Unpair all devices?', 'Every OBS dock and browser must be paired again. This app stays signed in.', 'Unpair all')) { await api('/api/pair/revoke', { method: 'POST' }); toast('All other devices unpaired', 'ok'); } }}>Unpair all docks/browsers</button>
      </Card>
      <Card title="Delete local data">
        <p className="mb-3 text-sm text-ink-300">Disconnects both accounts (revoking tokens), deletes history, app credentials and OBS password. Settings are kept.</p>
        <button className="btn-danger" onClick={async () => { if (await confirmDialog('Delete all local data?', 'This cannot be undone. You will need to set up credentials and reconnect accounts again.', 'Delete everything')) { await api('/api/data/delete-all', { method: 'POST' }); refresh(); toast('Local data deleted', 'ok'); } }}>Delete all local data</button>
      </Card>
    </>
  );
}

function Advanced({ s }: { s: any }) {
  const status = useStore(st => st.status);
  const [logs, setLogs] = useState<any[]>([]);
  const load = () => api('/api/logs').then(setLogs);
  useEffect(() => { load(); }, []);
  const yQuota = Math.round(4 * 3600_000 / s.youtube.minPollMs * 5 + 4 * 60 * 2);
  const u = useStore(st => st.update);
  const uText = !u ? 'Updates only work in the installed desktop app.' : ({
    dev: 'Running from source: updates are off.', idle: 'Not checked yet.', checking: 'Checking GitHub for a new version…', current: 'You have the latest version.',
    downloading: `Downloading ${u.version ?? 'update'}… ${u.percent}%`, ready: `${u.version} is downloaded. Restart to install, or it installs itself within 2 days (never while live or recording).`, error: `Couldn't check for updates: ${u.error ?? 'unknown error'}`
  } as Record<string, string>)[u.state];
  return (
    <>
      <Card title="Updates">
        <p className="text-sm">Version <b>{u?.current ?? '—'}</b> · <span className="text-ink-300">{uText}</span></p>
        <p className="mt-1 text-xs text-ink-500">Duostra checks GitHub Releases every 4 hours and downloads new versions in the background.</p>
        <div className="mt-3 flex gap-2">
          {u && u.state !== 'dev' && u.state !== 'ready' && <button className="btn-ghost text-xs" disabled={u.state === 'checking' || u.state === 'downloading'} onClick={() => api('/api/update/check', { method: 'POST' }).catch(e => toast(e.message, 'err'))}>Check for updates</button>}
          {u?.state === 'ready' && <button className="btn-primary text-xs" onClick={() => api('/api/update/install', { method: 'POST' }).catch(e => toast(e.message, 'err'))}>Restart to update</button>}
        </div>
      </Card>
      <Card title="API connection status">
        {(['twitch', 'youtube'] as Platform[]).map(p => <div key={p} className="flex items-start gap-3 border-b border-white/5 py-2 text-sm last:border-0"><PlatformIcon p={p} /><div className="flex-1"><div className="flex items-center gap-2"><StatusDot state={status[p].state} />{status[p].state}{status[p].error && <span className="text-red-300">· {status[p].error}</span>}</div>
          {!!status[p].unavailable?.length && <div className="text-xs text-amber-300">Unavailable events: {status[p].unavailable!.join(', ')}</div>}</div>
          <button className="btn-ghost !py-1 text-xs" onClick={() => api(`/api/reconnect/${p}`, { method: 'POST' })}>Reconnect</button></div>)}
      </Card>
      <Card title="Reconnection & performance">
        <label className="text-xs text-ink-300">Max reconnect delay · {s.reconnect.maxDelayMs / 1000}s</label>
        <input type="range" min={5000} max={120000} step={5000} value={s.reconnect.maxDelayMs} onChange={e => saveSettings({ reconnect: { maxDelayMs: +e.target.value } })} className="w-full accent-violet-500" />
        <label className="text-xs text-ink-300">YouTube min chat poll interval · {s.youtube.minPollMs / 1000}s</label>
        <input type="range" min={3000} max={30000} step={1000} value={s.youtube.minPollMs} onChange={e => saveSettings({ youtube: { minPollMs: +e.target.value } })} className="w-full accent-violet-500" />
        <p className="text-xs text-ink-500">Estimated YouTube quota for a 4-hour stream: ~{fmtNum(yQuota)} units (default daily quota is 10,000; each message sent costs ~50). Increase the interval for longer streams or request a quota increase from Google.</p>
      </Card>
      <Card title="Debug logs" right={<button className="btn-ghost !py-1 text-xs" onClick={load}>Refresh</button>}>
        <div className="max-h-80 overflow-auto rounded-lg bg-ink-950 p-2 font-mono text-[11px]">{logs.slice().reverse().map((l, i) => <div key={i} className={l.level === 'error' ? 'text-red-300' : l.level === 'warn' ? 'text-amber-300' : 'text-ink-300'}>{new Date(l.ts).toLocaleTimeString()} [{l.source}] {l.msg}</div>)}{!logs.length && <span className="text-ink-500">No logs</span>}</div>
        <p className="mt-2 text-xs text-ink-500">Logs never contain tokens or secrets.</p>
      </Card>
    </>
  );
}
