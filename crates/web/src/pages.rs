use crate::{
    api::*,
    chat::*,
    sound::{SOUNDS, play},
    ui::*,
};
use leptos::{
    html,
    prelude::*,
    wasm_bindgen::{JsCast, closure::Closure},
};
use serde_json::{Value, json};
use std::sync::LazyLock;
use wasm_bindgen_futures::JsFuture;

static OVERLAYS: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../../server/overlays.json")).unwrap());

const EV_TYPES: [(&str, &str); 10] = [
    ("follow", "Follow"),
    ("sub", "Subscription"),
    ("gift", "Gifted subs"),
    ("raid", "Raid"),
    ("cheer", "Cheer"),
    ("redeem", "Channel points"),
    ("superchat", "Super Chat"),
    ("supersticker", "Super Sticker"),
    ("member", "Membership"),
    ("giftmember", "Gifted memberships"),
];
pub fn ev_icon(kind: &str) -> &'static str {
    match kind {
        "follow" => "heart",
        "raid" => "users",
        _ => "star",
    }
}
pub fn test_chip() -> impl IntoView {
    view! { <span class="chip bg-amber-500/20 text-amber-300 !text-[10px]">"TEST"</span> }
}
pub fn notifications_allowed() -> bool {
    web_sys::Notification::permission() == web_sys::NotificationPermission::Granted
}
fn post(path: impl Into<String>) {
    call("POST", path, None, |_| {});
}
fn origin() -> String {
    window().location().origin().unwrap_or_default().replace("127.0.0.1", "localhost")
}

// ================= Welcome / account connection =================
pub fn welcome(done: impl Fn() + Copy + Send + Sync + 'static) -> impl IntoView {
    let s = st();
    let unconfigured = Memo::new(move |_| s.accounts.with(|a| !a.twitch.configured || !a.youtube.configured));
    view! {
        <div class="bg-mesh grid min-h-full place-items-center p-6">
            <div class="w-full max-w-xl animate-in">
                <div class="mb-8 text-center">
                    <img src="/favicon.png" class="mx-auto mb-5 h-16 w-16" alt="" />
                    <h1 class="text-3xl font-bold tracking-tight">"Welcome to "<span class="bg-gradient-to-r from-violet-400 to-rose-400 bg-clip-text text-transparent">"Duostra"</span></h1>
                    <p class="mt-2 text-ink-300">"Connect your streaming accounts to get started."</p>
                </div>
                <div class="panel p-5 space-y-3">
                    {Platform::ALL.map(|p| account_row(p, true)).collect_view()}
                    {move || unconfigured.get().then(credentials_form)}
                </div>
                <div class="mt-6 text-center">
                    <button class="btn-primary px-6 py-3 text-base" on:click=move |_| done()>"Open Streaming Dashboard →"</button>
                    {move || s.accounts.with(|a| !a.twitch.connected && !a.youtube.connected).then(|| view! { <p class="mt-2 text-xs text-ink-500">"You can connect accounts later in Settings → Accounts."</p> })}
                </div>
            </div>
        </div>
    }
}

fn account_row(p: Platform, big: bool) -> impl IntoView {
    let s = st();
    let a = Memo::new(move |_| s.accounts.with(|a| a.of(p).clone()));
    let status = Memo::new(move |_| s.status.with(|x| x.of(p).clone()));
    let (name, id) = (p.name(), p.id());
    let disconnect = move |_| confirm(format!("Disconnect {name}?"), format!("Duostra will revoke its access token and stop reading {name} chat."), "Disconnect", move || call("POST", format!("/api/disconnect/{id}"), None, |_| refresh()));
    let line = move || {
        let a = a.get();
        if a.connected {
            let st = status.get();
            format!("{} · {}{}", a.user.unwrap_or_default(), st.state, st.error.map_or(String::new(), |e| format!(" · {e}")))
        } else if a.configured {
            "Not connected".into()
        } else {
            "App credentials needed (see below)".into()
        }
    };
    let (tint, button, connect) = match p {
        Twitch => ("border-tw/25 bg-tw/[0.06]", "bg-tw hover:brightness-110", "Connect Twitch"),
        Youtube => ("border-yt/25 bg-yt/[0.05]", "bg-yt hover:brightness-110", "Connect YouTube"),
    };
    view! {
        <div class=format!("flex items-center gap-4 rounded-xl border p-4 {tint}")>
            {picon(p, if big { "w-9 h-9" } else { "w-7 h-7" })}
            <div class="min-w-0 flex-1">
                <div class="font-semibold">{name}{move || a.with(|a| a.connected).then_some(" Connected")}</div>
                <div class="flex items-center gap-1.5 text-xs text-ink-300">{status_dot(move || if a.with(|a| a.connected) { status.with(|s| s.state.clone()) } else { String::new() })}<span>{line}</span></div>
            </div>
            {move || if a.with(|a| a.connected) {
                view! { <div class="flex gap-2"><button class="btn-ghost !py-1.5 text-xs" on:click=move |_| post(format!("/api/reconnect/{id}"))>"Reconnect"</button><button class="btn-danger !py-1.5 text-xs" on:click=disconnect>"Disconnect"</button></div> }.into_any()
            } else {
                view! { <button disabled=move || !a.with(|a| a.configured) on:click=move |_| open_auth(p) class=format!("btn text-white {button}")>{connect}</button> }.into_any()
            }}
        </div>
    }
}

fn credentials_form() -> impl IntoView {
    let s = st();
    let fields = ["twitchId", "twitchSecret", "googleId", "googleSecret"].map(|k| (k, RwSignal::new(String::new())));
    let configured = move |p: Platform| s.accounts.with(|a| a.of(p).configured);
    let save = move |_| {
        let body: serde_json::Map<_, _> = fields.iter().map(|(k, v)| (k.to_string(), v.get().into())).collect();
        call("PUT", "/api/credentials", Some(body.into()), move |_| {
            fields.iter().for_each(|f| f.1.set(String::new()));
            refresh();
            toast("Credentials saved securely", true);
        });
    };
    let field = move |i: usize, kind: &'static str, placeholder: &'static str| view! { <input class="input" type=kind placeholder=placeholder prop:value=fields[i].1 on:input=move |e| fields[i].1.set(event_target_value(&e)) /> };
    let chip = move |p: Platform| move || configured(p).then(|| view! { <span class="chip bg-emerald-500/15 text-emerald-300">"configured"</span> });
    let redirect = |p: Platform| {
        let url = format!("{}/auth/{}/callback", origin(), p.id());
        view! { <code class="cursor-pointer rounded bg-white/10 px-1" on:click={ let url = url.clone(); move |_| copy(url.clone()) }>{url.clone()}</code> }
    };
    let open = Memo::new(move |_| !configured(Twitch) && !configured(Youtube));
    view! {
        <details class="rounded-xl border border-white/[0.06] bg-ink-900/60 p-4 text-sm" prop:open=open>
            <summary class="cursor-pointer font-medium">"Developer app credentials "{move || if configured(Twitch) && configured(Youtube) { "✓" } else { "(one-time setup)" }}</summary>
            <div class="mt-3 space-y-4 text-ink-300">
                <div>
                    <p class="mb-1 font-medium text-ink-100 flex items-center gap-2">{picon(Twitch, "w-4 h-4")}"Twitch "{chip(Twitch)}</p>
                    <ol class="list-decimal pl-5 space-y-0.5 text-xs">
                        <li>"Open "<a class="text-violet-300 underline" href="https://dev.twitch.tv/console/apps/create" target="_blank" rel="noreferrer">"dev.twitch.tv/console/apps/create"</a></li>
                        <li>"OAuth Redirect URL: "{redirect(Twitch)}" (click to copy)"</li>
                        <li>"Category: Application Integration · Client type: "<b>"Confidential"</b>" → Create → Manage → copy Client ID, click New Secret"</li>
                    </ol>
                    <div class="mt-2 grid grid-cols-2 gap-2">{field(0, "text", "Twitch Client ID")}{field(1, "password", "Twitch Client Secret")}</div>
                </div>
                <div>
                    <p class="mb-1 font-medium text-ink-100 flex items-center gap-2">{picon(Youtube, "w-4 h-4")}"YouTube (Google Cloud) "{chip(Youtube)}</p>
                    <ol class="list-decimal pl-5 space-y-0.5 text-xs">
                        <li>"Create a project at "<a class="text-violet-300 underline" href="https://console.cloud.google.com/projectcreate" target="_blank" rel="noreferrer">"console.cloud.google.com"</a>", enable "<b>"YouTube Data API v3"</b></li>
                        <li>"OAuth consent screen: External, add yourself as a "<b>"Test user"</b>", scope "<code>"youtube.force-ssl"</code></li>
                        <li>"Credentials → Create OAuth client ID → "<b>"Web application"</b>", redirect URI "{redirect(Youtube)}</li>
                    </ol>
                    <div class="mt-2 grid grid-cols-2 gap-2">{field(2, "text", "Google Client ID")}{field(3, "password", "Google Client Secret")}</div>
                </div>
                <button class="btn-primary" on:click=save disabled=move || fields.iter().all(|f| f.1.with(String::is_empty))>"Save credentials"</button>
                <p class="text-xs text-ink-500">"Secrets are stored only on this PC (encrypted with Windows DPAPI in the desktop app) and never sent to the browser UI."</p>
            </div>
        </details>
    }
}

