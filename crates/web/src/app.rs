use crate::{api::*, chat::*, pages::*, sound::play, ui::*};
use leptos::{ev, html, prelude::*, wasm_bindgen::JsCast};
use serde_json::json;
use std::time::Duration;

const NAV: [(&str, &str, &str); 8] = [
    ("dashboard", "Dashboard", "dashboard"),
    ("chat", "Unified Chat", "chat"),
    ("alerts", "Alerts", "bell"),
    ("analytics", "Analytics", "chart"),
    ("moderation", "Moderation", "shield"),
    ("obs", "OBS Controls", "video"),
    ("overlays", "Overlays", "layers"),
    ("settings", "Settings", "gear"),
];

fn hash_route() -> String {
    let h = window().location().hash().unwrap_or_default();
    let r = h.trim_start_matches('#').trim_start_matches('/');
    if r.is_empty() { "dashboard".into() } else { r.into() }
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Locked,
    Loading,
    Popout,
    Dock,
    Welcome,
    Shell,
}

pub fn app() -> impl IntoView {
    init();
    let s = st();
    let route = RwSignal::new(hash_route());
    let _ = window_event_listener(ev::hashchange, move |_| route.set(hash_route()));
    let welcomed = RwSignal::new(local("sf_welcomed").as_deref() == Some("1"));
    let screen = Memo::new(move |_| match route.get().as_str() {
        _ if s.locked.get() => Screen::Locked,
        _ if !s.ready.get() => Screen::Loading,
        "popout" => Screen::Popout,
        "dock" => Screen::Dock,
        _ if !welcomed.get() && s.accounts.with(|a| !a.twitch.connected && !a.youtube.connected) => Screen::Welcome,
        _ => Screen::Shell,
    });
    let done = move || {
        set_local("sf_welcomed", "1");
        welcomed.set(true);
    };
    move || match screen.get() {
        Screen::Locked => view! { <div class="grid h-full place-items-center text-ink-300">"🔒 This device is not paired. Reload to see instructions."</div> }.into_any(),
        Screen::Loading => view! { <div class="bg-mesh grid h-full place-items-center"><div class="h-8 w-8 animate-spin rounded-full border-2 border-violet-500 border-t-transparent" /></div> }.into_any(),
        Screen::Popout => (popout(), hosts()).into_any(),
        Screen::Dock => (dock(), alert_layer(true), hosts()).into_any(),
        Screen::Welcome => (update_banner(), welcome(done), hosts()).into_any(),
        Screen::Shell => (shell(route), alert_layer(false), hosts()).into_any(),
    }
}

fn open_popout() {
    open_window("/#/popout", "sf-popout", "width=380,height=600");
}
/// Viewer count of one platform, or a dash while it is offline.
fn viewers(p: Platform) -> String {
    st().stats.with(|s| if s.of(p).live { fmt_num(s.of(p).viewers) } else { "—".into() })
}
fn combined() -> String {
    fmt_num(st().stats.with(|s| s.combined_viewers))
}
fn platform_state(p: Platform) -> String {
    st().status.with(|s| s.of(p).state.clone())
}

