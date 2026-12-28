//! The accounts OMP is signed in to, and their models.

mod told;


use crate::{Answer, Luma};
use crate::dialog::{body, foot};
use crate::hub::{self, Login, Model, Quota};
use crate::look::*;
use crate::menu::{Aim, aimed};
use crate::usage::{account, age, is_about, roomiest};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::json;

/// OMP has no sign-in for these two, though Luma lists them.
const NONE: [&str; 2] = ["openai", "groq"];
/// OMP can sign in to these too, but Luma's own list leaves them out.
const MORE: [(&str, &str, &str); 2] = [("muse-code", "Muse Code", "OAuth"), ("opencode-go", "OpenCode Go", "API key")];

/// The backend's own name and description for this one speak of another program.
pub fn own_words<'a>(id: &str, name: &'a str, desc: &'a str) -> (&'a str, &'a str) {
    if id == "stencil" { ("Stencil", "Models of a Stencil account (free tier included)") } else { (name, desc) }
}

#[derive(Default)]
pub struct Providers {
    /// The provider being signed in to, in its own console.
    signing: Option<String>,
    /// The run of the backend that reads the catalog again, which takes some seconds. One that ended never answers.
    reading: Option<usize>,
    pub models: Option<Models>,
}

/// The dialog with one account's models.
pub struct Models {
    provider: String,
    profile: String,
    filter: Entity<InputState>,
    _typing: Subscription,
}

/// 128000 as "128K".
fn context(n: u64) -> Option<String> {
    match n {
        0 => None,
        1..1_000_000 => Some(format!("{}K ctx", n / 1_000)),
        _ => Some(format!("{}M ctx", (n / 100_000) as f64 / 10.)),
    }
}

