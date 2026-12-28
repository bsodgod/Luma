//! Category routing: which model each kind of task goes to.

mod told;

use crate::{Answer, Luma, unanswered};
use crate::dialog::{body, drop_form, foot, once, put_back, wrong};
use crate::hub::{Account, Mcp, Route, Snapshot, Step, Target, Tested, by_use};
use crate::look::*;
use crate::menu::{Aim, aimed};
use crate::versus::{favorite, ranked, tally};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

const GROUPS: [(&str, &str); 7] = [("all", "All"), ("engineering", "Engineering"), ("analysis", "Analysis"), ("research", "Research"), ("creative", "Creative"), ("automation", "Automation"), ("custom", "Custom")];
const EFFORTS: [&str; 3] = ["fast", "balanced", "deep"];
const COLUMNS: [Column; 6] = [(1.3, 150.), (1.2, 150.), (0.9, 110.), (0.8, 85.), (0., 74.), (0., 62.)];

/// The kinds of models that suit each route: the main one, and one of the other maker for when that fails or is used up.
const MIX: [(&str, &str, &str); 22] = [
    ("3d", "opus", "astra"),
    ("architecture", "opus", "astra"),
    ("art", "opus", "sol"),
    ("automation", "sol", "sonnet"),
    ("brainstorming", "sonnet", "sol"),
    ("coding", "astra", "opus"),
    ("data", "sol", "sonnet"),
    ("debugging", "astra", "opus"),
    ("design", "opus", "sol"),
    ("devops", "sol", "sonnet"),
    ("frontend", "opus", "astra"),
    ("general", "haiku", "luna"),
    ("performance", "astra", "opus"),
    ("reading", "haiku", "luna"),
    ("research", "sonnet", "astra"),
    ("reversing", "astra", "opus"),
    ("review", "opus", "astra"),
    ("security", "opus", "astra"),
    ("summarization", "haiku", "luna"),
    ("testing", "sol", "sonnet"),
    ("translation", "haiku", "luna"),
    ("writing", "sonnet", "sol"),
];

pub struct Routing {
    filter: Entity<InputState>,
    group: &'static str,
    prompt: Entity<InputState>,
    pub testing: bool,
    tested: Option<Tested>,
    pub form: Option<Form>,
    /// Those that were put aside with something in them, by a click beside them or by Escape.
    left: Vec<Form>,
    /// Ids of new routes that the state does not show yet. A second one of that name would take the place of the first.
    pub given: BTreeSet<String>,
    mover: Mover,
    _typing: [Subscription; 2],
}

/// Moves routes from API keys to plans, one after the other.
#[derive(Default)]
struct Mover {
    /// What the backend is still to save, and whether the route leaves an account that is there.
    left: Vec<(Value, bool)>,
    /// How many left such an account, and what the backend said about the last one it did not save.
    moved: usize,
    why: Option<String>,
    /// Routes it did not save. They are only tried again when the person refreshes or replaces routes, or after a start.
    refused: BTreeSet<String>,
    /// The run of the backend in which routes are being replaced, by this or an import. Nothing else starts on them then.
    busy: Option<usize>,
    /// Counts the times that happened, so that an answer to an earlier one is known.
    turn: usize,
    /// The person knows about routes that have to stay on an API key.
    told: bool,
}

pub struct Form {
    /// The route's id; None for a new one.
    id: Option<String>,
    builtin: bool,
    group: String,
    effort: String,
    name: Entity<InputState>,
    hint: Entity<TextareaState>,
    main: Pick,
    spare: Pick,
    /// Narrows the list of main models.
    find: Entity<InputState>,
    /// The same for the fallback, when there are too many to show.
    find_spare: Entity<InputState>,
    /// The MCP servers to attach; None leaves them as they are.
    mcps: Option<Vec<String>>,
    /// What it was opened with.
    was: Option<Typed>,
    /// The same with a model that Luma offered. As long as only that differs, the person has changed nothing.
    offered: Option<Typed>,
    saving: bool,
    wrong: Option<String>,
    _typing: [Subscription; 2],
}

impl Form {
    fn typed(&self, cx: &App) -> Typed {
        Typed { name: self.name.read(cx).value().to_string(), hint: self.hint.read(cx).value().to_string(), effort: self.effort.clone(), models: [self.main.clone(), self.spare.clone()], mcps: self.mcps.clone() }
    }

    fn changed(&self, cx: &App) -> bool {
        let typed = Some(self.typed(cx));
        self.was != typed && self.offered != typed
    }

    /// It opens again in place of one that was just made from the route as it is now.
    fn instead_of(mut self, new: Form) -> Form {
        if self.id.is_some() && self.was != new.was {
            (self.was, self.wrong) = (new.was, Some("This route was changed since you typed this. Saving replaces it.".into()));
        }
        self
    }

    /// Tells this form from every other one, whatever is typed in it.
    fn number(&self) -> EntityId {
        self.name.entity_id()
    }
}

/// What stands in a form.
#[derive(Clone, PartialEq)]
struct Typed {
    name: String,
    hint: String,
    effort: String,
    models: [Pick; 2],
    mcps: Option<Vec<String>>,
}

/// The models of a route with another main one: the one it has now goes behind that.
fn offered(offer: Pick, [own, spare]: &[Pick; 2]) -> [Pick; 2] {
    let behind = if own.model.is_empty() || own.half() == offer.half() { spare } else { own };
    [offer, behind.clone()]
}

/// A chosen model; no provider means none is chosen.
#[derive(Clone, Debug, Default, PartialEq)]
struct Pick {
    provider: String,
    profile: String,
    model: String,
}

/// The newest model of a kind among "provider/model" names, and its maker in the backend's words.
fn newest<'a>(choices: &'a [String], kind: &str) -> Option<(&'static str, &'a str)> {
    let (maker, own) = if matches!(kind, "opus" | "sonnet" | "haiku") { ("claude", "anthropic/") } else { ("openai", "openai-codex/") };
    // Longer numbers are dates, not versions.
    let version = |id: &str| id.split(['-', '.']).filter(|p| p.len() < 4).filter_map(|p| p.parse().ok()).collect::<Vec<u32>>();
    let all = choices.iter().filter_map(|c| c.strip_prefix(own)).filter(|id| *id != kind && id.split('-').any(|p| p == kind));
    all.max_by_key(|id| (version(id), std::cmp::Reverse(id.len()))).map(|id| (maker, id))
}

/// Which models a route gets of those there are: the main one and its fallback.
fn mixed<'a>(id: &str, choices: &'a [String]) -> Option<[Option<(&'static str, &'a str)>; 2]> {
    let (_, main, spare) = MIX.iter().find(|(route, ..)| *route == id)?;
    match (newest(choices, main), newest(choices, spare)) {
        (None, None) => None,
        (None, spare) => Some([spare, None]),
        both => Some([both.0, both.1]),
    }
}

/// The models that `mixed` may give to routes. By itself Luma takes none that may cost money; a click is a yes to them.
fn mixable(s: &Snapshot, clicked: bool) -> Vec<String> {
    s.choices().into_iter().filter(|c| clicked || s.mark(c).is_empty()).collect()
}

