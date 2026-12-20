import { useEffect, useState } from 'react';
import { useStore, onServer, getState, saveSettings, fmtNum, uptime, api, Ev, Msg } from './api';
import { Icon, PlatformIcon, StatusDot, ConfirmHost, ToastHost, useNow } from './ui';
import { ChatFeed, Composer } from './Chat';
import { Welcome, Dashboard, ChatPage, AlertsPage, AnalyticsPage, ModerationPage, ObsPage, OverlaysPage, SettingsPage, EventList, EV_ICON } from './pages';
import { play } from './sound';

const NAV = [
  ['dashboard', 'Dashboard', 'dashboard'], ['chat', 'Unified Chat', 'chat'], ['alerts', 'Alerts', 'bell'], ['analytics', 'Analytics', 'chart'],
  ['moderation', 'Moderation', 'shield'], ['obs', 'OBS Controls', 'video'], ['overlays', 'Overlays', 'layers'], ['settings', 'Settings', 'gear']
] as const;
type Route = (typeof NAV)[number][0] | 'dock' | 'popout';
export const openPopout = () => window.open('/#/popout', 'sf-popout', 'width=380,height=600');

const useRoute = () => {
  const get = () => (location.hash.replace(/^#\/?/, '') || 'dashboard') as Route;
  const [r, setR] = useState<Route>(get);
  useEffect(() => { const f = () => setR(get()); addEventListener('hashchange', f); return () => removeEventListener('hashchange', f); }, []);
  return r;
};

export default function App() {
  const route = useRoute();
  const ready = useStore(s => s.ready);
  const locked = useStore(s => s.locked);
  const acc = useStore(s => s.accounts);
  const [welcomed, setWelcomed] = useState(() => localStorage.getItem('sf_welcomed') === '1');
  if (locked) return <div className="grid h-full place-items-center text-ink-300">🔒 This device is not paired. Reload to see instructions.</div>;
  if (!ready) return <div className="bg-mesh grid h-full place-items-center"><div className="h-8 w-8 animate-spin rounded-full border-2 border-violet-500 border-t-transparent" /></div>;
  if (route === 'popout') return <><Popout /><ToastHost /><ConfirmHost /></>;
  if (route === 'dock') return <><Dock /><AlertLayer dock /><ToastHost /><ConfirmHost /></>;
  if (!welcomed && !acc.twitch.connected && !acc.youtube.connected) return <><UpdateBanner /><Welcome onDone={() => { localStorage.setItem('sf_welcomed', '1'); setWelcomed(true); }} /><ToastHost /><ConfirmHost /></>;
  return <><Shell route={route} /><AlertLayer /><ToastHost /><ConfirmHost /></>;
}

// ================= main shell =================
function Shell({ route }: { route: Route }) {
  const online = useStore(s => s.online);
  const right = useStore(s => s.settings.layout.rightSidebar);
  const compact = useStore(s => s.settings.appearance.compact);
  const [collapsed, setCollapsed] = useState(() => localStorage.getItem('sf_nav') === '1');
  const page = { dashboard: <Dashboard />, chat: <ChatPage />, alerts: <AlertsPage />, analytics: <AnalyticsPage />, moderation: <ModerationPage />, obs: <ObsPage />, overlays: <OverlaysPage />, settings: <SettingsPage />, dock: null, popout: null }[route] ?? <Dashboard />;
  const fullHeight = route === 'dashboard' || route === 'chat';
  const small = collapsed || compact;
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === '/' && document.activeElement?.tagName !== 'TEXTAREA' && document.activeElement?.tagName !== 'INPUT') { e.preventDefault(); document.getElementById('composer')?.focus(); } };
    addEventListener('keydown', k); return () => removeEventListener('keydown', k);
  }, []);
  return (
    <div className="bg-mesh flex h-full">
      <nav className={`flex shrink-0 flex-col border-r border-white/[0.05] bg-ink-900/70 backdrop-blur ${small ? 'w-[68px]' : 'w-[220px]'} transition-all max-md:w-[68px]`}>
        <div className="flex items-center gap-3 px-4 py-5">
          <img src="/favicon.png" className="h-9 w-9" alt="" />
          {!small && <div className="max-md:hidden"><div className="font-bold tracking-tight">Duostra</div><div className="text-[10px] uppercase tracking-widest text-ink-500">Twitch × YouTube</div></div>}
        </div>
        <ul className="flex-1 space-y-1 px-3">
          {NAV.map(([id, label, icon]) => (
            <li key={id}><a href={`#/${id}`} title={label} className={`flex items-center gap-3 rounded-xl px-3 py-2.5 text-sm font-medium transition ${route === id ? 'bg-gradient-to-r from-violet-500/20 to-transparent text-white shadow-[inset_2px_0_0_#a78bfa]' : 'text-ink-300 hover:bg-white/[0.04] hover:text-white'}`}>
              <Icon name={icon} className="w-[18px] h-[18px] shrink-0" />{!small && <span className="max-md:hidden">{label}</span>}</a></li>
          ))}
        </ul>
        <div className="space-y-2 px-3 pb-4">
          <ConnPills small={small} />
          <button onClick={() => { setCollapsed(!collapsed); localStorage.setItem('sf_nav', collapsed ? '0' : '1'); }} className="flex w-full items-center gap-3 rounded-xl px-3 py-2 text-xs text-ink-500 hover:text-white max-md:hidden"><Icon name="sidebar" />{!small && 'Collapse'}</button>
        </div>
      </nav>
      <main className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-14 shrink-0 items-center gap-3 border-b border-white/[0.05] px-5">
          <h1 className="text-lg font-semibold">{NAV.find(n => n[0] === route)?.[1] ?? 'Dashboard'}</h1>
          {!online && <span className="chip bg-amber-500/15 text-amber-300"><span className="live-dot h-1.5 w-1.5 rounded-full bg-amber-400" />Reconnecting to backend…</span>}
          <div className="ml-auto flex items-center gap-2">
            <button onClick={openPopout} className="btn-ghost !py-1.5 text-xs" title="Always-on-top transparent chat over your game (Ctrl+Shift+C)"><Icon name="external" className="w-3.5 h-3.5" />Pop-out chat</button>
            <ViewerPill />
          </div>
        </header>
        <UpdateBanner />
        <div className={`min-h-0 flex-1 ${fullHeight ? 'overflow-hidden' : 'overflow-auto'}`}>{page}</div>
      </main>
      {right && <RightSidebar />}
    </div>
  );
}

