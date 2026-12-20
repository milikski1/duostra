import { ReactNode, useEffect, useState } from 'react';
import type { Platform } from './api';

const paths: Record<string, string> = {
  dashboard: 'M3 13h8V3H3v10zm0 8h8v-6H3v6zm10 0h8V11h-8v10zm0-18v6h8V3h-8z',
  chat: 'M4 4h16a1 1 0 011 1v11a1 1 0 01-1 1H8l-4 4V5a1 1 0 011-1z',
  bell: 'M12 22a2 2 0 002-2h-4a2 2 0 002 2zm6-6V11a6 6 0 00-5-5.9V4a1 1 0 10-2 0v1.1A6 6 0 006 11v5l-2 2v1h16v-1l-2-2z',
  chart: 'M4 20V10m6 10V4m6 16v-7m4 7H2',
  shield: 'M12 2l8 3v6c0 5-3.4 9.4-8 11-4.6-1.6-8-6-8-11V5l8-3z',
  video: 'M3 6h12a1 1 0 011 1v10a1 1 0 01-1 1H3a1 1 0 01-1-1V7a1 1 0 011-1zm13 4l6-3v10l-6-3',
  gear: 'M12 15.5A3.5 3.5 0 1012 8.5a3.5 3.5 0 000 7zm7.4-2.5l2-1.6-2-3.4-2.4.8a7 7 0 00-1.8-1L14.8 5h-4l-.4 2.8a7 7 0 00-1.8 1l-2.4-.8-2 3.4 2 1.6a7 7 0 000 2l-2 1.6 2 3.4 2.4-.8a7 7 0 001.8 1l.4 2.8h4l.4-2.8a7 7 0 001.8-1l2.4.8 2-3.4-2-1.6a7 7 0 000-2z',
  send: 'M3 20l18-8L3 4v6l12 2-12 2v6z',
  search: 'M11 4a7 7 0 105.2 11.7L21 20.5 20.5 21l-4.8-4.8A7 7 0 0011 4z',
  pause: 'M7 5h3v14H7zM14 5h3v14h-3z',
  down: 'M12 16l-6-6h12z',
  eye: 'M12 5C6 5 2 12 2 12s4 7 10 7 10-7 10-7-4-7-10-7zm0 11a4 4 0 110-8 4 4 0 010 8z',
  clock: 'M12 2a10 10 0 100 20 10 10 0 000-20zm1 10.4V6h-2v7.4l5 3 1-1.7z',
  dots: 'M12 6a2 2 0 110-4 2 2 0 010 4zm0 8a2 2 0 110-4 2 2 0 010 4zm0 8a2 2 0 110-4 2 2 0 010 4z',
  star: 'M12 2l3 7h7l-5.5 4.5 2 7.5L12 17l-6.5 4 2-7.5L2 9h7z',
  warn: 'M12 2L1 21h22L12 2zm1 15h-2v-2h2v2zm0-4h-2V9h2v4z',
  x: 'M6 6l12 12M18 6L6 18',
  check: 'M5 12l5 5L20 7',
  pin: 'M14 3l7 7-3 1-4 4 1 5-2 1-4-5-5 5-1-1 5-5-5-4 1-2 5 1 4-4z',
  sidebar: 'M3 4h18v16H3zM15 4v16',
  copy: 'M8 8h12v12H8zM4 16V4h12',
  mic: 'M12 3a3 3 0 00-3 3v6a3 3 0 006 0V6a3 3 0 00-3-3zm7 9a7 7 0 01-14 0m7 7v3',
  heart: 'M12 21s-8-5.3-8-11a5 5 0 019-3 5 5 0 019 3c0 5.7-8 11-8 11z',
  users: 'M16 11a4 4 0 10-4-4 4 4 0 004 4zM8 11a3 3 0 10-3-3 3 3 0 003 3zm8 2c-3 0-8 1.5-8 4.5V20h16v-2.5c0-3-5-4.5-8-4.5zM8 13c-.6 0-1.3 0-2 .2C3.8 13.7 1 14.8 1 17v3h5v-2.5c0-1.6.8-2.8 2-3.7z',
  external: 'M14 3h7v7m0-7L10 14M19 14v6H4V5h6',
  layers: 'M12 3l9 5-9 5-9-5 9-5zm-9 9l9 5 9-5M3 16l9 5 9-5'
};
const stroked = new Set(['chart', 'x', 'check', 'copy', 'mic', 'sidebar', 'external', 'layers']);

