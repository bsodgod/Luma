//! The part "API keys" of Settings, the strip above the message box, and what a phone sees of them.

use super::{All, One, could, has_plan, key_is_off, lender, plans_own, why, with};
use crate::hub::{Route, Snapshot};
use crate::look::*;
use crate::settings::opening_with;
use crate::{Page, Luma};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};

const ABOUT: &str = "An API key is a long password, and the provider may charge you each time it is used. Luma only uses the keys that are on here. Your plans, such as Claude Pro or ChatGPT Plus, go on either way.";
const FOOT: &str = "This holds for everything Luma starts, not for OMP in a terminal or for other programs. A command that a chat runs can still read a key from a file by itself. While a key is off, commands and MCP servers do not get it from Windows either, except one that other programs need too, such as those of Amazon, Cloudflare and Hugging Face. Keys that you gave OMP's memory or voice in its own settings are not in this list. Luma still asks providers which models they have and what is left of your limits. No model answers then.";
/// Why a phone's switch is locked.
pub const ONLY_HERE: &str = "Only the PC can turn a key on.";
/// How many providers a search shows, and how many names a sentence has.
const FOUND: usize = 8;
const FEW: usize = 4;

/// What people call some of them. The others have OMP's name.
const NAMES: [(&str, &str); 8] = [
    ("anthropic", "Claude"), ("openai-codex", "ChatGPT"), ("google", "Gemini"), ("zai", "Z.AI"),
    ("opencode-zen", "OpenCode Zen"), ("opencode-go", "OpenCode Go"), ("xai", "xAI"), ("xai-oauth", "Grok"),
];
/// Two that have one key, by the account that it is from.
const PAIRS: [(&str, &str); 2] = [("opencode-zen", "OpenCode Zen and Go"), ("xai", "xAI and Grok")];

pub(super) fn name(id: &str, one: &One) -> String {
    let own = NAMES.iter().find(|n| n.0 == id).map(|n| n.1).or(Some(one.label.as_str()).filter(|l| !l.is_empty()));
    match own {
        Some(own) => own.into(),
        // The person made up the name of a server of their own.
        None if one.is_in("file") => id.into(),
        None => id.get(..1).map_or(String::new(), str::to_uppercase) + id.get(1..).unwrap_or_default(),
    }
}

pub(super) fn whose(name: &str) -> String {
    if name.ends_with('s') { format!("{name}'") } else { format!("{name}'s") }
}

/// "Coding, Research and 4 more"
pub fn few(names: &[String]) -> String {
    match names.get(..FEW).filter(|_| names.len() > FEW) {
        Some(start) => format!("{} and {} more", start.join(", "), names.len() - FEW),
        None => names.join(", "),
    }
}

/// A provider in the list.
#[derive(Debug, PartialEq)]
pub(super) struct Line {
    id: String,
    pub name: String,
    on: bool,
    /// Where the key is, and what happens with it.
    pub about: String,
    /// The routes that want it while it is off.
    pub wants: String,
}

fn place(one: &One) -> String {
    let at = |place: &String| match place.as_str() {
        "typed" | "stored" => "saved in OMP".to_string(),
        "file" => "in OMP's own file models.yml".into(),
        "env" if one.name.is_empty() => "set in Windows".into(),
        "env" => format!("set in Windows as {}", one.name),
        _ => format!("in a settings file (.env) as {}", one.name),
    };
    match &one.has[..] {
        [] => "No key yet.".into(),
        [first, more @ ..] => {
            let first = at(first);
            let more: String = more.iter().map(|m| format!(" Also {}.", at(m))).collect();
            format!("{}{}.{more}", first[..1].to_uppercase(), &first[1..])
        }
    }
}

/// `plan`: the person has one of this account. `maker`: they have one of the same maker, on whichever account.
fn outcome(id: &str, one: &One, plan: bool, maker: bool, holds: bool) -> &'static str {
    let own = plans_own(id, one);
    match (one.may, one.there()) {
        (on, false) => if on { "One you add will be used." } else { "One you add will not be used." },
        (true, _) if own => "This is the key of a plan. Used.",
        (false, _) if own => "This is the key of a plan. Not used.",
        (true, _) if plan && one.is_in("file") => "Used before your plan.",
        (true, _) if plan => "Your plan goes first. The key is used when the plan's sign-in fails, so its models say \"API key\".",
        (true, _) => "Used. It may cost money.",
        (false, _) if plan && !holds => "Not used, and with this OMP your plan is not either.",
        (false, _) if plan && one.whole => "Not used, and your plan is not either: models.yml sends this provider to another address.",
        (false, _) if maker => "Not used. Your plan goes on without it.",
        (false, _) => "Not used.",
    }
}