// ================= Dashboard =================
fn mini(label: &'static str, value: impl IntoView) -> impl IntoView {
    view! { <div class="rounded-lg bg-white/[0.03] px-2.5 py-1.5"><div class="text-[10px] uppercase tracking-wider text-ink-500">{label}</div><div class="font-semibold tabular-nums">{value}</div></div> }
}

fn platform_card(p: Platform) -> impl IntoView {
    let s = st();
    let x = Memo::new(move |_| s.stats.with(|s| s.of(p).clone()));
    let connected = Memo::new(move |_| s.accounts.with(|a| a.of(p).connected));
    let live = Memo::new(move |_| x.with(|x| x.live));
    let chip = move || if live.get() {
        view! { <span class="chip bg-red-500/20 text-red-300"><span class="live-dot h-1.5 w-1.5 rounded-full bg-red-400" />"LIVE"</span> }.into_any()
    } else {
        view! { <span class="chip bg-white/5 text-ink-300">{if connected.get() { "Offline" } else { "Not connected" }}</span> }.into_any()
    };
    let count = move || if live.get() {
        view! { <span class="text-4xl font-bold tabular-nums tracking-tight">{move || fmt_num(x.with(|x| x.viewers))}</span><span class="mb-1 text-xs text-ink-300">"viewers"</span> }.into_any()
    } else {
        view! { <span class="text-xl font-semibold text-ink-300">{if connected.get() { "Ready when you go live" } else { "Connect in Settings" }}</span> }.into_any()
    };
    let sub = move || {
        let v = if p == Twitch { x.with(|x| x.category.clone()) } else { s.status.with(|s| s.youtube.note.clone()).filter(|n| !n.is_empty()).or_else(|| x.with(|x| x.status.clone())) };
        v.filter(|v| !v.is_empty()).unwrap_or_else(|| "—".into())
    };
    let title = move || x.with(|x| x.title.clone()).filter(|t| !t.is_empty());
    card(
        view! { <span class="flex items-center gap-2">{picon(p, "w-4 h-4")}{p.name()}</span> },
        chip,
        if p == Twitch { "glow-tw" } else { "glow-yt" },
        view! {
            <div class="flex h-10 items-end gap-2">{count}</div>
            {move || (p == Youtube && live.get() && x.with(|x| x.viewers.is_none())).then(|| view! { <p class="text-[11px] text-ink-500">"YouTube hides the count for this stream."</p> })}
            <div class="mt-3 grid grid-cols-2 gap-2 text-xs">
                {mini("Uptime", move || x.with(|x| uptime(x, s.now.get())))}
                {mini("Msgs / min", move || s.stats.with(|s| *s.mpm.of(p)))}
            </div>
            <p class="mt-3 truncate text-sm font-medium" title=title>{move || match title() { Some(t) => t.into_any(), None => view! { <span class="text-ink-500">"No title"</span> }.into_any() }}</p>
            <p class="truncate text-xs text-ink-300">{sub}</p>
        },
    )
}

fn combined_card() -> impl IntoView {
    let s = st();
    let share = move |p: Platform| s.stats.with(|s| *s.counts.of(p) as f64 / (s.counts.twitch + s.counts.youtube).max(1) as f64 * 100.0);
    let bar = move |p: Platform, class: &'static str| view! { <div class=class style=move || format!("width:{}%", share(p)) /> };
    card("Combined", (), "bg-gradient-to-br from-violet-500/[0.08] via-transparent to-rose-500/[0.06]", view! {
        <div class="flex items-end gap-2"><span class="text-4xl font-bold tabular-nums tracking-tight">{move || fmt_num(s.stats.with(|s| s.combined_viewers))}</span><span class="mb-1 text-xs text-ink-300">"total reported viewers"</span></div>
        <p class="text-[11px] text-ink-500">"Sum of platform-reported counts – not unique viewers."</p>
        <div class="mt-3 grid grid-cols-3 gap-2 text-xs">
            {mini("Stream time", move || s.stats.with(|x| x.stream_start.map_or("—".into(), |t| fmt_dur(s.now.get() - t))))}
            {mini("Messages", move || fmt_num(s.stats.with(|s| s.total)))}
            {mini("Msgs / min", move || s.stats.with(|s| s.mpm.twitch + s.mpm.youtube))}
        </div>
        <div class="mt-3">
            <div class="mb-1 flex justify-between text-[11px] text-ink-300">{Platform::ALL.map(|p| view! { <span>{move || format!("{} {}%", p.name(), share(p).round())}</span> }).collect_view()}</div>
            <div class="flex h-2 overflow-hidden rounded-full bg-white/5">{bar(Twitch, "bg-tw transition-all")}{bar(Youtube, "bg-yt transition-all")}</div>
        </div>
    })
}

fn activity_bars(data: Signal<Vec<Sample>>, height: impl Fn() -> u32 + Copy + Send + Sync + 'static) -> impl IntoView {
    let style = move || format!("height:{}px", height());
    let data = Memo::new(move |_| data.get());
    move || {
        let d = data.get();
        if d.is_empty() {
            return view! { <div class="grid place-items-center text-xs text-ink-500" style=style>"No activity yet"</div> }.into_any();
        }
        let max = d.iter().map(|d| d.twitch + d.youtube).max().unwrap_or(0).max(1) as f64;
        let part = |n: u64| format!("height:{}%", n as f64 / max * 100.0);
        view! {
            <div class="flex items-end gap-[2px]" style=style role="img" aria-label="Messages per minute">
                {d.iter().map(|d| view! {
                    <div class="group relative flex flex-1 flex-col justify-end" style="height:100%" title=format!("{} · Twitch {} · YouTube {}", fmt_time(d.m), d.twitch, d.youtube)>
                        <div class="rounded-t-sm bg-yt/80" style=part(d.youtube) />
                        <div class="bg-tw/90" style=part(d.twitch) />
                    </div>
                }).collect_view()}
            </div>
        }.into_any()
    }
}

pub fn event_list(events: Signal<Vec<Ev>>, compact: bool) -> impl IntoView {
    let empty = Memo::new(move |_| events.with(Vec::is_empty));
    let row = move |e: Ev| {
        let name = EV_TYPES.iter().find(|t| t.0 == e.kind).map(|t| t.1);
        view! {
            <li class="flex items-center gap-2.5 rounded-lg bg-white/[0.025] px-2.5 py-2 animate-in">
                <div class=format!("grid h-7 w-7 shrink-0 place-items-center rounded-lg {}", if e.platform == Twitch { "bg-tw/20 text-violet-300" } else { "bg-yt/20 text-rose-300" })>{icon(ev_icon(&e.kind), "w-3.5 h-3.5")}</div>
                <div class="min-w-0 flex-1">
                    <div class="flex items-center gap-1.5 text-sm"><b class="truncate">{e.user}</b>{e.simulated.then(test_chip)}</div>
                    {(!compact).then(|| view! { <div class="truncate text-xs text-ink-300">{name}" · "{e.details}</div> })}
                </div>
                <span class="text-[10px] text-ink-500 tabular-nums">{fmt_time(e.ts)}</span>
            </li>
        }
    };
    move || if empty.get() {
        view! { <p class="py-4 text-center text-xs text-ink-500">"No alerts yet"</p> }.into_any()
    } else {
        view! { <ul class="space-y-1.5"><For each=move || events.get() key=|e| e.id.clone() children=row /></ul> }.into_any()
    }
}

/// Viewers over time as two stacked areas.
fn viewer_trend(height: u32) -> impl IntoView {
    let data = Memo::new(|_| st().stats.with(|s| s.trend.clone()));
    let style = format!("height:{height}px");
    move || {
        let d = data.get();
        let sum = |d: &Sample| d.twitch + d.youtube;
        let Some(peak) = d.iter().rev().max_by_key(|d| sum(d)).filter(|_| d.len() > 1) else {
            return view! { <div class="grid place-items-center text-center text-xs text-ink-300" style=style.clone()>"Fills in while you're live"</div> }.into_any();
        };
        let max = sum(peak).max(1) as f64;
        let line = |f: &dyn Fn(&Sample) -> u64| d.iter().enumerate().map(|(i, x)| format!("{:.2} {:.2}", i as f64 / (d.len() - 1) as f64 * 100.0, 100.0 - f(x) as f64 / max * 96.0)).collect::<Vec<_>>();
        let area = |top: &dyn Fn(&Sample) -> u64, base: &dyn Fn(&Sample) -> u64| {
            let mut b = line(base);
            b.reverse();
            format!("M{}L{}Z", line(top).join("L"), b.join("L"))
        };
        view! {
            <figure>
                <svg viewBox="0 0 100 100" preserveAspectRatio="none" class="w-full" style=style.clone() role="img" aria-label=format!("Viewers over the last {} minutes, peak {}", d.len(), sum(peak))>
                    <path d=area(&|d| d.twitch, &|_| 0) fill="#9146ff" fill-opacity=".75" /><path d=area(&sum, &|d| d.twitch) fill="#ff0033" fill-opacity=".7" />
                </svg>
                <figcaption class="mt-1.5 flex justify-between text-xs text-ink-300"><span>{format!("Peak {} at {}", fmt_num(sum(peak)), fmt_time(peak.m))}</span><span>{format!("{} to {}", fmt_time(d[0].m), fmt_time(d[d.len() - 1].m))}</span></figcaption>
            </figure>
        }.into_any()
    }
}

