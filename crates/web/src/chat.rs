use crate::{api::*, ui::*};
use leptos::{ev, html, prelude::*};
use serde_json::{Value, json};
use std::sync::Arc;

fn hl_label(h: &str) -> &str {
    match h {
        "mention" => "Mention",
        "mod" => "Mod",
        "sub" => "Sub",
        "member" => "Member",
        "keyword" => "Keyword",
        "first" => "First chat",
        "user" => "Watched user",
        h => h,
    }
}

// ---------------- message row ----------------
#[derive(Clone, Copy, PartialEq)]
pub enum Quick {
    Mute,
    Kick,
    Ban,
}
type Row = Arc<Msg>;

pub fn message_row(m: Row, menu: Option<ModMenu>, quick: bool) -> impl IntoView {
    let look = Memo::new(|_| setting("/appearance"));
    move || {
        let m = m.clone();
        let a = look.get();
        let color = m.user.color.clone().unwrap_or_else(|| a[if m.platform == Twitch { "twitchColor" } else { "youtubeColor" }].as_str().unwrap_or("").into());
        let pad = match a["spacing"].as_str() {
            _ if a["compact"] == true => "py-0.5",
            Some("compact") => "py-0.5",
            Some("cozy") => "py-2",
            _ => "py-1",
        };
        let paid = match (&m.paid, m.platform) {
            (Some(_), Youtube) => "bg-gradient-to-r from-yt/20 to-transparent border-l-2 border-yt my-1 py-2",
            (Some(_), Twitch) => "bg-gradient-to-r from-tw/25 to-transparent border-l-2 border-tw my-1 py-2",
            _ => "",
        };
        let hl = if !m.hl.is_empty() && m.paid.is_none() { "bg-violet-500/[0.07] border-l-2 border-violet-400/70" } else { "" };
        let own = if m.highlighted { "bg-tw/15 border-l-2 border-tw" } else { "" };
        let gone = if m.deleted { "opacity-40" } else { "" };
        let badge = |b: &Badge| match &b.url {
            Some(u) => view! { <img src=u.clone() alt=b.title.clone() title=b.title.clone() class="mr-1 inline h-[1.1em] w-[1.1em] -mt-0.5" /> }.into_any(),
            None => {
                let style = match b.id.as_str() {
                    "moderator" => "bg-emerald-500/20 text-emerald-300",
                    "owner" => "bg-amber-500/20 text-amber-300",
                    "member" => "bg-sky-500/20 text-sky-300",
                    "verified" => "bg-white/10 text-ink-100",
                    "vip" => "bg-pink-500/20 text-pink-300",
                    _ => "bg-white/10 text-ink-300",
                };
                view! { <span title=b.title.clone() class=format!("chip mr-1 !py-0 !text-[0.65em] uppercase {style}")>{b.title.clone()}</span> }.into_any()
            }
        };
        let part = |p: &Part| match p.t.as_str() {
            "emote" => view! { <img src=p.url.clone() alt=p.alt.clone() title=p.alt.clone() loading="lazy" class="inline h-[1.75em] align-middle mx-0.5" /> }.into_any(),
            "mention" => view! { <span class="rounded bg-violet-500/20 px-1 text-violet-200">{p.v.clone()}</span> }.into_any(),
            _ => view! { <span>{p.v.clone()}</span> }.into_any(),
        };
        let open = {
            let m = m.clone();
            move |e: ev::MouseEvent| {
                if let Some(menu) = menu {
                    menu.open(m.clone(), &event_target::<web_sys::Element>(&e));
                }
            }
        };
        let actions = menu.map(|menu| if quick {
            let m = m.clone();
            view! {
                <span class="absolute right-1 top-1 hidden gap-1 group-hover:flex">
                    {[(Quick::Mute, "Mute 10m", "Mute 10m", "bg-amber-500/25 text-amber-200"), (Quick::Kick, "Kick", "Short timeout – removes their messages", "bg-sky-500/25 text-sky-200"), (Quick::Ban, "Ban", "Ban", "bg-red-500/30 text-red-200")].map(|(k, label, title, cls)| {
                        let m = m.clone();
                        let p = m.platform;
                        let need = if k == Quick::Ban { "ban" } else { "timeout" };
                        view! { <button disabled=move || !can(p, need) on:click={ let m = m.clone(); move |_| menu.quick(&m, k) } title=title class=format!("rounded-full px-2 py-0.5 text-[11px] font-semibold backdrop-blur disabled:opacity-30 {cls}")>{label}</button> }
                    }).collect_view()}
                    <button on:click=open.clone() class="rounded-full bg-white/10 px-1.5" aria-label="More actions">{icon("dots", "w-3 h-3")}</button>
                </span>
            }.into_any()
        } else {
            view! { <button on:click=open.clone() class="absolute right-1 top-1 hidden rounded-md bg-ink-700 p-1 text-ink-300 hover:text-white group-hover:block" aria-label="Message actions">{icon("dots", "w-3.5 h-3.5")}</button> }.into_any()
        });
        view! {
            <div class=format!("group relative mx-2 my-px rounded-lg px-2 {pad} leading-snug transition-colors hover:bg-white/[0.035] {paid} {hl} {own} {gone}") style=format!("font-size:{}px", a["fontSize"].as_f64().unwrap_or(14.0))>
                {m.reply.as_ref().map(|r| view! { <div class="mb-0.5 truncate text-[0.8em] text-ink-300 pl-5">"↳ replying to "<b>"@"{r.user.clone()}</b>": "{r.text.clone()}</div> })}
                {m.paid.as_ref().map(|p| view! { <div class="mb-1 flex items-center gap-2 text-[0.8em] font-semibold">{icon("star", "w-3.5 h-3.5 text-amber-300")}<span class="text-amber-200">{p.amount.clone()}</span></div> })}
                <span class="align-middle">
                    {(a["showTimestamps"] != false).then(|| view! { <span class="mr-1.5 text-[0.75em] tabular-nums text-ink-500">{fmt_time(m.ts)}</span> })}
                    {picon(m.platform, "mr-1.5 inline w-[1.05em] h-[1.05em] -mt-0.5")}
                    {(a["showBadges"] != false).then(|| m.user.badges.iter().map(badge).collect_view())}
                    <button class="font-semibold hover:underline" style=format!("color:{color}") on:click=open>{m.user.name.clone()}</button>
                    <span class="text-ink-500">": "</span>
                </span>
                <span class=if m.deleted { "break-words line-through" } else { "break-words" }>
                    {if m.deleted && m.parts.is_empty() { view! { <i>"message deleted"</i> }.into_any() } else { m.parts.iter().map(part).collect_view().into_any() }}
                </span>
                {(!m.hl.is_empty() || m.sus.is_some()).then(|| view! {
                    <span class="ml-2 inline-flex gap-1 align-middle">
                        {m.hl.iter().filter(|h| *h != "paid").map(|h| view! { <span class="chip bg-violet-500/15 text-violet-200 !text-[0.65em]">{hl_label(h).to_string()}</span> }).collect_view()}
                        {m.sus.clone().map(|s| view! { <span class="chip bg-amber-500/15 text-amber-300 !text-[0.65em]" title="Suspicious message heuristic">{icon("warn", "w-3 h-3")}{s}</span> })}
                    </span>
                })}
                {actions}
            </div>
        }
    }
}
pub fn row_key(m: &Row) -> (Platform, String, bool) {
    (m.platform, m.id.clone(), m.deleted)
}