/// What the backend takes in to give every built-in route its mixed models. It has no routes if there are no models for them.
fn mix(s: &Snapshot, clicked: bool) -> Value {
    let choices = mixable(s, clicked);
    let half = |m: Option<(&str, &str)>| m.map(|(provider, model)| json!({ "provider": provider, "model": model }));
    let route = |(id, r): (&String, &Route)| {
        let [main, spare] = mixed(id, &choices)?;
        Some((id.clone(), json!({ "label": r.label, "description": r.description, "group": r.group, "effort": r.effort, "primary": half(main), "fallback": half(spare) })))
    };
    let mut config = json!({ "format": "ai-orchestrator-routing-v3", "categories": s.categories.iter().filter_map(route).collect::<Map<_, _>>() });
    // A new Luma has the fallback switched off. From then on that switch is the person's.
    if !clicked && s.categories.values().all(|r| target(r).0.is_empty()) {
        config["settings"] = json!({ "autoFallback": true });
    }
    config
}

/// Whether the models of Claude that `mixed` would take may cost money. Those of GPT are always from the plan.
fn mix_costs(s: &Snapshot) -> bool {
    s.may_cost("anthropic") && s.choices().iter().any(|c| c.starts_with("anthropic/"))
}

/// An account and a model.
type Half = (String, String);

/// A route's main model and its fallback, with the plan for each account that is paid by use if the plan has the model.
fn planned(s: &Snapshot, main: &Half, spare: Option<&Half>) -> (Half, Option<Half>) {
    let better = |half: &Half| s.plan_for(&half.0, &half.1).map_or_else(|| half.clone(), |(plan, model)| (plan.into(), model));
    let new = better(main);
    // The same model twice is no fallback. The account that is paid by use can still be one for the plan.
    let spare = spare.and_then(|spare| match better(spare) {
        same if same == new && new == *main => Some(spare.clone()),
        same if same == new => s.signed_in(&main.0).map(|_| main.clone()),
        other => Some(other),
    });
    (new, spare)
}

/// What becomes of routes on accounts that are paid by use.
#[derive(Default)]
struct Plans {
    /// As in `Mover`. Without an API key "openai" already means the plan, so then a route leaves nothing.
    moves: Vec<(Value, bool)>,
    /// How many routes stay because the backend takes none with an account that is not signed in, and those accounts.
    stuck: usize,
    missing: BTreeSet<String>,
}

/// Looks for the routes that a plan can take over. Those that are `kept` stay as they are.
fn to_plans(s: &Snapshot, kept: impl Fn(&String) -> bool) -> Plans {
    let mut plans = Plans::default();
    for (id, r) in s.categories.iter().filter(|(id, _)| !kept(id)) {
        let step = |role: &str| r.resolved.chain.iter().find(|s| s.role == role);
        // Without a model of its own a route gets the account's usual one.
        let half = |t: &Target, role: &str| {
            let model = t.model.clone().filter(|m| !m.is_empty()).or_else(|| Some(step(role)?.model.clone()));
            Some((t.provider.clone().filter(|p| !p.is_empty())?, model.unwrap_or_default()))
        };
        let Some(main) = half(&r.primary, "primary") else { continue };
        let spare = r.fallback.as_ref().and_then(|t| half(t, "fallback"));
        let (new, new_spare) = planned(s, &main, spare.as_ref());
        if new == main && new_spare == spare {
            continue;
        }
        let leaves = |role: &str, old: Option<&Half>, new: Option<&Half>| old != new && step(role).is_some_and(|s| s.ready && by_use(&s.provider) && new.is_some_and(|new| new.0 != s.provider));
        let paid = leaves("primary", Some(&main), Some(&new)) || leaves("fallback", spare.as_ref(), new_spare.as_ref());
        let there = |role: &str, old: Option<&Half>, new: Option<&Half>| new.is_none() || old.map(|h| &h.0) != new.map(|h| &h.0) || step(role).is_some_and(|s| s.ready);
        if !there("primary", Some(&main), Some(&new)) || !there("fallback", spare.as_ref(), new_spare.as_ref()) {
            if paid {
                plans.stuck += 1;
                plans.missing.extend(r.resolved.chain.iter().filter(|s| !s.ready).map(|s| s.provider.clone()));
            }
            continue;
        }
        let (fallback, fallback_model) = new_spare.map_or((Value::Null, String::new()), |(provider, model)| (provider.into(), model));
        let label = if r.label.is_empty() { id } else { &r.label };
        plans.moves.push((json!({ "id": id, "label": label, "primaryProvider": new.0, "primaryModel": new.1, "fallbackProvider": fallback, "fallbackModel": fallback_model }), paid));
    }
    plans
}

impl Pick {
    fn half(&self) -> Option<Half> {
        (!self.provider.is_empty()).then(|| (self.provider.clone(), self.model.clone()))
    }

    /// The same with another account and model.
    fn with(self, s: &Snapshot, (provider, model): Half) -> Self {
        let profile = if self.provider == provider { self.profile } else { s.signed_in(&provider).map_or_else(|| "omp".into(), |f| f.name.clone()) };
        Self { provider, profile, model }
    }

    fn of(a: &Account) -> Self {
        Self { provider: a.provider.clone(), profile: a.profile.clone(), model: a.default_model.clone() }
    }

    fn name(&self) -> String {
        match (self.provider.as_str(), self.model.as_str()) {
            ("", _) => "No provider chosen".into(),
            (provider, "") => format!("{provider}/no model chosen"),
            (provider, model) => format!("{provider}/{model}"),
        }
    }
}

impl Routing {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter routes (e.g. coding, reversing, 3d)…"));
        let prompt = cx.new(|cx| InputState::new(window, cx).placeholder("Describe a task to see which category, OMP provider, model, and tools it resolves to…"));
        let _typing = [
            cx.subscribe(&filter, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }),
            cx.subscribe_in(&prompt, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::PressEnter { .. }) { this.test_prompt(window, cx) }),
        ];
        Self { filter, group: "all", prompt, testing: false, tested: None, form: None, left: vec![], given: BTreeSet::new(), mover: Mover::default(), _typing }
    }

    /// Closes the form. What was changed in it is there again when it opens the next time.
    pub fn put_aside(&mut self, cx: &App) {
        self.left.extend(self.form.take().filter(|f| f.changed(cx)));
    }

    /// The form, unless it is being saved. What is changed then would be lost.
    fn open(&mut self) -> Option<&mut Form> {
        self.form.as_mut().filter(|f| !f.saving)
    }

    fn forget(&mut self, which: impl Fn(&Form) -> bool) {
        drop_form(&mut self.form, &mut self.left, which);
    }

    /// Whether something stands in a form that is not saved.
    pub fn wrote(&self, cx: &App) -> bool {
        self.form.iter().chain(&self.left).any(|f| f.changed(cx))
    }
}

fn text(value: &Option<String>, or: &str) -> String {
    value.clone().filter(|v| !v.is_empty()).unwrap_or_else(|| or.into())
}

fn group(route: &Route) -> &str {
    route.group.as_deref().unwrap_or(if route.builtin { "engineering" } else { "custom" })
}

/// What a route uses: what it resolves to, or else what it asks for. Both are empty until the person picks a model.
fn target(route: &Route) -> (String, String) {
    let (r, p) = (&route.resolved, &route.primary);
    match text(&r.provider.clone().or(p.provider.clone()), "") {
        provider if provider.is_empty() => Default::default(),
        provider => (provider, text(&r.model.clone().or(p.model.clone()), "default")),
    }
}