/// Shown on the dashboard until a stream starts: what is ready and what still needs a click.
fn go_live_checklist() -> impl IntoView {
    let s = st();
    let ready = Memo::new(move |_| (s.accounts.with(|a| [a.twitch.connected, a.youtube.connected]), s.obs.with(|o| o.connected)));
    let items = move || {
        let ([t, y], o) = ready.get();
        [(t, "Twitch account", "#/settings"), (y, "YouTube account", "#/settings"), (o, "OBS connection", "#/obs")]
    };
    let left = move || match items().iter().filter(|i| !i.0).count() {
        0 => "All set".to_string(),
        n => format!("{n} to do"),
    };
    card("Before you go live", view! { <span class="text-xs text-ink-300">{left}</span> }, "", view! {
        <ul class="space-y-1">{move || items().map(|(ok, label, href)| view! {
            <li class="flex items-center gap-2.5 py-1 text-sm">
                <span class=format!("grid h-5 w-5 place-items-center rounded-full {}", if ok { "bg-emerald-500/20 text-emerald-300" } else { "border border-white/20" })>{ok.then(|| icon("check", "w-3 h-3"))}</span>
                <span class=if ok { "text-ink-300" } else { "" }>{label}</span>{(!ok).then(|| view! { <a class="ml-auto text-xs font-semibold text-violet-300 hover:text-violet-200" href=href>"Connect"</a> })}</li>
        }).collect_view()}</ul>
        <a class="btn-ghost mt-3 w-full text-xs" href="#/overlays">{icon("layers", "w-4 h-4")}"Set up overlays"</a>
    })
}

fn minutes() -> Signal<Vec<Sample>> {
    Signal::derive(|| st().stats.with(|s| s.minutes.clone()))
}
fn events(limit: usize, keep: impl Fn(&Ev) -> bool + Send + Sync + 'static) -> Signal<Vec<Ev>> {
    Signal::derive(move || st().events.with(|l| l.iter().filter(|e| keep(e)).take(limit).cloned().collect()))
}

pub fn dashboard() -> impl IntoView {
    let live = Memo::new(|_| st().stats.with(|s| s.twitch.live || s.youtube.live));
    view! {
        <div class="flex h-full min-h-0 flex-col gap-4 p-4">
            <div class="grid gap-4 md:grid-cols-3">{platform_card(Twitch)}{platform_card(Youtube)}{combined_card()}</div>
            <div class="grid min-h-0 flex-1 gap-4 lg:grid-cols-[1fr_320px]">
                <div class="panel flex min-h-[320px] flex-col overflow-hidden">{chat_feed(false, true, false)}{composer(false)}</div>
                <div class="hidden min-h-0 flex-col gap-4 lg:flex">
                    {move || if live.get() { card("Viewers", (), "", viewer_trend(80)).into_any() } else { go_live_checklist().into_any() }}
                    {card("Chat activity, last 60 min", (), "", activity_bars(minutes(), move || if live.get() { 80 } else { 56 }))}
                    {card("Recent alerts", (), "min-h-0 flex-1 overflow-auto", event_list(events(30, |_| true), false))}
                </div>
            </div>
        </div>
    }
}

pub fn chat_page() -> impl IntoView {
    let important = Memo::new(|_| st().messages.with(|l| l.iter().rev().filter(|m| !m.hl.is_empty()).take(100).cloned().collect::<Vec<_>>()));
    let show = Memo::new(|_| s_bool("/layout/importantPanel"));
    let empty = Memo::new(move |_| important.with(Vec::is_empty));
    view! {
        <div class="grid h-full min-h-0 gap-4 p-4 xl:grid-cols-[1fr_340px]">
            <div class="panel flex min-h-0 flex-col overflow-hidden">{chat_feed(false, true, false)}{composer(false)}</div>
            {move || show.get().then(|| view! {
                <div class="panel hidden min-h-0 flex-col overflow-hidden xl:flex">
                    <header class="flex items-center justify-between border-b border-white/5 px-4 py-3"><h3 class="panel-title">"Important messages"</h3><span class="chip bg-violet-500/15 text-violet-200">{move || important.with(Vec::len)}</span></header>
                    <div class="min-h-0 flex-1 overflow-auto py-1">
                        <For each=move || important.get() key=row_key let:m>{message_row(m, None, false)}</For>
                        {move || empty.get().then(|| view! { <p class="p-6 text-center text-xs text-ink-500">"Mentions, mods, paid messages, keywords and watched users show up here. Configure in Settings → Notifications."</p> })}
                    </div>
                </div>
            })}
        </div>
    }
}

// ================= Alerts =================
pub fn alerts_page() -> impl IntoView {
    let f = RwSignal::new("all".to_string());
    let sounds = SOUNDS.map(|s| view! { <option value=s prop:selected=move || s_str("/alerts/sound") == s>{s}</option> }).collect_view();
    let desktop = |on: bool| {
        leptos::task::spawn_local(async move {
            if on && !notifications_allowed()
                && let Ok(p) = web_sys::Notification::request_permission()
            {
                let _ = JsFuture::from(p).await;
            }
            save("/alerts/desktop", on);
        });
    };
    let type_toggle = |(t, label): (&'static str, &'static str)| {
        let p = if ["superchat", "supersticker", "member", "giftmember"].contains(&t) { Youtube } else { Twitch };
        toggle(view! { <span class="flex items-center gap-2">{picon(p, "w-3.5 h-3.5")}{label}</span> }, "", move || s_bool(&format!("/alerts/enabled/{t}")), move |v| save(&format!("/alerts/enabled/{t}"), v))
    };
    let filter = segmented(f.into(), vec![opt("all", "All", ""), opt("twitch", picon(Twitch, "w-3.5 h-3.5"), ""), opt("youtube", picon(Youtube, "w-3.5 h-3.5"), "")], move |v| f.set(v.into()));
    view! {
        <div class="grid gap-4 p-4 lg:grid-cols-[1fr_380px]">
            {card("Alert feed", filter, "", event_list(events(200, move |e| f.with(|f| f == "all" || f == e.platform.id())), false))}
            <div class="space-y-4">
                {card("Test mode", (), "", view! {
                    <p class="mb-3 text-xs text-ink-300">"Fires clearly labelled "<span class="chip bg-amber-500/20 text-amber-300">"TEST"</span>" events. They are never counted or stored as real activity."</p>
                    <div class="flex flex-wrap gap-1.5">{EV_TYPES.map(|(t, l)| view! { <button class="btn-ghost !px-2.5 !py-1 text-xs" on:click=move |_| test_alert(t)>{l}</button> }).collect_view()}</div>
                })}
                {card("Alert types", (), "", EV_TYPES.map(type_toggle).collect_view())}
                {card("Sound & display", (), "", view! {
                    <label class="text-xs text-ink-300">"Sound"</label>
                    <div class="mt-1 mb-3 flex gap-2"><select class="input" on:change=move |e| { let v = event_target_value(&e); play(&v, s_num("/alerts/volume")); save("/alerts/sound", v) }>{sounds}</select><button class="btn-ghost" on:click=|_| play(&s_str("/alerts/sound"), s_num("/alerts/volume"))>"▶"</button></div>
                    <label class="text-xs text-ink-300">{|| format!("Volume {}%", (s_num("/alerts/volume") * 100.0).round())}</label>
                    {set_range("/alerts/volume", "w-full accent-violet-500", "0", "1", "0.05")}
                    <label class="text-xs text-ink-300">{|| format!("Duration {}s", s_num("/alerts/duration"))}</label>
                    {set_range("/alerts/duration", "w-full accent-violet-500", "2", "20", "1")}
                    <div class="mt-2 flex gap-4 text-xs text-ink-300">
                        <label class="flex items-center gap-2">"Twitch color "{set_color("/alerts/twitchColor")}</label>
                        <label class="flex items-center gap-2">"YouTube color "{set_color("/alerts/youtubeColor")}</label>
                    </div>
                    {toggle("Desktop notifications", "Windows toast notifications for alerts", || s_bool("/alerts/desktop"), desktop)}
                })}
                {card("OBS alert overlay", (), "", view! {
                    <p class="mb-2 text-xs text-ink-300">"Alert types and duration here also apply to the Alert box on stream."</p>
                    <a class="btn-ghost w-full text-xs" href="#/overlays">{icon("layers", "w-4 h-4")}"Open Overlays"</a>
                })}
            </div>
        </div>
    }
}
fn test_alert(kind: &str) {
    call("POST", "/api/test-alert", Some(json!({ "type": kind })), |_| {});
}

