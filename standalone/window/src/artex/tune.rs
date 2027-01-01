//! Settings > Artex: how it works, its agents and what they may use, its rules, and where it sends notices.

use super::paper::{Ask, Paper};
use super::site::{Why, escaped, number};
use super::{Open, Site, Told};
use crate::dialog::once;
use crate::look::*;
use crate::settings::{Part, entry_line, opening};
use crate::{Luma, Page};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

/// How often the page on screen is read again.
const WAIT_FOR: Duration = Duration::from_secs(30);
const LIST: [Column; 2] = [(1., 200.), (0., 128.)];
pub(super) const RULES: [Column; 3] = [(1., 200.), (0., 88.), (0., 128.)];
/// What stands in Artex's answer for a secret that it has.
const MASKED: &str = "__masked__";

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sheet {
    General,
    Agents,
    Rules,
    /// What is changed in requests and answers.
    Traffic,
    Skills,
    Mcps,
    Tools,
    Notices,
}

const SHEETS: [(Sheet, &str); 8] = [(Sheet::General, "General"), (Sheet::Agents, "Agents"), (Sheet::Rules, "Rules"), (Sheet::Traffic, "Traffic"), (Sheet::Skills, "Skills"), (Sheet::Mcps, "MCPs"), (Sheet::Tools, "Tools"), (Sheet::Notices, "Notices")];

pub struct Tune {
    sheet: Sheet,
    /// What Artex said about each.
    known: HashMap<Sheet, Value>,
    asked: Option<(Sheet, Instant)>,
    /// What is being changed.
    busy: HashSet<String>,
    wrong: Option<String>,
    find: Entity<InputState>,
    _heard: Subscription,
}

impl Tune {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search…"));
        let _heard = cx.subscribe(&find, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() });
        Self { sheet: Sheet::General, known: HashMap::new(), asked: None, busy: HashSet::new(), wrong: None, find, _heard }
    }

    /// Whether that is being changed right now.
    pub(super) fn working(&self, what: &str) -> bool {
        self.busy.contains(what)
    }

    pub fn leave(&mut self) {
        (self.asked, self.wrong) = (None, None);
        self.known.clear();
        self.busy.clear();
    }
}

pub(super) fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// An ID, which Artex writes now as a number and now as a text.
pub(super) fn id(value: &Value) -> String {
    value["id"].as_str().map_or_else(|| value["id"].as_u64().map(|n| n.to_string()).unwrap_or_default(), str::to_string)
}

pub(super) fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

fn words(value: &Value) -> BTreeSet<String> {
    value.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string).or_else(|| v.as_u64().map(|n| n.to_string()))).collect()
}

/// A whole number that the person typed. Nothing typed is 0.
fn count(answers: &Value, key: &str, name: &str) -> Told<u64> {
    let typed = text(answers, key);
    if typed.is_empty() { Ok(0) } else { typed.parse().map_err(|_| Why::Said(format!("\"{name}\" takes a whole number."))) }
}

/// "NAME=value" lines.
fn pairs(typed: &str) -> Told<Map<String, Value>> {
    typed.lines().map(str::trim).filter(|l| !l.is_empty()).map(|line| {
        let (name, value) = line.split_once('=').filter(|(name, _)| !name.trim().is_empty()).ok_or_else(|| Why::Said(format!("This line needs the form NAME=value: {}", line.chars().take(40).collect::<String>())))?;
        Ok((name.trim().to_string(), value.trim().into()))
    }).collect()
}

/// What an agent can be started by, by Artex's word for it.
const STARTS: [(&str, &str); 5] = [("on_finding", "A finding"), ("on_goal_met", "A goal is reached"), ("on_task_create", "A new test"), ("on_task_timeout", "A test runs out of time"), ("hour", "Every hour")];

/// What the agent is told then.
const TOLD: [(&str, &str); 5] = [("finding_message", "A test has a new finding. Do your task for it."), ("goal_message", "A test reached a goal. Do your task for it."), ("task_create_message", "A new test began. Do your task for it."), ("task_timeout_message", "A test ran out of time. Do your task for it."), ("interval_message", "An hour went by. Do your task.")];

fn trigger(start: &str) -> Value {
    let mut all = json!({ "enabled": true, "interval_sec": if start == "hour" { 3_600 } else { 0 }, "tool_names": [] });
    for (key, said) in TOLD {
        all[key] = said.into();
    }
    for (key, _) in STARTS.iter().filter(|s| s.0 != "hour") {
        all[*key] = (*key == start).into();
    }
    all
}

/// By what a trigger starts its agent.
fn starts(trigger: &Value) -> &'static str {
    STARTS.iter().find(|(key, _)| trigger[*key] == true).map_or("hour", |s| s.0)
}