function UpdateBanner() {
  const u = useStore(s => s.update);
  const [busy, setBusy] = useState(false);
  if (!u || u.state !== 'ready') return null;
  const when = u.deadline ? new Date(u.deadline).toLocaleString([], { weekday: 'short', hour: 'numeric', minute: '2-digit' }) : '';
  return (
    <div role="status" className="flex shrink-0 flex-wrap items-center gap-3 border-b border-violet-400/20 bg-gradient-to-r from-violet-600/20 to-rose-600/15 px-5 py-2 text-sm">
      <Icon name="external" className="w-4 h-4 text-violet-300" />
      <span><b>Duostra {u.version}</b> is ready to install. <span className="text-ink-300">If you don't restart, it installs automatically after {when}, but never while you're live or recording.</span></span>
      <button className="btn-primary ml-auto !py-1.5 text-xs" disabled={busy} onClick={async () => { setBusy(true); await api('/api/update/install', { method: 'POST' }).catch(() => setBusy(false)); }}>{busy ? 'Restarting…' : 'Restart to update'}</button>
    </div>
  );
}

function ConnPills({ small }: { small?: boolean }) {
  const st = useStore(s => s.status);
  const obs = useStore(s => s.obs.connected);
  const rows: [string, React.ReactNode, string | undefined][] = [['Twitch', <PlatformIcon p="twitch" className="w-3.5 h-3.5" />, st.twitch.state], ['YouTube', <PlatformIcon p="youtube" className="w-3.5 h-3.5" />, st.youtube.state], ['OBS', <Icon name="video" className="w-3.5 h-3.5 text-ink-300" />, obs ? 'connected' : undefined]];
  return (
    <div className={`rounded-xl bg-white/[0.03] p-2 ${small ? 'space-y-2' : 'space-y-1.5'}`}>
      {rows.map(([n, ic, s]) => <div key={n} className="flex items-center gap-2 text-xs text-ink-300" title={`${n}: ${s || 'disconnected'}`}>{ic}{!small && <span className="flex-1 max-md:hidden">{n}</span>}<StatusDot state={s} /></div>)}
    </div>
  );
}