/// The routes with a model of this provider, by name.
fn routes(s: &Snapshot, ids: &[&str]) -> Vec<String> {
    let wants = |r: &Route| r.resolved.chain.iter().any(|step| ids.contains(&step.provider.as_str()));
    s.categories.iter().filter(|(_, r)| wants(r)).map(|(id, r)| if r.label.is_empty() { id.clone() } else { r.label.clone() }).collect()
}

fn line(id: &str, one: &One, all: &All, s: &Snapshot) -> Line {
    // The one that has its key from this account.
    let second = all.keys.iter().find(|(other, one)| lender(other, one) == Some(id));
    let pair = PAIRS.iter().find(|p| second.is_some() && p.0 == id).map(|p| p.1.to_string());
    let plan = one.plan || second.is_some_and(|(_, one)| one.plan);
    let ids: Vec<_> = std::iter::once(id).chain(second.map(|(other, _)| other.as_str())).collect();
    // Beside a plan nothing is missing.
    let names = if ids.iter().any(|id| s.off(id)) { routes(s, &ids) } else { vec![] };
    let wants = match names.len() {
        0 => String::new(),
        1 => format!("1 route wants it: {}.", names[0]),
        n => format!("{n} routes want it: {}.", few(&names)),
    };
    let maker = plan || has_plan(id, &all.keys) || has_plan(id, &all.rest);
    Line { id: id.into(), name: pair.unwrap_or_else(|| name(id, one)), on: one.may, about: format!("{} {}", place(one), outcome(id, one, plan, maker, all.holds)), wants }
}

/// Those with a key, or a decision about one, from A to Z.
pub(super) fn lines(all: &All, s: &Snapshot) -> Vec<Line> {
    let mut out: Vec<_> = all.keys.iter().filter(|(id, one)| lender(id, one).is_none()).map(|(id, one)| line(id, one, all, s)).collect();
    out.sort_by_key(|l| l.name.to_lowercase());
    out
}

/// Providers without a key whose name has these words in it, also those that were decided about.
pub(super) fn search(all: &All, s: &Snapshot, find: &str) -> Vec<Line> {
    let find = find.trim().to_lowercase();
    let fits = |(id, one): &(&String, &One)| !find.is_empty() && format!("{} {id}", name(id, one)).to_lowercase().contains(&find);
    let decided = all.keys.iter().filter(|(_, one)| !one.there());
    let mut out: Vec<_> = decided.chain(all.rest.iter().filter(|(id, _)| !all.keys.contains_key(*id))).filter(fits).map(|(id, one)| line(id, one, all, s)).collect();
    out.sort_by_key(|l| (!l.name.to_lowercase().starts_with(&find), l.name.to_lowercase()));
    out.truncate(FOUND);
    out
}

/// What the person has not heard of yet: keys that Luma left off or turned off by itself.
pub(super) fn news(all: &All) -> Option<String> {
    let mine = all.keys.iter().filter(|(id, one)| one.there() && !one.may && !one.by_you && lender(id, one).is_none());
    let (new, old): (Vec<_>, Vec<_>) = mine.partition(|(_, one)| !one.told);
    let named = |stopped: bool| new.iter().filter(|(_, one)| one.stopped == stopped).map(|(id, one)| name(id, one)).collect::<Vec<_>>();
    let gone = named(true);
    let gone = match gone.len() {
        0 => None,
        1 => Some(format!("You have a plan for {} now, so Luma turned its API key off.", gone[0])),
        _ => Some(format!("You have plans for these now, so Luma turned their API keys off: {}.", few(&gone))),
    };
    let names = named(false);
    let plans = all.keys.values().chain(all.rest.values()).any(|one| one.plan);
    let then = if plans { " Your plans work as before." } else { "" };
    let found = Some(match names.len() {
        0 => return gone,
        _ if all.damaged && old.is_empty() => format!("Luma could not read its list of allowed API keys, so all of them are off now: {}.", few(&names)),
        // Not the first ones that Luma found.
        1 if !old.is_empty() || all.keys.values().any(|one| one.by_you) => format!("Luma found a new API key and leaves it unused: {}.{then}", names[0]),
        1 => format!("Luma found an API key and leaves it unused: {}.{then}", names[0]),
        n => format!("Luma found {n} API keys and leaves them unused: {}.{then}", few(&names)),
    });
    Some(gone.into_iter().chain(found).collect::<Vec<_>>().join(" "))
}

/// The part as a phone gets it. A switch that is off is locked there.
pub fn told(luma: &Luma) -> Value {
    items(&lines(&luma.parts.apikeys.now, &luma.state.snapshot))
}

