import { memo, useMemo, useRef, useState, KeyboardEvent, useEffect } from 'react';
import { Virtuoso, VirtuosoHandle } from 'react-virtuoso';
import { api, useStore, saveSettings, fmtTime, Msg, Platform, getState } from './api';
import { Icon, PlatformIcon, Segmented, Modal, confirmDialog, toast } from './ui';

type Filter = 'all' | Platform;
const HL_LABEL: Record<string, string> = { mention: 'Mention', mod: 'Mod', sub: 'Sub', member: 'Member', keyword: 'Keyword', first: 'First chat', paid: 'Paid', user: 'Watched user' };

// ---------------- message row ----------------
const BADGE_STYLE: Record<string, string> = { moderator: 'bg-emerald-500/20 text-emerald-300', owner: 'bg-amber-500/20 text-amber-300', member: 'bg-sky-500/20 text-sky-300', verified: 'bg-white/10 text-ink-100', vip: 'bg-pink-500/20 text-pink-300' };

export const MessageRow = memo(function MessageRow({ m, onMenu, onQuick }: { m: Msg; onMenu?: (m: Msg, el: HTMLElement) => void; onQuick?: (m: Msg, kind: 'mute' | 'kick' | 'ban') => void }) {
  const caps = useStore(s => s.accounts[m.platform].capabilities);
  const a = useStore(s => s.settings?.appearance);
  const color = m.user.color || (m.platform === 'twitch' ? a?.twitchColor : a?.youtubeColor);
  const pad = a?.compact || a?.spacing === 'compact' ? 'py-0.5' : a?.spacing === 'cozy' ? 'py-2' : 'py-1';
  const hl = m.hl?.length && !m.paid;
  return (
    <div className={`group relative mx-2 my-px rounded-lg px-2 ${pad} leading-snug transition-colors hover:bg-white/[0.035]
      ${m.paid ? (m.platform === 'youtube' ? 'bg-gradient-to-r from-yt/20 to-transparent border-l-2 border-yt my-1 py-2' : 'bg-gradient-to-r from-tw/25 to-transparent border-l-2 border-tw my-1 py-2') : ''}
      ${hl ? 'bg-violet-500/[0.07] border-l-2 border-violet-400/70' : ''} ${m.highlighted ? 'bg-tw/15 border-l-2 border-tw' : ''} ${m.deleted ? 'opacity-40' : ''}`}
      style={{ fontSize: a?.fontSize || 14 }}>
      {m.reply && <div className="mb-0.5 truncate text-[0.8em] text-ink-300 pl-5">↳ replying to <b>@{m.reply.user}</b>: {m.reply.text}</div>}
      {m.paid && <div className="mb-1 flex items-center gap-2 text-[0.8em] font-semibold"><Icon name="star" className="w-3.5 h-3.5 text-amber-300" /><span className="text-amber-200">{m.paid.amount}</span></div>}
      <span className="align-middle">
        {a?.showTimestamps !== false && <span className="mr-1.5 text-[0.75em] tabular-nums text-ink-500">{fmtTime(m.ts)}</span>}
        <PlatformIcon p={m.platform} className="mr-1.5 inline w-[1.05em] h-[1.05em] -mt-0.5" />
        {a?.showBadges !== false && m.user.badges?.map((b, i) => b.url
          ? <img key={i} src={b.url} alt={b.title} title={b.title} className="mr-1 inline h-[1.1em] w-[1.1em] -mt-0.5" />
          : <span key={i} title={b.title} className={`chip mr-1 !py-0 !text-[0.65em] uppercase ${BADGE_STYLE[b.id] || 'bg-white/10 text-ink-300'}`}>{b.title}</span>)}
        <button className="font-semibold hover:underline" style={{ color: color || undefined }} onClick={e => onMenu?.(m, e.currentTarget)}>{m.user.name}</button>
        <span className="text-ink-500">: </span>
      </span>
      <span className={`break-words ${m.deleted ? 'line-through' : ''}`}>
        {m.deleted && !m.parts.length ? <i>message deleted</i> : m.parts.map((p, i) =>
          p.t === 'emote' ? <img key={i} src={p.url} alt={p.alt} title={p.alt} loading="lazy" className="inline h-[1.75em] align-middle mx-0.5" />
            : p.t === 'mention' ? <span key={i} className="rounded bg-violet-500/20 px-1 text-violet-200">{p.v}</span>
              : <span key={i}>{p.v}</span>)}
      </span>
      {(!!m.hl?.length || m.sus) && (
        <span className="ml-2 inline-flex gap-1 align-middle">
          {m.hl?.filter(h => h !== 'paid').map(h => <span key={h} className="chip bg-violet-500/15 text-violet-200 !text-[0.65em]">{HL_LABEL[h] || h}</span>)}
          {m.sus && <span className="chip bg-amber-500/15 text-amber-300 !text-[0.65em]" title="Suspicious message heuristic"><Icon name="warn" className="w-3 h-3" />{m.sus}</span>}
        </span>
      )}
      {onQuick ? (
        <span className="absolute right-1 top-1 hidden gap-1 group-hover:flex">
          {([['mute', 'Mute 10m', 'bg-amber-500/25 text-amber-200'], ['kick', 'Kick', 'bg-sky-500/25 text-sky-200'], ['ban', 'Ban', 'bg-red-500/30 text-red-200']] as const).map(([k, label, cls]) =>
            <button key={k} disabled={!caps[k === 'ban' ? 'ban' : 'timeout']} onClick={() => onQuick(m, k)} title={k === 'kick' ? 'Short timeout – removes their messages' : label}
              className={`rounded-full px-2 py-0.5 text-[11px] font-semibold backdrop-blur disabled:opacity-30 ${cls}`}>{label}</button>)}
          {onMenu && <button onClick={e => onMenu(m, e.currentTarget)} className="rounded-full bg-white/10 px-1.5" aria-label="More actions"><Icon name="dots" className="w-3 h-3" /></button>}
        </span>
      ) : onMenu && <button onClick={e => onMenu(m, e.currentTarget)} className="absolute right-1 top-1 hidden rounded-md bg-ink-700 p-1 text-ink-300 hover:text-white group-hover:block" aria-label="Message actions"><Icon name="dots" className="w-3.5 h-3.5" /></button>}
    </div>
  );
});