function ViewerPill() {
  const st = useStore(s => s.stats);
  return (
    <div className="flex items-center gap-1 rounded-xl border border-white/[0.06] bg-ink-900/80 px-1 py-1 text-sm tabular-nums" title="Combined = sum of platform-reported viewers (not unique viewers)">
      <span className="flex items-center gap-1.5 rounded-lg px-2 py-0.5"><PlatformIcon p="twitch" className="w-3.5 h-3.5" />{st.twitch.live ? fmtNum(st.twitch.viewers) : '—'}</span>
      <span className="flex items-center gap-1.5 rounded-lg px-2 py-0.5"><PlatformIcon p="youtube" className="w-3.5 h-3.5" />{st.youtube.live ? fmtNum(st.youtube.viewers) : '—'}</span>
      <span className="flex items-center gap-1.5 rounded-lg bg-gradient-to-r from-violet-500/25 to-rose-500/20 px-2.5 py-0.5 font-semibold"><Icon name="eye" className="w-3.5 h-3.5" />{fmtNum(st.combinedViewers)}</span>
    </div>
  );
}

function RightSidebar() {
  const st = useStore(s => s.stats);
  const events = useStore(s => s.events);
  const obs = useStore(s => s.obs);
  const now = useNow();
  const pick = (types: string[]) => events.filter(e => types.includes(e.type));
  const Section = ({ title, list }: { title: string; list: Ev[] }) => <div><h4 className="panel-title mb-2">{title}</h4><EventList events={list} limit={4} compact /></div>;
  return (
    <aside className="hidden w-[300px] shrink-0 flex-col gap-4 overflow-auto border-l border-white/[0.05] bg-ink-900/50 p-4 2xl:flex">
      <div className="grid grid-cols-2 gap-2">
        <Stat label="Twitch" icon={<PlatformIcon p="twitch" className="w-3.5 h-3.5" />} value={st.twitch.live ? fmtNum(st.twitch.viewers) : '—'} sub={uptime(st.twitch, now)} />
        <Stat label="YouTube" icon={<PlatformIcon p="youtube" className="w-3.5 h-3.5" />} value={st.youtube.live ? fmtNum(st.youtube.viewers) : '—'} sub={uptime(st.youtube, now)} />
      </div>
      <div className="rounded-2xl bg-gradient-to-br from-violet-600/25 via-fuchsia-600/10 to-rose-600/20 p-4 border border-white/[0.06]">
        <div className="text-[11px] uppercase tracking-widest text-ink-300">Combined viewers</div>
        <div className="text-3xl font-bold tabular-nums">{fmtNum(st.combinedViewers)}</div>
        <div className="text-[10px] text-ink-300">sum of platform counts · not unique</div>
      </div>
      <Section title="Recent followers" list={pick(['follow'])} />
      <Section title="Recent subscribers" list={pick(['sub', 'gift', 'member', 'giftmember'])} />
      <Section title="Recent Super Chats & cheers" list={pick(['superchat', 'supersticker', 'cheer'])} />
      <div className="mt-auto rounded-xl bg-white/[0.03] p-3 text-xs">
        <div className="mb-1 flex items-center gap-2 font-medium"><Icon name="video" className="w-3.5 h-3.5" />OBS <StatusDot state={obs.connected ? 'connected' : undefined} /><span className="text-ink-300">{obs.connected ? 'connected' : 'not connected'}</span></div>
        {obs.connected && <div className="text-ink-300">{obs.streaming ? `LIVE · ${fmtNum(obs.bitrateKbps)} kb/s` : 'Not streaming'}{obs.recording ? ' · REC' : ''} · {obs.scene}</div>}
      </div>
    </aside>
  );
}
const Stat = ({ label, icon, value, sub }: { label: string; icon: React.ReactNode; value: string; sub: string }) => (
  <div className="rounded-xl border border-white/[0.06] bg-white/[0.03] p-3"><div className="flex items-center gap-1.5 text-[11px] text-ink-300">{icon}{label}</div><div className="text-xl font-bold tabular-nums">{value}</div><div className="text-[10px] text-ink-500 tabular-nums">{sub}</div></div>
);