// ================= main shell =================
fn shell(route: RwSignal<String>) -> impl IntoView {
    let s = st();
    let route = Memo::new(move |_| NAV.iter().find(|n| n.0 == route.get()).unwrap_or(&NAV[0]).0);
    let right = Memo::new(|_| s_bool("/layout/rightSidebar"));
    let collapsed = RwSignal::new(local("sf_nav").as_deref() == Some("1"));
    let small = Memo::new(move |_| collapsed.get() || s_bool("/appearance/compact"));
    let keys = window_event_listener(ev::keydown, |e| {
        let typing = document().active_element().is_some_and(|a| ["TEXTAREA", "INPUT"].contains(&a.tag_name().as_str()));
        if e.key() == "/" && !typing {
            e.prevent_default();
            if let Some(c) = document().get_element_by_id("composer") {
                let _ = c.unchecked_into::<web_sys::HtmlElement>().focus();
            }
        }
    });
    on_cleanup(move || keys.remove());
    let page = move || match route.get() {
        "chat" => chat_page().into_any(),
        "alerts" => alerts_page().into_any(),
        "analytics" => analytics_page().into_any(),
        "moderation" => moderation_page().into_any(),
        "obs" => obs_page().into_any(),
        "overlays" => overlays_page().into_any(),
        "settings" => settings_page().into_any(),
        _ => dashboard().into_any(),
    };
    view! {
        <div class="bg-mesh flex h-full">
            <nav class=move || format!("flex shrink-0 flex-col border-r border-white/[0.05] bg-ink-900/70 backdrop-blur {} transition-all max-md:w-[68px]", if small.get() { "w-[68px]" } else { "w-[220px]" })>
                <div class="flex items-center gap-3 px-4 py-5">
                    <img src="/favicon.png" class="h-9 w-9" alt="" />
                    {move || (!small.get()).then(|| view! { <div class="max-md:hidden"><div class="font-bold tracking-tight">"Duostra"</div><div class="text-[10px] uppercase tracking-widest text-ink-500">"Twitch × YouTube"</div></div> })}
                </div>
                <ul class="flex-1 space-y-1 px-3">
                    {NAV.map(|(id, label, ic)| view! {
                        <li><a href=format!("#/{id}") title=label class=move || format!("flex items-center gap-3 rounded-xl px-3 py-2.5 text-sm font-medium transition {}", if route.get() == id { "bg-gradient-to-r from-violet-500/20 to-transparent text-white shadow-[inset_2px_0_0_#a78bfa]" } else { "text-ink-300 hover:bg-white/[0.04] hover:text-white" })>
                            {icon(ic, "w-[18px] h-[18px] shrink-0")}{move || (!small.get()).then(|| view! { <span class="max-md:hidden">{label}</span> })}</a></li>
                    }).collect_view()}
                </ul>
                <div class="space-y-2 px-3 pb-4">
                    {conn_pills(small)}
                    <button on:click=move |_| { let c = !collapsed.get(); collapsed.set(c); set_local("sf_nav", if c { "1" } else { "0" }) } class="flex w-full items-center gap-3 rounded-xl px-3 py-2 text-xs text-ink-500 hover:text-white max-md:hidden">{icon("sidebar", "w-4 h-4")}{move || (!small.get()).then_some("Collapse")}</button>
                </div>
            </nav>
            <main class="flex min-w-0 flex-1 flex-col">
                <header class="flex h-14 shrink-0 items-center gap-3 border-b border-white/[0.05] px-5">
                    <h1 class="text-lg font-semibold">{move || NAV.iter().find(|n| n.0 == route.get()).map(|n| n.1)}</h1>
                    {move || (!s.online.get()).then(|| view! { <span class="chip bg-amber-500/15 text-amber-300"><span class="live-dot h-1.5 w-1.5 rounded-full bg-amber-400" />"Reconnecting to backend…"</span> })}
                    <div class="ml-auto flex items-center gap-2">
                        <button on:click=|_| open_popout() class="btn-ghost !py-1.5 text-xs" title="Always-on-top transparent chat over your game (Ctrl+Shift+C)">{icon("external", "w-3.5 h-3.5")}"Pop-out chat"</button>
                        {viewer_pill()}
                    </div>
                </header>
                {update_banner()}
                <div class=move || if ["dashboard", "chat"].contains(&route.get()) { "min-h-0 flex-1 overflow-hidden" } else { "min-h-0 flex-1 overflow-auto" }>{page}</div>
            </main>
            {move || right.get().then(right_sidebar)}
        </div>
    }
}

fn update_banner() -> impl IntoView {
    let busy = RwSignal::new(false);
    let ready = Memo::new(|_| st().update.get().filter(|u| u.state == "ready"));
    let install = move |_| {
        busy.set(true);
        leptos::task::spawn_local(async move {
            if api("POST", "/api/update/install", None).await.is_err() {
                busy.set(false);
            }
        });
    };
    move || {
        ready.get().map(|u| {
            let when = u.deadline.map(|d| fmt_date(d, json!({ "weekday": "short", "hour": "numeric", "minute": "2-digit" })));
            view! {
                <div role="status" class="flex shrink-0 flex-wrap items-center gap-3 border-b border-violet-400/20 bg-gradient-to-r from-violet-600/20 to-rose-600/15 px-5 py-2 text-sm">
                    {icon("external", "w-4 h-4 text-violet-300")}
                    <span><b>"Duostra "{u.version}</b>" is ready to install. "<span class="text-ink-300">"If you don't restart, it installs automatically after "{when}", but never while you're live or recording."</span></span>
                    <button class="btn-primary ml-auto !py-1.5 text-xs" disabled=busy on:click=install>{move || if busy.get() { "Restarting…" } else { "Restart to update" }}</button>
                </div>
            }
        })
    }
}