// ================= Analytics =================
pub fn analytics_page() -> impl IntoView {
    let s = st();
    let available = Memo::new(move |_| s.history.with(|h| h.available));
    let enabled = Memo::new(|_| s_bool("/history/enabled"));
    let [q, user, platform] = [(); 3].map(|_| RwSignal::new(String::new()));
    let rows = RwSignal::new(Vec::<Value>::new());
    let act = RwSignal::new(Vec::<Sample>::new());
    let params = move || format!("q={}&platform={}&user={}", encode(&q.get()), platform.get(), encode(&user.get()));
    let search = move || call("GET", format!("/api/history?{}", untrack(params)), None, move |r| { rows.try_set(parse_list(&r)); });
    Effect::new(move |_| {
        enabled.track();
        if available.get() {
            call("GET", "/api/history/activity?hours=24", None, move |d| {
                let one = |x: Value| Sample { m: x["t"].as_f64().unwrap_or(0.0), twitch: x["twitch"].as_u64().unwrap_or(0), youtube: x["youtube"].as_u64().unwrap_or(0) };
                act.try_set(parse_list(&d).into_iter().map(one).collect());
            });
            search();
        }
    });
    let stat = |title: &'static str, value: Signal<String>| card(title, (), "", view! { <div class="text-3xl font-bold tabular-nums">{move || value.get()}</div> });
    let legend = |class: &'static str, name: &'static str| view! { <span class="flex items-center gap-1"><i class=class />{name}</span> };
    let field = move |v: RwSignal<String>, class: &'static str, placeholder: &'static str| view! { <input class=class placeholder=placeholder prop:value=v on:input=move |e| v.set(event_target_value(&e)) on:keydown=move |e| if e.key() == "Enter" { search() } /> };
    let row = |r: Value| {
        let get = |k: &str| r[k].as_str().unwrap_or("").to_string();
        let paid = Some(get("paid")).filter(|p| !p.is_empty()).map(|p| view! { <span class="chip mr-1 bg-amber-500/15 text-amber-300">{p}</span> });
        view! { <tr class="border-t border-white/5"><td class="p-2 text-xs text-ink-500 whitespace-nowrap">{fmt_date(r["ts"].as_f64().unwrap_or(0.0), json!({}))}</td><td class="p-2">{Platform::from_id(&get("platform")).map(|p| picon(p, "w-3.5 h-3.5"))}</td><td class="p-2 font-medium">{get("user")}</td><td class="p-2 break-all">{paid}{get("text")}</td></tr> }
    };
    let stored = move || {
        if !available.get() {
            return view! { <p class="text-sm text-ink-300">"SQLite is unavailable in this runtime, so history is disabled."</p> }.into_any();
        }
        if !enabled.get() {
            return view! {
                <div class="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-white/[0.03] p-4">
                    <p class="text-sm text-ink-300">"Chat history is "<b>"off"</b>". When on, messages are saved "<b>"only on this PC"</b>" (SQLite) for search & analytics; deleted/banned messages are removed automatically."</p>
                    <button class="btn-primary" on:click=|_| save("/history/enabled", true)>"Enable history"</button>
                </div>
            }.into_any();
        }
        view! {
            <div class="mb-3"><div class="mb-1 text-xs text-ink-300">"Activity · last 24h (5 min buckets)"</div>{activity_bars(act.into(), || 90)}</div>
            <div class="mb-3 flex flex-wrap gap-2">
                {field(q, "input max-w-xs", "Search text")}
                {field(user, "input max-w-[180px]", "Username")}
                <select class="input max-w-[140px]" prop:value=platform on:change=move |e| platform.set(event_target_value(&e))><option value="">"All platforms"</option><option value="twitch">"Twitch"</option><option value="youtube">"YouTube"</option></select>
                <button class="btn-primary" on:click=move |_| search()>{icon("search", "w-4 h-4")}"Search"</button>
                <a class="btn-ghost ml-auto" href=move || format!("/api/history/export.csv?{}", params())>"Export CSV"</a>
            </div>
            <div class="max-h-[420px] overflow-auto rounded-xl border border-white/5">
                <table class="w-full text-sm"><thead class="sticky top-0 bg-ink-800 text-left text-xs text-ink-300"><tr><th class="p-2">"Time"</th><th class="p-2"></th><th class="p-2">"User"</th><th class="p-2">"Message"</th></tr></thead>
                    <tbody>{move || rows.get().into_iter().map(row).collect_view()}</tbody></table>
                {move || rows.with(Vec::is_empty).then(|| view! { <p class="p-6 text-center text-xs text-ink-500">"No results"</p> })}
            </div>
        }.into_any()
    };
    let peak = move || s.stats.with(|s| s.minutes.iter().map(|m| m.twitch + m.youtube).max().unwrap_or(0).to_string());
    view! {
        <div class="space-y-4 p-4">
            <div class="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                {stat("Messages this session", Signal::derive(move || fmt_num(s.stats.with(|s| s.total))))}
                {stat("Messages / min", Signal::derive(move || s.stats.with(|s| s.mpm.twitch + s.mpm.youtube).to_string()))}
                {stat("Peak / min (60m)", Signal::derive(peak))}
                {stat("Total reported viewers", Signal::derive(move || fmt_num(s.stats.with(|s| s.combined_viewers))))}
            </div>
            {card("Viewers while live", (), "", viewer_trend(140))}
            {card("Messages per minute, this session", view! { <span class="flex gap-3 text-xs text-ink-300">{legend("h-2 w-2 rounded-sm bg-tw", "Twitch")}{legend("h-2 w-2 rounded-sm bg-yt", "YouTube")}</span> }, "", activity_bars(minutes(), || 140))}
            {card("Chat history", move || available.get().then(|| view! { <span class="text-xs text-ink-300">{move || fmt_num(s.history.with(|h| h.count))}" stored"</span> }), "", stored)}
        </div>
    }
}

// ================= Moderation =================
pub fn moderation_page() -> impl IntoView {
    let s = st();
    let sus = Memo::new(move |_| s.messages.with(|l| l.iter().rev().filter(|m| m.sus.is_some() && !m.deleted).take(50).cloned().collect::<Vec<_>>()));
    let empty = Memo::new(move |_| sus.with(Vec::is_empty));
    let cap = |p: Platform, k: &'static str| move || if can(p, k) { view! { <span class="text-emerald-300">"✓"</span> } } else { view! { <span class="text-ink-500">"—"</span> } };
    let log = move || {
        let l = s.mod_log.get();
        if l.is_empty() {
            return view! { <p class="text-xs text-ink-500">"None yet"</p> }.into_any();
        }
        view! { <ul class="space-y-1 text-sm">{l.into_iter().take(30).map(|l| view! { <li class="flex items-center gap-2">{picon(l.platform, "w-3.5 h-3.5")}<b>{l.user}</b><span class="text-ink-300">{l.action}</span><span class="ml-auto text-xs text-ink-500">{fmt_time(l.ts)}</span></li> }).collect_view()}</ul> }.into_any()
    };
    view! {
        <div class="grid gap-4 p-4 lg:grid-cols-2">
            {card("Permissions", (), "", view! {
                <table class="w-full text-sm"><thead class="text-xs text-ink-300"><tr><th class="py-1 text-left">"Action"</th><th>{picon(Twitch, "mx-auto")}</th><th>{picon(Youtube, "mx-auto")}</th></tr></thead>
                    <tbody>{["delete", "timeout", "ban", "unban", "userInfo"].map(|k| view! { <tr class="border-t border-white/5"><td class="py-1.5 capitalize">{if k == "userInfo" { "User info" } else { k }}</td><td class="text-center">{cap(Twitch, k)}</td><td class="text-center">{cap(Youtube, k)}</td></tr> }).collect_view()}</tbody></table>
                <p class="mt-3 text-xs text-ink-500">"Actions are checked per platform before being shown. YouTube moderation is only possible while your livestream chat is active. YouTube has no VIP role; Twitch unbans are available here, YouTube unbans must be done in YouTube Studio."</p>
                <p class="mt-2 text-xs text-ink-500">"Tip: click any username in chat to open its moderation menu."</p>
            })}
            {card("Recent moderation actions (this session)", (), "", log)}
            {card(move || format!("Suspicious messages ({})", sus.with(Vec::len)), (), "lg:col-span-2", view! {
                <p class="mb-2 text-xs text-ink-500">"Heuristics: links, excessive caps, repeated characters, follower-selling spam. Review before acting – these are hints, not verdicts."</p>
                <For each=move || sus.get() key=row_key let:m>{message_row(m, None, false)}</For>
                {move || empty.get().then(|| view! { <p class="py-6 text-center text-xs text-ink-500">"Nothing suspicious right now 🎉"</p> })}
            })}
        </div>
    }
}