export function Icon({ name, className = 'w-4 h-4' }: { name: string; className?: string }) {
  const s = stroked.has(name);
  return <svg viewBox="0 0 24 24" className={className} fill={s ? 'none' : 'currentColor'} stroke={s ? 'currentColor' : 'none'} strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" aria-hidden><path d={paths[name]} /></svg>;
}

export function PlatformIcon({ p, className = 'w-4 h-4' }: { p: Platform; className?: string }) {
  return p === 'twitch'
    ? <svg viewBox="0 0 24 24" className={className} aria-label="Twitch"><path fill="#9146FF" d="M4.3 2L3 5.4V20h5v3h2.8l3-3h4.1L22 14.8V2H4.3zm15.8 11.9l-3.2 3.2h-5l-2.8 2.8v-2.8H5V3.9h15.1v10z" /><path fill="#9146FF" d="M16.2 7.2h1.9v5.6h-1.9zM11.1 7.2H13v5.6h-1.9z" /></svg>
    : <svg viewBox="0 0 24 24" className={className} aria-label="YouTube"><path fill="#FF0033" d="M23.5 6.2a3 3 0 00-2.1-2.1C19.5 3.6 12 3.6 12 3.6s-7.5 0-9.4.5A3 3 0 00.5 6.2 31 31 0 000 12a31 31 0 00.5 5.8 3 3 0 002.1 2.1c1.9.5 9.4.5 9.4.5s7.5 0 9.4-.5a3 3 0 002.1-2.1A31 31 0 0024 12a31 31 0 00-.5-5.8z" /><path fill="#fff" d="M9.6 15.6V8.4l6.3 3.6z" /></svg>;
}

export function Toggle({ on, onChange, label, hint }: { on: boolean; onChange: (v: boolean) => void; label?: ReactNode; hint?: ReactNode }) {
  return (
    <label className="flex items-center justify-between gap-4 py-2 cursor-pointer select-none">
      <span><span className="text-sm">{label}</span>{hint && <span className="block text-xs text-ink-300 mt-0.5">{hint}</span>}</span>
      <button type="button" role="switch" aria-checked={on} onClick={() => onChange(!on)} className={`relative h-6 w-11 shrink-0 rounded-full transition ${on ? 'bg-violet-500' : 'bg-ink-600'}`}>
        <span className={`absolute top-0.5 h-5 w-5 rounded-full bg-white shadow transition-all ${on ? 'left-5.5' : 'left-0.5'}`} />
      </button>
    </label>
  );
}