fn conn_pills(small: Memo<bool>) -> impl IntoView {
    let obs = || on_off(st().obs.with(|o| o.connected));
    let row = move |name: &'static str, ic: AnyView, state: Signal<String>| {
        let title = move || state.with(|s| format!("{name}: {}", if s.is_empty() { "disconnected" } else { s }));
        view! { <div class="flex items-center gap-2 text-xs text-ink-300" title=title>{ic}{move || (!small.get()).then(|| view! { <span class="flex-1 max-md:hidden">{name}</span> })}{status_dot(move || state.get())}</div> }
    };
    view! {
        <div class=move || if small.get() { "rounded-xl bg-white/[0.03] p-2 space-y-2" } else { "rounded-xl bg-white/[0.03] p-2 space-y-1.5" }>
            {Platform::ALL.map(|p| row(p.name(), picon(p, "w-3.5 h-3.5"), Signal::derive(move || platform_state(p)))).collect_view()}
            {row("OBS", icon("video", "w-3.5 h-3.5 text-ink-300").into_any(), Signal::derive(obs))}
        </div>
    }
}

fn viewer_pill() -> impl IntoView {
    view! {
        <div class="flex items-center gap-1 rounded-xl border border-white/[0.06] bg-ink-900/80 px-1 py-1 text-sm tabular-nums" title="Combined = sum of platform-reported viewers (not unique viewers)">
            {Platform::ALL.map(|p| view! { <span class="flex items-center gap-1.5 rounded-lg px-2 py-0.5">{picon(p, "w-3.5 h-3.5")}{move || viewers(p)}</span> }).collect_view()}
            <span class="flex items-center gap-1.5 rounded-lg bg-gradient-to-r from-violet-500/25 to-rose-500/20 px-2.5 py-0.5 font-semibold">{icon("eye", "w-3.5 h-3.5")}{combined}</span>
        </div>
    }
}

fn right_sidebar() -> impl IntoView {
    let s = st();
    let section = |title: &'static str, types: &'static [&'static str]| {
        let list = Signal::derive(move || s.events.with(|l| l.iter().filter(|e| types.contains(&e.kind.as_str())).take(4).cloned().collect::<Vec<_>>()));
        view! { <div><h4 class="panel-title mb-2">{title}</h4>{event_list(list, true)}</div> }
    };
    let obs_line = move || {
        s.obs.with(|o| {
            let live = if o.streaming { format!("LIVE · {} kb/s", fmt_num(o.bitrate_kbps)) } else { "Not streaming".into() };
            o.connected.then(|| view! { <div class="text-ink-300">{live}{o.recording.then_some(" · REC")}" · "{o.scene.clone()}</div> })
        })
    };
    view! {
        <aside class="hidden w-[300px] shrink-0 flex-col gap-4 overflow-auto border-l border-white/[0.05] bg-ink-900/50 p-4 2xl:flex">
            <div class="grid grid-cols-2 gap-2">
                {Platform::ALL.map(|p| view! {
                    <div class="rounded-xl border border-white/[0.06] bg-white/[0.03] p-3"><div class="flex items-center gap-1.5 text-[11px] text-ink-300">{picon(p, "w-3.5 h-3.5")}{p.name()}</div><div class="text-xl font-bold tabular-nums">{move || viewers(p)}</div><div class="text-[10px] text-ink-500 tabular-nums">{move || s.stats.with(|x| uptime(x.of(p), s.now.get()))}</div></div>
                }).collect_view()}
            </div>
            <div class="rounded-2xl bg-gradient-to-br from-violet-600/25 via-fuchsia-600/10 to-rose-600/20 p-4 border border-white/[0.06]">
                <div class="text-[11px] uppercase tracking-widest text-ink-300">"Combined viewers"</div>
                <div class="text-3xl font-bold tabular-nums">{combined}</div>
                <div class="text-[10px] text-ink-300">"sum of platform counts · not unique"</div>
            </div>
            {section("Recent followers", &["follow"])}
            {section("Recent subscribers", &["sub", "gift", "member", "giftmember"])}
            {section("Recent Super Chats & cheers", &["superchat", "supersticker", "cheer"])}
            <div class="mt-auto rounded-xl bg-white/[0.03] p-3 text-xs">
                <div class="mb-1 flex items-center gap-2 font-medium">{icon("video", "w-3.5 h-3.5")}"OBS "{status_dot(move || on_off(s.obs.with(|o| o.connected)))}<span class="text-ink-300">{move || if s.obs.with(|o| o.connected) { "connected" } else { "not connected" }}</span></div>
                {obs_line}
            </div>
        </aside>
    }
}

