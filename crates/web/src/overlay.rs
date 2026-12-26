//! Public OBS browser-source overlays. Uses a read-only key; receives only public chat/alert data.
//! One page, many widgets: overlay.html?key=…&w=<widget>[&s=<scene>]. No `w` = the classic combined overlay.
use crate::{
    api::{Badge, Ev, Msg, Paid, Part, PlatStats, Platform, Stats, Twitch, User, Youtube, encode, now as clock, parse, parse_list, retry_delay, socket},
    sound::play,
    ui::{icon, picon},
};
use leptos::prelude::*;
use serde_json::{Value, json};
use std::{cell::Cell, collections::HashMap, sync::OnceLock, time::Duration};

struct Query {
    key: String,
    widget: String,
    scene: String,
    /// Sample data is only for the framed previews inside the app. A top-level page (OBS) can never show it.
    demo: bool,
    clean: bool,
    theme: Option<String>,
}
fn query() -> &'static Query {
    static Q: OnceLock<Query> = OnceLock::new();
    Q.get_or_init(|| {
        let q = web_sys::UrlSearchParams::new_with_str(&window().location().search().unwrap_or_default()).expect("query string");
        let get = |k: &str| q.get(k).filter(|v| !v.is_empty());
        let framed = window().top().ok().flatten().as_ref() != Some(&window());
        let demo = get("demo").as_deref() == Some("1") && framed;
        Query {
            key: get("key").unwrap_or_default(),
            widget: get("w").unwrap_or_else(|| "all".into()),
            scene: get("s").unwrap_or_else(|| "starting".into()),
            demo,
            clean: q.has("clean"),
            theme: get("theme").filter(|_| demo),
        }
    })
}

fn label(kind: &str) -> &str {
    match kind {
        "follow" => "just followed",
        "sub" => "just subscribed",
        "gift" => "gifted subs",
        "raid" => "is raiding",
        "cheer" => "cheered",
        "redeem" => "redeemed",
        "superchat" => "sent a Super Chat",
        "supersticker" => "sent a Super Sticker",
        "member" => "became a member",
        "giftmember" => "gifted memberships",
        k => k,
    }
}
fn ev_icon(kind: &str) -> impl IntoView + use<> {
    let name = match kind {
        "follow" => "heart",
        "raid" | "member" => "users",
        "redeem" => "check",
        "superchat" => "chat",
        _ => "star",
    };
    icon(name, "w-4 h-4")
}
const SUBS: &[&str] = &["sub", "gift", "member", "giftmember"];
const TIPS: &[&str] = &["superchat", "supersticker", "cheer"];