// ---------------- moderation menu ----------------
pub fn can(p: Platform, action: &str) -> bool {
    st().accounts.with(|a| a.of(p).capabilities.get(action) == Some(&true))
}
#[derive(Clone, Copy)]
pub struct ModMenu {
    menu: RwSignal<Option<(Row, f64, f64)>>,
    info: RwSignal<Option<(Platform, Value)>>,
}
impl ModMenu {
    pub fn new() -> Self {
        ModMenu { menu: RwSignal::new(None), info: RwSignal::new(None) }
    }
    fn open(self, m: Row, el: &web_sys::Element) {
        let r = el.get_bounding_client_rect();
        let size = |v: Result<leptos::wasm_bindgen::JsValue, _>| v.ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
        self.menu.set(Some((m, r.left().min(size(window().inner_width()) - 230.0), (r.bottom() + 4.0).min(size(window().inner_height()) - 320.0))));
    }
    /// No platform has a kick API: kick = shortest practical timeout (purges messages).
    fn quick(self, m: &Row, k: Quick) {
        match k {
            Quick::Ban => act(m, "ban", None),
            Quick::Mute => act(m, "timeout", Some(600)),
            Quick::Kick => act(m, "timeout", Some(if m.platform == Twitch { 1 } else { 10 })),
        }
    }
    pub fn view(self) -> impl IntoView {
        let close = move || self.menu.set(None);
        let item = "flex w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left text-sm hover:bg-white/[0.06] disabled:opacity-30";
        view! {
            {move || self.menu.get().map(|(m, x, y)| {
                let p = m.platform;
                let run = {
                    let m = m.clone();
                    move |action: &'static str, secs: Option<u32>| { let m = m.clone(); move |_: ev::MouseEvent| { close(); act(&m, action, secs) } }
                };
                let (id, uid, name) = (m.id.clone(), m.user.id.clone().unwrap_or_default(), m.user.name.clone());
                let info = move |_| { close(); call("GET", format!("/api/user/{}/{}", p.id(), encode(&uid)), None, move |v| self.info.set(Some((p, v)))) };
                let watch = move |_| {
                    close();
                    let mut l = s_list("/highlights/users");
                    if l.contains(&name) { l.retain(|n| *n != name) } else { l.push(name.clone()) }
                    save("/highlights/users", l);
                    toast(format!("Watch list updated for {name}"), true);
                };
                let feature = move |_| { close(); call("POST", "/api/feature", Some(json!({ "id": id })), |_| toast("Shown on overlay", true)) };
                view! {
                    <div class="fixed inset-0 z-40" on:mousedown=move |_| close()>
                        <div class="panel absolute w-56 p-1.5 animate-in" style=format!("left:{x}px;top:{y}px") on:mousedown=|e| e.stop_propagation()>
                            <div class="flex items-center gap-2 px-3 py-1.5 text-xs text-ink-300">{picon(p, "w-3.5 h-3.5")}<b class="text-white truncate">{m.user.name.clone()}</b></div>
                            <button class=item disabled=!can(p, "userInfo") on:click=info>{icon("users", "w-4 h-4")}"User info"</button>
                            <button class=item on:click=watch>{icon("star", "w-4 h-4")}"Toggle highlight user"</button>
                            <button class=item on:click=feature>{icon("pin", "w-4 h-4")}"Show on overlay"</button>
                            <div class="my-1 h-px bg-white/5" />
                            <button class=item disabled=!can(p, "delete") || m.deleted on:click=run("delete", None)>{icon("x", "w-4 h-4")}"Delete message"</button>
                            {[(60, "Timeout 1m"), (600, "Timeout 10m"), (3600, "Timeout 1h")].map(|(d, l)| view! { <button class=item disabled=!can(p, "timeout") on:click=run("timeout", Some(d))>{icon("clock", "w-4 h-4")}{l}</button> }).collect_view()}
                            <button class=format!("{item} text-red-300") disabled=!can(p, "ban") on:click=run("ban", None)>{icon("shield", "w-4 h-4")}"Ban permanently…"</button>
                            {(!can(p, "delete")).then(|| view! { <p class="px-3 py-1 text-[11px] text-ink-500">{if p == Youtube { "YouTube moderation needs an active livestream chat." } else { "Missing moderation permission – reconnect Twitch." }}</p> })}
                        </div>
                    </div>
                }
            })}
            {move || self.info.get().map(|(p, i)| {
                let s = |k: &str| i[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
                modal("User info".into(), move || self.info.set(None), view! {
                    <div class="flex gap-4">
                        {s("avatar").map(|u| view! { <img src=u class="h-16 w-16 rounded-full" alt="" /> })}
                        <div class="text-sm space-y-1 min-w-0">
                            <div class="flex items-center gap-2 text-base font-semibold">{picon(p, "w-4 h-4")}{s("name")}</div>
                            {s("created").map(|c| view! { <div class="text-ink-300">"Account created "{fmt_date(js_sys::Date::parse(&c), json!({ "year": "numeric", "month": "numeric", "day": "numeric" }))}</div> })}
                            {s("subscribers").map(|n| view! { <div class="text-ink-300">"Subscribers: "{n}</div> })}
                            {s("description").map(|d| view! { <p class="text-ink-300 line-clamp-4">{d}</p> })}
                            <a href=s("url") target="_blank" rel="noreferrer" class="inline-flex items-center gap-1 text-violet-300 hover:underline">"Open channel "{icon("external", "w-3 h-3")}</a>
                        </div>
                    </div>
                })
            })}
        }
    }
}

fn act(m: &Row, action: &'static str, secs: Option<u32>) {
    let (p, id, user, name) = (m.platform, m.id.clone(), m.user.id.clone(), m.user.name.clone());
    let who = name.clone();
    let run = move || {
        let (id, user, name) = (id.clone(), user.clone(), name.clone());
        leptos::task::spawn_local(async move {
            let body = json!({ "platform": p.id(), "action": action, "messageId": id, "userId": user, "confirm": action == "ban", "duration": secs });
            match api("POST", "/api/mod", Some(body)).await {
                Ok(_) => {
                    toast(format!("{action} → {name}"), true);
                    let action = secs.map_or(action.to_string(), |s| format!("{action} {s}s"));
                    st().mod_log.update(|l| l.insert(0, ModEntry { ts: now(), platform: p, action, user: name }));
                }
                Err(e) => toast(format!("Moderation failed: {e}"), false),
            }
        });
    };
    if action == "ban" {
        confirm(format!("Ban {who}?"), format!("This permanently bans {who} from your {} chat.", p.name()), "Ban permanently", run);
    } else {
        run();
    }
}

// ---------------- chat feed ----------------
pub fn chat_feed(compact: bool, toolbar: bool, quick: bool) -> impl IntoView {
    let s = st();
    let filter = RwSignal::new("all".to_string());
    let q = RwSignal::new(String::new());
    let at_bottom = RwSignal::new(true);
    let paused = RwSignal::new(false);
    let seen = RwSignal::new(0usize);
    let scroller = NodeRef::<html::Div>::new();
    let menu = ModMenu::new();
    let list = Memo::new(move |_| {
        let (f, ql) = (filter.get(), q.get().trim().to_lowercase());
        s.messages.with(|l| l.iter().filter(|m| (f == "all" || m.platform.id() == f) && (ql.is_empty() || m.text.to_lowercase().contains(&ql) || m.user.name.to_lowercase().contains(&ql))).cloned().collect::<Vec<_>>())
    });
    let len = Memo::new(move |_| list.with(Vec::len));
    let count = move |p: Platform| s.messages.with(|l| l.iter().filter(|m| m.platform == p).count());
    let unseen = move || len.get().saturating_sub(seen.get());
    let to_end = move |smooth: bool| {
        if let Some(e) = scroller.get_untracked() {
            let o = web_sys::ScrollToOptions::new();
            o.set_top(e.scroll_height() as f64);
            o.set_behavior(if smooth { web_sys::ScrollBehavior::Smooth } else { web_sys::ScrollBehavior::Instant });
            e.scroll_to_with_scroll_to_options(&o);
        }
    };
    // Follow new messages while at the bottom and not paused.
    Effect::new(move |_| {
        list.track();
        scroller.track();
        if at_bottom.get_untracked() && !paused.get_untracked() {
            seen.set(len.get_untracked());
            to_end(false);
            request_animation_frame(move || to_end(false)); // again once the new rows are laid out
        }
    });
    let on_scroll = move |_| {
        if let Some(e) = scroller.get_untracked() {
            let bottom = e.scroll_height() - e.scroll_top() - e.client_height() <= 60;
            at_bottom.set(bottom);
            if bottom && !paused.get_untracked() {
                seen.set(len.get_untracked());
            }
        }
    };
    let jump = move || {
        paused.set(false);
        to_end(true);
    };
    let keys = window_event_listener(ev::keydown, move |e| {
        if e.ctrl_key()
            && let Some(f) = match e.key().as_str() { "1" => Some("all"), "2" => Some("twitch"), "3" => Some("youtube"), _ => None }
        {
            e.prevent_default();
            filter.set(f.into());
        }
    });
    on_cleanup(move || keys.remove());
    let tab = move |p: Platform, name: &'static str| view! { {picon(p, "w-3.5 h-3.5")}{(!compact).then_some(name)}<span class="text-ink-500 tabular-nums">{move || count(p)}</span> };
    let empty = Memo::new(move |_| len.get() == 0);

    view! {
        <div class="flex h-full min-h-0 flex-col">
            <div class=format!("flex flex-wrap items-center gap-2 {} border-b border-white/[0.05]", if compact { "px-2 py-1.5" } else { "px-3 py-2.5" })>
                {segmented(filter.into(), vec![opt("all", "ALL CHAT", "Ctrl+1"), opt("twitch", tab(Twitch, "TWITCH"), "Ctrl+2"), opt("youtube", tab(Youtube, "YOUTUBE"), "Ctrl+3")], move |v| filter.set(v.into()))}
                {toolbar.then(|| view! {
                    <div class="relative ml-auto min-w-0 flex-1 max-w-56">
                        {icon("search", "absolute left-2.5 top-2 w-3.5 h-3.5 text-ink-500")}
                        <input prop:value=q on:input=move |e| q.set(event_target_value(&e)) placeholder="Search chat" class="input !py-1.5 !pl-8 text-xs" />
                    </div>
                    <button title=move || if paused.get() { "Resume auto-scroll" } else { "Pause auto-scroll" } on:click=move |_| if paused.get() { jump() } else { paused.set(true) } class=move || format!("btn-ghost !px-2 !py-1.5 {}", if paused.get() { "!text-amber-300" } else { "" })>
                        {move || icon(if paused.get() { "down" } else { "pause" }, "w-3.5 h-3.5")}
                    </button>
                })}
            </div>
            <div class="relative min-h-0 flex-1">
                {move || if empty.get() { empty_chat(move || !q.get().is_empty() || filter.get() != "all").into_any() } else {
                    view! { <div node_ref=scroller on:scroll=on_scroll class="h-full overflow-y-auto"><For each=move || list.get() key=row_key let:m>{message_row(m, Some(menu), quick)}</For></div> }.into_any()
                }}
                {move || (!empty.get() && (unseen() > 0 || paused.get())).then(|| view! {
                    <button on:click=move |_| jump() class="absolute bottom-3 left-1/2 -translate-x-1/2 btn-primary !py-1.5 !text-xs animate-in shadow-xl">
                        {icon("down", "w-3.5 h-3.5")}{if paused.get() { "Paused · " } else { "" }}{match unseen() { 0 => "Jump to newest".into(), n => format!("{n} new") }}
                    </button>
                })}
            </div>
            {menu.view()}
        </div>
    }
}

fn empty_chat(filtered: impl Fn() -> bool + Copy + Send + Sync + 'static) -> impl IntoView {
    let s = st();
    view! {
        <div class="grid h-full place-items-center p-6 text-center">
            <div class="max-w-xs">
                <div class="mx-auto mb-3 grid h-12 w-12 place-items-center rounded-2xl bg-white/[0.04]">{icon("chat", "w-6 h-6 text-ink-500")}</div>
                <p class="text-sm font-medium">{move || if filtered() { "No messages match" } else { "Waiting for chat…" }}</p>
                {move || (!filtered()).then(|| view! { <p class="mt-1 text-xs text-ink-300">{
                    if s.accounts.with(|a| !a.twitch.connected && !a.youtube.connected) { "Connect Twitch or YouTube in Settings → Accounts.".to_string() }
                    else { s.status.with(|st| st.youtube.note.clone()).unwrap_or_else(|| "Messages from Twitch and YouTube appear here in real time.".into()) }
                }</p> })}
            </div>
        </div>
    }
}

// ---------------- composer ----------------
#[derive(Clone, PartialEq)]
struct Sent {
    id: String,
    text: String,
    results: Option<Vec<(String, Result<(), String>)>>, // None while sending
}

pub fn composer(compact: bool) -> impl IntoView {
    let s = st();
    let target = RwSignal::new(local("sf_target").filter(|t| t == "twitch" || t == "youtube").unwrap_or_else(|| "both".into()));
    let text = RwSignal::new(String::new());
    let sent = RwSignal::new(Vec::<Sent>::new());
    let busy = RwSignal::new(false);
    let area = NodeRef::<html::Textarea>::new();
    let connected = move |p: Platform| s.accounts.with(|a| a.of(p).connected);
    let targets = move || match Platform::from_id(&target.get()) {
        Some(p) => vec![p],
        None => Platform::ALL.into_iter().filter(|p| connected(*p)).collect(),
    };
    let limit = move || targets().into_iter().map(|p| s.limits.with(|l| *l.of(p) as usize)).min();
    // platforms don't support newlines; Shift+Enter lines are joined
    let clean = Memo::new(move |_| text.get().lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "));
    let len = move || clean.with(|c| c.encode_utf16().count());
    let over = move || limit().is_some_and(|l| len() > l);
    let ok = move || len() > 0 && !over() && !busy.get() && !targets().is_empty() && targets().into_iter().all(connected);

    let send = move |msg: String, to: String| async move {
        let id: String = window().crypto().map(|c| c.random_uuid()).unwrap_or_default();
        sent.update(|l| {
            l.insert(0, Sent { id: id.clone(), text: msg.clone(), results: None });
            l.truncate(5);
        });
        let r = api("POST", "/api/send", Some(json!({ "text": msg, "target": to, "clientId": id }))).await;
        let delivered = r.is_ok();
        let results = match r {
            Ok(v) => v["results"].as_object().into_iter().flatten().map(|(p, r)| (p.clone(), if r["ok"] == true { Ok(()) } else { Err(r["error"].as_str().unwrap_or("Failed").to_string()) })).collect(),
            Err(e) => vec![("error".to_string(), Err(e))],
        };
        sent.update(|l| l.iter_mut().filter(|x| x.id == id).for_each(|x| x.results = Some(results.clone())));
        delivered
    };
    let submit = move || {
        if !untrack(ok) {
            return;
        }
        busy.set(true);
        let t = untrack(targets);
        let to = if t.len() == 1 { t[0].id().to_string() } else { "both".into() };
        leptos::task::spawn_local(async move {
            if send(clean.get_untracked(), to).await {
                text.set(String::new());
            }
            busy.set(false);
        });
    };
    let sent_row = move |x: Sent| {
        let failed: Vec<String> = x.results.iter().flatten().filter(|r| r.1.is_err()).map(|r| r.0.clone()).collect();
        let retry = (!failed.is_empty() && failed[0] != "error").then(|| {
            let (msg, to) = (x.text.clone(), if failed.len() == 2 { "both".into() } else { failed[0].clone() });
            view! { <button class="text-violet-300 hover:underline" on:click=move |_| { let f = send(msg.clone(), to.clone()); leptos::task::spawn_local(async { f.await; }) }>"Retry"</button> }
        });
        let results = match x.results {
            None => view! { <span class="text-ink-500">"sending…"</span> }.into_any(),
            Some(l) => l.into_iter().map(|(p, r)| {
                let error = r.err();
                let mark = match &error {
                    None => icon("check", "w-3 h-3").into_any(),
                    Some(_) if compact => "!".into_any(),
                    Some(e) => e.chars().take(48).collect::<String>().into_any(),
                };
                view! { <span class=if error.is_none() { "chip bg-emerald-500/15 text-emerald-300" } else { "chip bg-red-500/15 text-red-300" } title=error>{Platform::from_id(&p).map(|p| picon(p, "w-3 h-3"))}{mark}</span> }
            }).collect_view().into_any(),
        };
        view! { <div class="flex items-center gap-2 text-xs text-ink-300 animate-in"><span class="truncate flex-1">"“"{x.text}"”"</span>{results}{retry}</div> }
    };
    let quick = Memo::new(|_| s_list("/quickReplies"));
    let pick = move |t: &'static str| {
        target.set(t.into());
        set_local("sf_target", t);
    };
    let only = |v, p: Platform, title| Opt { disabled: Signal::derive(move || !connected(p)), ..opt(v, picon(p, "w-4 h-4"), title) };
    let options = vec![
        only("twitch", Twitch, "Twitch only"),
        Opt { disabled: Signal::derive(move || !connected(Twitch) && !connected(Youtube)), ..opt("both", "Both", "Send to both platforms") },
        only("youtube", Youtube, "YouTube only"),
    ];

    view! {
        <div class=format!("border-t border-white/[0.05] bg-ink-900/60 {}", if compact { "p-2" } else { "p-3" })>
            {move || (!sent.with(Vec::is_empty)).then(|| view! {
                <div class="mb-2 flex flex-col gap-1">
                    <For each=move || sent.get().into_iter().take(if compact { 1 } else { 3 }) key=|x| (x.id.clone(), x.results.is_some()) let:x>{sent_row(x)}</For>
                </div>
            })}
            {move || (!quick.with(Vec::is_empty)).then(|| view! {
                <div class="mb-2 flex gap-1.5 overflow-x-auto">
                    {quick.get().into_iter().map(|r| view! { <button class="chip shrink-0 bg-white/[0.05] text-ink-300 hover:text-white hover:bg-white/10 !py-1" on:click={ let r = r.clone(); move |_| text.set(r.clone()) }>{r.clone()}</button> }).collect_view()}
                </div>
            })}
            <div class=move || format!("flex items-end gap-2 rounded-2xl border border-white/[0.08] bg-ink-900 p-1.5 transition {}", match target.get().as_str() { "twitch" => "focus-within:border-tw/60", "youtube" => "focus-within:border-yt/60", _ => "focus-within:border-violet-500/60" })>
                {segmented(target.into(), options, pick)}
                <textarea id="composer" node_ref=area rows="1" prop:value=text on:input=move |e| text.set(event_target_value(&e))
                    on:keydown=move |e| if e.key() == "Enter" && !e.shift_key() && !e.is_composing() { e.prevent_default(); submit() }
                    placeholder=move || if targets().is_empty() { "Connect an account to chat" } else { match target.get().as_str() { "twitch" => "Message Twitch…", "youtube" => "Message YouTube…", _ => "Message both chats…" } }
                    class="max-h-28 min-h-[34px] flex-1 resize-none bg-transparent px-2 py-1.5 text-sm outline-none placeholder:text-ink-500" />
                <span class=move || format!("self-center text-[11px] tabular-nums {}", if over() { "text-red-400" } else { "text-ink-500" })>{len}"/"{move || limit().map_or("—".into(), |l| l.to_string())}</span>
                <button on:click=move |_| submit() disabled=move || !ok() class="btn-primary !px-3 !py-2" aria-label="Send">{icon("send", "w-4 h-4")}</button>
            </div>
        </div>
    }
}