// ================= OBS =================
pub fn obs_page() -> impl IntoView {
    let s = st();
    let o = s.obs;
    let url = RwSignal::new(untrack(|| s_str("/obs/url")));
    let pw = RwSignal::new(String::new());
    let pw_set = Memo::new(move |_| s.security.with(|x| x.obs_password_set));
    let connected = Memo::new(move |_| o.with(|o| o.connected));
    let streaming = Memo::new(move |_| o.with(|o| o.streaming));
    let recording = Memo::new(move |_| o.with(|o| o.recording));
    let act = |action: &'static str, scene: Option<String>| {
        let run = move || call("POST", "/api/obs/action", Some(json!({ "action": action, "scene": scene, "confirm": action == "stopStream" })), |_| {});
        if action == "stopStream" {
            confirm("Stop the OBS stream?", "This ends your live broadcast on every output OBS is streaming to.", "Stop stream", run);
        } else {
            run();
        }
    };
    let connect = move |_| {
        let mut body = json!({ "url": url.get() });
        if !pw.with(String::is_empty) {
            body["password"] = pw.get().into();
        }
        call("PUT", "/api/obs/config", Some(body), move |_| {
            pw.try_set(String::new());
            call("POST", "/api/obs/connect", None, |_| refresh());
        });
    };
    let drop_rate = move || o.with(|o| o.stats.as_ref().map(|s| if s.total_frames > 0 { s.dropped_frames as f64 / s.total_frames as f64 * 100.0 } else { 0.0 }));
    let duration = move || o.with(|o| {
        let t = o.stats.as_ref().filter(|_| o.streaming).map_or("—".into(), |s| fmt_dur(s.duration_ms));
        t + if o.stats.as_ref().is_some_and(|s| s.reconnecting) { " · reconnecting" } else { "" }
    });
    let frames = move || o.with(|o| o.stats.as_ref().map(|s| format!("{} net · {} render · {} fps · CPU {}%", s.dropped_frames, s.render_skipped, s.fps, s.cpu)));
    let scene_list = Memo::new(move |_| o.with(|o| (o.scenes.clone(), o.scene.clone())));
    let scenes = move || if connected.get() {
        let (all, active) = scene_list.get();
        view! { <div class="grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-4">{all.into_iter().map(|n| {
            let class = if Some(&n) == active.as_ref() { "border-violet-400/60 bg-violet-500/15 text-white shadow-lg shadow-violet-900/30" } else { "border-white/5 bg-white/[0.03] text-ink-300 hover:bg-white/[0.06] hover:text-white" };
            view! { <button on:click={ let n = n.clone(); move |_| act("scene", Some(n.clone())) } class=format!("rounded-xl border px-3 py-4 text-sm font-medium transition {class}")>{n.clone()}</button> }
        }).collect_view()}</div> }.into_any()
    } else {
        view! { <p class="text-sm text-ink-500">"Connect to OBS to control scenes."</p> }.into_any()
    };
    let button = move |class: &'static str, label: &'static str, action: &'static str| view! { <button class=class disabled=move || !connected.get() on:click=move |_| act(action, None)>{label}</button> };
    let outputs = Memo::new(move |_| o.with(|o| o.outputs.clone()));
    view! {
        <div class="grid gap-4 p-4 lg:grid-cols-[1fr_360px]">
            <div class="space-y-4">
                <div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
                    {card("Stream", (), "", view! { <div class=move || if streaming.get() { "text-2xl font-bold text-red-400" } else { "text-2xl font-bold text-ink-300" }>{move || if streaming.get() { "● LIVE" } else { "Offline" }}</div><div class="text-xs text-ink-500">{duration}</div> })}
                    {card("Recording", (), "", view! { <div class=move || if recording.get() { "text-2xl font-bold text-rose-300" } else { "text-2xl font-bold text-ink-300" }>{move || if recording.get() { "● REC" } else { "Stopped" }}</div> })}
                    {card("Bitrate", (), "", view! { <div class="text-2xl font-bold tabular-nums">{move || if streaming.get() { fmt_num(o.with(|o| o.bitrate_kbps)) } else { "—".into() }}<span class="text-sm text-ink-300">" kb/s"</span></div> })}
                    {card("Dropped frames", (), "", view! { <div class=move || if drop_rate().is_some_and(|d| d > 1.0) { "text-2xl font-bold tabular-nums text-amber-300" } else { "text-2xl font-bold tabular-nums" }>{move || drop_rate().map_or("—".into(), |d| format!("{d:.2}%"))}</div><div class="text-xs text-ink-500">{frames}</div> })}
                </div>
                {card(move || o.with(|o| o.scene.as_ref().filter(|s| !s.is_empty()).map_or("Scenes".into(), |s| format!("Scenes · active: {s}"))), (), "", scenes)}
                {card("Controls", (), "", view! {
                    <div class="flex flex-wrap gap-2">
                        {move || if recording.get() { button("btn-danger", "■ Stop recording", "stopRecord") } else { button("btn-ghost", "● Start recording", "startRecord") }}
                        {move || if streaming.get() { button("btn-danger", "■ Stop stream…", "stopStream") } else { button("btn-primary", "▶ Start stream", "startStream") }}
                    </div>
                    <p class="mt-3 text-xs text-ink-500">"Start/Stop Stream controls OBS's main stream output. Multiple RTMP Outputs plugin targets are controlled from the plugin's own dock; Duostra never changes your OBS output configuration."</p>
                })}
                {move || Some(outputs.get()).filter(|l| !l.is_empty()).map(|l| card("OBS outputs (incl. plugin outputs when exposed)", (), "", view! {
                    <ul class="grid gap-1 text-sm sm:grid-cols-2">{l.into_iter().map(|x| view! { <li class="flex items-center gap-2 rounded-lg bg-white/[0.03] px-3 py-1.5">{status_dot(move || on_off(x.active))}<span class="truncate">{x.name}</span><span class="ml-auto text-[10px] text-ink-500">{x.kind}</span></li> }).collect_view()}</ul>
                }))}
            </div>
            <div class="space-y-4">
                {card("OBS WebSocket", view! { <span class="flex items-center gap-1.5 text-xs">{status_dot(move || o.with(|o| if o.connected { "connected".into() } else if o.error.is_some() { "error".into() } else { String::new() }))}{move || if connected.get() { "Connected" } else { "Disconnected" }}</span> }, "", view! {
                    <p class="mb-3 text-xs text-ink-300">"In OBS: "<b>"Tools → WebSocket Server Settings"</b>" → Enable, then copy the password."</p>
                    <label class="text-xs text-ink-300">"Server URL"</label><input class="input mb-2" prop:value=url on:input=move |e| url.set(event_target_value(&e)) />
                    <label class="text-xs text-ink-300">"Password "{move || pw_set.get().then(|| view! { <span class="text-emerald-300">"(saved)"</span> })}</label><input class="input mb-2" type="password" placeholder=move || if pw_set.get() { "••••••••  (leave blank to keep)" } else { "Password" } prop:value=pw on:input=move |e| pw.set(event_target_value(&e)) />
                    {toggle("Connect automatically", "", || s_bool("/obs/autoConnect"), |v| call("PUT", "/api/obs/config", Some(json!({ "autoConnect": v })), |_| refresh()))}
                    {move || o.with(|o| o.error.clone()).map(|e| view! { <p class="mb-2 text-xs text-red-300">{e}</p> })}
                    <div class="flex gap-2">{move || if connected.get() { view! { <button class="btn-ghost flex-1" on:click=|_| post("/api/obs/disconnect")>"Disconnect"</button> }.into_any() } else { view! { <button class="btn-primary flex-1" on:click=connect>"Connect"</button> }.into_any() }}</div>
                    <p class="mt-2 text-[11px] text-ink-500">"The password is stored by the local backend only and never sent back to any UI."</p>
                })}
                {dock_overlay_links()}
            </div>
        </div>
    }
}

fn dock_overlay_links() -> impl IntoView {
    let s = st();
    let dock = RwSignal::new(String::new());
    let generate = move |_| call("POST", "/api/pair", None, move |r| { dock.try_set(format!("{}/pair?code={}&next=dock", origin(), r["code"].as_str().unwrap_or(""))); });
    let rotate = |_| confirm("Regenerate overlay URL?", "The old overlay URL stops working; you will need to update the OBS browser source.", "Regenerate", || call("POST", "/api/overlay/rotate", None, |_| refresh()));
    card("OBS dock & overlay", (), "", view! {
        <p class="text-xs text-ink-300 mb-1"><b>"Dock"</b>": OBS → Docks → Custom Browser Docks. Paste this one-time link (valid 10 min); OBS remembers the pairing."</p>
        {move || if dock.with(String::is_empty) {
            view! { <button class="btn-ghost mb-3 w-full text-xs" on:click=generate>"Generate dock URL"</button> }.into_any()
        } else {
            view! { <button class="btn-ghost mb-3 w-full !justify-start truncate text-xs" on:click=move |_| copy(dock.get())>{icon("copy", "w-4 h-4")}{dock.get()}</button> }.into_any()
        }}
        <p class="text-xs text-ink-300 mb-1"><b>"Overlay"</b>": OBS → Sources → + → Browser. Read-only, contains no account tokens."</p>
        <button class="btn-ghost w-full !justify-start truncate text-xs" on:click=move |_| copy(s.overlay_url.get())>{icon("copy", "w-4 h-4")}{move || s.overlay_url.get()}</button>
        <button class="mt-2 text-[11px] text-ink-500 hover:text-ink-300" on:click=rotate>"Regenerate overlay URL"</button>
    })
}

// ================= Overlays (one OBS browser source per widget) =================
const THEMES: [(&str, &str, &str); 5] = [
    ("glass", "Glass", "See-through purple to red tint"),
    ("neon", "Neon", "Dark with glowing edges"),
    ("broadcast", "Broadcast", "Flat, sharp, TV-style"),
    ("block", "Block", "Chunky pixel edges"),
    ("minimal", "Minimal", "Text only, no boxes"),
];
struct Group {
    title: &'static str,
    hint: &'static str,
    items: &'static [(&'static str, &'static str)],
}
const OVERLAY_GROUPS: [Group; 5] = [
    Group {
        title: "Scenes",
        hint: "Full-screen, 1920 × 1080. Each one gets its own OBS scene. Your social handles appear along the bottom.",
        items: &[("scene:starting", "Countdown and live chat while people arrive."), ("scene:brb", "For breaks. Uses the scene texts."), ("scene:ending", "Thanks the people behind your recent alerts by name.")],
    },
    Group {
        title: "Alerts and events",
        hint: "Follows, subs, raids, Super Chats and more. Choose which types show, and for how long, on the Alerts page.",
        items: &[
            ("alerts", "One alert at a time. A burst waits its turn, so nobody is skipped."),
            ("feed", "The last 6 events, newest first."),
            ("supporters", "Latest follower, subscriber or member, and tip."),
            ("goal", "Counts up as people follow or sub, and keeps its progress when Duostra restarts."),
        ],
    },
    Group {
        title: "Chat",
        hint: "Twitch and YouTube chat together. Font, names and message time are in Settings → OBS.",
        items: &[("chat", "Your live chat in a box."), ("featured", "Only the message you pick with 'Show on overlay' in chat.")],
    },
    Group {
        title: "Camera and branding",
        hint: "Frames and names around you.",
        items: &[("webcam", "Put it above your camera in OBS and match its size."), ("lowerthird", "Name and tagline bar."), ("socials", "Rotates through your handles.")],
    },
    Group { title: "Stream info", hint: "Live numbers from Twitch and YouTube.", items: &[("viewers", "Viewers on each platform."), ("uptime", "Time since you went live.")] },
];