// ================= OBS dock (narrow layout) =================
fn dock() -> impl IntoView {
    let sound = RwSignal::new(local("sf_dock_sound").as_deref() == Some("1"));
    let flip = move |_| {
        let on = !sound.get();
        sound.set(on);
        set_local("sf_dock_sound", if on { "1" } else { "0" });
    };
    view! {
        <div class="flex h-full flex-col bg-ink-950">
            <header class="flex items-center gap-2 border-b border-white/[0.05] px-2 py-1.5 text-xs tabular-nums">
                {Platform::ALL.map(|p| view! { <span class="flex items-center gap-1">{picon(p, "w-3.5 h-3.5")}{status_dot(move || platform_state(p))}{move || viewers(p)}</span> }).collect_view()}
                <span class="flex items-center gap-1 font-semibold" title="Sum of platform counts">{icon("eye", "w-3.5 h-3.5")}{combined}</span>
                <button class=move || if sound.get() { "ml-auto rounded p-1 text-violet-300" } else { "ml-auto rounded p-1 text-ink-500" } title="Alert sounds in this dock" on:click=flip>{icon("bell", "w-3.5 h-3.5")}</button>
            </header>
            <div class="min-h-0 flex-1">{chat_feed(true, true, false)}</div>
            {composer(true)}
        </div>
    }
}

// ================= aero pop-out chat (transparent, rounded, always on top in the desktop app) =================
const SIZES: [(i32, i32); 3] = [(340, 480), (380, 600), (460, 760)];
fn popout() -> impl IntoView {
    let alpha = RwSignal::new(local("sf_pop_alpha").and_then(|a| a.parse::<f64>().ok()).filter(|a| *a > 0.0).unwrap_or(0.55));
    let show = RwSignal::new(local("sf_pop_composer").as_deref() != Some("0"));
    let size = StoredValue::new(1usize);
    for e in [document().document_element(), document().body().map(Into::into)].into_iter().flatten() {
        let _ = e.unchecked_into::<web_sys::HtmlElement>().style().set_property("background", "transparent");
    }
    document().set_title("Duostra Chat");
    let range = NodeRef::<html::Input>::new();
    let set_alpha = move |e| {
        let v = event_target_value(&e);
        alpha.set(v.parse().unwrap_or(0.55));
        set_local("sf_pop_alpha", &v);
    };
    let flip = move |_| {
        let on = !show.get();
        show.set(on);
        set_local("sf_pop_composer", if on { "1" } else { "0" });
    };
    let cycle = move |_| {
        size.update_value(|n| *n = (*n + 1) % SIZES.len());
        let (w, h) = SIZES[size.get_value()];
        let _ = window().resize_to(w, h);
    };
    let tint = move || {
        let a = alpha.get();
        format!("background:linear-gradient(160deg, rgba(145,70,255,{}), rgba(11,11,15,{a}) 40%, rgba(255,0,51,{}))", a * 0.25, a * 0.18)
    };
    view! {
        <div class="h-full p-1.5">
            <div class="group/pop flex h-full flex-col overflow-hidden rounded-[22px] border border-white/15 shadow-2xl backdrop-blur-xl" style=tint>
                <header class="flex items-center gap-2 px-3 py-2 text-xs tabular-nums" style="-webkit-app-region:drag;app-region:drag">
                    <img src="/favicon.png" class="h-4 w-4" alt="" />
                    {Platform::ALL.map(|p| view! { <span class="flex items-center gap-1">{picon(p, "w-3.5 h-3.5")}{move || viewers(p)}</span> }).collect_view()}
                    <span class="flex items-center gap-1 font-semibold">{icon("eye", "w-3.5 h-3.5")}{combined}</span>
                    <div class="ml-auto flex items-center gap-1 opacity-0 transition group-hover/pop:opacity-100" style="-webkit-app-region:no-drag;app-region:no-drag">
                        <input node_ref=range type="range" min="0.1" max="0.95" step="0.05" prop:value=alpha.get_untracked().to_string() on:input=set_alpha title="Background opacity" class="w-16 accent-violet-400" />
                        <button class="rounded-full p-1 hover:bg-white/10" title="Toggle composer" on:click=flip>{icon("send", "w-3 h-3")}</button>
                        <button class="rounded-full p-1 hover:bg-white/10" title="Resize" on:click=cycle>{icon("sidebar", "w-3 h-3")}</button>
                        <button class="rounded-full p-1 hover:bg-red-500/40" title="Close" on:click=|_| { let _ = window().close(); }>{icon("x", "w-3 h-3")}</button>
                    </div>
                </header>
                <div class="min-h-0 flex-1 [text-shadow:0_1px_2px_rgba(0,0,0,.7)]">{chat_feed(true, false, true)}</div>
                {move || show.get().then(|| view! { <div class="[&>div]:!bg-transparent [&>div]:!border-white/10">{composer(true)}</div> })}
            </div>
        </div>
    }
}