// ---------------- moderation menu ----------------
export function useModMenu() {
  const [menu, setMenu] = useState<{ m: Msg; x: number; y: number } | null>(null);
  const [info, setInfo] = useState<any>(null);
  const caps = useStore(s => s.accounts);
  const open = (m: Msg, el: HTMLElement) => { const r = el.getBoundingClientRect(); setMenu({ m, x: Math.min(r.left, innerWidth - 230), y: Math.min(r.bottom + 4, innerHeight - 320) }); };
  const run = (action: string, extra: any = {}) => { if (menu) { setMenu(null); act(menu.m, action, extra); } };
  const act = async (m: Msg, action: string, extra: any = {}) => {
    if (action === 'ban' && !(await confirmDialog(`Ban ${m.user.name}?`, `This permanently bans ${m.user.name} from your ${m.platform === 'twitch' ? 'Twitch' : 'YouTube'} chat.`, 'Ban permanently'))) return;
    try {
      await api('/api/mod', { method: 'POST', body: { platform: m.platform, action, messageId: m.id, userId: m.user.id, confirm: action === 'ban', ...extra } });
      modLog.unshift({ ts: Date.now(), platform: m.platform, action: `${action}${extra.duration ? ` ${extra.duration}s` : ''}`, user: m.user.name });
      toast(`${action} → ${m.user.name}`, 'ok');
    } catch (e: any) { toast(`Moderation failed: ${e.message}`, 'err'); }
  };
  const c = menu ? caps[menu.m.platform].capabilities : {};
  const item = 'flex w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left text-sm hover:bg-white/[0.06] disabled:opacity-30';
  const el = (
    <>
      {menu && (
        <div className="fixed inset-0 z-40" onMouseDown={() => setMenu(null)}>
          <div className="panel absolute w-56 p-1.5 animate-in" style={{ left: menu.x, top: menu.y }} onMouseDown={e => e.stopPropagation()}>
            <div className="flex items-center gap-2 px-3 py-1.5 text-xs text-ink-300"><PlatformIcon p={menu.m.platform} className="w-3.5 h-3.5" /><b className="text-white truncate">{menu.m.user.name}</b></div>
            <button className={item} disabled={!c.userInfo} onClick={async () => { const m = menu.m; setMenu(null); try { setInfo({ ...(await api(`/api/user/${m.platform}/${encodeURIComponent(m.user.id || '')}`)), platform: m.platform }); } catch (e: any) { toast(e.message, 'err'); } }}><Icon name="users" />User info</button>
            <button className={item} onClick={() => { const n = menu.m.user.name; setMenu(null); const u = getState().settings.highlights.users; saveSettings({ highlights: { users: u.includes(n) ? u.filter((x: string) => x !== n) : [...u, n] } }); toast(`Watch list updated for ${n}`, 'ok'); }}><Icon name="star" />Toggle highlight user</button>
            <button className={item} onClick={() => { const id = menu.m.id; setMenu(null); api('/api/feature', { method: 'POST', body: { id } }).then(() => toast('Shown on overlay', 'ok')); }}><Icon name="pin" />Show on overlay</button>
            <div className="my-1 h-px bg-white/5" />
            <button className={item} disabled={!c.delete || menu.m.deleted} onClick={() => run('delete')}><Icon name="x" />Delete message</button>
            {[60, 600, 3600].map(d => <button key={d} className={item} disabled={!c.timeout} onClick={() => run('timeout', { duration: d })}><Icon name="clock" />Timeout {d < 3600 ? `${d / 60}m` : '1h'}</button>)}
            <button className={`${item} text-red-300`} disabled={!c.ban} onClick={() => run('ban')}><Icon name="shield" />Ban permanently…</button>
            {!c.delete && <p className="px-3 py-1 text-[11px] text-ink-500">{menu.m.platform === 'youtube' ? 'YouTube moderation needs an active livestream chat.' : 'Missing moderation permission – reconnect Twitch.'}</p>}
          </div>
        </div>
      )}
      <Modal open={!!info} onClose={() => setInfo(null)} title="User info">
        {info && <div className="flex gap-4">
          {info.avatar && <img src={info.avatar} className="h-16 w-16 rounded-full" alt="" />}
          <div className="text-sm space-y-1 min-w-0">
            <div className="flex items-center gap-2 text-base font-semibold"><PlatformIcon p={info.platform} />{info.name}</div>
            {info.created && <div className="text-ink-300">Account created {new Date(info.created).toLocaleDateString()}</div>}
            {info.subscribers && <div className="text-ink-300">Subscribers: {info.subscribers}</div>}
            {info.description && <p className="text-ink-300 line-clamp-4">{info.description}</p>}
            <a href={info.url} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1 text-violet-300 hover:underline">Open channel <Icon name="external" className="w-3 h-3" /></a>
          </div>
        </div>}
      </Modal>
    </>
  );
  // Quick actions for the pop-out. No platform has a kick API: kick = shortest practical timeout (purges messages).
  const quick = (m: Msg, kind: 'mute' | 'kick' | 'ban') =>
    kind === 'ban' ? act(m, 'ban') : act(m, 'timeout', { duration: kind === 'mute' ? 600 : m.platform === 'twitch' ? 1 : 10 });
  return { open, el, quick };
}
export const modLog: { ts: number; platform: Platform; action: string; user: string }[] = [];