fn labelled(label: impl IntoView, control: impl IntoView) -> impl IntoView {
    view! { <label class="text-xs text-ink-300">{label}{control}</label> }
}
fn range(label: impl Fn() -> String + Send + 'static, ptr: &'static str, min: &'static str, max: &'static str, step: &'static str) -> impl IntoView {
    labelled(label, set_range(ptr, "mt-3 w-full accent-violet-500", min, max, step))
}
fn number(label: &'static str, ptr: &'static str, min: &'static str) -> impl IntoView {
    let floor: f64 = min.parse().unwrap_or(0.0);
    let set = move |v: String| save(ptr, v.parse().unwrap_or(floor).max(floor) as i64);
    labelled(label, input(In { kind: "number", class: "input mt-1", min: Some(min), max: Some("1000000"), ..Default::default() }, move || s_num(ptr).to_string(), set))
}
fn edit(id: &str) -> Option<AnyView> {
    let text = |label, ptr, max| labelled(label, set_text(ptr, Some(max)));
    let two = |v: AnyView| view! { <div class="grid gap-3 sm:grid-cols-2">{v}</div> }.into_any();
    let px = |name: &'static str, ptr: &'static str| move || format!("{name}: {}px", s_num(ptr));
    Some(match id {
        "scene:starting" => two(view! {
            {text("Starting soon text", "/widgets/scenes/starting", "60")}{text("Be right back text", "/widgets/scenes/brb", "60")}{text("Ending text", "/widgets/scenes/ending", "60")}{text("Subtitle on all scenes", "/widgets/scenes/subtitle", "60")}
            {range(|| match s_num("/widgets/scenes/countdown") { 0.0 => "Countdown: off".into(), n => format!("Countdown: {n} min") }, "/widgets/scenes/countdown", "0", "30", "1")}
            {set_toggle("Show live chat", "", "/widgets/scenes/showChat")}
        }.into_any()),
        "alerts" => view! { {set_toggle("Play the alert sound in OBS", "Leave off if OBS already captures your desktop audio, or viewers hear it twice", "/widgets/alerts/sound")}<button class="btn-ghost mt-1 text-xs" on:click=|_| test_alert("follow")>"Send a test alert"</button> }.into_any(),
        "goal" => {
            let reset = |_| confirm("Reset goal progress?", "Counted follows, subs, Super Chats and raids go back to zero. The starting number you typed stays.", "Reset", || call("POST", "/api/goals/reset", None, |_| toast("Goal progress reset", true)));
            view! {
                {two(view! {
                    {labelled("Counts", set_select("/widgets/goal/type", "input mt-1", &[("follow", "Follows"), ("sub", "Subs and members"), ("superchat", "Super Chats and cheers"), ("raid", "Raids")], |_| {}))}
                    {text("Title", "/widgets/goal/title", "40")}{number("Starting number", "/widgets/goal/start", "0")}{number("Target", "/widgets/goal/target", "1")}
                }.into_any())}
                <button class="btn-ghost mt-3 text-xs" on:click=reset>"Reset progress"</button>
            }.into_any()
        }
        "webcam" => two(view! {
            {text("Name tag (empty for none)", "/widgets/webcam/name", "30")}{range(px("Corners", "/widgets/webcam/radius"), "/widgets/webcam/radius", "0", "80", "1")}{range(px("Border", "/widgets/webcam/thickness"), "/widgets/webcam/thickness", "0", "24", "1")}
            {set_toggle("Glow", "", "/widgets/webcam/glow")}
        }.into_any()),
        "lowerthird" => two(view! { {text("Name", "/widgets/lowerthird/title", "60")}{text("Tagline", "/widgets/lowerthird/subtitle", "60")} }.into_any()),
        "socials" => view! {
            <div class="grid gap-3 sm:grid-cols-[1fr_160px]">
                {labelled("One per line", set_area("/widgets/socials/items", "input mt-1 h-20", Some("500"), "twitch.tv/yourname\nyoutube.com/@yourname"))}
                {range(|| format!("Each for {}s", s_num("/widgets/socials/seconds")), "/widgets/socials/seconds", "2", "30", "1")}
            </div>
        }.into_any(),
        _ => return None,
    })
}

/// The real overlay page in a frame, scaled to fit, showing sample activity. Runs only while on screen.
fn preview(src: impl Fn() -> String + Copy + Send + Sync + 'static, w: f64, h: f64, title: &'static str) -> impl IntoView {
    let r = NodeRef::<html::Div>::new();
    let size = RwSignal::new((0.0, 0.0));
    let seen = RwSignal::new(false);
    Effect::new(move |_| {
        let Some(el) = r.get() else { return };
        let on_size = Closure::<dyn FnMut(js_sys::Array)>::new(move |l: js_sys::Array| {
            let b = l.get(0).unchecked_into::<web_sys::ResizeObserverEntry>().content_rect();
            size.try_set((b.width(), b.height()));
        });
        let on_seen = Closure::<dyn FnMut(js_sys::Array)>::new(move |l: js_sys::Array| {
            seen.try_set(l.pop().unchecked_into::<web_sys::IntersectionObserverEntry>().is_intersecting());
        });
        let o = web_sys::IntersectionObserverInit::new();
        o.set_root_margin("150px");
        let (Ok(a), Ok(b)) = (web_sys::ResizeObserver::new(on_size.as_ref().unchecked_ref()), web_sys::IntersectionObserver::new_with_options(on_seen.as_ref().unchecked_ref(), &o)) else { return };
        a.observe(&el);
        b.observe(&el);
        let held = StoredValue::new_local((a, b, on_size, on_seen));
        on_cleanup(move || {
            held.try_with_value(|(a, b, ..)| {
                a.disconnect();
                b.disconnect();
            });
        });
    });
    let scale = Memo::new(move |_| {
        let (bw, bh) = size.get();
        (bw / w).min(bh / h).min(1.0)
    });
    let shown = Memo::new(move |_| seen.get() && scale.get() > 0.0);
    let style = move || {
        let ((bw, bh), k) = (size.get(), scale.get());
        format!("width:{w}px;height:{h}px;left:{}px;top:{}px;transform:scale({k});transform-origin:0 0;color-scheme:normal", (bw - w * k) / 2.0, (bh - h * k) / 2.0)
    };
    view! {
        <div node_ref=r class=format!("stage relative overflow-hidden rounded-t-2xl {}", if w == 1920.0 { "aspect-video" } else { "h-52" })>
            {move || shown.get().then(|| view! { <iframe src=src title=format!("{title} preview") tabindex="-1" class="pointer-events-none absolute border-0" style=style /> })}
        </div>
    }
}

fn overlay_card(id: &'static str, desc: &'static str, obs: Memo<bool>, open: RwSignal<&'static str>) -> impl IntoView {
    let s = st();
    let o = &OVERLAYS[id];
    let (name, w, h) = (o["name"].as_str().unwrap_or(""), o["w"].as_f64().unwrap_or(0.0), o["h"].as_f64().unwrap_or(0.0));
    let url = move || format!("{}&w={}", s.overlay_url.get(), id.replacen(':', "&s=", 1));
    let busy = RwSignal::new(false);
    let add = move |_| {
        busy.set(true);
        leptos::task::spawn_local(async move {
            match api("POST", "/api/obs/add-overlay", Some(json!({ "id": id }))).await {
                Ok(r) => {
                    let scene = r["scene"].as_str().unwrap_or("");
                    toast(if r["updated"] == true { format!("Already in \"{scene}\", link refreshed") } else { format!("Added to \"{scene}\" in OBS") }, true);
                }
                Err(e) => toast(e, false),
            }
            busy.try_set(false);
        });
    };
    let opened = Memo::new(move |_| open.get() == id);
    let customize = edit(id).is_some().then(|| view! { <button class="btn-ghost text-xs" aria-expanded=move || opened.get().to_string() on:click=move |_| open.set(if opened.get() { "" } else { id })>{move || if opened.get() { "Close" } else { "Customize" }}</button> });
    view! {
        <article class="panel">
            {preview(move || url() + "&demo=1", w, h, name)}
            <div class="p-4">
                <div class="flex items-baseline justify-between gap-3"><h3 class="font-semibold">{name}</h3><span class="shrink-0 text-xs tabular-nums text-ink-300">{format!("{w} × {h}")}</span></div>
                <p class="mt-0.5 text-sm text-ink-300">{desc}</p>
                <div class="mt-3 flex flex-wrap items-center gap-2">
                    {move || obs.get().then(|| view! { <button class="btn-primary text-xs" disabled=busy on:click=add>{move || if busy.get() { "Adding…" } else { "Add to OBS" }}</button> })}
                    <button class=move || if obs.get() { "btn-ghost text-xs" } else { "btn-primary text-xs" } on:click=move |_| copy(url())>{icon("copy", "w-4 h-4")}"Copy link"</button>
                    {customize}
                </div>
                {move || opened.get().then(|| view! { <div class="mt-4 border-t border-white/[0.08] pt-3">{edit(id)}</div> })}
            </div>
        </article>
    }
}