fn hms(ms: f64) -> String {
    let s = (ms.max(0.0) / 1000.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
fn lines(v: &str) -> Vec<String> {
    v.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
}
fn pic(p: Platform) -> AnyView {
    picon(p, "ic")
}
fn test(e: &Ev) -> Option<impl IntoView + use<>> {
    (e.simulated && !query().demo).then(|| view! { <span class="test">"TEST"</span> })
}

#[derive(Clone, PartialEq)]
struct Row {
    m: Msg,
    at: f64,
}
const DEMO_CHAT: [(Platform, &str, &str, &str, &str); 7] = [
    (Twitch, "pixelpanda", "#c4b5fd", "that clutch was insane", ""),
    (Youtube, "Maya R.", "#fda4af", "hi from YouTube!", ""),
    (Twitch, "nightowl_gg", "#93c5fd", "gg everyone", ""),
    (Youtube, "Leo S.", "#fdba74", "love the stream, keep it up", "$5.00"),
    (Twitch, "kitsune", "#6ee7b7", "first time here, the vibes are great", ""),
    (Twitch, "lunarfox", "#fcd34d", "can you try hard mode next?", ""),
    (Youtube, "Priya", "#f9a8d4", "what game is after this?", ""),
];
const DEMO_EVENTS: [(Platform, &str, &str, &str); 5] = [
    (Twitch, "follow", "kitsune", "New follower"),
    (Youtube, "superchat", "Leo S.", "$5.00 · \"love the stream\""),
    (Twitch, "raid", "nightowl_gg", "Raiding with 42 viewers"),
    (Twitch, "sub", "pixelpanda", "Tier 1 subscription"),
    (Youtube, "member", "Priya", "New member"),
];
fn demo_row(i: usize) -> Row {
    thread_local!(static ID: Cell<u32> = const { Cell::new(0) });
    let id = ID.replace(ID.get() + 1);
    let (platform, name, color, text, paid) = DEMO_CHAT[i % DEMO_CHAT.len()];
    let user = User { name: name.into(), color: Some(color.into()), ..Default::default() };
    let parts = vec![Part { t: "text".into(), v: text.into(), ..Default::default() }];
    let paid = (!paid.is_empty()).then(|| Paid { amount: paid.into() });
    Row { at: clock(), m: Msg { id: format!("{name}{id}"), platform, ts: clock(), user, text: String::new(), parts, reply: None, paid, highlighted: false, deleted: false, hl: vec![], sus: None } }
}
fn demo_event(i: usize, id: String) -> Ev {
    let (platform, kind, user, details) = DEMO_EVENTS[i % DEMO_EVENTS.len()];
    Ev { id, platform, kind: kind.into(), user: user.into(), details: details.into(), ts: 0.0, simulated: true }
}
/// Adds one, keeping at most the last `keep` before it.
fn push<T>(l: &mut Vec<T>, x: T, keep: usize) {
    let extra = l.len().saturating_sub(keep);
    l.drain(..extra);
    l.push(x);
}

#[derive(Clone, Copy)]
struct Ov {
    cfg: RwSignal<Value>,
    colors: RwSignal<(String, String)>,
    msgs: RwSignal<Vec<Row>>,
    featured: RwSignal<Vec<Row>>,
    queue: RwSignal<Vec<Ev>>,
    events: RwSignal<Vec<Ev>>,
    goals: RwSignal<HashMap<String, f64>>,
    stats: RwSignal<Option<Stats>>,
    now: RwSignal<f64>,
    loaded: f64,
}

impl Ov {
    fn get(self, ptr: &str) -> Value {
        self.cfg.with(|c| c.pointer(ptr).cloned().unwrap_or_default())
    }
    fn on(self, ptr: &str) -> bool {
        self.get(ptr) == true
    }
    fn str(self, ptr: &str) -> String {
        self.get(ptr).as_str().unwrap_or("").into()
    }
    fn num(self, ptr: &str) -> f64 {
        self.get(ptr).as_f64().unwrap_or(0.0)
    }
    fn color(self, p: Platform) -> String {
        self.colors.with(|c| if p == Twitch { c.0.clone() } else { c.1.clone() })
    }
    fn theme(self) -> String {
        query().theme.clone().unwrap_or_else(|| Some(self.str("/theme")).filter(|t| !t.is_empty()).unwrap_or_else(|| "glass".into()))
    }

    fn connect(self, attempt: u32) {
        let retry = std::rc::Rc::new(Cell::new(attempt));
        let (opened, closed) = (retry.clone(), retry);
        let url = format!("ws://{}/ws?overlay={}", window().location().host().unwrap_or_default(), encode(&query().key));
        let close = move || { let attempts = closed.get(); set_timeout(move || self.connect(closed.get() + 1), retry_delay(attempts, 10_000)) };
        socket(&url, move || opened.set(0), move |kind, d| self.on_push(kind, d), close);
    }

    fn on_push(self, kind: &str, d: &Value) {
        if kind == "hello" {
            let color = |k: &str| d["appearance"][k].as_str().unwrap_or("").to_string();
            self.colors.set((color("twitchColor"), color("youtubeColor")));
            self.cfg.set(d["overlay"].clone());
        } else if kind == "overlay" {
            self.cfg.set(d.clone());
        }
        if query().demo {
            return; // previews use live settings but sample activity
        }
        let wanted = |e: &Ev| self.cfg.with_untracked(|c| c["alerts"]["enabled"][&e.kind] != false);
        let row = || {
            let mut d = d.clone();
            d["ts"] = clock().into();
            parse_list::<Msg>(&json!([d])).pop().map(|m| Row { m, at: clock() })
        };
        match kind {
            "hello" => {
                self.stats.set(Some(parse(&d["stats"])));
                self.events.set(parse_list(&d["events"]).into_iter().filter(wanted).collect());
                self.goals.set(parse(&d["goalCounts"]));
            }
            "chat" => {
                if let Some(r) = row() {
                    self.msgs.update(|l| push(l, r, 40));
                }
            }
            "feature" => {
                if let Some(r) = row() {
                    self.featured.update(|l| push(l, r, 14));
                }
            }
            "delete" | "clearUser" => {
                let ids: Vec<String> = if kind == "delete" { parse_list(&json!([d["id"]])) } else { parse_list(&d["ids"]) };
                let keep = |r: &Row| d["platform"] != r.m.platform.id() || !ids.contains(&r.m.id);
                self.msgs.update(|l| l.retain(keep));
                self.featured.update(|l| l.retain(keep));
            }
            "stats" => self.stats.set(Some(parse(d))),
            "goals" => self.goals.set(parse(d)),
            "event" => {
                if let Some(e) = parse_list::<Ev>(&json!([d])).pop().filter(wanted) {
                    self.queue.update(|l| push(l, e.clone(), 49));
                    self.events.update(|l| {
                        l.insert(0, e);
                        l.truncate(30);
                    });
                }
            }
            _ => {}
        }
    }

    // ---------- pieces ----------
    fn recent(self, list: RwSignal<Vec<Row>>, max: usize) -> Memo<Vec<Row>> {
        Memo::new(move |_| {
            let (secs, now) = (self.num("/duration"), self.now.get());
            let mut l = list.with(|l| l.iter().filter(|r| query().demo || secs == 0.0 || now - r.at < secs * 1000.0).cloned().collect::<Vec<_>>());
            l.split_off(l.len().saturating_sub(max))
        })
    }

    fn row(self, r: Row) -> impl IntoView {
        let Msg { platform, user, parts, paid, .. } = r.m;
        let badge = |b: &Badge| b.url.clone().map(|u| view! { <img class="badge" src=u alt="" /> });
        let badges = move || self.on("/showBadges").then(|| (pic(platform), user.badges.iter().map(badge).collect_view()));
        let (name, color) = (user.name.clone(), user.color.clone());
        let name = move || self.on("/showNames").then(|| view! { <span class="name" style=color.clone().map(|c| format!("color:{c}"))>{name.clone()}</span> });
        let class = if paid.is_some() { "msg paid" } else { "msg" };
        view! {
            <div class=class style=move || format!("--mp:{}", self.color(platform))>
                {badges}
                {paid.map(|p| view! { <span class="amount">{p.amount}</span> })}
                {name}
                {parts.into_iter().map(|p| if p.t == "emote" { view! { <img class="emote" src=p.url alt=p.alt /> }.into_any() } else { view! { <span>{p.v}</span> }.into_any() }).collect_view()}
            </div>
        }
    }
    fn rows(self, list: Memo<Vec<Row>>) -> impl IntoView {
        view! { <For each=move || list.get() key=|r| (r.m.platform, r.m.id.clone(), r.at.to_bits()) children=move |r| self.row(r) /> }
    }
    // OBS can't blur the game behind a browser source, so glass is a tint only.
    fn chat_box(self, list: Memo<Vec<Row>>, title: Option<&'static str>) -> impl IntoView {
        let title = Memo::new(move |_| title.map_or_else(|| self.str("/boxTitle"), str::to_string));
        view! {
            <div class="box panel">
                {move || Some(title.get()).filter(|t| !t.is_empty()).map(|t| view! { <div class="head"><img src="/favicon.png" alt="" />{t}</div> })}
                <div class="list">{self.rows(list)}</div>
            </div>
        }
    }
    fn chat(self) -> Memo<Vec<Row>> {
        let (all, picked) = (self.recent(self.msgs, 15), self.recent(self.featured, 15));
        Memo::new(move |_| if self.on("/selectedOnly") { picked.get() } else { all.get() })
    }

    /// Shows alerts one at a time, each for its full duration, so a burst never drops any.
    fn alerts(self) -> impl IntoView {
        let head = Memo::new(move |_| self.queue.with(|q| q.first().cloned()));
        let out = RwSignal::new(false);
        let secs = RwSignal::new(6.0);
        Effect::new(move |_| {
            if head.with(Option::is_none) {
                return;
            }
            let (alerts, sound) = untrack(|| (self.get("/alerts"), self.on("/widgets/alerts/sound")));
            let s = alerts["duration"].as_f64().filter(|d| *d > 0.0).unwrap_or(6.0).max(2.0);
            secs.set(s);
            out.set(false);
            if sound && !query().demo {
                play(alerts["sound"].as_str().unwrap_or("chime"), alerts["volume"].as_f64().unwrap_or(0.0));
            }
            let ms = (s * 1000.0) as u64;
            set_timeout(move || out.set(true), Duration::from_millis(ms));
            set_timeout(move || self.queue.update(|q| { q.remove(0); }), Duration::from_millis(ms + 400));
        });
        let theme = Memo::new(move |_| self.theme());
        let spark = |i: usize| {
            let (a, r) = (i as f64 * 0.35, 230.0 + i as f64 * 9.0);
            let c = ["var(--tw)", "var(--yt)", "#fde68a"][i % 3];
            view! { <span class="spark" style=format!("--c:{c};--x:{}px;--y:{}px", a.cos() * r, a.sin() * 120.0) /> }
        };
        move || {
            head.get().map(|e| {
                let p = e.platform;
                let more = (!e.details.is_empty() && !e.details.starts_with("New ")).then(|| view! { <div class="more">{e.details.clone()}</div> });
                view! {
                    <div class=move || if out.get() { "alert out" } else { "alert" } style=move || format!("--ep:{};--d:{}s", self.color(p), secs.get())>
                        {move || (!out.get() && theme.get() != "minimal").then(|| (0..18).map(spark).collect_view())}
                        <div class="card">
                            <div class="medal">{ev_icon(&e.kind)}</div>
                            <div>
                                <div class="who">{e.user.clone()}{test(&e)}</div>
                                <div class="what">{pic(p)}{label(&e.kind).to_string()}</div>
                                {more}
                            </div>
                            <div class="life" />
                        </div>
                    </div>
                }
            })
        }
    }

    fn viewers(self) -> impl IntoView {
        move || {
            self.stats.get().map(|s| {
                let counts: Vec<_> = Platform::ALL.into_iter().filter(|p| s.of(*p).live).map(|p| view! { <span>{pic(p)}{s.of(p).viewers.map_or("—".into(), |v| v.to_string())}</span> }).collect();
                view! { <div class="viewers pill panel">{if counts.is_empty() { view! { <span class="off">"Offline"</span> }.into_any() } else { counts.into_any() }}</div> }
            })
        }
    }
    fn uptime(self) -> impl IntoView {
        let start = Memo::new(move |_| self.stats.with(|s| s.as_ref().and_then(|s| s.stream_start)));
        view! {
            <div class="pill panel">{move || match start.get() {
                Some(t) => view! { <span class="live"><i />"LIVE"</span>{move || hms(self.now.get() - t)} }.into_any(),
                None => view! { <span class="off">"Offline"</span> }.into_any(),
            }}</div>
        }
    }

    fn feed(self) -> impl IntoView {
        let row = move |e: Ev| {
            let p = e.platform;
            view! { <div class="row panel" style=move || format!("--ep:{}", self.color(p))><span class="chip">{ev_icon(&e.kind)}</span><span class="clip"><b>{e.user.clone()}</b>{test(&e)}" "<span style="opacity:.85">{label(&e.kind).to_string()}</span></span></div> }
        };
        view! { <div class="stack"><For each=move || self.events.with(|l| l.iter().take(6).cloned().collect::<Vec<_>>()) key=|e| e.id.clone() children=row /></div> }
    }
    fn supporters(self) -> impl IntoView {
        let tile = move |title: &'static str, types: &'static [&'static str]| {
            let e = Memo::new(move |_| self.events.with(|l| l.iter().find(|e| types.contains(&e.kind.as_str())).cloned()));
            // Rebuilt for each new supporter, which replays the entrance animation.
            let who = move || view! { <div class="big clip">{match e.get() { Some(e) => (pic(e.platform), e.user.clone(), test(&e)).into_any(), None => "Could be you".into_any() }}</div> };
            view! { <div class="tile"><div class="cap">{title}</div>{who}</div> }
        };
        view! { <div class="tiles panel">{tile("Latest follower", &["follow"])}{tile("Latest subscriber", SUBS)}{tile("Latest tip", TIPS)}</div> }
    }

    fn goal(self) -> impl IntoView {
        let target = Memo::new(move |_| self.num("/widgets/goal/target").max(1.0));
        let count = Memo::new(move |_| {
            if query().demo {
                return (target.get() * 0.64).round();
            }
            let kind = self.str("/widgets/goal/type");
            let one = [kind.as_str()];
            let types: &[&str] = match kind.as_str() {
                "sub" => SUBS,
                "superchat" => TIPS,
                _ => &one,
            };
            self.num("/widgets/goal/start") + self.goals.with(|g| types.iter().filter_map(|t| g.get(*t)).sum::<f64>())
        });
        let done = Memo::new(move |_| count.get() >= target.get());
        let title = move || self.str("/widgets/goal/title") + if done.get() { " reached!" } else { "" };
        view! {
            <div class=move || if done.get() { "goal panel done" } else { "goal panel" }>
                <div class="top"><span class="clip">{title}</span><span>{move || format!("{} / {}", count.get(), target.get())}</span></div>
                <div class="bar"><i style=move || format!("--pct:{}%", (count.get() / target.get() * 100.0).min(100.0)) /></div>
            </div>
        }
    }
    /// The mask cuts the middle out so the camera shows through; the name tag must sit outside it.
    fn webcam(self) -> impl IntoView {
        let style = move || format!("--t:{}px;--cr:{}px;--glow:{}", self.num("/widgets/webcam/thickness").max(0.0), self.num("/widgets/webcam/radius").max(0.0), if self.on("/widgets/webcam/glow") { "9px" } else { "0px" });
        let name = Memo::new(move |_| match self.str("/widgets/webcam/name") {
            n if n.is_empty() && query().demo => "Your name".into(),
            n => n,
        });
        view! {
            <div class="cam" style=style><i /></div>
            {move || Some(name.get()).filter(|n| !n.is_empty()).map(|n| view! { <div class="camtag">{n}</div> })}
        }
    }
    fn lower_third(self) -> impl IntoView {
        let text = Memo::new(move |_| {
            let (t, s) = (self.str("/widgets/lowerthird/title"), self.str("/widgets/lowerthird/subtitle"));
            if query().demo && t.is_empty() && s.is_empty() { ("Your name".into(), "Live on Twitch and YouTube".into()) } else { (t, s) }
        });
        move || {
            let (t, s) = text.get();
            (!t.is_empty() || !s.is_empty()).then(|| view! { <div class="lower panel"><div class="big">{t}</div>{(!s.is_empty()).then(|| view! { <div style="opacity:.85">{s}</div> })}</div> })
        }
    }
    fn socials(self) -> impl IntoView {
        let item = Memo::new(move |_| {
            let mut all = self.str("/widgets/socials/items");
            if all.is_empty() && query().demo {
                all = "twitch.tv/yourname\nyoutube.com/@yourname".into();
            }
            let l = lines(&all);
            let secs = Some(self.num("/widgets/socials/seconds")).filter(|s| *s > 0.0).unwrap_or(6.0).max(2.0);
            let i = (self.now.get() / 1000.0 / secs) as usize % l.len().max(1);
            l.get(i).map(|t| (i, t.clone()))
        });
        move || {
            item.get().map(|(_, t)| {
                let low = t.to_lowercase();
                let p = if low.contains("twitch") { Some(Twitch) } else if low.contains("youtu") { Some(Youtube) } else { None };
                view! { <div class="pill panel social"><span>{p.map(pic)}{t}</span></div> }
            })
        }
    }

    fn scene(self) -> impl IntoView {
        let scene = query().scene.as_str();
        let title = move || Some(self.str(&format!("/widgets/scenes/{scene}"))).filter(|t| !t.is_empty()).unwrap_or_else(|| self.str("/widgets/scenes/starting"));
        let subtitle = Memo::new(move |_| self.str("/widgets/scenes/subtitle"));
        let left = Memo::new(move |_| {
            let mins = self.num("/widgets/scenes/countdown");
            if scene == "starting" && mins > 0.0 { mins * 60_000.0 - (self.now.get() - self.loaded) } else { 0.0 }
        });
        let names = Memo::new(move |_| {
            let mut l: Vec<String> = vec![];
            if scene == "ending" {
                self.events.with(|ev| ev.iter().filter(|e| query().demo || !e.simulated).for_each(|e| if !l.contains(&e.user) { l.push(e.user.clone()) }));
            }
            l.truncate(12);
            l.join(", ")
        });
        let handles = Memo::new(move |_| lines(&self.str("/widgets/socials/items")).into_iter().take(4).collect::<Vec<_>>());
        let show_chat = Memo::new(move |_| self.on("/widgets/scenes/showChat"));
        let chat = self.recent(self.msgs, 14);
        view! {
            <div class="scene">
                <div class="beam l" /><div class="beam r" /><div class="dots" />
                <div class="copy">
                    <img src="/favicon.png" alt="" />
                    <h1>{title}</h1>
                    {move || Some(subtitle.get()).filter(|s| !s.is_empty()).map(|s| view! { <div class="sub">{s}</div> })}
                    {move || Some(left.get()).filter(|l| *l > 0.0).map(|l| view! { <div class="count">{hms(l)}</div> })}
                    {move || Some(names.get()).filter(|n| !n.is_empty()).map(|n| view! { <div class="thanks"><b>"Thank you"</b><br />{n}</div> })}
                </div>
                {move || show_chat.get().then(|| view! { <div class="side">{self.chat_box(chat, Some("Live chat"))}</div> })}
                {move || Some(handles.get()).filter(|h| !h.is_empty()).map(|h| view! { <div class="foot">{h.into_iter().map(|h| view! { <span>{h}</span> }).collect_view()}</div> })}
            </div>
        }
    }

    /// The classic combined overlay.
    fn all(self) -> impl IntoView {
        let flag = |ptr: &'static str| Memo::new(move |_| self.on(ptr));
        let (viewers, chat, alerts) = (flag("/showViewers"), flag("/showChat"), flag("/showAlerts"));
        let boxed = Memo::new(move |_| self.str("/chatStyle") == "box");
        let list = self.chat();
        view! {
            {move || viewers.get().then(|| view! { <div style="position:absolute;top:0;right:0;z-index:1">{self.viewers()}</div> })}
            {move || chat.get().then(|| if boxed.get() { self.chat_box(list, None).into_any() } else { view! { <div class="bubbles">{self.rows(list)}</div> }.into_any() })}
            {move || alerts.get().then(|| self.alerts())}
        }
    }

    fn body(self) -> AnyView {
        match query().widget.as_str() {
            "chat" => self.chat_box(self.chat(), None).into_any(),
            "featured" => {
                let one = self.recent(self.featured, 1);
                (move || one.get().pop().map(|r| view! { <div class="featured panel">{self.row(r)}</div> })).into_any()
            }
            "alerts" => self.alerts().into_any(),
            "feed" => self.feed().into_any(),
            "supporters" => self.supporters().into_any(),
            "viewers" => self.viewers().into_any(),
            "uptime" => self.uptime().into_any(),
            "goal" => self.goal().into_any(),
            "webcam" => self.webcam().into_any(),
            "lowerthird" => self.lower_third().into_any(),
            "socials" => self.socials().into_any(),
            "scene" => self.scene().into_any(),
            _ => self.all().into_any(),
        }
    }
    fn style(self) -> String {
        let theme = self.theme();
        // Font used when the streamer hasn't picked their own (all ship with Windows).
        let font = match self.str("/font") {
            f if !f.is_empty() && f != "Segoe UI" => f,
            _ => match theme.as_str() {
                "neon" | "broadcast" => "Bahnschrift".into(),
                "block" => "Cascadia Mono\", \"Consolas".into(),
                _ => "Segoe UI Variable Display".into(),
            },
        };
        let anim = match self.str("/animation").as_str() {
            "none" => "none".to_string(),
            a => format!("{} .38s cubic-bezier(.2, .9, .3, 1) both", if a == "fade" { "fade" } else { "slide" }),
        };
        let tint = self.get("/boxOpacity").as_f64().unwrap_or(0.55).clamp(0.0, 1.0);
        format!("font-family:\"{font}\", \"Segoe UI\", sans-serif;font-size:{}px;--a:{tint};--tw:{};--yt:{};--anim:{anim}", self.num("/fontSize"), self.color(Twitch), self.color(Youtube))
    }
}

pub fn overlay() -> impl IntoView {
    let q = query();
    if q.key.is_empty() {
        return view! { <p style="color:#fff;font:16px sans-serif">"Missing overlay key. Copy the overlay link from Duostra again."</p> }.into_any();
    }
    let demo = |n: usize| if q.demo { n } else { 0 };
    let loaded = clock();
    let live = |viewers| PlatStats { live: true, viewers: Some(viewers), ..Default::default() };
    let ov = Ov {
        cfg: RwSignal::new(Value::Null),
        colors: RwSignal::new(("#9146FF".into(), "#FF0033".into())),
        msgs: RwSignal::new((0..demo(DEMO_CHAT.len())).map(demo_row).collect()),
        featured: RwSignal::new((0..demo(1)).map(|_| demo_row(4)).collect()),
        queue: RwSignal::new((0..demo(1)).map(|i| demo_event(i, "d0".into())).collect()),
        events: RwSignal::new((0..demo(DEMO_EVENTS.len())).map(|i| demo_event(i, format!("d{i}"))).collect()),
        goals: Default::default(),
        stats: RwSignal::new(q.demo.then(|| Stats { stream_start: Some(loaded - 5_025_000.0), twitch: live(128), youtube: live(74), ..Default::default() })),
        now: RwSignal::new(loaded),
        loaded,
    };
    set_interval(move || ov.now.set(clock()), Duration::from_secs(1));
    if q.demo {
        let i = StoredValue::new(0usize);
        let tick = move || {
            i.update_value(|i| *i += 1);
            let i = i.get_value();
            ov.msgs.update(|l| push(l, demo_row(i), 20));
            if ov.queue.with_untracked(Vec::is_empty) {
                ov.queue.set(vec![demo_event(i, format!("q{i}"))]);
            }
        };
        set_interval(tick, Duration::from_millis(2600));
    }
    ov.connect(0);
    let ready = Memo::new(move |_| ov.cfg.with(|c| !c.is_null()));
    let css = Memo::new(move |_| ov.str("/customCss"));
    (move || {
        ready.get().then(|| view! {
            <div class="sf" data-theme=move || ov.theme() style=move || ov.style()>
                {move || Some(css.get()).filter(|c| !c.is_empty()).map(|c| view! { <style>{c}</style> })}
                {ov.body()}
                {(q.demo && !q.clean).then(|| view! { <span class="sample">"Sample"</span> })}
            </div>
        })
    })
    .into_any()
}