pub(super) fn items(lines: &[Line]) -> Value {
    // The phone shows why a switch is locked in place of the rest.
    let locked = |l: &Line| if l.on { String::new() } else { [&l.about, &l.wants, ONLY_HERE].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(" ") };
    let one = |l: &Line| json!({ "key": format!("apikeys:{}", l.id), "title": l.name, "about": l.about, "kind": "switch", "value": l.on, "all": [], "locked": locked(l) });
    json!({ "name": "API keys", "items": lines.iter().map(one).collect::<Vec<_>>() })
}

impl Luma {
    /// Opens the part.
    pub fn apikeys_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.show_keys();
        self.go(Page::Settings, window, cx);
    }

    /// The button that does so.
    pub fn apikeys_button(&self, id: &'static str, cx: &mut Context<Self>) -> component::button::Button {
        button(id, "API keys").on_click(cx.listener(|this, _, window, cx| this.apikeys_open(window, cx)))
    }

    fn apikeys_line(&self, l: Line, first: bool, cx: &mut Context<Self>) -> Div {
        let id = l.id.clone();
        let switch = Switch::new(SharedString::from(format!("apikey-{id}"))).accessibility_label(format!("Use the API key of {}", l.name)).checked(l.on).on_click(cx.listener(move |this, on: &bool, window, cx| {
            if let Err(why) = this.apikeys_set(&id, *on, window, cx) {
                this.fail(why, window, cx);
            }
        }));
        let words = col().gap(px(2.)).child(div().font_weight(FontWeight::MEDIUM).child(l.name)).child(say(l.about));
        let words = words.when(!l.wants.is_empty(), |d| d.child(say(l.wants).text_color(rgb(WAIT))));
        labeled(words, switch).gap_x_6().py(px(12.)).when(!first, |d| d.border_t_1().border_color(rgb(LINE)))
    }

    pub fn apikeys_part(&self, cx: &mut Context<Self>) -> Div {
        let (part, s) = (&self.parts.apikeys, &self.state.snapshot);
        let all = &part.now;
        let again = press("apikeys-look", if part.looking { "Looking…" } else { "Look again" }).outline().disabled(part.looking).on_click(cx.listener(|this, _, window, cx| this.apikeys_look(window, cx)));
        let find = part.find.read(cx).value().to_string();
        let found = search(all, s, &find);
        let mut shown = lines(all, s);
        // One that was found and decided about stays where it is as long as it is looked for.
        shown.retain(|l| found.iter().all(|f| f.id != l.id));
        shown.sort_by_key(|l| !part.first.contains(&l.id));
        let warn = |text: String| div().pb(px(12.)).text_size(px(12.5)).text_color(rgb(WAIT)).child(text);
        let failed = all.wrong.as_ref().map(|why| warn(format!("Luma could not look for API keys: {why} A key that is not listed here is not used.")));
        let damaged = (all.damaged && !shown.iter().any(|l| l.on)).then(|| warn("Luma could not read its list of allowed keys, so all of them are off now. Turn on the ones you want.".into()));
        let whole: Vec<_> = shown.iter().filter(|l| !all.holds && !l.on).map(|l| l.name.clone()).collect();
        let moved = (!whole.is_empty()).then(|| warn(format!("This OMP is newer than Luma knows. To be safe, a provider whose key is off is left out whole, with its plan: {}. Turn the key on to use it, or wait for a newer Luma.", few(&whole))));
        let none = (shown.is_empty() && (part.looking || all.wrong.is_none())).then(|| empty(if part.looking { "Looking for API keys…" } else { "Luma found no API key on this PC." }));
        let shown: Vec<_> = shown.into_iter().enumerate().map(|(i, l)| self.apikeys_line(l, i == 0, cx)).collect();
        let nobody = (found.is_empty() && !find.trim().is_empty()).then(|| say("No provider like this.").py(px(12.)));
        let found: Vec<_> = found.into_iter().enumerate().map(|(i, l)| self.apikeys_line(l, i == 0, cx)).collect();
        col()
            .child(opening_with("API keys", ABOUT, again))
            .children(failed)
            .children(damaged)
            .children(moved)
            .children(none)
            .children(shown)
            .child(heading("Other providers", "Decide before there is a key.", div()))
            .child(Input::new(&part.find).bg(rgb(INSET)))
            .children(nobody)
            .children(found)
            .child(small().pt(px(26.)).child(FOOT))
    }

    /// Above the message box: keys that Luma left off, and why the model of this chat cannot answer.
    pub(super) fn apikeys_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let news = news(&self.parts.apikeys.now).map(|text| {
            let ok = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                if let Err(why) = with(|s| s.heard()) {
                    this.fail(why, window, cx);
                }
                this.apikeys_wall(window, cx);
                cx.notify();
            };
            let choose = button("apikeys-choose", "Choose").outline().on_click(cx.listener(move |this, _, window, cx| {
                ok(this, window, cx);
                this.apikeys_open(window, cx);
            }));
            let ok = button("apikeys-ok", "OK").ghost().on_click(cx.listener(move |this, _, window, cx| ok(this, window, cx)));
            strip(text, row().child(choose).child(ok))
        });
        let here = self.apikeys_here().map(|(text, sign_in)| {
            let sign_in = sign_in.then(|| button("apikeys-sign-in", "Sign in").outline().on_click(cx.listener(|this, _, window, cx| this.go(Page::Providers, window, cx))));
            strip(text, row().children(sign_in).child(self.apikeys_button("apikeys-here", cx).outline()))
        });
        (news.is_some() || here.is_some()).then(|| col().w_full().children(news).children(here).into_any_element())
    }

    /// What keeps the chat on screen from an answer, and whether a sign-in would help.
    fn apikeys_here(&self) -> Option<(String, bool)> {
        let s = &self.state.snapshot;
        // The last answer says so already.
        let said = self.chat().and_then(|c| c.outcome()).and_then(|o| o.error).is_some_and(|e| key_is_off(&e));
        match self.model() {
            Some(model) => self.apikeys_why(&model).filter(|_| !said).map(|why| (why, false)),
            None => (self.loaded && self.apikeys_could() && !self.state.snapshot.unlisted()).then(|| (NOTHING.into(), true)),
        }
        .filter(|_| s.omp.installed)
    }

    /// Why this "provider/model" may not be used, if its key is off and nothing else is there.
    pub fn apikeys_why(&self, model: &str) -> Option<String> {
        let (s, provider) = (&self.state.snapshot, model.split('/').next()?);
        s.off(provider).then(|| s.keys.get(provider).map(|one| why(provider, one))).flatten()
    }

    /// The same before a message is sent.
    pub fn apikeys_allowed(&self, model: &str) -> Result<(), String> {
        self.apikeys_why(model).map_or(Ok(()), Err)
    }

    /// What is wrong when there is no model at all.
    pub fn apikeys_none(&self) -> &'static str {
        none(&self.state.snapshot)
    }

    /// Under the accounts of the page Providers: those that are not among them because their key is off.
    pub fn apikeys_kept_off(&self, cx: &mut Context<Self>) -> Option<Div> {
        let s = &self.state.snapshot;
        let off: Vec<_> = lines(&self.parts.apikeys.now, s).into_iter().filter(|l| s.off(&l.id)).map(|l| l.name).collect();
        let text = match off.len() {
            0 => return None,
            1 => format!("1 API key is off: {}.", off[0]),
            n => format!("{n} API keys are off: {}.", few(&off)),
        };
        Some(row().flex_wrap().gap_3().pt(px(14.)).child(say(text)).child(self.apikeys_button("apikeys-off", cx).outline()))
    }
}