pub fn overlays_page() -> impl IntoView {
    let s = st();
    let obs = Memo::new(move |_| s.obs.with(|o| o.connected));
    let theme = Memo::new(|_| s_str("/overlay/theme"));
    let open = RwSignal::new("");
    let themes = THEMES.map(|(v, label, desc)| {
        let on = move || theme.with(|t| t == v);
        view! {
            <button role="radio" aria-checked=move || on().to_string() on:click=move |_| save("/overlay/theme", v) class=move || format!("overflow-hidden rounded-2xl border text-left transition focus-visible:outline-2 focus-visible:outline-violet-300 {}", if on() { "border-violet-400 bg-violet-500/15" } else { "border-white/[0.08] bg-ink-850 hover:border-white/25" })>
                <div class="[&>.stage]:h-36">{preview(move || format!("{}&w=chat&demo=1&clean&theme={v}", s.overlay_url.get()), 440.0, 300.0, label)}</div>
                <div class="px-3.5 py-2.5"><div class="flex items-center gap-2 text-sm font-semibold">{label}{move || on().then(|| icon("check", "w-3.5 h-3.5 text-violet-300"))}</div><div class="text-xs text-ink-300">{desc}</div></div>
            </button>
        }
    });
    view! {
        <div class="mx-auto max-w-[1500px] space-y-8 p-5">
            <section aria-labelledby="ov-theme">
                <div class="mb-3 flex flex-wrap items-end justify-between gap-3">
                    <div><h2 id="ov-theme" class="text-xl font-bold tracking-tight">"Pick a look"</h2><p class="text-sm text-ink-300">"Every overlay follows it, including the ones already in OBS."</p></div>
                    {move || theme.with(|t| t != "minimal").then(|| view! { <div class="w-56">{range(|| format!("Background strength: {}%", (s_num("/overlay/boxOpacity") * 100.0).round()), "/overlay/boxOpacity", "0", "0.95", "0.05")}</div> })}
                </div>
                <div class="grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-5" role="radiogroup" aria-labelledby="ov-theme">{themes.collect_view()}</div>
            </section>
            <div class="flex flex-wrap items-center gap-3 rounded-2xl border border-white/[0.08] bg-ink-850 px-4 py-3 text-sm">
                {status_dot(move || on_off(obs.get()))}
                {move || if obs.get() {
                    view! { <span><b>"OBS is connected."</b>" "<span class="text-ink-300">"Add to OBS puts an overlay in the scene that is live now, sized and placed. Move it wherever you like."</span></span> }.into_any()
                } else {
                    view! { <span class="flex-1"><b>"Connect OBS to add overlays with one click."</b>" "<span class="text-ink-300">"Or copy a link and paste it into a Browser source at the size shown."</span></span><a class="btn-primary text-xs" href="#/obs">"Connect OBS"</a> }.into_any()
                }}
            </div>
            {OVERLAY_GROUPS.map(|g| view! {
                <section>
                    <h2 class="text-lg font-bold tracking-tight">{g.title}</h2>
                    <p class="mb-3 text-sm text-ink-300">{g.hint}</p>
                    <div class=format!("grid items-start gap-4 md:grid-cols-2 {}", if g.title == "Scenes" { "lg:grid-cols-3" } else { "2xl:grid-cols-3" })>{g.items.iter().map(|(id, desc)| overlay_card(id, desc, obs, open)).collect_view()}</div>
                </section>
            }).collect_view()}
        </div>
    }
}

// ================= Settings =================
const TABS: [&str; 6] = ["Accounts", "Appearance", "Notifications", "OBS", "Privacy", "Advanced"];
pub fn settings_page() -> impl IntoView {
    let tab = RwSignal::new(TABS[0]);
    let body = move || {
        let v = match tab.get() {
            "Appearance" => appearance().into_any(),
            "Notifications" => notifications().into_any(),
            "OBS" => (dock_overlay_links(), overlay_settings()).into_any(),
            "Privacy" => privacy().into_any(),
            "Advanced" => advanced().into_any(),
            _ => (card("Connected accounts", (), "", view! { <div class="space-y-3">{account_row(Twitch, false)}{account_row(Youtube, false)}</div> }), credentials_form()).into_any(),
        };
        view! { <div class="space-y-4 animate-in">{v}</div> }
    };
    view! {
        <div class="mx-auto max-w-4xl p-4">
            <div class="mb-4 flex flex-wrap gap-1">{TABS.map(|t| view! { <button on:click=move |_| tab.set(t) class=move || format!("rounded-xl px-4 py-2 text-sm font-medium transition {}", if tab.get() == t { "bg-white/[0.08] text-white" } else { "text-ink-300 hover:text-white" })>{t}</button> }).collect_view()}</div>
            {body}
        </div>
    }
}

fn appearance() -> impl IntoView {
    card("Appearance", (), "", view! {
        <label class="text-xs text-ink-300">{|| format!("Chat font size · {}px", s_num("/appearance/fontSize"))}</label>
        {set_range("/appearance/fontSize", "mb-3 w-full accent-violet-500", "11", "28", "1")}
        <div class="mb-3 flex flex-wrap items-center gap-3"><span class="text-sm">"Message spacing"</span>{segmented(Signal::derive(|| s_str("/appearance/spacing")), vec![opt("compact", "Compact", ""), opt("normal", "Normal", ""), opt("cozy", "Cozy", "")], |v| save("/appearance/spacing", v))}
            <button class="btn-ghost !py-1 text-xs" on:click=|_| save_patch(json!({ "appearance": { "fontSize": 20, "spacing": "cozy" } }))>"Large text mode"</button></div>
        {set_toggle("Compact mode", "Denser layout for small monitors", "/appearance/compact")}
        {set_toggle("Show timestamps", "", "/appearance/showTimestamps")}
        {set_toggle("Show badges", "", "/appearance/showBadges")}
        {set_toggle("Right stats sidebar", "", "/layout/rightSidebar")}
        {set_toggle("Important messages panel", "", "/layout/importantPanel")}
        <div class="mt-2 flex flex-wrap gap-4 text-sm">
            <label class="flex items-center gap-2">"Twitch name color "{set_color("/appearance/twitchColor")}</label>
            <label class="flex items-center gap-2">"YouTube name color "{set_color("/appearance/youtubeColor")}</label>
        </div>
        <p class="mt-2 text-xs text-ink-500">"Twitch users' own chosen colors are used when set. Theme: dark (optimized for streaming)."</p>
    })
}

fn list_editor(label: &'static str, ptr: &'static str, placeholder: &'static str) -> impl IntoView {
    let v = RwSignal::new(String::new());
    let items = Memo::new(move |_| s_list(ptr));
    let add = move || {
        let t = v.get_untracked().trim().to_string();
        let mut l = items.get_untracked();
        if !t.is_empty() && !l.contains(&t) {
            l.push(t);
            save(ptr, l);
        }
        v.set(String::new());
    };
    let chip = move |k: String| {
        let remove = { let k = k.clone(); move |_| save(ptr, items.get_untracked().into_iter().filter(|x| *x != k).collect::<Vec<_>>()) };
        view! { <span class="chip bg-violet-500/15 text-violet-200 !py-1">{k.clone()}<button on:click=remove aria-label=format!("Remove {k}")>{icon("x", "w-3 h-3")}</button></span> }
    };
    view! {
        <div class="py-2">
            <div class="mb-1 text-sm">{label}</div>
            <div class="mb-2 flex flex-wrap gap-1.5">{move || items.get().into_iter().map(chip).collect_view()}</div>
            <div class="flex gap-2"><input class="input" prop:value=v placeholder=placeholder on:input=move |e| v.set(event_target_value(&e)) on:keydown=move |e| if e.key() == "Enter" { add() } /><button class="btn-ghost" on:click=move |_| add()>"Add"</button></div>
        </div>
    }
}

fn notifications() -> impl IntoView {
    view! {
        {card("Highlight & Important messages", (), "", view! {
            {set_toggle("Mentions of my username", "", "/highlights/mentions")}
            {set_toggle("Moderator / owner messages", "", "/highlights/mods")}
            {set_toggle("Twitch subscribers", "", "/highlights/subs")}
            {set_toggle("YouTube members", "", "/highlights/members")}
            {set_toggle("Paid messages (Super Chats, cheers)", "", "/highlights/paid")}
            {set_toggle("First-time chatters", "Not exposed by current Twitch EventSub or YouTube APIs – kept for future support", "/highlights/first")}
            {set_toggle("Sound on highlighted messages", "", "/highlights/sound")}
            {list_editor("Keywords", "/highlights/keywords", "e.g. giveaway")}
            {list_editor("Watched usernames", "/highlights/users", "username")}
        })}
        {card("Quick replies", (), "", list_editor("Shown above the message composer", "/quickReplies", "e.g. Thanks for the raid!"))}
        <p class="text-xs text-ink-500">"Alert sounds, volume, desktop notifications and per-alert toggles live on the Alerts page."</p>
    }
}