export function Segmented<T extends string>({ value, onChange, options, size = 'md' }: { value: T; onChange: (v: T) => void; options: { v: T; label: ReactNode; disabled?: boolean; title?: string }[]; size?: 'sm' | 'md' }) {
  return (
    <div className="inline-flex rounded-xl bg-ink-900 p-1 border border-white/[0.06]">
      {options.map(o => (
        <button key={o.v} type="button" disabled={o.disabled} title={o.title} onClick={() => onChange(o.v)}
          className={`rounded-lg ${size === 'sm' ? 'px-2.5 py-1 text-xs' : 'px-3.5 py-1.5 text-sm'} font-medium transition disabled:opacity-35 flex items-center gap-1.5 ${value === o.v ? 'bg-ink-700 text-white shadow' : 'text-ink-300 hover:text-white'}`}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Card({ title, right, children, className = '', glow }: { title?: ReactNode; right?: ReactNode; children: ReactNode; className?: string; glow?: 'tw' | 'yt' }) {
  return (
    <section className={`panel p-4 ${glow === 'tw' ? 'glow-tw' : glow === 'yt' ? 'glow-yt' : ''} ${className}`}>
      {(title || right) && <header className="mb-3 flex items-center justify-between gap-2"><h3 className="panel-title">{title}</h3>{right}</header>}
      {children}
    </section>
  );
}

export function StatusDot({ state }: { state?: string }) {
  const c = state === 'connected' ? 'bg-emerald-400' : state === 'connecting' || state === 'reconnecting' ? 'bg-amber-400 live-dot' : state === 'disconnected' || !state ? 'bg-ink-500' : 'bg-red-500';
  return <span className={`inline-block h-2 w-2 rounded-full ${c}`} />;
}

export function Modal({ open, onClose, title, children }: { open: boolean; onClose: () => void; title: ReactNode; children: ReactNode }) {
  useEffect(() => { const k = (e: KeyboardEvent) => e.key === 'Escape' && onClose(); window.addEventListener('keydown', k); return () => window.removeEventListener('keydown', k); }, [onClose]);
  if (!open) return null;
  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/60 backdrop-blur-sm p-4" onMouseDown={onClose}>
      <div className="panel w-full max-w-md p-5 animate-in" onMouseDown={e => e.stopPropagation()} role="dialog" aria-modal>
        <div className="mb-4 flex items-center justify-between"><h2 className="text-lg font-semibold">{title}</h2><button className="text-ink-300 hover:text-white" onClick={onClose} aria-label="Close"><Icon name="x" /></button></div>
        {children}
      </div>
    </div>
  );
}

/** Promise-based confirm dialog. */
let confirmHook: ((o: { title: string; body: string; danger?: string; resolve: (v: boolean) => void }) => void) | null = null;
export const confirmDialog = (title: string, body: string, danger = 'Confirm') => new Promise<boolean>(resolve => confirmHook ? confirmHook({ title, body, danger, resolve }) : resolve(window.confirm(body)));
export function ConfirmHost() {
  const [c, setC] = useState<null | { title: string; body: string; danger?: string; resolve: (v: boolean) => void }>(null);
  useEffect(() => { confirmHook = setC; return () => { confirmHook = null; }; }, []);
  const done = (v: boolean) => { c?.resolve(v); setC(null); };
  return (
    <Modal open={!!c} onClose={() => done(false)} title={c?.title}>
      <p className="text-sm text-ink-300 mb-5">{c?.body}</p>
      <div className="flex justify-end gap-2"><button className="btn-ghost" onClick={() => done(false)}>Cancel</button><button className="btn-danger" autoFocus onClick={() => done(true)}>{c?.danger}</button></div>
    </Modal>
  );
}

/** Lightweight toast system for non-blocking feedback. */
type Toast = { id: number; text: ReactNode; kind: 'ok' | 'err' | 'info' };
let pushToast: ((t: Toast) => void) | null = null;
export const toast = (text: ReactNode, kind: Toast['kind'] = 'info') => pushToast?.({ id: Math.random(), text, kind });
export function ToastHost() {
  const [list, setList] = useState<Toast[]>([]);
  useEffect(() => { pushToast = t => { setList(l => [...l.slice(-3), t]); setTimeout(() => setList(l => l.filter(x => x.id !== t.id)), 3500); }; return () => { pushToast = null; }; }, []);
  return (
    <div className="fixed bottom-4 left-1/2 -translate-x-1/2 z-50 flex flex-col gap-2 items-center pointer-events-none">
      {list.map(t => <div key={t.id} className={`animate-in rounded-xl px-4 py-2 text-sm shadow-xl border ${t.kind === 'err' ? 'bg-red-950/90 border-red-500/30 text-red-200' : t.kind === 'ok' ? 'bg-emerald-950/90 border-emerald-500/30 text-emerald-200' : 'bg-ink-800/95 border-white/10'}`}>{t.text}</div>)}
    </div>
  );
}

export function useNow(ms = 1000) {
  const [n, setN] = useState(Date.now());
  useEffect(() => { const t = setInterval(() => setN(Date.now()), ms); return () => clearInterval(t); }, [ms]);
  return n;
}

export function copy(text: string) { navigator.clipboard.writeText(text).then(() => toast('Copied to clipboard', 'ok'), () => toast('Copy failed', 'err')); }