/// The OMP agent that follows a route. OMP has its own names for some.
fn agent(id: &str) -> String {
    match id {
        "reading" => "scout",
        "review" => "reviewer",
        "security" => "security-reviewer",
        "coding" | "general" => "task",
        "summarization" => "sonic",
        "debugging" => "debugger",
        "architecture" => "architect",
        "frontend" => "frontend",
        "reversing" => "reverser",
        "testing" => "tester",
        "research" => "researcher",
        "design" => "designer",
        "performance" => "perf",
        "devops" => "devops",
        "data" => "data",
        "writing" => "writer",
        "art" => "artist",
        "3d" => "modeler-3d",
        "automation" => "automator",
        "brainstorming" => "brainstormer",
        "translation" => "translator",
        _ => return format!("luma-{}", id.split('_').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-").trim_matches('-')),
    }
    .into()
}

/// Why nothing new can be made yet: nobody knows which ids are taken.
pub const UNREAD: &str = "Luma has not read your settings yet. Try again in a moment.";

/// How long the instructions of a route may be, as the backend counts.
const MOST_HINT: usize = 600;

fn too_long(hint: &str) -> Option<String> {
    let long = hint.encode_utf16().count();
    (long > MOST_HINT).then(|| format!("The instructions are {long} characters long, {MOST_HINT} is the most."))
}

/// The id of something new, made of its name, or why it gets none. A name in other letters gives none, so it gets a number.
pub fn free_id(name: &str, kind: &str, taken: impl Fn(&str) -> bool) -> Result<String, String> {
    // The backend takes 32 characters.
    let id: String = slug(name).chars().take(32).collect();
    match id.trim_end_matches(['-', '_']) {
        "" => Ok((1..).map(|n| format!("{kind}-{n}")).find(|id| !taken(id)).unwrap_or_default()),
        id if taken(id) => Err(format!("There already is a {kind} named {id}. Pick another name.")),
        id => Ok(id.into()),
    }
}

pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        match c {
            'a'..='z' | '0'..='9' | '_' | '-' => out.push(c),
            'A'..='Z' => out.push(c.to_ascii_lowercase()),
            _ if out.ends_with('-') => {}
            _ => out.push('-'),
        }
    }
    out.trim_matches(['-', '_']).into()
}

