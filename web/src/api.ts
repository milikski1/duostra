// Client state: one WebSocket to the local backend + REST helpers. No secrets ever reach this code.
import { useSyncExternalStore } from 'react';

export type Platform = 'twitch' | 'youtube';
export type Part = { t: 'text' | 'mention'; v: string } | { t: 'emote'; url: string; alt: string };
export interface Badge { id: string; title: string; url?: string }
export interface ChatUser { id?: string; name: string; color?: string | null; badges: Badge[]; isMod?: boolean; isOwner?: boolean; isBroadcaster?: boolean; isSub?: boolean; isMember?: boolean; isVip?: boolean; isVerified?: boolean; avatar?: string }
export interface Msg { id: string; platform: Platform; ts: number; rx?: number; user: ChatUser; text?: string; parts: Part[]; reply?: { user: string; text: string } | null; paid?: { amount: string; tier?: number } | null; highlighted?: boolean; first?: boolean; deleted?: boolean; hl?: string[]; sus?: string | null }
export interface Ev { id: string; platform: Platform; type: string; user: string; details: string; ts: number; simulated?: boolean }
export interface PlatStats { live?: boolean; viewers?: number | null; title?: string; category?: string; startedAt?: string | null; status?: string; url?: string }
export interface Stats { twitch: PlatStats; youtube: PlatStats; combinedViewers: number; counts: Record<Platform, number>; total: number; mpm: Record<Platform, number>; streamStart: number | null; sessionStart: number; minutes: { m: number; twitch: number; youtube: number }[]; trend: { m: number; twitch: number; youtube: number }[] }
export interface PlatStatus { state: string; user?: string; error?: string | null; note?: string | null; retryIn?: number; unavailable?: string[]; live?: boolean }
export interface ObsState { connected: boolean; streaming: boolean; recording: boolean; scene: string | null; scenes: string[]; outputs: { name: string; kind: string; active: boolean }[]; stats: null | { droppedFrames: number; totalFrames: number; durationMs: number; reconnecting: boolean; fps: number; cpu: number; renderSkipped: number; renderTotal: number }; bitrateKbps: number; error: string | null }
export type Caps = Partial<Record<'delete' | 'timeout' | 'ban' | 'unban' | 'userInfo', boolean>>;
export interface Account { connected: boolean; user: string | null; configured: boolean; capabilities: Caps }
export type Settings = any; // shape defined server-side in server/store.js DEFAULTS

export interface State {
  ready: boolean; online: boolean;
  messages: Msg[]; events: Ev[];
  status: Record<Platform, PlatStatus>; stats: Stats; obs: ObsState; settings: Settings;
  accounts: Record<Platform, Account>; security: { tokensEncrypted: boolean; obsPasswordSet: boolean };
  history: { available: boolean; count: number }; overlayUrl: string; limits: Record<Platform, number>;
  locked: boolean;
  update: UpdateState | null;
}
export interface UpdateState { state: 'dev' | 'idle' | 'checking' | 'current' | 'downloading' | 'ready' | 'error'; current: string; version: string | null; percent: number; deadline: number | null; error: string | null }

const emptyStats: Stats = { twitch: {}, youtube: {}, combinedViewers: 0, counts: { twitch: 0, youtube: 0 }, total: 0, mpm: { twitch: 0, youtube: 0 }, streamStart: null, sessionStart: Date.now(), minutes: [], trend: [] };
let state: State = {
  ready: false, online: false, locked: false, messages: [], events: [],
  status: { twitch: { state: 'disconnected' }, youtube: { state: 'disconnected' } }, stats: emptyStats,
  obs: { connected: false, streaming: false, recording: false, scene: null, scenes: [], outputs: [], stats: null, bitrateKbps: 0, error: null },
  settings: null, accounts: { twitch: { connected: false, user: null, configured: false, capabilities: {} }, youtube: { connected: false, user: null, configured: false, capabilities: {} } },
  security: { tokensEncrypted: false, obsPasswordSet: false }, history: { available: false, count: 0 }, overlayUrl: '', limits: { twitch: 500, youtube: 200 }, update: null
};
const subs = new Set<() => void>();
const set = (p: Partial<State>) => { state = { ...state, ...p }; subs.forEach(f => f()); };
export const getState = () => state;
export function useStore<T>(sel: (s: State) => T): T { return useSyncExternalStore(cb => (subs.add(cb), () => subs.delete(cb)), () => sel(state)); }