// ---------------- chat feed ----------------
export function ChatFeed({ compact = false, initialFilter = 'all' as Filter, toolbar = true, quickMod = false }) {
  const messages = useStore(s => s.messages);
  const [filter, setFilter] = useState<Filter>(initialFilter);
  const [q, setQ] = useState('');
  const [atBottom, setAtBottom] = useState(true);
  const [paused, setPaused] = useState(false);
  const ref = useRef<VirtuosoHandle>(null);
  const mod = useModMenu();
  const list = useMemo(() => {
    const ql = q.trim().toLowerCase();
    return messages.filter(m => (filter === 'all' || m.platform === filter) && (!ql || (m.text || '').toLowerCase().includes(ql) || m.user.name.toLowerCase().includes(ql)));
  }, [messages, filter, q]);
  const seen = useRef(list.length);
  if (atBottom && !paused) seen.current = list.length;
  const unseen = Math.max(0, list.length - seen.current);
  const counts = useMemo(() => ({ twitch: messages.filter(m => m.platform === 'twitch').length, youtube: messages.filter(m => m.platform === 'youtube').length }), [messages]);
  const jump = () => { setPaused(false); ref.current?.scrollToIndex({ index: list.length - 1, behavior: 'smooth' }); };

  useEffect(() => {
    const k = (e: globalThis.KeyboardEvent) => { if (e.ctrlKey && ['1', '2', '3'].includes(e.key)) { e.preventDefault(); setFilter((['all', 'twitch', 'youtube'] as Filter[])[+e.key - 1]); } };
    window.addEventListener('keydown', k); return () => window.removeEventListener('keydown', k);
  }, []);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className={`flex flex-wrap items-center gap-2 ${compact ? 'px-2 py-1.5' : 'px-3 py-2.5'} border-b border-white/[0.05]`}>
        <Segmented size="sm" value={filter} onChange={setFilter} options={[
          { v: 'all', label: <>ALL CHAT</>, title: 'Ctrl+1' },
          { v: 'twitch', label: <><PlatformIcon p="twitch" className="w-3.5 h-3.5" />{!compact && 'TWITCH'}<span className="text-ink-500 tabular-nums">{counts.twitch}</span></>, title: 'Ctrl+2' },
          { v: 'youtube', label: <><PlatformIcon p="youtube" className="w-3.5 h-3.5" />{!compact && 'YOUTUBE'}<span className="text-ink-500 tabular-nums">{counts.youtube}</span></>, title: 'Ctrl+3' }
        ]} />
        {toolbar && <>
          <div className="relative ml-auto min-w-0 flex-1 max-w-56">
            <Icon name="search" className="absolute left-2.5 top-2 w-3.5 h-3.5 text-ink-500" />
            <input value={q} onChange={e => setQ(e.target.value)} placeholder="Search chat" className="input !py-1.5 !pl-8 text-xs" />
          </div>
          <button title={paused ? 'Resume auto-scroll' : 'Pause auto-scroll'} onClick={() => paused ? jump() : setPaused(true)} className={`btn-ghost !px-2 !py-1.5 ${paused ? '!text-amber-300' : ''}`}><Icon name={paused ? 'down' : 'pause'} className="w-3.5 h-3.5" /></button>
        </>}
      </div>
      <div className="relative min-h-0 flex-1">
        {list.length === 0 ? <EmptyChat filtered={!!q || filter !== 'all'} /> : (
          <Virtuoso ref={ref} data={list} computeItemKey={(_, m) => m.platform + m.id} followOutput={paused ? false : 'auto'} atBottomThreshold={60}
            atBottomStateChange={setAtBottom} initialTopMostItemIndex={list.length - 1} increaseViewportBy={400}
            itemContent={(_, m) => <MessageRow m={m} onMenu={mod.open} onQuick={quickMod ? mod.quick : undefined} />} className="!h-full" />
        )}
        {(unseen > 0 || paused) && list.length > 0 && (
          <button onClick={jump} className="absolute bottom-3 left-1/2 -translate-x-1/2 btn-primary !py-1.5 !text-xs animate-in shadow-xl">
            <Icon name="down" className="w-3.5 h-3.5" />{paused ? 'Paused · ' : ''}{unseen > 0 ? `${unseen} new` : 'Jump to newest'}
          </button>
        )}
      </div>
      {mod.el}
    </div>
  );
}