// ================= OBS dock (narrow layout) =================
function Dock() {
  const st = useStore(s => s.stats);
  const status = useStore(s => s.status);
  const [sound, setSound] = useState(() => localStorage.getItem('sf_dock_sound') === '1');
  return (
    <div className="flex h-full flex-col bg-ink-950">
      <header className="flex items-center gap-2 border-b border-white/[0.05] px-2 py-1.5 text-xs tabular-nums">
        <span className="flex items-center gap-1"><PlatformIcon p="twitch" className="w-3.5 h-3.5" /><StatusDot state={status.twitch.state} />{st.twitch.live ? fmtNum(st.twitch.viewers) : '—'}</span>
        <span className="flex items-center gap-1"><PlatformIcon p="youtube" className="w-3.5 h-3.5" /><StatusDot state={status.youtube.state} />{st.youtube.live ? fmtNum(st.youtube.viewers) : '—'}</span>
        <span className="flex items-center gap-1 font-semibold" title="Sum of platform counts"><Icon name="eye" className="w-3.5 h-3.5" />{fmtNum(st.combinedViewers)}</span>
        <button className={`ml-auto rounded p-1 ${sound ? 'text-violet-300' : 'text-ink-500'}`} title="Alert sounds in this dock" onClick={() => { localStorage.setItem('sf_dock_sound', sound ? '0' : '1'); setSound(!sound); }}><Icon name="bell" className="w-3.5 h-3.5" /></button>
      </header>
      <div className="min-h-0 flex-1"><ChatFeed compact /></div>
      <Composer compact />
    </div>
  );
}

// ================= aero pop-out chat (transparent, rounded, always on top in the desktop app) =================
const SIZES = [[340, 480], [380, 600], [460, 760]];
function Popout() {
  const st = useStore(s => s.stats);
  const [alpha, setAlpha] = useState(() => Number(localStorage.getItem('sf_pop_alpha') || 0.55));
  const [composer, setComposer] = useState(() => localStorage.getItem('sf_pop_composer') !== '0');
  const [size, setSize] = useState(1);
  useEffect(() => {
    document.documentElement.style.background = document.body.style.background = 'transparent';
    document.title = 'Duostra Chat';
  }, []);
  const setA = (v: number) => { setAlpha(v); localStorage.setItem('sf_pop_alpha', String(v)); };
  const cycle = () => { const n = (size + 1) % SIZES.length; setSize(n); window.resizeTo(SIZES[n][0], SIZES[n][1]); };
  return (
    <div className="h-full p-1.5">
      <div className="group/pop flex h-full flex-col overflow-hidden rounded-[22px] border border-white/15 shadow-2xl backdrop-blur-xl"
        style={{ background: `linear-gradient(160deg, rgba(145,70,255,${alpha * 0.25}), rgba(11,11,15,${alpha}) 40%, rgba(255,0,51,${alpha * 0.18}))` }}>
        <header className="flex items-center gap-2 px-3 py-2 text-xs tabular-nums" style={{ WebkitAppRegion: 'drag' } as React.CSSProperties}>
          <img src="/favicon.png" className="h-4 w-4" alt="" />
          <span className="flex items-center gap-1"><PlatformIcon p="twitch" className="w-3.5 h-3.5" />{st.twitch.live ? fmtNum(st.twitch.viewers) : '—'}</span>
          <span className="flex items-center gap-1"><PlatformIcon p="youtube" className="w-3.5 h-3.5" />{st.youtube.live ? fmtNum(st.youtube.viewers) : '—'}</span>
          <span className="flex items-center gap-1 font-semibold"><Icon name="eye" className="w-3.5 h-3.5" />{fmtNum(st.combinedViewers)}</span>
          <div className="ml-auto flex items-center gap-1 opacity-0 transition group-hover/pop:opacity-100" style={{ WebkitAppRegion: 'no-drag' } as React.CSSProperties}>
            <input type="range" min={0.1} max={0.95} step={0.05} value={alpha} onChange={e => setA(+e.target.value)} title="Background opacity" className="w-16 accent-violet-400" />
            <button className="rounded-full p-1 hover:bg-white/10" title="Toggle composer" onClick={() => { localStorage.setItem('sf_pop_composer', composer ? '0' : '1'); setComposer(!composer); }}><Icon name="send" className="w-3 h-3" /></button>
            <button className="rounded-full p-1 hover:bg-white/10" title="Resize" onClick={cycle}><Icon name="sidebar" className="w-3 h-3" /></button>
            <button className="rounded-full p-1 hover:bg-red-500/40" title="Close" onClick={() => window.close()}><Icon name="x" className="w-3 h-3" /></button>
          </div>
        </header>
        <div className="min-h-0 flex-1 [text-shadow:0_1px_2px_rgba(0,0,0,.7)]"><ChatFeed compact toolbar={false} quickMod /></div>
        {composer && <div className="[&>div]:!bg-transparent [&>div]:!border-white/10"><Composer compact /></div>}
      </div>
    </div>
  );
}