type Listener = (type: string, data: any) => void;
const listeners = new Set<Listener>();
export const onServer = (f: Listener) => (listeners.add(f), () => { listeners.delete(f); });

const MAX = 1500;
function insert(arr: Msg[], m: Msg) {
  const a = arr.length >= MAX ? arr.slice(arr.length - MAX + 1) : arr.slice();
  let i = a.length; while (i > 0 && a[i - 1].ts > m.ts) i--;
  a.splice(i, 0, m); return a;
}

export async function api<T = any>(path: string, opts: { method?: string; body?: unknown } = {}): Promise<T> {
  const r = await fetch(path, { method: opts.method || 'GET', headers: opts.body !== undefined ? { 'Content-Type': 'application/json' } : {}, body: opts.body !== undefined ? JSON.stringify(opts.body) : undefined, credentials: 'same-origin' });
  if (r.status === 401) set({ locked: true });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.error || `Request failed (${r.status})`);
  return j as T;
}

export async function refresh() {
  const s = await api<Omit<State, 'ready' | 'online' | 'locked'>>('/api/state');
  set({ ...s, ready: true });
}

export const saveSettings = (patch: Settings) => api('/api/settings', { method: 'PUT', body: patch }).then(s => set({ settings: s }));

let attempt = 0;
export function connect() {
  refresh().catch(() => {});
  const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`);
  ws.onopen = () => { attempt = 0; set({ online: true }); };
  ws.onclose = () => { set({ online: false }); setTimeout(connect, Math.min(15000, 500 * 2 ** attempt++)); };
  ws.onmessage = e => {
    const { type, data } = JSON.parse(e.data);
    switch (type) {
      case 'hello': set({ messages: data.messages, events: data.events, status: data.status, stats: data.stats }); break;
      case 'chat': set({ messages: insert(state.messages, data) }); break;
      case 'event': set({ events: [data, ...state.events].slice(0, 200) }); break;
      case 'delete': set({ messages: state.messages.map(m => m.platform === data.platform && m.id === data.id ? { ...m, deleted: true } : m) }); break;
      case 'clearUser': { const ids = new Set(data.ids); set({ messages: state.messages.map(m => m.platform === data.platform && ids.has(m.id) ? { ...m, deleted: true } : m) }); break; }
      case 'status': { const was = state.status; set({ status: data }); if ((['twitch', 'youtube'] as const).some(p => was[p]?.state !== data[p]?.state)) refresh().catch(() => {}); break; }
      case 'stats': set({ stats: data }); break;
      case 'obs': set({ obs: data }); break;
      case 'settings': set({ settings: data }); break;
      case 'update': set({ update: data }); break;
    }
    listeners.forEach(f => f(type, data));
  };
}

// ---------- helpers ----------
export const fmtNum = (n?: number | null) => n == null ? '—' : n >= 10000 ? (n / 1000).toFixed(1) + 'k' : n.toLocaleString();
export function fmtDur(ms: number) {
  if (!ms || ms < 0) return '0:00:00';
  const s = Math.floor(ms / 1000), h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60);
  return `${h}:${String(m).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
}
export const fmtTime = (ts: number) => new Date(ts).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
export const uptime = (s?: PlatStats, now = Date.now()) => s?.live && s.startedAt ? fmtDur(now - Date.parse(s.startedAt)) : '—';

export function openAuth(platform: Platform) {
  const w = window.open(`/auth/${platform}/start`, 'sf-auth', 'width=520,height=760');
  const t = setInterval(() => { if (!w || w.closed) { clearInterval(t); refresh(); } }, 700);
}