function EmptyChat({ filtered }: { filtered: boolean }) {
  const acc = useStore(s => s.accounts);
  const st = useStore(s => s.status);
  return (
    <div className="grid h-full place-items-center p-6 text-center">
      <div className="max-w-xs">
        <div className="mx-auto mb-3 grid h-12 w-12 place-items-center rounded-2xl bg-white/[0.04]"><Icon name="chat" className="w-6 h-6 text-ink-500" /></div>
        <p className="text-sm font-medium">{filtered ? 'No messages match' : 'Waiting for chat…'}</p>
        {!filtered && <p className="mt-1 text-xs text-ink-300">
          {!acc.twitch.connected && !acc.youtube.connected ? 'Connect Twitch or YouTube in Settings → Accounts.' :
            st.youtube.note || 'Messages from Twitch and YouTube appear here in real time.'}
        </p>}
      </div>
    </div>
  );
}

// ---------------- composer ----------------
type Target = 'twitch' | 'both' | 'youtube';
interface Sent { id: string; text: string; target: Target; ts: number; results?: Record<string, { ok: boolean; error?: string }>; pending?: boolean }

export function Composer({ compact = false }) {
  const acc = useStore(s => s.accounts);
  const limits = useStore(s => s.limits);
  const quick: string[] = useStore(s => s.settings?.quickReplies) || [];
  const [target, setTarget] = useState<Target>(() => (localStorage.getItem('sf_target') as Target) || 'both');
  const [text, setText] = useState('');
  const [sent, setSent] = useState<Sent[]>([]);
  const [busy, setBusy] = useState(false);
  const can = { twitch: acc.twitch.connected, youtube: acc.youtube.connected };
  const targets = target === 'both' ? (['twitch', 'youtube'] as Platform[]).filter(p => can[p]) : [target as Platform];
  const limit = Math.min(...targets.map(p => limits[p]));
  const clean = text.replace(/\s*\n\s*/g, ' ').trim(); // platforms don't support newlines; Shift+Enter lines are joined
  const over = clean.length > limit;
  const ok = clean && !over && !busy && targets.every(p => can[p]) && targets.length > 0;

  const doSend = async (msg: string, tgt: Target) => {
    const id = crypto.randomUUID();
    setSent(s => [{ id, text: msg, target: tgt, ts: Date.now(), pending: true }, ...s].slice(0, 5));
    try {
      const r = await api<{ results: Sent['results'] }>('/api/send', { method: 'POST', body: { text: msg, target: tgt, clientId: id } });
      setSent(s => s.map(x => x.id === id ? { ...x, pending: false, results: r.results } : x));
      return true;
    } catch (e: any) {
      setSent(s => s.map(x => x.id === id ? { ...x, pending: false, results: { error: { ok: false, error: e.message } } } : x));
      return false;
    }
  };
  const submit = async () => {
    if (!ok) return;
    setBusy(true);
    const tgt: Target = target === 'both' && targets.length === 1 ? targets[0] : target;
    if (await doSend(clean, tgt)) setText('');
    setBusy(false);
  };
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); submit(); } };
  const pick = (t: Target) => { setTarget(t); localStorage.setItem('sf_target', t); };
  const accent = target === 'twitch' ? 'focus-within:border-tw/60' : target === 'youtube' ? 'focus-within:border-yt/60' : 'focus-within:border-violet-500/60';

  return (
    <div className={`border-t border-white/[0.05] bg-ink-900/60 ${compact ? 'p-2' : 'p-3'}`}>
      {sent.length > 0 && (
        <div className="mb-2 flex flex-col gap-1">
          {sent.slice(0, compact ? 1 : 3).map(s => (
            <div key={s.id} className="flex items-center gap-2 text-xs text-ink-300 animate-in">
              <span className="truncate flex-1">“{s.text}”</span>
              {s.pending ? <span className="text-ink-500">sending…</span> : Object.entries(s.results || {}).map(([p, r]) => (
                <span key={p} title={r.error} className={`chip ${r.ok ? 'bg-emerald-500/15 text-emerald-300' : 'bg-red-500/15 text-red-300'}`}>
                  {p === 'twitch' || p === 'youtube' ? <PlatformIcon p={p} className="w-3 h-3" /> : null}{r.ok ? <Icon name="check" className="w-3 h-3" /> : (compact ? '!' : r.error?.slice(0, 48))}
                </span>))}
              {!s.pending && Object.values(s.results || {}).some(r => !r.ok) && Object.keys(s.results || {}).every(k => k !== 'error') &&
                <button className="text-violet-300 hover:underline" onClick={() => { const failed = Object.entries(s.results!).filter(([, r]) => !r.ok).map(([p]) => p); doSend(s.text, failed.length === 2 ? 'both' : failed[0] as Target); }}>Retry</button>}
            </div>
          ))}
        </div>
      )}
      {quick.length > 0 && <div className="mb-2 flex gap-1.5 overflow-x-auto">{quick.map(q => <button key={q} onClick={() => setText(q)} className="chip shrink-0 bg-white/[0.05] text-ink-300 hover:text-white hover:bg-white/10 !py-1">{q}</button>)}</div>}
      <div className={`flex items-end gap-2 rounded-2xl border border-white/[0.08] bg-ink-900 p-1.5 transition ${accent}`}>
        <Segmented size="sm" value={target} onChange={pick} options={[
          { v: 'twitch', label: <PlatformIcon p="twitch" className="w-4 h-4" />, disabled: !can.twitch, title: 'Twitch only' },
          { v: 'both', label: compact ? 'Both' : 'Both', disabled: !can.twitch && !can.youtube, title: 'Send to both platforms' },
          { v: 'youtube', label: <PlatformIcon p="youtube" className="w-4 h-4" />, disabled: !can.youtube, title: 'YouTube only' }
        ]} />
        <textarea id="composer" rows={1} value={text} onChange={e => setText(e.target.value)} onKeyDown={onKey}
          placeholder={targets.length ? `Message ${target === 'both' ? 'both chats' : target === 'twitch' ? 'Twitch' : 'YouTube'}…` : 'Connect an account to chat'}
          className="max-h-28 min-h-[34px] flex-1 resize-none bg-transparent px-2 py-1.5 text-sm outline-none placeholder:text-ink-500" />
        <span className={`self-center text-[11px] tabular-nums ${over ? 'text-red-400' : 'text-ink-500'}`}>{clean.length}/{limit === Infinity ? '—' : limit}</span>
        <button onClick={submit} disabled={!ok} className="btn-primary !px-3 !py-2" aria-label="Send"><Icon name="send" className="w-4 h-4" /></button>
      </div>
    </div>
  );
}