/// The services that Artex can write to, and what each needs: Artex's word, the name, whether it is a secret.
type Needs = (&'static str, &'static str, &'static [(&'static str, &'static str, bool)]);
const KINDS: [Needs; 9] = [
    ("email", "Email", &[("host", "Server for sending", false), ("port", "Port", false), ("username", "User name", false), ("password", "Password", true), ("from", "From", false), ("to", "To", false)]),
    ("slack", "Slack", &[("webhook", "Webhook address", true)]),
    ("telegram", "Telegram", &[("bot_token", "Bot token", true), ("chat_id", "Chat ID", false)]),
    ("teams", "Teams", &[("webhook", "Webhook address", true)]),
    ("line", "LINE", &[("channel_access_token", "Channel access token", true), ("to", "To", false)]),
    ("webhook", "Webhook", &[("url", "Address", true)]),
    ("feishu", "Feishu", &[("webhook", "Webhook address", true), ("secret", "Signing secret, if it has one", true)]),
    ("dingtalk", "DingTalk", &[("webhook", "Webhook address", true), ("secret", "Signing secret, if it has one", true)]),
    ("wecom", "WeCom", &[("webhook", "Webhook address", true)]),
];

/// What was typed for a service as Artex takes it. What was left empty stays as it is.
fn config(kind: &str, answers: &Value, old: &Value) -> Told<Value> {
    let mut all = old.as_object().cloned().unwrap_or_default();
    for (key, name, secret) in KINDS.iter().find(|k| k.0 == kind).map_or(&[][..], |k| k.2) {
        let typed = text(answers, key);
        if typed.is_empty() && *secret && all.contains_key(*key) {
            continue;
        }
        let value = match (kind, *key) {
            ("email", "port") => count(answers, key, name)?.into(),
            ("email", "to") => typed.split([',', ';', ' ']).map(str::trim).filter(|t| !t.is_empty()).collect::<Value>(),
            _ => typed.into(),
        };
        all.insert(key.to_string(), value);
    }
    if kind == "email" {
        all.insert("tls".into(), (all.get("port").and_then(Value::as_u64) == Some(465)).into());
    }
    Ok(Value::Object(all))
}

impl Site {
    fn sheet(&self, sheet: Sheet) -> Told<Value> {
        let get = |path: &str| self.ask("GET", path, None);
        match sheet {
            Sheet::General => get("/api/settings"),
            Sheet::Agents => get("/api/agents"),
            Sheet::Rules => Ok(json!({ "rules": get("/api/intercept/rules")?["rules"].take(), "judge": get("/api/intercept/judge")? })),
            Sheet::Traffic => self.rewrites(),
            Sheet::Skills => get("/api/skills"),
            Sheet::Mcps => get("/api/mcp"),
            Sheet::Tools => Ok(json!({ "tools": get("/api/tools")?["tools"].take(), "agents": get("/api/agents")?["agents"].take() })),
            Sheet::Notices => {
                let meta = get("/api/notify/meta")?;
                Ok(json!({ "channels": get("/api/notify/channels")?["channels"].take(), "enabled": meta["enabled"], "stats": meta["stats"] }))
            }
        }
    }

    pub(super) fn told(&self, method: &str, path: &str, body: Value) -> Told<()> {
        self.ask(method, path, Some(&body)).map(drop)
    }

    pub(super) fn gone(&self, path: &str) -> Told<()> {
        self.ask("DELETE", path, None).map(drop)
    }
}

impl Luma {
    fn artex_tunes(&self) -> bool {
        self.page == Page::Settings && self.settings.on(Part::Artex)
    }

    /// Reads the page on screen, when it is time.
    pub(crate) fn artex_tune(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let t = &self.parts.artex.tune;
        let Some(site) = self.parts.artex.site.clone().filter(|_| self.artex_tunes()) else { return };
        let sheet = t.sheet;
        if t.asked.is_some_and(|(was, at)| was == sheet && at.elapsed() < WAIT_FOR) || !t.busy.is_empty() {
            return;
        }
        self.parts.artex.tune.asked = Some((sheet, Instant::now()));
        self.artex_ask(move || site.sheet(sheet), window, cx, move |this, said, _, _| {
            let t = &mut this.parts.artex.tune;
            match said {
                Ok(said) => {
                    t.known.insert(sheet, said);
                    t.wrong = None;
                }
                Err(why) => t.wrong = Some(why.words()),
            }
        });
    }

    /// Something was changed at Artex, so what is on screen is read again.
    pub(super) fn artex_anew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.artex.tune.asked = None;
        self.parts.artex.trail.again();
        self.artex_tune(window, cx);
        self.artex_trace(window, cx);
    }

    /// Changes one thing at Artex. `what` names it, so that it is not changed twice at once.
    pub(super) fn artex_put(&mut self, what: impl Into<String>, act: impl FnOnce(&Site) -> Told<()> + Send + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let what = what.into();
        let a = &mut self.parts.artex;
        let Some(site) = a.site.clone() else { return };
        if !a.tune.busy.insert(what.clone()) {
            return;
        }
        self.artex_ask(move || act(&site), window, cx, move |this, done, window, cx| {
            this.parts.artex.tune.busy.remove(&what);
            if let Err(why) = done {
                this.fail(why.words(), window, cx);
            }
            this.artex_anew(window, cx);
        });
    }

    /// Changes settings of Artex. The page shows that at once.
    fn artex_keep(&mut self, change: Value, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(known), Some(change)) = (self.parts.artex.tune.known.get_mut(&Sheet::General).and_then(Value::as_object_mut), change.as_object()) {
            known.extend(change.clone());
        }
        self.artex_put("settings", move |site| site.told("PUT", "/api/settings", change), window, cx);
    }

    /// Reads something in the background, and opens the form that it is for.
    fn artex_fetch<T: Send + 'static>(&mut self, get: impl FnOnce(&Site) -> Told<T> + Send + 'static, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(T, &mut Window, &mut Context<Self>) -> Paper + 'static) {
        let Some(site) = self.parts.artex.site.clone() else { return };
        self.artex_ask(move || get(&site), window, cx, |this, said, window, cx| match said {
            // The person may have opened something else meanwhile.
            Ok(said) if this.parts.artex.open.is_none() => this.parts.artex.open = Some(Open::Paper(then(said, window, cx))),
            Ok(_) => {}
            Err(why) => this.fail(why.words(), window, cx),
        });
    }

    pub(super) fn artex_write(&mut self, paper: Paper, cx: &mut Context<Self>) {
        self.parts.artex.open = Some(Open::Paper(paper));
        cx.notify();
    }

    /// The part Artex of the page Settings.
    pub(super) fn artex_settings(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = &self.parts.artex;
        let page = col().child(opening("Artex", "How your security tests work, and what their agents may use."));
        if a.site.is_none() {
            let go = button("artex-go", "Go to Artex").outline().on_click(cx.listener(|this, _, window, cx| this.artex_show(window, cx)));
            return Some(page.child(entry_line("Artex is off", "Start it, and all of its settings are here.", go)).children(self.artex_setting(cx)).into_any_element());
        }
        let now = a.tune.sheet;
        let sheets = SHEETS.map(|(sheet, name)| {
            keyed(part(SharedString::from(format!("artex-sheet-{name}")), name, sheet == now)).on_click(cx.listener(move |this, _, window, cx| {
                this.parts.artex.tune.sheet = sheet;
                this.parts.artex.tune.find.update(cx, |find, cx| find.set_value("", window, cx));
                this.artex_tune(window, cx);
                cx.notify();
            }))
        });
        let known = a.tune.known.get(&now);
        let wrong = a.tune.wrong.clone().map(|why| small().pb_2().text_color(rgb(WAIT)).child(why));
        let body = match (now, known) {
            (_, None) => col().children(a.tune.wrong.is_none().then(|| small().child("Asking Artex…"))),
            (Sheet::General, Some(v)) => self.artex_general(v, cx),
            (Sheet::Agents, Some(v)) => self.artex_agents(v, cx),
            (Sheet::Rules, Some(v)) => self.artex_rules(v, cx),
            (Sheet::Traffic, Some(v)) => self.artex_rewrites(v, cx),
            (Sheet::Skills, Some(v)) => self.artex_skills(v, cx),
            (Sheet::Mcps, Some(v)) => self.artex_mcps(v, cx),
            (Sheet::Tools, Some(v)) => self.artex_tools(v, cx),
            (Sheet::Notices, Some(v)) => self.artex_notices(v, cx),
        };
        Some(page.child(row().pb_4().child(segment().flex_wrap().flex_shrink(1.).children(sheets))).children(wrong).child(body).into_any_element())
    }

    fn artex_choice(&self, key: &'static str, all: &[(&'static str, Value)], now: impl Fn(&Value) -> bool, cx: &mut Context<Self>) -> Div {
        segment().children(all.iter().map(|(name, change)| {
            let (on, change) = (now(change), change.clone());
            keyed(part(SharedString::from(format!("artex-{key}-{name}")), *name, on)).on_click(cx.listener(move |this, _, window, cx| this.artex_keep(change.clone(), window, cx)))
        }).collect::<Vec<_>>())
    }

    fn artex_general(&self, v: &Value, cx: &mut Context<Self>) -> Div {
        let a = &self.parts.artex;
        // A choice is on when all that it would set is so already.
        let is = |change: &Value| change.as_object().is_some_and(|c| c.iter().all(|(k, to)| v[k] == *to));
        let workers = [("1", json!({ "workers": 1 })), ("2", json!({ "workers": 2 })), ("3", json!({ "workers": 3 })), ("5", json!({ "workers": 5 })), ("8", json!({ "workers": 8 }))];
        let limit = |n: u32| json!({ "task_concurrency_enabled": true, "task_concurrency_limit": n });
        let tests = [("1", limit(1)), ("2", limit(2)), ("4", limit(4)), ("No limit", json!({ "task_concurrency_enabled": false }))];
        let pace = |name: &str| json!({ "noise_profile": name });
        let paces = [("Quiet", pace("quiet")), ("Balanced", pace("balanced")), ("Fast", pace("aggressive")), ("No limit", pace("off"))];
        let days = |n: u32| json!({ "traffic_capture": true, "traffic_retention_days": n });
        let keeps = [("7 days", days(7)), ("30 days", days(30)), ("For good", days(0))];
        let web = Switch::new("artex-web").accessibility_label("Search the web").checked(v["web_search_enabled"] == true).on_click(cx.listener(|this, on: &bool, window, cx| this.artex_keep(json!({ "web_search_enabled": *on }), window, cx)));
        let model = a.seen.as_ref().map(|s| &s.model).filter(|m| m.configured);
        let model = model.map_or("None yet.".to_string(), |m| format!("{} does the work. {}", m.model, if a.kept.now.plan { "It runs on your plan and uses up its limits." } else { "It is paid by your API key." }));
        let change = button("artex-model", "Change").outline().on_click(cx.listener(|this, _, window, cx| this.artex_model(window, cx)));
        let places: Vec<_> = a.seen.iter().flat_map(|s| &s.places).map(|p| self.artex_spot(p, cx)).collect();
        let add = button("artex-place-new", "Add").outline().on_click(cx.listener(|this, _, window, cx| this.artex_place(window, cx)));
        col()
            .child(entry_line("Model", model, change))
            .child(entry_line("Workers at once", "More find things sooner, and use up your model faster. It counts for tests that start from now on.", self.artex_choice("workers", &workers, is, cx)))
            .child(entry_line("Tests at once", "Others wait until one is done.", self.artex_choice("tests", &tests, is, cx)))
            .child(entry_line("Pace", "How fast requests go to one server. Quiet is two a second, Balanced five, Fast twenty.", self.artex_choice("pace", &paces, is, cx)))
            .child(entry_line("Search the web", "Agents look up known flaws and how things work.", web))
            .child(entry_line("Keep traffic", "The requests of a test and their answers, for the tab Traffic.", self.artex_choice("keep", &keeps, is, cx)))
            .child(heading("May be tested", "Tests stay within these addresses.", add))
            .child(super::view::places(places))
            .child(self.artex_foot(cx))
    }

    /// A name with what it is, and its buttons at the right.
    fn artex_item(&self, key: &str, name: &str, about: String, on: Option<(bool, Box<dyn Fn(&mut Self, bool, &mut Window, &mut Context<Self>)>)>, edit: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = self.parts.artex.tune.busy.contains(key);
        let switch = on.map(|(on, set)| Switch::new(SharedString::from(format!("artex-on-{key}"))).accessibility_label(name.to_string()).checked(on).disabled(busy).on_click(cx.listener(move |this, on: &bool, window, cx| set(this, *on, window, cx))));
        let edit = button(SharedString::from(format!("artex-edit-{key}")), "Edit").outline().on_click(once(cx, edit));
        line(SharedString::from(format!("artex-item-{key}")))
            .child(cell(LIST[0]).child(pair(name.to_string(), about)))
            .child(cell(LIST[1]).flex().items_center().justify_end().gap_3().children(switch).child(edit))
    }

    fn artex_agents(&self, v: &Value, cx: &mut Context<Self>) -> Div {
        let rows = list(v, "agents").iter().map(|one| {
            let (key, name) = (text(one, "key").to_string(), if text(one, "name").is_empty() { text(one, "key") } else { text(one, "name") });
            let it = key.clone();
            self.artex_item(&format!("agent-{key}"), name, text(one, "description").lines().next().unwrap_or_default().into(), None, move |this, window, cx| this.artex_agent(it.clone(), window, cx), cx).into_any_element()
        }).collect();
        let new = button("artex-agent-new", "New agent").outline().on_click(once(cx, |this, window, cx| {
            let asks = vec![
                Ask::line("name", "Name", "", window, cx).must(),
                Ask::text("description", "What it is for", "", (1, 3), window, cx),
                Ask::pick("start", "It starts with", &STARTS, "on_finding"),
                Ask::text("template", "Instructions", "", (5, 16), window, cx).must(),
            ];
            let paper = Paper::new("New agent", "It works on its own beside the tests. Each start uses your model.", "Add", asks, |site, v| {
                let key = key_of(text(v, "name"));
                site.told("POST", "/api/agents", json!({ "key": key, "name": v["name"], "description": v["description"] }))?;
                let rest = site.told("PUT", &format!("/api/agents/{key}/prompt"), json!({ "template": v["template"], "note": "" })).and_then(|()| site.told("POST", &format!("/api/agents/{key}/triggers"), trigger(text(v, "start"))));
                // Half an agent would stand in the way of the next try.
                rest.inspect_err(|_| drop(site.gone(&format!("/api/agents/{key}"))))
            });
            this.artex_write(paper, cx);
        }));
        col().child(section("Agents", new).pt_0()).child(table(&LIST, &["Agent", ""], rows, "None."))
    }

    /// Opens an agent with all that can be set for it.
    fn artex_agent(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        let at = format!("/api/agents/{}", escaped(&key));
        let from = at.clone();
        let get = move |site: &Site| {
            let get = |path: &str| site.ask("GET", path, None);
            let it = get(&from)?;
            let custom = it["agent"]["builtin"] != true;
            let triggers = if custom { get(&format!("{from}/triggers"))? } else { Value::Null };
            Ok(json!({ "it": it, "mcps": get("/api/mcp")?["servers"].take(), "skills": get("/api/skills")?["skills"].take(), "triggers": triggers }))
        };
        self.artex_fetch(get, window, cx, move |all, window, cx| {
            let (it, agent) = (&all["it"], &all["it"]["agent"]);
            let custom = agent["builtin"] != true;
            let name = text(agent, "name").to_string();
            let number_of = |key: &str, each: u64| agent[key].as_u64().filter(|n| *n > 0).map(|n| (n / each).max(1).to_string()).unwrap_or_default();
            // The newest of its instructions. Artex gives them as a text or as one of its versions.
            let prompt = it["prompt"].as_str().or_else(|| it["prompt"]["template_text"].as_str()).unwrap_or_default().to_string();
            let mut asks = vec![];
            let trigger_now = all["triggers"]["triggers"].as_array().or(all["triggers"].as_array()).and_then(|t| t.first()).cloned().unwrap_or_default();
            if custom {
                asks.push(Ask::line("name", "Name", &name, window, cx).must());
                asks.push(Ask::text("description", "What it is for", text(agent, "description"), (1, 3), window, cx));
                asks.push(Ask::pick("start", "It starts with", &STARTS, starts(&trigger_now)));
            }
            let models = list(it, "llm_profiles");
            if models.len() > 1 {
                let mut every = vec![(String::new(), "The model of all".to_string())];
                every.extend(models.iter().map(|m| (id(m), text(m, "model").to_string())));
                let every: Vec<(&str, &str)> = every.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                asks.push(Ask::pick("model", "Model", &every, &agent["llm_profile_id"].as_u64().map(|n| n.to_string()).unwrap_or_default()));
            }
            asks.push(Ask::text("template", "Instructions", &prompt, (6, 16), window, cx).must().code().about("Words such as {{.Goal}} are filled in by Artex. Leave them as they are."));
            asks.push(Ask::on("web", "Search the web", agent["web_search"] == true).about("Only while that is on under General."));
            asks.push(Ask::on("shell", "Keep a shell open", agent["interactive_shell"] == true).about("For programs that ask things while they run. It stays inside Artex's closed-off Linux."));
            asks.push(Ask::line("turns", "Steps at most", &number_of("max_turns", 1), window, cx).about("Empty is no limit."));
            asks.push(Ask::line("minutes", "Minutes at most", &number_of("run_seconds", 60), window, cx).about("Empty is no limit."));
            let named = |all: &Value, key: &str| all.as_array().into_iter().flatten().map(|m| (if key == "id" { id(m) } else { text(m, key).to_string() }, text(m, "name").to_string())).collect::<Vec<_>>();
            asks.push(Ask::many("mcps", "MCPs it may use", named(&all["mcps"], "id"), words(&it["visibility"]["mcp"])));
            asks.push(Ask::many("skills", "Skills it may use", named(&all["skills"], "name"), words(&it["visibility"]["skill"])));
            let (to, old) = (at.clone(), prompt.trim().to_string());
            let was_minutes = number_of("run_seconds", 60);
            let paper = Paper::new(name.clone(), "What is changed counts from its next start.", "Save", asks, move |site, v| {
                let mut set = json!({ "web_search": v["web"], "interactive_shell": v["shell"], "max_turns": count(v, "turns", "Steps at most")? });
                // Seconds that are no whole minutes stay, unless the person changed them.
                if text(v, "minutes") != was_minutes {
                    set["run_seconds"] = (count(v, "minutes", "Minutes at most")? * 60).into();
                }
                if let Some(model) = v["model"].as_str() {
                    set["llm_profile_id"] = model.parse::<u64>().map_or(Value::Null, Into::into);
                }
                // The instructions are what Artex may not like, so they go first.
                if text(v, "template") != old {
                    site.told("PUT", &format!("{to}/prompt"), json!({ "template": v["template"], "note": "" }))?;
                }
                site.told("PUT", &format!("{to}/config"), set)?;
                let mcps: Vec<u64> = words(&v["mcps"]).iter().filter_map(|id| id.parse().ok()).collect();
                site.told("PUT", &format!("{to}/visibility"), json!({ "mcp": mcps, "skill": v["skills"] }))?;
                if !custom {
                    return Ok(());
                }
                site.told("PATCH", &to, json!({ "name": v["name"], "description": v["description"] }))?;
                if text(v, "start") != starts(&trigger_now) || trigger_now.is_null() {
                    site.told("POST", &format!("{to}/triggers"), trigger(text(v, "start")))?;
                    let old = id(&trigger_now);
                    if number(&old) {
                        site.gone(&format!("/api/triggers/{old}"))?;
                    }
                }
                Ok(())
            });
            if custom {
                paper.extra("Remove…", "Remove", format!("Remove {name}?"), "Its instructions are deleted for good.", move |site, _| site.gone(&at))
            } else {
                paper.extra("Reset instructions…", "Reset", format!("Reset the instructions of {name}?"), "It gets those that came with Artex. What you wrote is replaced.", move |site, _| site.told("POST", &format!("{at}/prompt/reset"), json!({})))
            }
        });
    }

    fn artex_rules(&self, v: &Value, cx: &mut Context<Self>) -> Div {
        let judge = v["judge"].clone();
        let on = judge["enabled"] == true;
        let set = |change: fn(&mut Value, &str)| {
            let judge = judge.clone();
            move |to: &str| {
                let mut judge = judge.clone();
                change(&mut judge, to);
                judge
            }
        };
        let switch = set(|j, to| j["enabled"] = (to == "on").into());
        let switch = Switch::new("artex-judge").accessibility_label("A model decides the rest").checked(on).on_click(cx.listener(move |this, on: &bool, window, cx| {
            let judge = switch(if *on { "on" } else { "off" });
            this.artex_put("judge", move |site| site.told("PUT", "/api/intercept/judge", judge), window, cx);
        }));
        let waits = [("60", "1 min"), ("300", "5 min"), ("3600", "1 h")];
        let wait = set(|j, to| (j["ask_timeout_seconds"], j["ask_timeout_action"]) = (to.parse::<u64>().unwrap_or(300).into(), "deny".into()));
        let wait = on.then(|| {
            let parts = waits.map(|(word, name)| {
                let (judge, now) = (wait(word), judge["ask_timeout_seconds"].as_u64().map(|n| n.to_string()).as_deref() == Some(word));
                keyed(part(SharedString::from(format!("artex-wait-{word}")), name, now)).on_click(cx.listener(move |this, _, window, cx| {
                    let judge = judge.clone();
                    this.artex_put("judge", move |site| site.told("PUT", "/api/intercept/judge", judge), window, cx);
                }))
            });
            entry_line("If you do not answer", "When that model asks you, the step is refused after this time.", segment().children(parts))
        });
        let mut all: Vec<&Value> = list(v, "rules").iter().collect();
        all.sort_by_key(|r| std::cmp::Reverse(r["priority"].as_i64().unwrap_or(0)));
        let rows = all.into_iter().map(|rule| {
            let (key, it, same) = (id(rule), rule.clone(), rule.clone());
            let (word, color) = match text(rule, "action") { "allow" => ("Allow", GOOD), "deny" => ("Refuse", BAD), _ => ("Ask me", WAIT) };
            let busy = self.parts.artex.tune.busy.contains(&format!("rule-{key}"));
            let switch = Switch::new(SharedString::from(format!("artex-on-rule-{key}"))).accessibility_label(text(rule, "name").to_string()).checked(it["enabled"] == true).disabled(busy).on_click(cx.listener(move |this, on: &bool, window, cx| {
                let (key, on) = (id(&same), *on);
                this.artex_put(format!("rule-{key}"), move |site| site.told("POST", &format!("/api/intercept/rules/{key}/toggle"), json!({ "enabled": on })), window, cx);
            }));
            let edit = button(SharedString::from(format!("artex-edit-rule-{key}")), "Edit").outline().on_click(once(cx, move |this, window, cx| this.artex_rule(Some(it.clone()), window, cx)));
            line(SharedString::from(format!("artex-item-rule-{key}")))
                .child(cell(RULES[0]).child(pair(text(rule, "name").to_string(), text(rule, "pattern").to_string())))
                .child(cell(RULES[1]).text_color(rgb(color)).child(word))
                .child(cell(RULES[2]).flex().items_center().justify_end().gap_3().child(switch).child(edit))
                .into_any_element()
        }).collect();
        let new = button("artex-rule-new", "New rule").outline().on_click(once(cx, |this, window, cx| this.artex_rule(None, window, cx)));
        col()
            .children(self.artex_setting(cx))
            .child(entry_line("A model decides the rest", "For steps that no rule is about, your model says yes or no, and asks you when it is not sure. Each time uses your model.", switch))
            .children(wait)
            .child(heading("Rules", "Each step of an agent is held against these, from the top. The first that fits counts.", new))
            .child(table(&RULES, &["Rule", "Then", ""], rows, "No rule yet."))
    }

    fn artex_rule(&mut self, rule: Option<Value>, window: &mut Window, cx: &mut Context<Self>) {
        let old = rule.unwrap_or_else(|| json!({ "enabled": true, "priority": 100, "match_target": "tool_input", "match_type": "string", "action": "ask", "timeout_enabled": false, "timeout_seconds": 300, "timeout_action": "deny" }));
        let waits = if old["timeout_enabled"] != true { "0".to_string() } else { old["timeout_seconds"].as_u64().unwrap_or(300).to_string() };
        let mut all = vec![("0", "As long as it takes"), ("60", "1 min"), ("300", "5 min"), ("3600", "1 h")];
        let own = format!("{waits} s");
        if all.iter().all(|w| w.0 != waits) {
            all.push((&waits, &own));
        }
        let asks = vec![
            Ask::line("name", "Name", text(&old, "name"), window, cx).must(),
            Ask::pick("match_target", "It looks at", &[("tool_input", "What a step would do"), ("tool_name", "The tool it uses")], text(&old, "match_target")),
            Ask::pick("match_type", "It fits when", &[("string", "These words are in it"), ("argv", "It is this command"), ("regex", "This regular expression matches")], text(&old, "match_type")),
            Ask::text("pattern", "What to look for", text(&old, "pattern"), (1, 5), window, cx).must().code(),
            Ask::pick("action", "Then", &[("ask", "Ask me"), ("deny", "Refuse"), ("allow", "Allow")], text(&old, "action")),
            Ask::pick("wait", "It waits for my answer", &all, &waits).when("action", &["ask"]).about("After that the step is refused."),
            Ask::line("message", "What the agent is told", text(&old, "message"), window, cx).about("It helps the agent find another way that is fine."),
            Ask::line("priority", "Place", &old["priority"].as_i64().unwrap_or(100).to_string(), window, cx).about("Rules with a higher number come first."),
        ];
        let (key, name) = (id(&old), text(&old, "name").to_string());
        let to = key.clone();
        let paper = Paper::new(if key.is_empty() { "New rule" } else { "Rule" }, "Tests never leave the addresses that you allowed, whatever a rule says.", if key.is_empty() { "Add" } else { "Save" }, asks, move |site, v| {
            let mut rule = old.clone();
            for key in ["name", "match_target", "match_type", "pattern", "action", "message"] {
                rule[key] = v[key].clone();
            }
            rule["priority"] = text(v, "priority").parse::<i64>().map_err(|_| Why::Said("\"Place\" takes a whole number.".into()))?.into();
            if let Some(wait) = v["wait"].as_str().and_then(|w| w.parse::<u64>().ok()) {
                rule["timeout_enabled"] = (wait > 0).into();
                if wait > 0 {
                    (rule["timeout_seconds"], rule["timeout_action"]) = (wait.into(), "deny".into());
                }
            }
            if to.is_empty() { site.told("POST", "/api/intercept/rules", rule) } else { site.told("PUT", &format!("/api/intercept/rules/{to}"), rule) }
        });
        // One that came with Artex cannot be made again, so it can only be switched off.
        let paper = if key.is_empty() || name.starts_with("[built-in]") { paper } else { paper.extra("Remove…", "Remove", format!("Remove the rule {name}?"), "Steps that it was about are no longer held by it.", move |site, _| site.gone(&format!("/api/intercept/rules/{key}"))) };
        self.artex_write(paper, cx);
    }

    /// The search of a long list, and what it lets through.
    fn artex_sought(&self, cx: &App) -> (Div, impl Fn(&Value) -> bool + use<>) {
        let find = &self.parts.artex.tune.find;
        let sought = find.read(cx).value().trim().to_lowercase();
        let fits = move |one: &Value| sought.is_empty() || ["name", "key", "description"].iter().any(|k| text(one, k).to_lowercase().contains(&sought));
        (div().pb_3().child(Input::new(find).bg(rgb(INSET))), fits)
    }

    fn artex_skills(&self, v: &Value, cx: &mut Context<Self>) -> Div {
        let (find, fits) = self.artex_sought(cx);
        let rows = list(v, "skills").iter().filter(|s| fits(s)).map(|one| {
            let name = text(one, "name").to_string();
            let it = name.clone();
            self.artex_item(&format!("skill-{name}"), &name, text(one, "description").into(), None, move |this, window, cx| this.artex_skill(it.clone(), window, cx), cx).into_any_element()
        }).collect();
        let new = button("artex-skill-new", "New skill").outline().on_click(once(cx, |this, window, cx| {
            let asks = vec![
                Ask::line("name", "Name", "", window, cx).must().about("Small letters, digits and hyphens, such as check-uploads."),
                Ask::text("description", "What it does, and when to use it", "", (2, 4), window, cx).must(),
                Ask::text("instructions", "Steps", "", (6, 16), window, cx).must().code(),
            ];
            let paper = Paper::new("New skill", "Agents read it when it fits what they do. Say under Agents who may use it.", "Add", asks, |site, v| site.told("POST", "/api/skills", v.clone()));
            this.artex_write(paper, cx);
        }));
        col().child(section("Skills", new).pt_0()).child(find).child(table(&LIST, &["Skill", ""], rows, "None."))
    }

    fn artex_skill(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let at = format!("/api/skills/{}", escaped(&name));
        let file = format!("{at}/files/SKILL.md");
        let from = file.clone();
        self.artex_fetch(move |site| site.ask("GET", &from, None), window, cx, move |v, window, cx| {
            let asks = vec![Ask::text("content", "The skill", text(&v, "content"), (10, 20), window, cx).must().code()];
            Paper::new(name.clone(), "The lines at the top tell agents what it is for. Leave their form as it is.", "Save", asks, move |site, v| site.told("PUT", &file, json!({ "content": format!("{}\n", text(v, "content")) })))
                .extra("Remove…", "Remove", format!("Remove the skill {name}?"), "Its files are deleted for good.", move |site, _| site.gone(&at))
        });
    }

    fn artex_mcps(&self, v: &Value, cx: &mut Context<Self>) -> Div {
        let rows = list(v, "servers").iter().map(|one| {
            let (key, it, same) = (id(one), one.clone(), one.clone());
            let tools = words(&one["tools"]).len().max(list(one, "tools").len());
            let about = match (&one["last_connect_ok"], text(one, "last_connect_err")) {
                _ if one["enabled"] != true => "Off".to_string(),
                (Value::Bool(false), why) => format!("Does not answer. {why}"),
                _ if tools > 0 => format!("{tools} tools"),
                _ => "It starts with the next test".into(),
            };
            let set = move |this: &mut Self, on: bool, window: &mut Window, cx: &mut Context<Self>| {
                let mut it = same.clone();
                it["enabled"] = on.into();
                this.artex_put(format!("mcp-{}", id(&it)), move |site| site.told("POST", "/api/mcp", it), window, cx);
            };
            self.artex_item(&format!("mcp-{key}"), text(one, "name"), about, Some((one["enabled"] == true, Box::new(set))), move |this, window, cx| this.artex_mcp(Some(it.clone()), window, cx), cx).into_any_element()
        }).collect();
        let new = button("artex-mcp-new", "Add").outline().on_click(once(cx, |this, window, cx| this.artex_mcp(None, window, cx)));
        col().child(section("MCPs of Artex", new).pt_0()).child(table(&LIST, &["MCP", ""], rows, "None yet.")).child(small().pt_3().child("These are for the agents of Artex only. Those of your chats stand under MCPs. Say under Agents who may use one."))
    }

    fn artex_mcp(&mut self, server: Option<Value>, window: &mut Window, cx: &mut Context<Self>) {
        let old = server.unwrap_or_else(|| json!({ "enabled": true, "transport": "stdio" }));
        let env = old["env"].as_object().into_iter().flatten().map(|(k, v)| format!("{k}={}", v.as_str().unwrap_or_default())).collect::<Vec<_>>().join("\n");
        let args = list(&old, "args").iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
        let asks = vec![
            Ask::line("name", "Name", text(&old, "name"), window, cx).must(),
            Ask::pick("transport", "It is", &[("stdio", "A program"), ("http", "An address"), ("sse", "An old address (SSE)")], text(&old, "transport")),
            Ask::line("command", "Program", text(&old, "command"), window, cx).must().code().when("transport", &["stdio"]).about("It runs inside Artex's closed-off Linux, such as npx or uvx."),
            Ask::text("args", "What it is started with, one on each line", &args, (1, 6), window, cx).code().when("transport", &["stdio"]),
            Ask::line("url", "Address", text(&old, "url"), window, cx).must().code().when("transport", &["http", "sse"]),
            Ask::text("env", "Keys and the like, one NAME=value on each line", &env, (1, 6), window, cx).code().about("For a program these are its environment, for an address its headers. Keys that Artex has show as __masked__. Leave that, and it keeps them."),
        ];
        let (key, name) = (id(&old), text(&old, "name").to_string());
        let paper = Paper::new(if key.is_empty() { "New MCP" } else { "MCP" }, "Use only what you trust. Its tools work for agents that test for you.", if key.is_empty() { "Add" } else { "Save" }, asks, move |site, v| {
            let mut it = old.clone();
            (it["name"], it["transport"]) = (v["name"].clone(), v["transport"].clone());
            (it["command"], it["url"]) = (text(v, "command").into(), text(v, "url").into());
            it["args"] = text(v, "args").lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            it["env"] = Value::Object(pairs(text(v, "env"))?);
            if !it["id"].is_null() {
                return site.told("POST", "/api/mcp", it);
            }
            // Artex would try a new one that is on before it answers. That can take longer than Luma waits.
            it["enabled"] = false.into();
            it["id"] = site.ask("POST", "/api/mcp", Some(&it))?["id"].take();
            it["enabled"] = true.into();
            site.told("POST", "/api/mcp", it.clone())?;
            if it["transport"] != "stdio" {
                // The list says what came of it.
                let _ = site.ask("POST", &format!("/api/mcp/{}/refresh", id(&it)), None);
            }
            Ok(())
        });
        let paper = if key.is_empty() { paper } else { paper.extra("Remove…", "Remove", format!("Remove {name}?"), "Agents can no longer use its tools.", move |site, _| site.gone(&format!("/api/mcp/{key}"))) };
        self.artex_write(paper, cx);
    }

    fn artex_tools(&self, v: &Value, cx: &mut Context<Self>) -> Div {
        let (find, fits) = self.artex_sought(cx);
        let agents: Vec<(String, String)> = list(v, "agents").iter().map(|a| (text(a, "key").to_string(), text(a, "name").to_string())).collect();
        let rows = list(v, "tools").iter().filter(|t| fits(t)).map(|one| {
            let (key, it, same, agents) = (text(one, "key").to_string(), one.clone(), one.clone(), agents.clone());
            let set = move |this: &mut Self, on: bool, window: &mut Window, cx: &mut Context<Self>| {
                let (at, body) = tool(&same, &json!({ "enabled": on }));
                this.artex_put(format!("tool-{}", text(&same, "key")), move |site| site.told("PUT", &at, body), window, cx);
            };
            let edit = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                let now = words(&it["agents"]);
                // An agent that is gone keeps its place, or saving would change more than the person did.
                let mut all = agents.clone();
                all.extend(now.iter().filter(|k| agents.iter().all(|a| a.0 != **k)).map(|k| (k.clone(), k.clone())));
                let asks = vec![Ask::many("agents", "Who may use it", all, now), Ask::text("description", "What agents are told about it", text(&it, "description"), (3, 14), window, cx).must()];
                let (old, key) = (it.clone(), text(&it, "key").to_string());
                let paper = Paper::new(key.clone(), "", "Save", asks, move |site, v| {
                    let (at, body) = tool(&old, v);
                    site.told("PUT", &at, body)
                });
                let paper = if it["system"] == true { paper.extra("Reset…", "Reset", format!("Reset {key}?"), "It gets the words and agents that came with Artex.", move |site, _| site.told("POST", &format!("/api/tools/{}/reset", escaped(&key)), json!({}))) } else { paper };
                this.artex_write(paper, cx);
            };
            self.artex_item(&format!("tool-{key}"), &key, text(one, "description").lines().next().unwrap_or_default().into(), Some((one["enabled"] == true, Box::new(set))), edit, cx).into_any_element()
        }).collect();
        col().child(find).child(table(&LIST, &["Tool", ""], rows, "No tool fits.")).child(small().pt_3().child("Artex needs many of these. If tests go wrong after a change, reset the tool."))
    }

    fn artex_notices(&self, v: &Value, cx: &mut Context<Self>) -> Div {
        let on = Switch::new("artex-notify").accessibility_label("Send notices").checked(v["enabled"] == true).disabled(self.parts.artex.tune.busy.contains("settings")).on_click(cx.listener(|this, on: &bool, window, cx| this.artex_keep(json!({ "notify_enabled": *on }), window, cx)));
        let rows = list(v, "channels").iter().map(|one| {
            let (key, it) = (id(one), one.clone());
            let kind = KINDS.iter().find(|k| k.0 == text(one, "kind")).map_or(text(one, "kind"), |k| k.1);
            let least = match text(&one["filter"], "min_severity") { "" => "All findings".to_string(), "critical" => "Critical findings only".into(), least => format!("{} findings and worse", super::capital(least)) };
            let to = key.clone();
            let set = move |this: &mut Self, on: bool, window: &mut Window, cx: &mut Context<Self>| {
                let to = to.clone();
                this.artex_put(format!("notice-{to}"), move |site| site.told("PATCH", &format!("/api/notify/channels/{to}"), json!({ "enabled": on })), window, cx);
            };
            self.artex_item(&format!("notice-{key}"), text(one, "name"), format!("{kind}. {least}"), Some((one["enabled"] == true, Box::new(set))), move |this, window, cx| this.artex_notice(Some(it.clone()), window, cx), cx).into_any_element()
        }).collect();
        let new = button("artex-notice-new", "Add").outline().on_click(once(cx, |this, window, cx| this.artex_notice(None, window, cx)));
        col()
            .child(entry_line("Send notices", "Artex writes to you elsewhere when it finds something, also while Luma is in the background.", on))
            .child(section("Where to", new))
            .child(table(&LIST, &["Place", ""], rows, "Nowhere yet."))
            .child(small().pt_3().child("What a test finds leaves this PC that way. Luma's own notices do not need this."))
    }

    fn artex_notice(&mut self, channel: Option<Value>, window: &mut Window, cx: &mut Context<Self>) {
        let old = channel.unwrap_or_else(|| json!({ "kind": "email", "config": { "port": 465 } }));
        let (key, name, kind) = (id(&old), text(&old, "name").to_string(), text(&old, "kind").to_string());
        let mut asks = vec![Ask::line("name", "Name", &name, window, cx).must()];
        // Another service needs other things, so an old one keeps its own.
        let kinds: Vec<_> = KINDS.iter().filter(|k| key.is_empty() || k.0 == kind).collect();
        if key.is_empty() {
            asks.push(Ask::pick("kind", "Service", &kinds.iter().map(|k| (k.0, k.1)).collect::<Vec<_>>(), &kind));
        }
        // Services share names such as "to", and a form has each only once.
        let mut seen: Vec<&'static str> = vec![];
        for (service, _, needs) in &kinds {
            for (at, called, secret) in needs.iter() {
                let here: &'static [&'static str] = match *at { "webhook" => &["slack", "teams", "feishu", "dingtalk", "wecom"], "secret" => &["feishu", "dingtalk"], "to" => &["email", "line"], _ => std::slice::from_ref(service) };
                if seen.contains(at) {
                    continue;
                }
                seen.push(at);
                let now = &old["config"][*at];
                let shown = now.as_str().map(str::to_string).or_else(|| now.as_u64().map(|n| n.to_string())).unwrap_or_else(|| words(now).into_iter().collect::<Vec<_>>().join(", "));
                let has = shown.starts_with(MASKED);
                let ask = if *secret { Ask::secret(at, called, has || !shown.is_empty(), window, cx) } else { Ask::line(at, called, &shown, window, cx) };
                let ask = if (*secret && (has || *at == "secret")) || *at == "username" || *at == "password" { ask } else { ask.must() };
                asks.push(if key.is_empty() { ask.when("kind", here) } else { ask });
            }
        }
        asks.push(Ask::pick("least", "Tell me about", &[("", "All findings"), ("medium", "Medium and worse"), ("high", "High and worse"), ("critical", "Critical only")], text(&old["filter"], "min_severity")));
        asks.push(Ask::on("change", "Also when a finding changes", old["filter"]["on_status_change"] == true).about("Such as when it is fixed."));
        let to = key.clone();
        let paper = Paper::new(if key.is_empty() { "New place for notices" } else { "Place for notices" }, "Artex sends one to try it when you save.", if key.is_empty() { "Add" } else { "Save" }, asks, move |site, v| {
            let kind = v["kind"].as_str().unwrap_or(&kind);
            let same = if kind == text(&old, "kind") && !to.is_empty() { old["config"].clone() } else { json!({}) };
            let mut filter = if old["filter"].is_object() { old["filter"].clone() } else { json!({}) };
            (filter["min_severity"], filter["on_status_change"]) = (v["least"].clone(), v["change"].clone());
            let body = json!({ "name": v["name"], "kind": kind, "config": config(kind, v, &same)?, "filter": filter });
            let id_now = if to.is_empty() {
                let made = site.ask("POST", "/api/notify/channels", Some(&body))?;
                id(&made)
            } else {
                site.told("PATCH", &format!("/api/notify/channels/{to}"), body)?;
                to.clone()
            };
            let tried = site.ask("POST", &format!("/api/notify/channels/{id_now}/test"), Some(&json!({})));
            let tried = tried.and_then(|said| if said["ok"] == false { Err(Why::Said(text(&said, "error").to_string())) } else { Ok(()) });
            match tried {
                Err(Why::Said(why)) if to.is_empty() => {
                    // The next try would add a second one.
                    site.gone(&format!("/api/notify/channels/{id_now}"))?;
                    Err(Why::Said(format!("The try did not arrive, so it is not added. {why}")))
                }
                Err(Why::Said(why)) => Err(Why::Said(format!("It is saved, but the try did not arrive. {why}"))),
                other => other,
            }
        });
        let paper = if key.is_empty() { paper } else { paper.extra("Remove…", "Remove", format!("Remove {name}?"), "Artex no longer writes there.", move |site, _| site.gone(&format!("/api/notify/channels/{key}"))) };
        self.artex_write(paper, cx);
    }
}

