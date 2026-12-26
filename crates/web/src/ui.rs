use crate::api::*;
use leptos::{ev, html, prelude::*, wasm_bindgen::JsCast};
use serde_json::Value;

pub fn icon(name: &str, class: &str) -> impl IntoView + use<> {
    let d = match name {
        "dashboard" => "M3 13h8V3H3v10zm0 8h8v-6H3v6zm10 0h8V11h-8v10zm0-18v6h8V3h-8z",
        "chat" => "M4 4h16a1 1 0 011 1v11a1 1 0 01-1 1H8l-4 4V5a1 1 0 011-1z",
        "bell" => "M12 22a2 2 0 002-2h-4a2 2 0 002 2zm6-6V11a6 6 0 00-5-5.9V4a1 1 0 10-2 0v1.1A6 6 0 006 11v5l-2 2v1h16v-1l-2-2z",
        "chart" => "M4 20V10m6 10V4m6 16v-7m4 7H2",
        "shield" => "M12 2l8 3v6c0 5-3.4 9.4-8 11-4.6-1.6-8-6-8-11V5l8-3z",
        "video" => "M3 6h12a1 1 0 011 1v10a1 1 0 01-1 1H3a1 1 0 01-1-1V7a1 1 0 011-1zm13 4l6-3v10l-6-3",
        "gear" => "M12 15.5A3.5 3.5 0 1012 8.5a3.5 3.5 0 000 7zm7.4-2.5l2-1.6-2-3.4-2.4.8a7 7 0 00-1.8-1L14.8 5h-4l-.4 2.8a7 7 0 00-1.8 1l-2.4-.8-2 3.4 2 1.6a7 7 0 000 2l-2 1.6 2 3.4 2.4-.8a7 7 0 001.8 1l.4 2.8h4l.4-2.8a7 7 0 001.8-1l2.4.8 2-3.4-2-1.6a7 7 0 000-2z",
        "send" => "M3 20l18-8L3 4v6l12 2-12 2v6z",
        "search" => "M11 4a7 7 0 105.2 11.7L21 20.5 20.5 21l-4.8-4.8A7 7 0 0011 4z",
        "pause" => "M7 5h3v14H7zM14 5h3v14h-3z",
        "down" => "M12 16l-6-6h12z",
        "eye" => "M12 5C6 5 2 12 2 12s4 7 10 7 10-7 10-7-4-7-10-7zm0 11a4 4 0 110-8 4 4 0 010 8z",
        "clock" => "M12 2a10 10 0 100 20 10 10 0 000-20zm1 10.4V6h-2v7.4l5 3 1-1.7z",
        "dots" => "M12 6a2 2 0 110-4 2 2 0 010 4zm0 8a2 2 0 110-4 2 2 0 010 4zm0 8a2 2 0 110-4 2 2 0 010 4z",
        "warn" => "M12 2L1 21h22L12 2zm1 15h-2v-2h2v2zm0-4h-2V9h2v4z",
        "x" => "M6 6l12 12M18 6L6 18",
        "check" => "M5 12l5 5L20 7",
        "pin" => "M14 3l7 7-3 1-4 4 1 5-2 1-4-5-5 5-1-1 5-5-5-4 1-2 5 1 4-4z",
        "sidebar" => "M3 4h18v16H3zM15 4v16",
        "copy" => "M8 8h12v12H8zM4 16V4h12",
        "heart" => "M12 21s-8-5.3-8-11a5 5 0 019-3 5 5 0 019 3c0 5.7-8 11-8 11z",
        "users" => "M16 11a4 4 0 10-4-4 4 4 0 004 4zM8 11a3 3 0 10-3-3 3 3 0 003 3zm8 2c-3 0-8 1.5-8 4.5V20h16v-2.5c0-3-5-4.5-8-4.5zM8 13c-.6 0-1.3 0-2 .2C3.8 13.7 1 14.8 1 17v3h5v-2.5c0-1.6.8-2.8 2-3.7z",
        "external" => "M14 3h7v7m0-7L10 14M19 14v6H4V5h6",
        "layers" => "M12 3l9 5-9 5-9-5 9-5zm-9 9l9 5 9-5M3 16l9 5 9-5",
        _ => "M12 2l3 7h7l-5.5 4.5 2 7.5L12 17l-6.5 4 2-7.5L2 9h7z", // star
    };
    let line = ["chart", "x", "check", "copy", "sidebar", "external", "layers"].contains(&name);
    let (fill, stroke) = if line { ("none", "currentColor") } else { ("currentColor", "none") };
    view! { <svg viewBox="0 0 24 24" class=class.to_string() fill=fill stroke=stroke stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d=d /></svg> }
}