fn about(m: &Model) -> String {
    let name = m.name.clone().filter(|n| *n != m.id && !n.is_empty());
    let has = |on: bool, what: &str| on.then(|| what.to_string());
    let sees = m.input.iter().any(|i| i == "image");
    [name, context(m.context_window), has(m.reasoning, "thinking"), has(sees, "vision"), has(m.pricing_status.as_deref() == Some("free"), "free")].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

impl Luma {
    /// Opens OMP's own sign-in in a console. The person types there, so no key passes through here.
    fn sign_in(&mut self, provider: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let mut console = match hub::sign_in(provider) {
            Ok(console) => console,
            Err(why) => return self.fail(why, window, cx),
        };
        self.providers.signing = Some(provider.unwrap_or_default().into());
        let ended = cx.background_spawn(async move { console.wait() });
        cx.spawn_in(window, async move |this, cx| {
            let _ = ended.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.providers.signing = None;
                this.read_catalog(window, cx);
                this.apikeys_signed_in(window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub fn read_catalog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_catalog(window, cx, |this, answer, window, cx| match answer {
            Ok(answer) => this.say(answer.text.lines().next().unwrap_or("Done").to_string(), window, cx),
            Err(why) => this.fail(why, window, cx),
        });
    }

    /// Has OMP ask the providers again which models they have. `then` hears how it went.
    fn ask_catalog(&mut self, window: &Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Answer, String>, &mut Window, &mut Context<Self>) + 'static) {
        self.providers.reading = Some(self.run);
        self.request(json!({ "tool": "ai_hub_omp_refresh_models", "args": {} }), window, cx, |this, answer, window, cx| {
            this.providers.reading = None;
            this.cyber_ask(window, cx);
            then(this, answer, window, cx);
            this.refresh(window, cx);
        });
        cx.notify();
    }

    fn reads_catalog(&self) -> bool {
        self.providers.reading == Some(self.run)
    }

    pub fn show_models(&mut self, provider: &str, profile: &str, window: &mut Window, cx: &mut Context<Self>) {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Find a model…"));
        filter.update(cx, |filter, cx| filter.focus(window, cx));
        let _typing = cx.subscribe(&filter, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() });
        self.providers.models = Some(Models { provider: provider.into(), profile: profile.into(), filter, _typing });
        cx.notify();
    }

    /// The buttons at the right of the page's title.
    pub fn providers_actions(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let reading = self.reads_catalog();
        button("read-catalog", if reading { "Reading…" } else { "Refresh catalog" }).outline().tooltip("Asks the providers again which models they have.").disabled(reading).on_click(cx.listener(|this, _, window, cx| this.read_catalog(window, cx)))
    }

    pub fn providers_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state.snapshot;
        let why = match (self.loaded, s.omp.installed) {
            (false, _) if self.hub.is_none() => Some("Luma cannot ask OMP yet. The line at the top says why.".to_string()),
            (false, _) => Some(self.waiting("Loading accounts…")),
            (_, false) => Some("OMP is not installed. START.txt in the Luma folder has the line that gets it, or see omp.sh. Then press Refresh catalog on the Providers page.".into()),
            _ => None,
        };
        let known = s.accounts();
        let why = why.or_else(|| (known.is_empty() && !self.apikeys_could()).then(|| "No accounts yet. Sign in to one below, and its models show up here.".into()));
        let accounts: Vec<_> = known.iter().filter_map(|a| self.account_tile(&a.provider, &a.profile, cx)).collect();
        let more = MORE.map(|(id, name, auth)| Login { id: id.into(), name: name.into(), auth: auth.into(), desc: String::new() });
        let logins = s.omp.login_catalog.iter().filter(|l| !NONE.contains(&l.id.as_str())).chain(more.iter().filter(|_| self.loaded));
        let new: Vec<_> = logins.filter(|l| !s.providers.contains_key(&l.id) || s.off(&l.id)).map(|l| self.login_line(l, cx)).collect();
        let other = press("sign-in-other", "Another one…").outline().on_click(cx.listener(|this, _, window, cx| this.sign_in(None, window, cx)));
        col()
            .children(why.map(empty))
            .child(tiles(330., 4, accounts))
            .children(self.apikeys_kept_off(cx))
            .child(heading("Add an account", "A console window of OMP opens, and for a plan your browser too. Luma never sees what you type there. When it waits for a key, press one: then the models show up here.", other))
            .child(tiles(250., 5, new).gap(px(8.)))
            .into_any_element()
    }

    /// An account: who it is, how full its fullest limit is, and its models. Of several, the one with the most left counts.
    fn account_tile(&self, provider: &str, profile: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = &self.state.snapshot;
        let p = s.providers.get(provider)?;
        let f = p.profiles.iter().find(|f| f.name == profile)?;
        let name = [&f.label, &p.display_name].into_iter().find(|n| !n.is_empty()).map_or(provider, |n| n);
        let name = own_words(provider, name, "").0.to_string();
        let limits = roomiest(s.omp.quotas.iter().filter(|q| q.provider == provider));
        let plan = limits.iter().find_map(|q| q.plan.clone()).filter(|p| !p.is_empty());
        // What only counts for one model says nothing about the plan.
        let whole = |q: &&&Quota| !limits.iter().any(|q| is_about(q, None)) || is_about(q, None);
        let fullest = limits.iter().filter(whole).max_by(|a, b| a.used_pct.total_cmp(&b.used_pct)).map(|q| {
            let resets = Some(format!("resets in {}", q.resets_in)).filter(|_| !q.resets_in.is_empty());
            let more = resets.into_iter().chain(q.email.clone().filter(|_| account(&s.omp.quotas, q).is_some())).chain(Some(age(q)).filter(|a| !a.is_empty())).collect::<Vec<_>>().join(" · ");
            col()
                .gap(px(6.))
                .child(row().justify_between().gap_2().child(div().min_w_0().truncate().text_size(px(12.5)).child(q.label.clone())).child(div().flex_none().text_size(px(12.5)).text_color(rgb(fullness(q.used_pct).unwrap_or(TEXT))).child(format!("{:.0}% used", q.used_pct))))
                .child(meter(q.used_pct / 100., fullness(q.used_pct).unwrap_or(maker(provider))))
                .child(small().truncate().child(more))
        });
        let limits = fullest.unwrap_or_else(|| say("Reports no limits."));
        // The header says already that OMP keeps the sign-ins.
        let who = Some(&f.status_text).filter(|t| !t.is_empty() && *t != "Linked in OMP").cloned();
        let starts = row().gap_2().pb(px(12.)).map(|d| match f.default_model.as_str() {
            "" => d.child(small().child("No default model")),
            model => d.child(small().flex_none().child("Default model")).child(pill(&format!("{provider}/{model}"), model.to_string())),
        });
        let (key, again) = ((provider.to_string(), profile.to_string()), provider.to_string());
        let models = press(SharedString::from(format!("models-{provider}")), format!("{} models", f.models.len())).outline().on_click(cx.listener(move |this, _, window, cx| this.show_models(&key.0, &key.1, window, cx)));
        let signing = self.providers.signing.as_deref() == Some(provider);
        let known = s.omp.login_catalog.iter().any(|l| l.id == provider) || MORE.iter().any(|l| l.0 == provider);
        let again = known.then(|| press(SharedString::from(format!("login-{provider}")), if signing { "Signing in…" } else { "Sign in again" }).ghost().disabled(self.providers.signing.is_some()).on_click(cx.listener(move |this, _, window, cx| this.sign_in(Some(&again), window, cx))));
        let title = row().gap(px(10.)).child(div().flex_none().size(px(10.)).rounded_full().bg(rgb(maker(provider)))).child(div().flex_1().min_w_0().truncate().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(name)).children(plan.map(tag));
        Some(
            aimed(tile().id(SharedString::from(format!("account-{provider}"))), Aim::Account(provider.into(), profile.into()), cx)
                .child(title)
                .children(who.map(|who| say(who).truncate().pl(px(20.))))
                .child(div().pt(px(14.)).pb(px(12.)).flex_1().child(limits))
                .child(starts)
                .children(self.cyber_line(provider, cx))
                .child(row().flex_wrap().gap_2().child(models).children(again))
                .into_any_element(),
        )
    }

    /// A provider without an account yet. All of it is its button.
    fn login_line(&self, l: &Login, cx: &mut Context<Self>) -> AnyElement {
        let signing = self.providers.signing.as_ref() == Some(&l.id);
        let id = l.id.clone();
        let (name, desc) = own_words(&l.id, &l.name, &l.desc);
        let how = if signing { "Signing in…" } else { match l.auth.as_str() { "OAuth" => "Your plan", "API key" => "API key", _ => "Plan or API key" } };
        let about = SharedString::from(desc.to_string());
        keyed(row().id(SharedString::from(format!("login-{id}"))))
            .test_support()
            .aria_label(format!("Sign in to {name}"))
            .min_w_0()
            .gap(px(10.))
            .px(px(12.))
            .h(px(44.))
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(LINE))
            .cursor_pointer()
            .hover(|d| d.border_color(rgb(LIGHT)).bg(rgb(RAISED)))
            .when(!about.is_empty(), |d| d.tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx)))
            .child(dot(maker(&id)))
            .child(div().flex_1().min_w_0().truncate().child(name.to_string()))
            .child(small().flex_none().text_color(rgb(if signing { WAIT } else { DIM })).child(how))
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.providers.signing.is_none() {
                    this.sign_in(Some(&id), window, cx)
                }
            }))
            .into_any_element()
    }

    pub fn models_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.providers.models.as_ref()?;
        let p = self.state.snapshot.providers.get(&open.provider)?;
        let f = p.profiles.iter().find(|f| f.name == open.profile)?;
        let find = open.filter.read(cx).value().trim().to_lowercase();
        let shown: Vec<_> = f.models.iter().filter(|m| format!("{} {}", m.id, m.name.as_deref().unwrap_or("")).to_lowercase().contains(&find)).collect();
        let rows = shown.iter().map(|m| {
            let usual = f.default_model == m.id;
            let (provider, model) = (open.provider.clone(), m.id.clone());
            keyed(entry(SharedString::from(format!("default-{}", m.id)), usual))
                .aria_label(m.id.clone())
                .child(row().gap_3().child(dot(maker(&format!("{}/{}", open.provider, m.id)))).child(col().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(m.id.clone())).child(small().truncate().child(about(m)))).children(crate::cyber::badge(&format!("{}/{}", open.provider, m.id))).when(usual, |d| d.child(div().flex_none().text_size(px(12.)).child("Default"))))
                .on_click(cx.listener(move |this, _, window, cx| this.change("ai_hub_set_omp_default_model", json!({ "provider": provider, "model": model }), window, cx, |_, _, _| {})))
        });
        let none = shown.is_empty().then(|| empty("No model like this."));
        let body = body("models").child(Input::new(&open.filter).bg(rgb(INSET))).child(col().children(rows)).children(none);
        let foot = foot().child(small().flex_1().child(format!("{} of {} models", shown.len(), f.models.len()))).child(self.cancel("Close", cx));
        Some(self.modal(580., own_words(&open.provider, &f.label, "").0.to_string(), "Pick the model that is filled in when you choose this account for a route. A new chat keeps the model used last.", body, foot, cx))
    }
}