// ================= alerts: toasts, sounds, desktop notifications =================
function AlertLayer({ dock }: { dock?: boolean }) {
  const [list, setList] = useState<Ev[]>([]);
  useEffect(() => onServer((type, data) => {
    const s = getState().settings;
    if (type === 'event') {
      const e = data as Ev;
      if (!s.alerts.enabled[e.type]) return;
      setList(l => [...l.slice(-2), e]);
      setTimeout(() => setList(l => l.filter(x => x.id !== e.id)), s.alerts.duration * 1000);
      if (!dock || localStorage.getItem('sf_dock_sound') === '1') play(s.alerts.sound, s.alerts.volume);
      if (!dock && s.alerts.desktop && 'Notification' in window && Notification.permission === 'granted' && document.hidden)
        new Notification(`${e.simulated ? '[TEST] ' : ''}${e.user}`, { body: e.details, silent: true, icon: '/favicon.png' });
    } else if (type === 'chat' && !dock) {
      const m = data as Msg;
      if (s.highlights.sound && m.hl?.some(h => h !== 'mod')) play('pop', s.alerts.volume * 0.6);
    }
  }), [dock]);
  const colors = useStore(s => s.settings.alerts);
  return (
    <div className={`pointer-events-none fixed z-40 flex flex-col gap-2 ${dock ? 'left-2 right-2 top-10' : 'right-5 top-16 w-80'}`}>
      {list.map(e => (
        <div key={e.id} className="animate-in pointer-events-auto overflow-hidden rounded-2xl border border-white/10 bg-ink-800/95 shadow-2xl backdrop-blur" style={{ boxShadow: `0 10px 40px -10px ${e.platform === 'twitch' ? colors.twitchColor : colors.youtubeColor}88` }}>
          <div className="h-1" style={{ background: e.platform === 'twitch' ? colors.twitchColor : colors.youtubeColor }} />
          <div className="flex items-center gap-3 p-3">
            <div className="grid h-9 w-9 shrink-0 place-items-center rounded-xl" style={{ background: (e.platform === 'twitch' ? colors.twitchColor : colors.youtubeColor) + '33' }}><Icon name={EV_ICON[e.type] || 'star'} className="w-4 h-4" /></div>
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-1.5 text-sm"><PlatformIcon p={e.platform} className="w-3.5 h-3.5" /><b className="truncate">{e.user}</b>{e.simulated && <span className="chip bg-amber-500/20 text-amber-300 !text-[10px]">TEST</span>}</div>
              <div className="truncate text-xs text-ink-300">{e.details}</div>
            </div>
          </div>
        </div>
      ))}
    </div>
  );
}

export { saveSettings };