pub fn picon(p: Platform, class: impl Into<String>) -> AnyView {
    let class = class.into();
    match p {
        Twitch => view! { <svg viewBox="0 0 24 24" class=class aria-label="Twitch"><path fill="#9146FF" d="M4.3 2L3 5.4V20h5v3h2.8l3-3h4.1L22 14.8V2H4.3zm15.8 11.9l-3.2 3.2h-5l-2.8 2.8v-2.8H5V3.9h15.1v10z" /><path fill="#9146FF" d="M16.2 7.2h1.9v5.6h-1.9zM11.1 7.2H13v5.6h-1.9z" /></svg> }.into_any(),
        Youtube => view! { <svg viewBox="0 0 24 24" class=class aria-label="YouTube"><path fill="#FF0033" d="M23.5 6.2a3 3 0 00-2.1-2.1C19.5 3.6 12 3.6 12 3.6s-7.5 0-9.4.5A3 3 0 00.5 6.2 31 31 0 000 12a31 31 0 00.5 5.8 3 3 0 002.1 2.1c1.9.5 9.4.5 9.4.5s7.5 0 9.4-.5a3 3 0 002.1-2.1A31 31 0 0024 12a31 31 0 00-.5-5.8z" /><path fill="#fff" d="M9.6 15.6V8.4l6.3 3.6z" /></svg> }.into_any(),
    }
}

pub fn toggle(label: impl IntoView, hint: &'static str, on: impl Fn() -> bool + Copy + Send + Sync + 'static, change: impl Fn(bool) + Send + Sync + 'static) -> impl IntoView {
    view! {
        <label class="flex items-center justify-between gap-4 py-2 cursor-pointer select-none">
            <span><span class="text-sm">{label}</span>{(!hint.is_empty()).then(|| view! { <span class="block text-xs text-ink-300 mt-0.5">{hint}</span> })}</span>
            <button type="button" role="switch" aria-checked=move || on().to_string() on:click=move |_| change(!on.with_untracked_scope())
                class=move || format!("relative h-6 w-11 shrink-0 rounded-full transition {}", if on() { "bg-violet-500" } else { "bg-ink-600" })>
                <span class=move || format!("absolute top-0.5 h-5 w-5 rounded-full bg-white shadow transition-all {}", if on() { "left-5.5" } else { "left-0.5" }) />
            </button>
        </label>
    }
}
/// Reads a reactive closure once without subscribing to it.
trait Peek {
    fn with_untracked_scope(&self) -> bool;
}
impl<F: Fn() -> bool> Peek for F {
    fn with_untracked_scope(&self) -> bool {
        untrack(self)
    }
}
/// A toggle bound to one setting.
pub fn set_toggle(label: impl IntoView, hint: &'static str, ptr: &'static str) -> impl IntoView {
    toggle(label, hint, move || s_bool(ptr), move |v| save(ptr, v))
}

#[derive(Default)]
pub struct In {
    pub kind: &'static str,
    pub class: &'static str,
    pub min: Option<&'static str>,
    pub max: Option<&'static str>,
    pub step: Option<&'static str>,
    pub maxlength: Option<&'static str>,
}
/// An input bound to a saved value. While it has focus the server's (slightly older) echo never overwrites what you type.
pub fn input(o: In, get: impl Fn() -> String + Copy + Send + Sync + 'static, on: impl Fn(String) + 'static) -> impl IntoView {
    let r = NodeRef::<html::Input>::new();
    Effect::new(move |_| {
        let v = get();
        if let Some(e) = r.get()
            && document().active_element().as_ref() != Some(e.unchecked_ref())
        {
            e.set_value(&v);
        }
    });
    let sync = move |_| {
        if let Some(e) = r.get_untracked() {
            e.set_value(&untrack(get));
        }
    };
    view! { <input node_ref=r type=o.kind class=o.class min=o.min max=o.max step=o.step maxlength=o.maxlength on:input=move |e| on(event_target_value(&e)) on:blur=sync /> }
}
pub fn set_range(ptr: &'static str, class: &'static str, min: &'static str, max: &'static str, step: &'static str) -> impl IntoView {
    input(In { kind: "range", class, min: Some(min), max: Some(max), step: Some(step), ..Default::default() }, move || s_num(ptr).to_string(), move |v| save(ptr, num(&v)))
}
pub fn set_color(ptr: &'static str) -> impl IntoView {
    input(In { kind: "color", ..Default::default() }, move || s_str(ptr), move |v| save(ptr, v))
}
pub fn set_text(ptr: &'static str, maxlength: Option<&'static str>) -> impl IntoView {
    input(In { kind: "text", class: "input mt-1", maxlength, ..Default::default() }, move || s_str(ptr), move |v| save(ptr, v))
}
pub fn set_select(ptr: &'static str, class: &'static str, options: &'static [(&'static str, &'static str)], after: impl Fn(&str) + 'static) -> impl IntoView {
    let opts = options.iter().map(|(v, l)| view! { <option value=*v prop:selected=move || s_str(ptr) == *v>{*l}</option> }).collect_view();
    view! { <select class=class on:change=move |e| { let v = event_target_value(&e); after(&v); save(ptr, v) }>{opts}</select> }
}
pub fn set_area(ptr: &'static str, class: &'static str, maxlength: Option<&'static str>, placeholder: &'static str) -> impl IntoView {
    let r = NodeRef::<html::Textarea>::new();
    Effect::new(move |_| {
        let v = s_str(ptr);
        if let Some(e) = r.get()
            && document().active_element().as_ref() != Some(e.unchecked_ref())
        {
            e.set_value(&v);
        }
    });
    view! { <textarea node_ref=r class=class maxlength=maxlength placeholder=placeholder on:input=move |e| save(ptr, event_target_value(&e)) /> }
}
/// Whole numbers stay whole in the saved JSON.
pub fn num(v: &str) -> Value {
    let n: f64 = v.parse().unwrap_or(0.0);
    if n.fract() == 0.0 { (n as i64).into() } else { n.into() }
}