/// When every account is gone because its key is off.
const NOTHING: &str = "There is no model to ask. Sign in to a provider, or allow one of your API keys in Settings.";

/// What is wrong when there is no model at all.
pub fn none(s: &Snapshot) -> &'static str {
    match () {
        _ if s.unlisted() => crate::hub::UNLISTED,
        _ if could(s) => NOTHING,
        _ => "There is no model to ask. Sign in to a provider first.",
    }
}

/// Why a route cannot run at all, if that is for keys that are off.
pub fn lacking(s: &Snapshot, route: &Route) -> Option<String> {
    let chain = &route.resolved.chain;
    let mut names: Vec<_> = chain.iter().map(|step| name(&step.provider, &s.keys.get(&step.provider).cloned().unwrap_or_default())).collect();
    names.dedup();
    let all = !chain.is_empty() && chain.iter().all(|step| s.off(&step.provider));
    all.then(|| format!("Every model of this route needs an API key that is off: {}. Turn it on in Settings, or pick another model in Routing.", few(&names)))
}

/// Who runs an agent of this route when its first model needs a key that is off. The backend would only try that one.
pub fn instead<'a>(s: &Snapshot, route: &'a Route) -> Option<(&'a str, &'a str)> {
    let chain = &route.resolved.chain;
    s.off(&chain.first()?.provider).then_some(())?;
    chain.iter().find(|step| s.has(&step.provider, &step.model)).map(|step| (step.provider.as_str(), step.model.as_str()))
}

fn strip(text: String, buttons: Div) -> Div {
    let words = div().flex_1().min_w(px(180.)).py(px(3.)).text_size(px(12.)).child(text);
    row().w_full().flex_wrap().gap_x_3().gap_y_1().py(px(5.)).child(dot(WAIT)).child(words).child(buttons.flex_none().gap_2())
}