// ================= alerts: toasts, sounds, desktop notifications =================
fn alert_layer(dock: bool) -> impl IntoView {
    let list = RwSignal::new(Vec::<Ev>::new());
    on_server(move |kind, data| {
        let volume = untrack(|| s_num("/alerts/volume"));
        if kind == "event" {
            let Some(e) = parse_list::<Ev>(&json!([data])).pop() else { return };
            let a = untrack(|| setting("/alerts"));
            if a["enabled"][&e.kind] != true {
                return;
            }
            let id = e.id.clone();
            list.update(|l| {
                let extra = l.len().saturating_sub(2);
                l.drain(..extra);
                l.push(e.clone());
            });
            let secs = a["duration"].as_f64().unwrap_or(6.0);
            set_timeout(move || { list.try_update(|l| l.retain(|x| x.id != id)); }, Duration::from_millis((secs * 1000.0) as u64));
            if !dock || local("sf_dock_sound").as_deref() == Some("1") {
                play(a["sound"].as_str().unwrap_or("chime"), volume);
            }
            if !dock && a["desktop"] == true && document().hidden() && notifications_allowed() {
                let o = web_sys::NotificationOptions::new();
                o.set_body(&e.details);
                o.set_silent(Some(true));
                o.set_icon("/favicon.png");
                let _ = web_sys::Notification::new_with_options(&format!("{}{}", if e.simulated { "[TEST] " } else { "" }, e.user), &o);
            }
        } else if kind == "chat" && !dock && untrack(|| s_bool("/highlights/sound")) {
            let hl: Vec<String> = parse_list(&data["hl"]);
            if hl.iter().any(|h| h != "mod") {
                play("pop", volume * 0.6);
            }
        }
    });
    let row = |e: Ev| {
        let ptr = if e.platform == Twitch { "/alerts/twitchColor" } else { "/alerts/youtubeColor" };
        view! {
            <div class="animate-in pointer-events-auto overflow-hidden rounded-2xl border border-white/10 bg-ink-800/95 shadow-2xl backdrop-blur" style=move || format!("box-shadow:0 10px 40px -10px {}88", s_str(ptr))>
                <div class="h-1" style=move || format!("background:{}", s_str(ptr)) />
                <div class="flex items-center gap-3 p-3">
                    <div class="grid h-9 w-9 shrink-0 place-items-center rounded-xl" style=move || format!("background:{}33", s_str(ptr))>{icon(ev_icon(&e.kind), "w-4 h-4")}</div>
                    <div class="min-w-0 flex-1">
                        <div class="flex items-center gap-1.5 text-sm">{picon(e.platform, "w-3.5 h-3.5")}<b class="truncate">{e.user}</b>{e.simulated.then(test_chip)}</div>
                        <div class="truncate text-xs text-ink-300">{e.details}</div>
                    </div>
                </div>
            </div>
        }
    };
    view! {
        <div class=format!("pointer-events-none fixed z-40 flex flex-col gap-2 {}", if dock { "left-2 right-2 top-10" } else { "right-5 top-16 w-80" })>
            <For each=move || list.get() key=|e| e.id.clone() children=row />
        </div>
    }
}