fn overlay_settings() -> impl IntoView {
    let boxed = Memo::new(|_| s_str("/overlay/chatStyle") == "box");
    let duration = || match s_num("/overlay/duration") {
        0.0 => "Message duration · forever".into(),
        n => format!("Message duration · {n}s"),
    };
    card("Overlay customization", (), "", view! {
        {set_toggle("Show chat", "", "/overlay/showChat")}
        {set_toggle("Only selected messages", "Show only messages you push with 'Show on overlay'", "/overlay/selectedOnly")}
        {set_toggle("Show alerts", "", "/overlay/showAlerts")}
        {set_toggle("Show viewer counts", "", "/overlay/showViewers")}
        {set_toggle("Show usernames", "", "/overlay/showNames")}
        {set_toggle("Show badges", "", "/overlay/showBadges")}
        <div class="grid gap-3 py-2 sm:grid-cols-2">
            {labelled("Chat style", set_select("/overlay/chatStyle", "input mt-1", &[("box", "Tinted chat box (like the pop-out)"), ("bubbles", "Floating bubbles")], |_| {}))}
            {move || boxed.get().then(|| view! {
                {range(|| format!("Box tint · {}%", (s_num("/overlay/boxOpacity") * 100.0).round()), "/overlay/boxOpacity", "0", "0.95", "0.05")}
                {labelled("Box title (empty = no header)", set_text("/overlay/boxTitle", Some("40")))}
            })}
            {labelled("Font", set_text("/overlay/font", None))}
            {range(|| format!("Font size · {}px", s_num("/overlay/fontSize")), "/overlay/fontSize", "12", "48", "1")}
            {labelled("Animation", set_select("/overlay/animation", "input mt-1", &[("slide", "Slide"), ("fade", "Fade"), ("none", "None")], |_| {}))}
            {range(duration, "/overlay/duration", "0", "120", "5")}
        </div>
        <label class="text-xs text-ink-300">"Custom CSS"</label>
        {set_area("/overlay/customCss", "input mt-1 h-28 font-mono text-xs", None, ".msg { text-shadow: 0 2px 4px #000; }  /* classes: .msg .name .alert .viewers */")}
        <p class="mt-1 text-xs text-ink-500">"Changes apply to open overlays instantly."</p>
    })
}

fn privacy() -> impl IntoView {
    let s = st();
    let clear = |_| confirm("Delete chat history?", "All locally stored chat messages will be permanently deleted.", "Delete history", || call("DELETE", "/api/history", None, |_| { refresh(); toast("History deleted", true) }));
    let unpair = |_| confirm("Unpair all devices?", "Every OBS dock and browser must be paired again. This app stays signed in.", "Unpair all", || call("POST", "/api/pair/revoke", None, |_| toast("All other devices unpaired", true)));
    let wipe = |_| confirm("Delete all local data?", "This cannot be undone. You will need to set up credentials and reconnect accounts again.", "Delete everything", || call("POST", "/api/data/delete-all", None, |_| { refresh(); toast("Local data deleted", true) }));
    let secure = move || if s.security.with(|s| s.tokens_encrypted) { "🔒 Tokens and secrets are encrypted with Windows DPAPI (desktop app)." } else { "⚠️ Running in standalone mode: tokens are stored unencrypted in your user profile. Use the desktop app for encrypted storage." };
    view! {
        {card("Chat history", (), "", view! {
            {set_toggle("Store chat history on this PC", "Off by default. Messages deleted or removed by moderation on the platform are also removed locally.", "/history/enabled")}
            <label class="text-xs text-ink-300">{|| format!("Retention · {} days", s_num("/history/retentionDays"))}</label>
            {set_range("/history/retentionDays", "w-full accent-violet-500", "1", "365", "1")}
            <div class="mt-2 flex items-center gap-2"><span class="text-xs text-ink-300">{move || fmt_num(s.history.with(|h| h.count))}" messages stored"</span>
                <button class="btn-danger ml-auto !py-1.5 text-xs" disabled=move || !s.history.with(|h| h.available) on:click=clear>"Delete history"</button></div>
        })}
        {card("Authentication security", (), "", view! {
            <p class="text-sm">{secure}</p>
            <p class="mt-2 text-xs text-ink-500">"The local server only accepts paired clients on localhost, validates Host/Origin headers, and never sends tokens to the UI or overlay."</p>
            <button class="btn-ghost mt-3 text-xs" on:click=unpair>"Unpair all docks/browsers"</button>
        })}
        {card("Delete local data", (), "", view! {
            <p class="mb-3 text-sm text-ink-300">"Disconnects both accounts (revoking tokens), deletes history, app credentials and OBS password. Settings are kept."</p>
            <button class="btn-danger" on:click=wipe>"Delete all local data"</button>
        })}
    }
}

fn advanced() -> impl IntoView {
    let s = st();
    let logs = RwSignal::new(Vec::<Value>::new());
    let load = move || call("GET", "/api/logs", None, move |l| { logs.try_set(parse_list(&l)); });
    load();
    let quota = || (4.0 * 3_600_000.0 / s_num("/youtube/minPollMs").max(1.0) * 5.0 + 480.0).round() as u64;
    let update_text = move || {
        let Some(u) = s.update.get() else { return "Updates only work in the installed desktop app.".into() };
        match u.state.as_str() {
            "dev" => "Running from source: updates are off.".into(),
            "idle" => "Not checked yet.".into(),
            "checking" => "Checking GitHub for a new version…".into(),
            "current" => "You have the latest version.".into(),
            "downloading" => format!("Downloading {}… {}%", u.version.as_deref().unwrap_or("update"), u.percent),
            "ready" => format!("{} is downloaded. Restart to install, or it installs itself within 2 days (never while live or recording).", u.version.unwrap_or_default()),
            "error" => format!("Couldn't check for updates: {}", u.error.as_deref().unwrap_or("unknown error")),
            _ => String::new(),
        }
    };
    let update_buttons = move || {
        let state = s.update.with(|u| u.as_ref().map(|u| u.state.clone()))?;
        Some(match state.as_str() {
            "dev" => return None,
            "ready" => view! { <button class="btn-primary text-xs" on:click=|_| post("/api/update/install")>"Restart to update"</button> }.into_any(),
            _ => view! { <button class="btn-ghost text-xs" disabled=state == "checking" || state == "downloading" on:click=|_| post("/api/update/check")>"Check for updates"</button> }.into_any(),
        })
    };
    let platform = move |p: Platform| {
        let x = Memo::new(move |_| s.status.with(|s| s.of(p).clone()));
        view! {
            <div class="flex items-start gap-3 border-b border-white/5 py-2 text-sm last:border-0">{picon(p, "w-4 h-4")}<div class="flex-1"><div class="flex items-center gap-2">{status_dot(move || x.with(|x| x.state.clone()))}{move || x.with(|x| x.state.clone())}{move || x.with(|x| x.error.clone()).map(|e| view! { <span class="text-red-300">"· "{e}</span> })}</div>
                {move || Some(x.with(|x| x.unavailable.join(", "))).filter(|u| !u.is_empty()).map(|u| view! { <div class="text-xs text-amber-300">"Unavailable events: "{u}</div> })}</div>
                <button class="btn-ghost !py-1 text-xs" on:click=move |_| post(format!("/api/reconnect/{}", p.id()))>"Reconnect"</button></div>
        }
    };
    let log = |l: &Value| {
        let class = match l["level"].as_str() {
            Some("error") => "text-red-300",
            Some("warn") => "text-amber-300",
            _ => "text-ink-300",
        };
        view! { <div class=class>{format!("{} [{}] {}", fmt_date(l["ts"].as_f64().unwrap_or(0.0), json!({ "timeStyle": "medium" })), l["source"].as_str().unwrap_or(""), l["msg"].as_str().unwrap_or(""))}</div> }
    };
    view! {
        {card("Updates", (), "", view! {
            <p class="text-sm">"Version "<b>{move || s.update.with(|u| u.as_ref().map_or("—".into(), |u| u.current.clone()))}</b>" · "<span class="text-ink-300">{update_text}</span></p>
            <p class="mt-1 text-xs text-ink-500">"Duostra checks GitHub Releases every 4 hours and downloads new versions in the background."</p>
            <div class="mt-3 flex gap-2">{update_buttons}</div>
        })}
        {card("API connection status", (), "", Platform::ALL.map(platform).collect_view())}
        {card("Reconnection & performance", (), "", view! {
            <label class="text-xs text-ink-300">{|| format!("Max reconnect delay · {}s", s_num("/reconnect/maxDelayMs") / 1000.0)}</label>
            {set_range("/reconnect/maxDelayMs", "w-full accent-violet-500", "5000", "120000", "5000")}
            <label class="text-xs text-ink-300">{|| format!("YouTube min chat poll interval · {}s", s_num("/youtube/minPollMs") / 1000.0)}</label>
            {set_range("/youtube/minPollMs", "w-full accent-violet-500", "3000", "30000", "1000")}
            <p class="text-xs text-ink-500">{move || format!("Estimated YouTube quota for a 4-hour stream: ~{} units (default daily quota is 10,000; each message sent costs ~50). Increase the interval for longer streams or request a quota increase from Google.", fmt_num(quota()))}</p>
        })}
        {card("Debug logs", view! { <button class="btn-ghost !py-1 text-xs" on:click=move |_| load()>"Refresh"</button> }, "", view! {
            <div class="max-h-80 overflow-auto rounded-lg bg-ink-950 p-2 font-mono text-[11px]">{move || logs.with(|l| l.iter().rev().map(log).collect_view())}{move || logs.with(Vec::is_empty).then(|| view! { <span class="text-ink-500">"No logs"</span> })}</div>
            <p class="mt-2 text-xs text-ink-500">"Logs never contain tokens or secrets."</p>
        })}
    }
}