pub struct Opt {
    pub v: &'static str,
    pub label: AnyView,
    pub title: &'static str,
    pub disabled: Signal<bool>,
}
pub fn opt(v: &'static str, label: impl IntoView + 'static, title: &'static str) -> Opt {
    Opt { v, label: label.into_any(), title, disabled: false.into() }
}
pub fn segmented(value: Signal<String>, options: Vec<Opt>, on: impl Fn(&'static str) + Copy + 'static) -> impl IntoView {
    view! {
        <div class="inline-flex rounded-xl bg-ink-900 p-1 border border-white/[0.06]">
            {options.into_iter().map(|o| view! {
                <button type="button" disabled=o.disabled title=(!o.title.is_empty()).then_some(o.title) on:click=move |_| on(o.v)
                    class=move || format!("rounded-lg px-2.5 py-1 text-xs font-medium transition disabled:opacity-35 flex items-center gap-1.5 {}", if value.get() == o.v { "bg-ink-700 text-white shadow" } else { "text-ink-300 hover:text-white" })>
                    {o.label}
                </button>
            }).collect_view()}
        </div>
    }
}

/// `title` and `right` are the card's header; pass () for none.
pub fn card(title: impl IntoView, right: impl IntoView, class: &'static str, children: impl IntoView) -> impl IntoView {
    view! {
        <section class=format!("panel p-4 {class}")>
            <header class="mb-3 flex items-center justify-between gap-2"><h3 class="panel-title">{title}</h3>{right}</header>
            {children}
        </section>
    }
}

pub fn status_dot(state: impl Fn() -> String + Send + Sync + 'static) -> impl IntoView {
    view! { <span class=move || format!("inline-block h-2 w-2 rounded-full {}", match state().as_str() {
        "connected" => "bg-emerald-400",
        "connecting" | "reconnecting" => "bg-amber-400 live-dot",
        "disconnected" | "" => "bg-ink-500",
        _ => "bg-red-500",
    }) /> }
}
pub fn on_off(on: bool) -> String {
    if on { "connected".into() } else { String::new() }
}

/// Contents of an open dialog; Escape and a click outside close it.
pub fn modal(title: String, close: impl Fn() + Copy + Send + Sync + 'static, children: impl IntoView) -> impl IntoView {
    let esc = window_event_listener(ev::keydown, move |e| {
        if e.key() == "Escape" {
            close();
        }
    });
    on_cleanup(move || esc.remove());
    view! {
        <div class="fixed inset-0 z-50 grid place-items-center bg-black/60 backdrop-blur-sm p-4" on:mousedown=move |_| close()>
            <div class="panel w-full max-w-md p-5 animate-in" on:mousedown=|e| e.stop_propagation() role="dialog" aria-modal="true">
                <div class="mb-4 flex items-center justify-between"><h2 class="text-lg font-semibold">{title}</h2><button class="text-ink-300 hover:text-white" on:click=move |_| close() aria-label="Close">{icon("x", "w-4 h-4")}</button></div>
                {children}
            </div>
        </div>
    }
}

/// Confirm dialog + toasts, once per page.
pub fn hosts() -> impl IntoView {
    let s = st();
    let ok = NodeRef::<html::Button>::new();
    Effect::new(move |_| {
        if let Some(b) = ok.get() {
            let _ = b.focus();
        }
    });
    view! {
        <div class="fixed bottom-4 left-1/2 -translate-x-1/2 z-50 flex flex-col gap-2 items-center pointer-events-none">
            <For each=move || s.toasts.get() key=|t| t.id let:t>
                <div class=format!("animate-in rounded-xl px-4 py-2 text-sm shadow-xl border {}", if t.ok { "bg-emerald-950/90 border-emerald-500/30 text-emerald-200" } else { "bg-red-950/90 border-red-500/30 text-red-200" })>{t.text}</div>
            </For>
        </div>
        {move || s.confirm.get().map(|c| {
            let close = move || s.confirm.set(None);
            modal(c.title, close, view! {
                <p class="text-sm text-ink-300 mb-5">{c.body}</p>
                <div class="flex justify-end gap-2"><button class="btn-ghost" on:click=move |_| close()>"Cancel"</button><button class="btn-danger" node_ref=ok on:click=move |_| { close(); c.yes.run(()) }>{c.danger}</button></div>
            })
        })}
    }
}