impl Luma {
    fn test_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.routing.prompt.read(cx).value().trim().to_string();
        if !prompt.is_empty() {
            self.tool("ai_hub_classify_task", json!({ "prompt": prompt }), window, cx, |this, answer, _, _| this.routing.tested = serde_json::from_value(answer.data).ok());
        }
    }

    pub fn edit_route(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let route = id.as_ref().and_then(|id| self.state.snapshot.categories.get(id)).cloned().unwrap_or_default();
        // While a route runs on its fallback, what it resolves to is not its main model.
        let own = route.resolved.chain.iter().any(|s| s.selected && s.role == "primary");
        let (r, p) = (&route.resolved, &route.primary);
        let mut main = match &id {
            Some(_) if own => Pick { provider: text(&r.provider, ""), profile: text(&r.profile, "omp"), model: text(&r.model, "") },
            Some(_) => Pick { provider: text(&p.provider, ""), profile: text(&p.profile, "omp"), model: text(&p.model, "") },
            None => Pick::default(),
        };
        // By OMP's name for the provider; the route itself may still use Luma's own.
        let spare = route.resolved.chain.iter().find(|s| s.role == "fallback");
        let mut spare = spare.map_or(Pick::default(), |s| Pick { provider: s.provider.clone(), profile: s.profile.clone(), model: s.model.clone() });
        // A route that is still to move opens with the plan, so that only a click puts it on the API key for good.
        if let Some(half) = main.half().filter(|_| id.as_ref().is_some_and(|id| !self.saved.keyed.contains(id))) {
            let s = &self.state.snapshot;
            let (new, new_spare) = planned(s, &half, spare.half().as_ref());
            (main, spare) = (main.with(s, new), new_spare.map_or(Pick::default(), |new| spare.with(s, new)));
        }
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Smart Contracts").default_value(route.label.clone()));
        let hint = cx.new(|cx| TextareaState::new(window, cx).placeholder("Short guidance added to every task on this route").auto_grow(3, 8).default_value(route.system_hint.clone().unwrap_or_default()));
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Filter models…"));
        let find_spare = cx.new(|cx| InputState::new(window, cx).placeholder("Filter models…"));
        let _typing = [&find, &find_spare].map(|find| cx.subscribe(find, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }));
        let mut form = Form {
            builtin: route.builtin,
            group: if id.is_some() { group(&route).into() } else { "custom".into() },
            effort: text(&route.effort, "balanced"),
            mcps: None,
            was: None,
            offered: None,
            saving: false,
            wrong: None,
            id, name, hint, main, spare, find, find_spare, _typing,
        };
        form.was = Some(form.typed(cx));
        self.routing.put_aside(cx);
        if let Some(left) = put_back(&mut self.routing.left, |left| left.changed(cx), |left| left.id == form.id) {
            form = left.instead_of(form);
        }
        if form.id.is_none() {
            form.name.update(cx, |name, cx| name.focus(window, cx));
        }
        self.routing.form = Some(form);
        cx.notify();
    }

    /// Opens a route with another main model, and with the one it has now behind it. Nothing changes until it is saved.
    fn offer_route(&mut self, id: &str, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_route(Some(id.into()), window, cx);
        let (s, Some(form)) = (&self.state.snapshot, &mut self.routing.form) else { return };
        let (Some((provider, model)), Some(was)) = (model.split_once('/'), &form.was) else { return };
        // From what the route has, for the form may have been put aside with this offer in it.
        let models = offered(Pick::default().with(s, (provider.into(), model.into())), &was.models);
        form.offered = Some(Typed { models: models.clone(), ..was.clone() });
        [form.main, form.spare] = models;
    }

    fn save_route(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (there, given) = (&self.state.snapshot.categories, &mut self.routing.given);
        let Some(form) = self.routing.form.as_mut().filter(|f| !f.saving) else { return };
        cx.notify();
        let label = form.name.read(cx).value().trim().to_string();
        let hint = form.hint.read(cx).value().trim().to_string();
        let id = match &form.id {
            Some(id) => Ok(id.clone()),
            None if label.is_empty() => Err("Give the route a name first.".into()),
            None if !self.loaded => Err(UNREAD.into()),
            None => free_id(&label, "route", |id| there.contains_key(id) || given.contains(id)),
        };
        let id = match too_long(&hint).map_or(id, Err) {
            Ok(id) => id,
            Err(why) => return form.wrong = Some(why),
        };
        if form.id.is_none() {
            given.insert(id.clone());
        }
        (form.saving, form.wrong) = (true, None);
        let mut args = json!({
            "id": id,
            "label": if label.is_empty() { &id } else { &label },
            "group": form.group,
            "effort": form.effort,
            "systemHint": hint,
        });
        if let Some(mcps) = &form.mcps {
            args["mcps"] = json!(mcps);
        }
        let (number, main, spare) = (form.number(), form.main.clone(), form.spare.clone());
        self.put_route(args, main, spare, window, cx, move |this, answer, window, cx| match answer {
            Ok(answer) => {
                // It can have been put aside meanwhile, and another one be open.
                this.routing.forget(|f| f.number() == number);
                this.say(answer.text.lines().next().unwrap_or("Saved").to_string(), window, cx);
            }
            Err(why) => {
                let r = &mut this.routing;
                r.given.remove(&id);
                r.form.iter_mut().chain(&mut r.left).filter(|f| f.number() == number).for_each(|f| (f.saving, f.wrong) = (false, Some(why.clone())));
                if r.form.as_ref().is_none_or(|f| f.number() != number) {
                    this.fail(why, window, cx);
                }
            }
        });
    }

    /// Has the backend save a route with these models, of which the second may be none. `args` holds the rest of it, and
    /// what is not in there stays as it is. `then` hears how it went.
    fn put_route(&mut self, mut args: Value, main: Pick, spare: Pick, window: &Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Answer, String>, &mut Window, &mut Context<Self>) + 'static) {
        let id = args["id"].as_str().unwrap_or_default().to_string();
        let (main_half, spare_half) = (main.half(), spare.half());
        // Picked by hand, an account that is paid by use is meant, also when the plan is not there at the moment.
        let paid = [&main, &spare].iter().any(|p| by_use(&p.provider));
        let better = main_half.is_some_and(|main| planned(&self.state.snapshot, &main, spare_half.as_ref()) != (main, spare_half));
        let keyed = better || paid && self.saved.keyed.contains(&id);
        (args["primaryProvider"], args["primaryProfile"], args["primaryModel"]) = (main.provider.into(), main.profile.into(), main.model.into());
        args["fallbackProvider"] = if spare.provider.is_empty() { Value::Null } else { spare.provider.into() };
        (args["fallbackProfile"], args["fallbackModel"]) = (spare.profile.into(), spare.model.into());
        self.routing.mover.left.retain(|(args, _)| args["id"] != id);
        self.request(json!({ "tool": "ai_hub_upsert_category", "args": args }), window, cx, move |this, answer, window, cx| {
            let saved = answer.is_ok();
            if saved {
                let changed = if keyed { this.saved.keyed.insert(id) } else { this.saved.keyed.remove(&id) };
                if changed {
                    this.save(window, cx);
                }
                this.routes_chosen(window, cx);
            }
            then(this, answer, window, cx);
            if saved {
                this.refresh(window, cx);
            }
        });
    }

    /// From now on the routes are the person's own.
    pub fn routes_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.saved.first_routes) {
            self.save(window, cx);
        }
    }

    /// Gives a new Luma its mixed routes, as soon as there is a model for them, and keeps routes on plans.
    pub fn sync_routes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.routing.mover.busy == Some(self.run) {
            return;
        }
        if !self.saved.first_routes {
            return self.favor_plans(window, cx);
        }
        let (snapshot, choices) = (&self.state.snapshot, mixable(&self.state.snapshot, false));
        let model = |t: Option<&Target>| t.and_then(|t| t.model.clone()).unwrap_or_default();
        let wanted: Vec<_> = snapshot.categories.iter().filter_map(|(id, r)| Some((r, mixed(id, &choices)?))).collect();
        let there = wanted.iter().all(|(r, [main, spare])| [model(Some(&r.primary)), model(r.fallback.as_ref())] == [main, spare].map(|m| m.map_or("", |m| m.1)));
        if !there {
            return self.mix_routes(false, window, cx);
        }
        if !wanted.is_empty() && wanted.iter().all(|(_, [_, spare])| spare.is_some()) {
            // Both makers are there. Until then, a second sign-in still changes the routes.
            self.routes_chosen(window, cx);
        }
        self.favor_plans(window, cx);
    }

    /// Routes are about to be replaced, so the moves that are left are off, and none starts until `free_routes`.
    pub fn hold_routes(&mut self) -> usize {
        let mover = &mut self.routing.mover;
        mover.left.clear();
        mover.busy = Some(self.run);
        mover.turn += 1;
        mover.turn
    }

    /// The backend has answered to what began with this `turn`.
    pub fn free_routes(&mut self, turn: usize) {
        if self.routing.mover.turn == turn {
            self.routing.mover.busy = None;
        }
    }

    /// Routes that a plan did not get are tried again with the next state.
    pub fn retry_routes(&mut self) {
        self.routing.mover.refused.clear();
    }

    /// These routes were written without the person picking an account for each, so they go to plans again.
    pub fn unkey<'a>(&mut self, ids: impl Iterator<Item = &'a String>, window: &mut Window, cx: &mut Context<Self>) {
        self.retry_routes();
        let before = self.saved.keyed.len();
        for id in ids {
            self.saved.keyed.remove(id);
        }
        if self.saved.keyed.len() != before {
            self.save(window, cx);
        }
    }

    fn favor_plans(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Not while a route is being edited.
        if self.routing.form.is_some() {
            return;
        }
        let plans = to_plans(&self.state.snapshot, |id| self.saved.keyed.contains(id) || self.routing.mover.refused.contains(id));
        if plans.stuck > 0 && !std::mem::replace(&mut self.routing.mover.told, true) {
            let which = if plans.stuck == 1 { "1 route uses".into() } else { format!("{} routes use", plans.stuck) };
            let missing = plans.missing.into_iter().collect::<Vec<_>>().join(" and ");
            window.push_notification(Notification::warning(format!("{which} your API key though a plan of the same maker has the model, because {missing} has no sign-in that Luma can use. Sign in to it, or pick another model for it in the route.")).autohide(false), cx);
        }
        if !plans.moves.is_empty() {
            let turn = self.hold_routes();
            let mover = &mut self.routing.mover;
            (mover.left, mover.moved, mover.why) = (plans.moves, 0, None);
            self.move_next(turn, window, cx);
        }
    }

    /// Has the backend save the routes that are left, one after the other.
    fn move_next(&mut self, turn: usize, window: &mut Window, cx: &mut Context<Self>) {
        let run = self.run;
        let Some((args, paid)) = self.routing.mover.left.pop() else {
            self.free_routes(turn);
            match self.routing.mover.moved {
                0 => {}
                1 => self.say("1 route now uses your plan instead of the API key. To use the key, pick it in the route.", window, cx),
                n => self.say(format!("{n} routes now use your plan instead of the API key. To use the key, pick it in the route."), window, cx),
            }
            if let Some(why) = self.routing.mover.why.take() {
                self.fail(format!("Some routes could not be moved from an API key to your plan. Refresh to try again. {why}"), window, cx);
            }
            return self.refresh(window, cx);
        };
        let id = args["id"].as_str().unwrap_or_default().to_string();
        self.request(json!({ "tool": "ai_hub_upsert_category", "args": args }), window, cx, move |this, answer, window, cx| {
            // The routes may be replaced by now.
            if this.run != run || this.routing.mover.turn != turn {
                return;
            }
            let mover = &mut this.routing.mover;
            match answer {
                Ok(_) => mover.moved += usize::from(paid),
                // It refused nothing. The next backend is asked again, for `busy` holds only for this one.
                Err(why) if unanswered(&why) => return,
                Err(why) => {
                    mover.refused.insert(id);
                    mover.why = Some(why);
                }
            }
            this.move_next(turn, window, cx);
        });
    }

    /// Gives the built-in routes models of GPT and Claude, by itself or because the person `clicked`.
    fn mix_routes(&mut self, clicked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let config = mix(&self.state.snapshot, clicked);
        let routes = config["categories"].as_object().cloned().unwrap_or_default();
        if routes.is_empty() {
            return self.fail("Sign in to Claude or ChatGPT first.".into(), window, cx);
        }
        let done = match () {
            _ if routes.values().all(|r| !r["fallback"].is_null()) => "Routes now mix GPT and Claude, each with the other as its fallback.",
            _ if !clicked && mix_costs(&self.state.snapshot) => "Routes now use the newest models of your plan. Claude is there by API key, which is paid by use, so Luma left it out.",
            _ => "Routes now use the newest models you have. Sign in to both ChatGPT and Claude to mix them.",
        };
        let turn = self.hold_routes();
        self.request(json!({ "tool": "ai_hub_import_config", "args": { "configJson": config.to_string() } }), window, cx, move |this, answer, window, cx| {
            this.free_routes(turn);
            match answer {
                Ok(_) => {
                    // An import only knows "openai", which can also be an API key. `favor_plans` names the plan.
                    this.unkey(routes.keys(), window, cx);
                    if clicked {
                        // Luma would mix them once more, without the key that the person has just said yes to.
                        this.routes_chosen(window, cx);
                    }
                    this.say(done, window, cx);
                }
                Err(why) => {
                    // Not again before the next start.
                    this.saved.first_routes &= unanswered(&why);
                    this.fail(why, window, cx);
                }
            }
            this.refresh(window, cx);
        });
    }

    pub fn routing_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mix = button("mix-routes", "Mix GPT + Claude").outline().on_click(cx.listener(|this, _, _, cx| {
            let costs = if mix_costs(&this.state.snapshot) { " Claude is there by API key, so what goes to it is paid by use." } else { "" };
            let text = format!("Every built-in route gets the newest model that suits it, from GPT or Claude, and one of the other as its fallback. That replaces the models picked now. Routes you made yourself stay as they are.{costs}");
            this.confirm("Mix GPT and Claude?", text, "Replace routes", |this, window, cx| this.mix_routes(true, window, cx), cx);
        }));
        row().gap(px(6.)).child(mix).child(button("new-route", "+ New route").primary().on_click(cx.listener(|this, _, window, cx| this.edit_route(None, window, cx))))
    }

    pub fn routing_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.routing;
        let filter = page.filter.read(cx).value().trim().to_lowercase();
        let shown = self.state.snapshot.categories.iter().filter(|(id, r)| {
            let (provider, model) = target(r);
            (page.group == "all" || page.group == group(r)) && format!("{id} {} {provider} {model}", r.label).to_lowercase().contains(&filter)
        });
        let rows: Vec<_> = shown.map(|(id, r)| self.route_row(id, r, cx)).collect();
        let table = table(&COLUMNS, &["Route", "Primary OMP model", "Fallback", "Tools / MCPs", "Effort", "Actions"], rows, if self.loaded { "No routes match this filter.".into() } else { self.waiting("Loading routes…") });
        let groups = GROUPS.map(|(id, name)| chip(id, name, page.group == id).on_click(cx.listener(move |this, _, _, cx| {
            this.routing.group = id;
            cx.notify();
        })));
        let test = chip("test-prompt", "Test prompt", page.testing).on_click(cx.listener(|this, _, _, cx| this.toggle_tester(cx)));
        col()
            .child(
                row().flex_wrap().gap_2().pb(px(10.)).child(div().w(px(300.)).child(Input::new(&page.filter).bg(rgb(INSET)))).child(chips().children(groups)).child(test),
            )
            .children(page.testing.then(|| self.tester(cx)))
            .child(table)
            .into_any_element()
    }

    fn route_row(&self, id: &str, r: &Route, cx: &mut Context<Self>) -> AnyElement {
        let (provider, model) = target(r);
        let step = |role: &str| r.resolved.chain.iter().find(|s| s.role == role);
        // An account that is not there is named, since the route then runs on its other model, if at all.
        let on = |model: String, provider: String, missing: Option<&Step>| match missing {
            Some(s) => col().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(model)).child(small().truncate().text_color(rgb(WAIT)).child(if self.state.snapshot.off(&s.provider) { format!("{}: API key is off", s.provider) } else { format!("{} not signed in", s.provider) })),
            None => {
                let paid = small().flex_none().child(self.state.snapshot.mark(&provider).trim_start());
                let access = crate::cyber::word(&format!("{provider}/{model}"));
                col().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(model)).child(row().min_w_0().gap_1().child(small().min_w_0().truncate().child(provider)).child(paid).children(access.map(|word| small().flex_none().child(word))))
            }
        };
        let spare = step("fallback").map_or(pair("None", "stops there"), |s| made(&format!("{}/{}", s.provider, s.model), on(if s.model.is_empty() { "default".into() } else { s.model.clone() }, s.provider.clone(), Some(s).filter(|s| !s.ready))));
        let mut tools: Vec<&str> = r.resolved.attached_mcps.iter().map(|m| m.id.as_str()).collect();
        if id == "reversing" {
            tools.insert(0, "Disassembler");
        }
        let tools = if tools.is_empty() { "—".into() } else { tools.join(", ") };
        let key = id.to_string();
        let name = if r.label.is_empty() { id.to_string() } else { r.label.clone() };
        let whole = key.clone();
        let edit = button(SharedString::from(format!("edit-{id}")), "Edit").outline().on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.edit_route(Some(key.clone()), window, cx);
        }));
        // What the person chose when several models answered the same question of this kind.
        let liked = ranked(self.parts.versus.ranks(), id).map(|r| {
            let (own, name) = (r.model.clone(), r.model.rsplit('/').next().unwrap_or(&r.model).to_string());
            let offer = favorite(r) && name != model && self.state.snapshot.choices().contains(&own);
            let key = id.to_string();
            let offer = offer.then(|| button(SharedString::from(format!("use-{id}")), "Use it for this route?").ghost().on_click(cx.listener(move |this, _, window, cx| this.offer_route(&key, &own, window, cx))));
            // Where the table is wider than the page, this still ends with the page.
            row().flex_wrap().max_w(px(Room::now().page - 24.)).gap_x_2().px(px(10.)).pb(px(8.)).mt(px(-3.)).child(dot(maker(&r.model))).child(small().child(format!("{name} {}", tally(r)))).children(offer)
        });
        let route = aimed(line(SharedString::from(format!("route-{id}"))), Aim::Route(id.into()), cx)
            .child(cell(COLUMNS[0]).child(pair(name, agent(id).to_string())))
            .child(cell(COLUMNS[1]).child(if provider.is_empty() { pair("No model chosen", "Click Edit to pick one") } else { made(&format!("{provider}/{model}"), on(model, provider.clone(), step("primary").filter(|s| !s.ready))) }))
            .child(cell(COLUMNS[2]).child(spare))
            .child(cell(COLUMNS[3]).child(small().truncate().child(tools)))
            .child(cell(COLUMNS[4]).child(small().child(text(&r.effort, "balanced"))))
            .child(cell(COLUMNS[5]).child(row().justify_end().child(edit)))
            // On a narrow page the button stands outside of it.
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.edit_route(Some(whole.clone()), window, cx)));
        col().child(route).children(liked).into_any_element()
    }

    fn tester(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let result = self.routing.tested.as_ref().filter(|t| t.category.is_some()).map(|t| {
            let to = match &t.resolved.provider {
                Some(p) => format!("{p}/{}{}", text(&t.resolved.model, "default"), self.state.snapshot.mark(p)),
                None => "unresolved".into(),
            };
            let mcps = if t.attached_mcps.is_empty() { &t.resolved.attached_mcps } else { &t.attached_mcps };
            let names: Vec<_> = mcps.iter().map(|m| m.id.as_str()).collect();
            let category = text(&t.category, "");
            let tools = if category == "reversing" { "Disassembler".into() } else if names.is_empty() { "none".into() } else { names.join(", ") };
            div().px_3().py(px(9.)).rounded(px(6.)).border_1().border_color(rgb(EDGE)).bg(rgb(HOVER)).font_family(MONO).text_size(px(12.)).child(format!("{category} → {to} · Tools: {tools}"))
        });
        panel()
            .px_3()
            .py(px(10.))
            .mb_3()
            .gap_2()
            .child(row().gap_2().child(div().flex_1().child(Input::new(&self.routing.prompt).bg(rgb(INSET)))).child(button("resolve", "Resolve").primary().on_click(cx.listener(|this, _, window, cx| this.test_prompt(window, cx)))))
            .children(result)
    }

    /// The accounts to pick one from. `none` is the choice of no account.
    fn accounts(&self, key: &'static str, picked: &Pick, none: Option<&'static str>, set: fn(&mut Form, Pick), cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut options: Vec<(String, Pick, bool)> = none.map(|label| (label.into(), Pick::default(), picked.provider.is_empty())).into_iter().collect();
        let s = &self.state.snapshot;
        options.extend(s.accounts().iter().map(|a| (format!("{}{}", a.label, if s.may_cost(&a.provider) { " · API key" } else { "" }), Pick::of(a), a.provider == picked.provider)));
        if !picked.provider.is_empty() && !options.iter().any(|(_, _, on)| *on) {
            options.push((format!("{} ({})", picked.provider, if s.off(&picked.provider) { "API key is off" } else { "not linked" }), picked.clone(), true));
        }
        let missing = options.is_empty();
        chips()
            .children(options.into_iter().enumerate().map(|(i, (label, pick, on))| {
                chip((key, i), label, on).on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(form) = this.routing.open() {
                        set(form, pick.clone());
                        // What was typed was meant for the other account's models.
                        let find = if key == "main" { &form.find } else { &form.find_spare };
                        find.update(cx, |find, cx| find.set_value("", window, cx));
                    }
                    cx.notify();
                }))
            }))
            .when(missing, |d| d.child(small().child("No accounts are linked in OMP yet.")))
    }

    fn models(&self, key: &'static str, picked: &Pick, filter: &str, most: usize, set: fn(&mut Form) -> &mut Pick, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let all = self.state.snapshot.models(&picked.provider, &picked.profile).iter();
        let shown = all.filter(|m| format!("{} {}", m.id, m.name.as_deref().unwrap_or("")).to_lowercase().contains(filter)).take(most);
        chips().children(shown.enumerate().map(|(i, m)| {
            let id = m.id.clone();
            let label = crate::cyber::with(m.id.clone(), &format!("{}/{}", picked.provider, m.id));
            chip((key, i), label, m.id == picked.model).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(form) = this.routing.open() {
                    set(form).model = id.clone();
                }
                cx.notify();
            }))
        }))
    }

    pub fn toggle_tester(&mut self, cx: &mut Context<Self>) {
        self.routing.testing = !self.routing.testing;
        cx.notify();
    }

    /// The route editor, over the page.
    pub fn route_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.routing.form.as_ref()?;
        let snapshot: &Snapshot = &self.state.snapshot;
        const SPARES: usize = 48;
        let [count, spares] = [&form.main, &form.spare].map(|pick| snapshot.models(&pick.provider, &pick.profile).len());
        // What was typed holds only as long as its field is there.
        let typed = |find: &Entity<InputState>, there: bool| if there { find.read(cx).value().trim().to_lowercase() } else { String::new() };
        let (find, find_spare) = (typed(&form.find, count > 14), typed(&form.find_spare, spares > SPARES));
        let efforts = EFFORTS.map(|e| chip(e, e, form.effort == e).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(form) = this.routing.open() {
                form.effort = e.into();
            }
            cx.notify();
        })));
        let everywhere = |m: &Mcp| m.categories.iter().any(|c| c == "*");
        let attached = form.mcps.clone().unwrap_or_else(|| {
            let here = |m: &Mcp| m.categories.iter().any(|c| Some(c) == form.id.as_ref());
            snapshot.mcps.iter().filter(|(_, m)| here(m)).map(|(id, _)| id.clone()).collect()
        });
        let mcps: Vec<_> = snapshot
            .mcps
            .iter()
            .map(|(id, m)| {
                let name = m.name.clone().unwrap_or_else(|| id.clone());
                let (all, on) = (everywhere(m), attached.contains(id));
                let mut next = attached.clone();
                match next.iter().position(|m| m == id) {
                    Some(i) => drop(next.remove(i)),
                    None => next.push(id.clone()),
                }
                chip(SharedString::from(format!("mcp-{id}")), if all { format!("{name} (all routes)") } else { name }, all || on).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(form) = this.routing.open().filter(|_| !all) {
                        form.mcps = Some(next.clone());
                    }
                    cx.notify();
                }))
            })
            .collect();
        let body = body("route-form")
            .when(form.id.is_none(), |d| d.child(field("Route name", Input::new(&form.name).disabled(form.saving).bg(rgb(INSET)))))
            .child(field("Effort / Thinking", chips().children(efforts)))
            .child(field("Primary OMP Provider", self.accounts("main", &form.main, None, |f, p| f.main = p, cx)))
            .child(field(format!("Primary model ({count} available in OMP)"), col().gap(px(5.)).when(count > 14, |d| d.child(Input::new(&form.find).bg(rgb(INSET)))).child(self.models("main-model", &form.main, &find, 60, |f| &mut f.main, cx))))
            .child(field("Fallback Provider", self.accounts("spare", &form.spare, Some("None (deny on limit/error)"), |f, p| f.spare = p, cx)))
            .when(!form.spare.provider.is_empty(), |d| {
                let models = self.models("spare-model", &form.spare, &find_spare, SPARES, |f| &mut f.spare, cx);
                d.child(field(format!("Fallback model ({spares} available)"), col().gap(px(5.)).when(spares > SPARES, |d| d.child(Input::new(&form.find_spare).bg(rgb(INSET)))).child(models)))
            })
            .when(!mcps.is_empty(), |d| d.child(field("Attached MCP tools", chips().children(mcps))))
            .child(field("System instructions (optional)", Textarea::new(&form.hint).disabled(form.saving).bg(rgb(INSET))));
        let delete = form.id.clone().filter(|_| !form.builtin).map(|id| {
            button("delete-route", "Delete route").danger().on_click(cx.listener(move |this, _, _, cx| {
                let id = id.clone();
                this.confirm(format!("Delete the route {id}?"), "Tasks of this kind go to the general route from then on.", "Delete route", move |this, window, cx| {
                    let gone = id.clone();
                    this.routing.mover.left.retain(|(args, _)| args["id"] != id);
                    this.change("ai_hub_delete_category", json!({ "id": id }), window, cx, move |this, _, _| this.routing.forget(|f| f.id.as_ref() == Some(&gone)))
                }, cx)
            }))
        });
        let missing = if form.main.model.is_empty() { Some("Pick a model") } else { (!form.spare.provider.is_empty() && form.spare.model.is_empty()).then_some("Pick a fallback model") };
        // Where there is no room for the names, what may cost money still says so.
        let named = |pick: &Pick| row().min_w_0().child(div().min_w_0().truncate().child(pick.name())).child(div().flex_none().whitespace_nowrap().child(snapshot.mark(&pick.provider)));
        let spare = if form.spare.provider.is_empty() { div().flex_none().child("No fallback") } else { named(&form.spare) };
        let sum = mono().w_full().flex().gap_1().child(named(&form.main)).child(div().flex_none().child("→")).child(spare);
        let label = match (missing, &form.id) {
            _ if form.saving => "Saving…",
            (Some(missing), _) => missing,
            (_, Some(_)) => "Save route",
            _ => "Create route",
        };
        let cancel = button("close-dialog", "Cancel").outline().on_click(once(cx, |this, _, cx| {
            this.routing.form = None;
            cx.notify();
        }));
        let foot = foot()
            .flex_wrap()
            .children(wrong(form.wrong.clone()))
            .justify_end()
            .child(sum)
            .children(delete)
            .child(cancel)
            .child(button("save-route", label).primary().disabled(missing.is_some() || form.saving).on_click(cx.listener(|this, _, window, cx| this.save_route(window, cx))));
        let title = match &form.id {
            Some(_) => format!("Edit Route · {}", form.name.read(cx).value()),
            None => "New Route".into(),
        };
        Some(self.modal(580., title, "Routes directly through OMP across all connected accounts.", body, foot, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Pick, agent, free_id, mix, mix_costs, mixed, offered, slug, to_plans, too_long};
    use crate::hub::Snapshot;
    use serde_json::{Value, json};

    /// What becomes of a route: its new halves and whether it leaves an account that is there; None if it stays.
    fn moved(there: &[&str], main: [&str; 2], spare: [&str; 2]) -> Option<([String; 4], bool)> {
        let half = |[provider, model]: [&str; 2]| if provider.is_empty() { Value::Null } else { json!({ "provider": provider, "model": model }) };
        // As the backend does it.
        let name = |p: &str| match p { "claude" => "anthropic", "openai" if !there.contains(&"openai") => "openai-codex", "gemini" if there.contains(&"google") => "google", "gemini" => "antigravity-cli", p => p }.to_string();
        let step = |role: &str, [p, m]: [&str; 2]| json!({ "role": role, "provider": name(p), "model": if m.is_empty() { "g" } else { m }, "ready": there.contains(&name(p).as_str()) });
        let chain: Vec<_> = [("primary", main), ("fallback", spare)].into_iter().filter(|(_, half)| !half[0].is_empty()).map(|(role, half)| step(role, half)).collect();
        let account = json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "models": [{ "id": "g" }, { "id": "h" }] }] });
        let state = json!({ "categories": { "x": { "label": "X", "primary": half(main), "fallback": half(spare), "resolved": { "chain": chain } } }, "providers": there.iter().map(|p| (p.to_string(), account.clone())).collect::<serde_json::Map<_, _>>() });
        let snapshot: Snapshot = serde_json::from_value(state).unwrap();
        assert!(to_plans(&snapshot, |id| id == "x").moves.is_empty());
        let mut plans = to_plans(&snapshot, |_| false);
        assert!(plans.stuck == plans.missing.len() && plans.stuck + plans.moves.len() <= 1);
        let moved = plans.moves.pop().map(|(args, paid)| (["primaryProvider", "primaryModel", "fallbackProvider", "fallbackModel"].map(|key| args[key].as_str().unwrap_or_default().into()), paid));
        moved.or_else(|| Some((["stuck", "", "", ""].map(String::from), plans.missing.pop_first()? == "anthropic")))
    }

    #[test]
    fn routes_leave_an_api_key_for_the_plan() {
        let to = |halves: [&str; 4], paid| Some((halves.map(String::from), paid));
        let (plan, both) = (["anthropic", "openai-codex"], ["anthropic", "openai", "openai-codex"]);
        // Without a key nothing changes but the name, so that a key added later takes nothing over.
        assert_eq!(moved(&plan, ["openai", "g"], ["claude", "g"]), to(["openai-codex", "g", "claude", "g"], false));
        assert_eq!(moved(&both, ["openai", "g"], ["claude", "g"]), to(["openai-codex", "g", "claude", "g"], true));
        assert_eq!(moved(&both, ["claude", "g"], ["openai", "h"]), to(["claude", "g", "openai-codex", "h"], true));
        assert_eq!(moved(&both, ["openai", "g"], ["", ""]), to(["openai-codex", "g", "", ""], true));
        assert_eq!(moved(&["google", "antigravity-cli"], ["gemini", "g"], ["", ""]), to(["antigravity-cli", "g", "", ""], true));
        // The plan first and the key behind it is fine, and becomes of the other way round.
        assert_eq!(moved(&both, ["openai-codex", "g"], ["openai", "g"]), None);
        assert_eq!(moved(&both, ["openai", "g"], ["openai-codex", "g"]), to(["openai-codex", "g", "openai", "g"], true));
        // Twice the same account is no fallback, though one that waits for its key stays.
        assert_eq!(moved(&plan, ["openai", "g"], ["openai-codex", "g"]), to(["openai-codex", "g", "", ""], false));
        assert_eq!(moved(&plan, ["openai-codex", "g"], ["openai", "g"]), None);
        // Luma's word for Google does not mean this plan, and a route may leave its model to the account.
        assert_eq!(moved(&["google-ai-ultra"], ["gemini", "g"], ["", ""]), to(["google-ai-ultra", "g", "", ""], false));
        assert_eq!(moved(&["google-ai-ultra", "antigravity-cli"], ["gemini", "g"], ["", ""]), to(["google-ai-ultra", "g", "", ""], false));
        assert_eq!(moved(&["google-ai-ultra", "antigravity-cli"], ["gemini", "g"], ["claude", "g"]), None);
        assert_eq!(moved(&both, ["openai", ""], ["claude", "h"]), to(["openai-codex", "g", "claude", "h"], true));
        // The backend would refuse this one, which matters as long as it costs money.
        assert_eq!(moved(&["openai", "openai-codex"], ["openai", "g"], ["claude", "g"]), to(["stuck", "", "", ""], true));
        assert_eq!(moved(&["openai", "openai-codex"], ["claude", "g"], ["openai", "g"]), to(["stuck", "", "", ""], true));
        assert_eq!(moved(&["openai-codex"], ["openai", "g"], ["claude", "g"]), None);
        // These stay: on the plan, a model only the key has, no plan, and no model yet.
        assert_eq!(moved(&both, ["openai-codex", "g"], ["claude", "g"]), None);
        assert_eq!(moved(&both, ["openai", "only-by-key"], ["claude", "g"]), None);
        assert_eq!(moved(&["anthropic", "openai"], ["openai", "g"], ["claude", "g"]), None);
        assert_eq!(moved(&both, ["", ""], ["", ""]), None);
    }

    #[test]
    fn routes_name_the_agents_that_luma_makes() {
        let bridge = include_str!("../../../core/mcp-app/dist/omp-bridge.mjs").replace("\r\n", "\n");
        let specialists = bridge.split_once("SPECIALIST_SPECS = {").unwrap().1.split_once("\n};").unwrap().0;
        let named = |block: &str| Some((block.lines().rev().nth(1)?.trim().trim_end_matches(": {").trim_matches('"').to_string(), block.lines().last()?.split('"').nth(1)?.to_string()));
        let all: Vec<_> = specialists.split_inclusive("\",\n").filter(|part| part.contains("agent: ")).filter_map(|part| named(part.trim_end())).collect();
        assert!(all.len() >= 16, "{all:?}");
        for (route, name) in all {
            assert_eq!(agent(&route), name);
        }
        assert_eq!([agent("my-own"), agent("my_tools"), agent("a-_")], ["luma-my-own", "luma-my-tools", "luma-a"]);
    }

    #[test]
    fn a_route_gets_the_newest_of_its_kind_and_the_other_maker_behind_it() {
        let all = |ids: &[&str]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
        let claude = ["anthropic/claude-opus-4-5-20251101", "anthropic/claude-opus-4-8", "anthropic/claude-opus-4-10", "other/claude-opus-9"];
        let gpt = ["openai-codex/gpt-6-astra", "openai-codex/gpt-6.3-astra", "openai-codex/gpt-6.2-astra", "openai-codex/gpt-7-sol"];
        let (opus, astra) = (Some(("claude", "claude-opus-4-10")), Some(("openai", "gpt-6.3-astra")));
        assert_eq!(mixed("coding", &all(&[claude, gpt].concat())), Some([astra, opus]));
        assert_eq!(mixed("review", &all(&[claude, gpt].concat())), Some([opus, astra]));
        assert_eq!(mixed("coding", &all(&claude)), Some([opus, None]));
        assert_eq!([mixed("writing", &all(&claude)), mixed("my-own", &all(&gpt))], [None; 2]);
    }

    #[test]
    fn by_itself_luma_puts_no_route_on_a_key() {
        let account = |how: &str, count: usize, models: &[&str]| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": how, "accountCount": count, "models": models.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>() }] });
        let claude = ["claude-opus-4-8", "claude-sonnet-4-6", "claude-haiku-4-5"];
        let gpt = ["gpt-6-astra", "gpt-6-sol", "gpt-6-luna"];
        let state = |claude: Value, route: Value| -> Snapshot { serde_json::from_value(json!({ "categories": { "coding": route, "review": {}, "general": {} }, "providers": { "openai-codex": account("oauth", 1, &gpt), "anthropic": claude } })).unwrap() };
        let makers = |config: &Value| {
            let all = config["categories"].as_object().unwrap().values().flat_map(|r| [&r["primary"]["provider"], &r["fallback"]["provider"]]);
            all.filter_map(Value::as_str).filter(|p| *p == "claude").count()
        };
        // Typed as a key, and one that was only found in the environment.
        for (how, count) in [("api_key", 1), ("oauth", 0)] {
            let s = state(account(how, count, &claude), json!({}));
            let alone = mix(&s, false);
            assert_eq!((alone["categories"].as_object().unwrap().len(), makers(&alone)), (3, 0), "{how}");
            assert_eq!(alone["categories"]["review"]["primary"], json!({ "provider": "openai", "model": "gpt-6-astra" }));
            // The fallback is switched on once, for a Luma without any route.
            assert_eq!(alone["settings"], json!({ "autoFallback": true }));
            let clicked = mix(&s, true);
            assert_eq!((makers(&clicked), &clicked["settings"], mix_costs(&s)), (3, &Value::Null, true), "{how}");
        }
        let both = state(account("oauth", 1, &claude), json!({ "primary": { "provider": "openai", "model": "gpt-6-astra" } }));
        assert_eq!((makers(&mix(&both, false)), &mix(&both, false)["settings"], mix_costs(&both)), (3, &Value::Null, false));
        // With nothing but a key there is nothing to mix unasked.
        let only: Snapshot = serde_json::from_value(json!({ "categories": { "coding": {} }, "providers": { "anthropic": account("api_key", 1, &claude) } })).unwrap();
        assert!(mix(&only, false)["categories"].as_object().unwrap().is_empty() && makers(&mix(&only, true)) == 1);
    }

    #[test]
    fn a_name_in_other_letters_gets_a_number() {
        let there = |ids: &'static [&'static str]| move |id: &str| ids.contains(&id);
        // "Contracts" in Cyrillic.
        let name = "\u{41a}\u{43e}\u{43d}\u{442}\u{440}\u{430}\u{43a}\u{442}\u{44b}";
        let free = |name: &str, kind: &str, ids| free_id(name, kind, there(ids)).unwrap();
        assert_eq!([free(name, "route", &[]), free(name, "route", &["route-1"]), free("***", "server", &["server-1", "server-2"])], ["route-1", "route-2", "server-3"]);
        // One that is taken is left to the person.
        assert_eq!(free_id("Smart Contracts", "route", there(&["smart-contracts"])).unwrap_err(), "There already is a route named smart-contracts. Pick another name.");
        assert_eq!(free(&"a".repeat(40), "route", &[]), "a".repeat(32));
        assert_eq!(free(&format!("{} more", "a".repeat(31)), "route", &[]), "a".repeat(31));
    }

    #[test]
    fn an_offered_model_never_costs_the_main_one() {
        let pick = |provider: &str, model: &str| Pick { provider: provider.into(), profile: "omp".into(), model: model.into() };
        let (own, spare, offer) = (pick("anthropic", "opus"), pick("openai-codex", "astra"), pick("kimi-code", "k3"));
        // However often it is asked for, for it goes by what the route has.
        assert_eq!(offered(offer.clone(), &[own.clone(), spare.clone()]), [offer.clone(), own.clone()]);
        // A route without a model has nothing to put behind it, and one that has this model already keeps its other.
        assert_eq!(offered(offer.clone(), &[Pick::default(), spare.clone()]), [offer, spare.clone()]);
        assert_eq!(offered(own.clone(), &[own.clone(), spare.clone()]), [own, spare]);
    }

    #[test]
    fn instructions_are_counted_as_the_backend_does() {
        // One such sign counts as two.
        let (fits, over) = (format!("{}\u{1f600}", "a".repeat(598)), format!("{}\u{1f600}", "a".repeat(599)));
        assert_eq!((too_long(""), too_long(&fits)), (None, None));
        assert_eq!(too_long(&over).as_deref(), Some("The instructions are 601 characters long, 600 is the most."));
    }

    #[test]
    fn names_become_ids() {
        assert_eq!(slug("Smart Contracts"), "smart-contracts");
        assert_eq!(slug("  --C++ & Rust!!  "), "c-rust");
        assert_eq!(slug("***"), "");
    }
}