/// Where a tool is changed, and the whole of it with that change.
fn tool(old: &Value, change: &Value) -> (String, Value) {
    let of = |key: &str| change.get(key).unwrap_or(&old[key]).clone();
    (format!("/api/tools/{}", escaped(text(old, "key"))), json!({ "description": of("description"), "schema": old["schema"], "agents": of("agents"), "enabled": of("enabled") }))
}

/// A name as Artex takes it for the key of an agent.
fn key_of(name: &str) -> String {
    let key: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let key = key.trim_matches('_');
    if key.starts_with(|c: char| c.is_ascii_lowercase()) { key.into() } else { format!("agent_{key}") }
}

#[cfg(test)]
mod tests {
    use super::{config, key_of, pairs, starts, tool, trigger};
    use serde_json::json;

    #[test]
    fn a_secret_that_was_not_typed_again_stays() {
        let old = json!({ "host": "a", "port": 587, "password": "__masked__", "from": "x@y.z", "to": ["a@b.c"] });
        let typed = json!({ "host": "b", "port": "465", "username": "", "password": "", "from": "x@y.z", "to": "a@b.c, d@e.f" });
        let new = config("email", &typed, &old).ok().unwrap();
        assert_eq!(new, json!({ "host": "b", "port": 465, "username": "", "password": "__masked__", "from": "x@y.z", "to": ["a@b.c", "d@e.f"], "tls": true }));
        assert!(config("email", &json!({ "port": "x" }), &old).is_err());
        assert_eq!(config("slack", &json!({ "webhook": "https://a" }), &json!({})).ok().unwrap(), json!({ "webhook": "https://a" }));
    }

    #[test]
    fn a_tool_is_sent_whole() {
        let old = json!({ "key": "a b", "description": "d", "schema": { "type": "object" }, "agents": ["worker"], "enabled": true, "calls": 4 });
        assert_eq!(tool(&old, &json!({ "enabled": false })), ("/api/tools/a%20b".into(), json!({ "description": "d", "schema": { "type": "object" }, "agents": ["worker"], "enabled": false })));
        assert_eq!(tool(&old, &json!({ "agents": [] })).1["agents"], json!([]));
    }

    #[test]
    fn names_lines_and_starts_are_read_right() {
        assert_eq!([key_of("Write a ticket!"), key_of("2nd"), key_of("Über")], ["write_a_ticket", "agent_2nd", "ber"]);
        assert_eq!(pairs("A=1\n\n B = x=y ").ok().unwrap(), json!({ "A": "1", "B": "x=y" }).as_object().unwrap().clone());
        assert!(pairs("no").is_err() && pairs("=x").is_err());
        for (start, _) in super::STARTS {
            assert_eq!(starts(&trigger(start)), start);
        }
    }
}
