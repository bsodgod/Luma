//! What runs unasked in chats that ask: what the person said yes to for good, and the tools of MCP servers that only look.
//! `permits.mjs` has the part that OMP runs. Whatever is not clear asks, as it always did.

mod rule;
mod tools;

pub use rule::always_asks;
pub use tools::Tool;

use crate::features::{BARE, Event, Feature};
use crate::history::ago;
use crate::keep::Kept;
use crate::look::*;
use crate::omp::{self, Ask, Kind, Mode};
use crate::settings::entry_more;
use crate::{Page, Luma, hub, idalog};
use gpui_kit::component::button::Button;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rule::{Files, Rule};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tools::{Choice, Choices, Seen};

pub const FEATURE: Feature = Feature {
    id: "permits",
    start: Some(Luma::start_permits),
    news: Some(|this, event, window, cx| this.hear_permits(event, window, cx)),
    settings: &[(crate::settings::Part::Permissions, Luma::permits_part)],
    takes: Some(Luma::look_into),
    ..BARE
};

const DAY: u64 = 86_400_000;

/// What is kept in `permits.json`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Held {
    rules: Vec<Rule>,
    tools: Choices,
    seen: BTreeMap<String, Seen>,
    /// The file was lost once, and with it what the person had set to ask. So only what they chose since then runs unasked.
    strict: bool,
    /// What the servers of Luma's list run or where they are, as a fingerprint: the text can hold a key.
    marks: BTreeMap<String, String>,
    /// Those of them on other computers.
    far: BTreeSet<String>,
}

impl Held {
    /// Whether only those tools of a server run unasked that the person chose. Luma knows some tools by their names, but
    /// what another computer does under such a name nobody here can tell.
    fn strict(&self, server: &str) -> bool {
        self.strict || self.far.contains(server)
    }

    /// Rules of an older Luma do not say whose tool they are for. Where that cannot be told, it asks once more.
    fn fill(&mut self) {
        for rule in self.rules.iter_mut().filter(|r| r.tool != "bash" && r.server.is_empty()) {
            rule.server = tools::behind(&self.seen, &rule.tool).map(|(server, _)| server.into()).unwrap_or_default();
        }
        self.rules.retain(|r| r.tool == "bash" || !r.server.is_empty());
    }

    /// Takes in what the servers are now: their fingerprints, and whether they are on another computer. A yes was for what
    /// stood behind the name then, so one that is another now asks again; a no stays. Gives those, and whether anything is new.
    fn meet(&mut self, servers: BTreeMap<String, (String, bool)>) -> (Vec<String>, bool) {
        let (mut others, mut new) = (vec![], false);
        for (server, (mark, far)) in servers {
            new |= if far { self.far.insert(server.clone()) } else { self.far.remove(&server) };
            let was = self.marks.insert(server.clone(), mark.clone());
            if was.as_ref() == Some(&mark) {
                continue;
            }
            new = true;
            let (rules, looks) = (self.rules.len(), self.tools.get(&server).map_or(0, |all| all.len()));
            if was.is_some() {
                self.rules.retain(|r| r.server != server);
                self.tools.entry(server.clone()).and_modify(|all| all.retain(|_, choice| *choice == Choice::Ask));
                if (rules, looks) != (self.rules.len(), self.tools.get(&server).map_or(0, |all| all.len())) {
                    others.push(server);
                }
            }
        }
        (others, new)
    }
}

/// A tool call that runs or waits. What stands here is what OMP runs; the question may leave out some of it.
struct Call {
    tool: String,
    input: Value,
    /// What a rule for it would say, if it may have one.
    offer: Option<String>,
    /// Why it asks although the person said yes for good.
    but: Option<String>,
}

pub struct Permits {
    held: Kept<Held>,
    /// By chat, and OMP's name for the call.
    calls: HashMap<(String, String), Call>,
    /// The chats in whose shell a command may mean something else by now.
    bent: HashSet<String>,
    /// The questions that wait for a look at files, by chat and OMP's name for the question.
    looking: HashSet<(String, String)>,
    /// `permits.json` was there and could not be read.
    lost: bool,
}

impl Permits {
    /// What a chat did is over.
    fn forget(&mut self, chat: &str) {
        self.calls.retain(|(id, _), _| id != chat);
        self.looking.retain(|(id, _)| id != chat);
    }

    pub fn new() -> Self {
        let file = hub::home().join("permits.json");
        let there = file.exists();
        let mut held = Kept::<Held>::load("permits");
        // What cannot be read was set aside, or stays as it is.
        let lost = there && std::fs::read(file).ok().and_then(|text| serde_json::from_slice::<Held>(&text).ok()).is_none();
        held.now.strict |= lost;
        held.now.fill();
        // One that no chat found for a month is gone.
        held.now.seen.retain(|_, s| s.at + 30 * DAY > now());
        Self { held, calls: HashMap::new(), bent: HashSet::new(), looking: HashSet::new(), lost }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn looks_file() -> PathBuf {
    hub::package().join("looks.json")
}

/// Whether a chat that starts now shows its models every tool of MCP servers by itself.
pub fn shown_directly() -> bool {
    std::fs::read(looks_file()).ok().and_then(|text| hub::json(&text).ok()).is_none_or(|all| all["direct"] != false)
}

/// The folders and files that hold keys. OMP asks about each use of them by its own tools, also with Full access.
pub fn key_places() -> Vec<String> {
    let (home, agent, data) = (hub::user(), hub::agent(), hub::data());
    let folders = [".ssh", ".aws", ".azure", ".kube", ".gnupg"].map(|name| home.join(name));
    let browsers = [r"Local\Google\Chrome\User Data", r"Local\Microsoft\Edge\User Data", r"Local\BraveSoftware\Brave-Browser\User Data", r"Local\Vivaldi\User Data", r"Local\Chromium\User Data", r"Roaming\Mozilla\Firefox", r"Roaming\Opera Software"].map(|name| home.join("AppData").join(name));
    let omp = ["agent.db", "agent.db-wal", "models.yml", "models.yaml", "mcp.json"].map(|name| agent.join(name));
    // Where other programs keep their sign-ins.
    let others = [".docker/config.json", ".config/gh/hosts.yml", ".config/gcloud", ".npmrc", ".cargo/credentials.toml", "AppData/Roaming/GitHub CLI/hosts.yml", "AppData/Roaming/gcloud"].map(|name| home.join(name));
    // What keeps a chat from doing more than it may lies here too, and programs that Luma starts.
    let own = [data.join("secrets.json"), hub::package(), hub::home().join("core"), hub::home().join("permits.json"), hub::home().join("apikeys.json")];
    folders.into_iter().chain(others).chain(browsers).chain(omp).chain(own).chain(crate::market::guarded(&hub::home())).filter(|path| path.exists()).map(|path| path.to_string_lossy().into_owned()).collect()
}

/// "Lint, Tests and 3 more"
fn names(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [one, two, three] => format!("{one}, {two} and {three}"),
        [one, two, more @ ..] => format!("{one}, {two} and {} more", more.len()),
    }
}

/// The name of a rule's folder, and the folder it lies in where two have the same name.
fn place(path: &str, rules: &[Rule]) -> String {
    let name = folder(path);
    if rules.iter().all(|r| r.folder == path || folder(&r.folder) != name) {
        return name;
    }
    Path::new(path).parent().map_or(name.clone(), |over| format!("{}\\{name}", folder(&over.to_string_lossy())))
}

impl Luma {
    fn start_permits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The window cannot show a message before it is built.
        cx.defer_in(window, |this, window, cx| {
            this.give_looks(window, cx);
            if this.parts.permits.lost {
                // If it cannot be written either, this is said again at the next start.
                let _ = this.parts.permits.held.save();
                this.fail("Luma could not read permits.json, its list of what runs unasked. Everything asks first again until you choose anew.".into(), window, cx);
            }
        });
    }

    fn hear_permits(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        let permits = &mut self.parts.permits;
        match event {
            Event::Frame { chat, raw } => {
                let key = |id: &Value| (chat.to_string(), id.as_str().unwrap_or_default().to_string());
                match raw["type"].as_str() {
                    Some("tool_execution_start") => {
                        let tool = raw["toolName"].as_str().unwrap_or_default().to_string();
                        // A script can run commands of its own, and nothing here says which.
                        if tool == "eval" || tool == "bash" && raw["args"]["command"].as_str().is_none_or(rule::bends_shell) {
                            permits.bent.insert(chat.to_string());
                        }
                        permits.calls.insert(key(&raw["toolCallId"]), Call { tool, input: raw["args"].clone(), offer: None, but: None });
                    }
                    Some("tool_execution_end") => {
                        permits.calls.remove(&key(&raw["toolCallId"]));
                    }
                    // The first word of an OMP that just started, with a new shell.
                    Some("response") if raw["id"] == "setup-1" => {
                        permits.bent.remove(*chat);
                        permits.forget(chat);
                    }
                    Some("extension_ui_request") if raw["method"] == "cancel" => {
                        permits.looking.remove(&key(&raw["targetId"]));
                    }
                    Some("extension_ui_request") if raw["method"] == "setStatus" && raw["statusKey"] == "luma-tools" => {
                        self.learn_tools(tools::told(raw["statusText"].as_str().unwrap_or_default()), window, cx);
                    }
                    _ => {}
                }
            }
            Event::Ended { chat, .. } => permits.forget(chat),
            _ => {}
        }
    }

    /// What the person said yes to for good that covers this question.
    fn rule_for(&mut self, ask: &Ask) -> Option<Rule> {
        let known = &self.chats.iter().find(|c| c.known.id == ask.chat)?.known;
        // Of the one that checks "Work until" the person is told that it asks each time.
        if known.hidden && known.origin == "done" {
            return None;
        }
        let large = self.parts.permits.calls.get(&(ask.chat.clone(), ask.call.clone())).is_some_and(|c| self.changes_ida(&c.tool).is_some() && idalog::places(&c.input) > idalog::MANY);
        // A yes for good is never for a stranger's server.
        if self.parts.permits.calls.get(&(ask.chat.clone(), ask.call.clone())).is_some_and(|c| self.market_server_tool(&c.tool)) {
            return None;
        }
        let permits = &mut self.parts.permits;
        let held = &permits.held.now;
        let call = permits.calls.get_mut(&(ask.chat.clone(), ask.call.clone()))?;
        let text = rule::text(&call.tool, &call.input).filter(|text| rule::bare(ask, &call.tool, text))?;
        // OMP puts `$$…$$` where it hides words, so what will run is not known.
        if known.may() != Mode::Ask || call.input.to_string().contains("$$") {
            return None;
        }
        // What the server calls its tool can say more than OMP's name for it.
        let behind = tools::behind(&held.seen, &call.tool);
        if call.tool != "bash" && behind.is_none_or(|(_, name)| always_asks(name)) {
            return None;
        }
        let server = behind.map_or("", |(server, _)| server);
        let rule = held.rules.iter().find(|r| r.folder == known.project && r.tool == call.tool && r.server == server && r.text == text).cloned();
        if call.tool == "bash" && permits.bent.contains(&ask.chat) {
            call.but = rule.map(|_| "You approved this for good, but an earlier command in this chat may have changed what it does.".into());
            return None;
        }
        if large {
            call.but = rule.map(|_| format!("You approved this for good, but this one call makes more than {} changes.", idalog::MANY));
            return None;
        }
        call.offer = Some(text);
        rule
    }

    /// Takes a question that the person said yes to for good, to see whether the files are still the same.
    fn look_into(&mut self, ask: &Ask, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(rule) = self.rule_for(ask) else { return false };
        let (ask, key) = (ask.clone(), (ask.chat.clone(), ask.id.clone()));
        self.parts.permits.looking.insert(key.clone());
        let files = cx.background_spawn(async move { rule::files(Path::new(&rule.folder), &rule.text) });
        cx.spawn_in(window, async move |this, cx| {
            let files = files.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // OMP may have taken it back meanwhile.
                if this.parts.permits.looking.remove(&key) {
                    this.looked_into(ask, files, window, cx);
                }
            });
        })
        .detach();
        true
    }

    fn looked_into(&mut self, ask: Ask, files: Option<Files>, window: &mut Window, cx: &mut Context<Self>) {
        // The person may have taken the yes back meanwhile.
        let Some(rule) = self.rule_for(&ask) else { return self.put(ask, window, cx) };
        let but = match files.map(|is| rule::changed(&rule.files, &is)) {
            Some(None) => return self.allow(&ask, &rule, cx),
            Some(Some(file)) => format!("You approved this for good, but {file} is not as it was then."),
            None => "You approved this for good, but Luma cannot tell any more which files decide what it does.".into(),
        };
        if let Some(call) = self.parts.permits.calls.get_mut(&(ask.chat.clone(), ask.call.clone())) {
            call.but = Some(but);
        }
        self.put(ask, window, cx);
    }

    fn allow(&mut self, ask: &Ask, rule: &Rule, cx: &mut Context<Self>) {
        let held = &mut self.parts.permits.held;
        for rule in held.now.rules.iter_mut().filter(|r| r.same(rule)) {
            (rule.used, rule.last) = (rule.used + 1, now());
        }
        // Only the count would be lost.
        let _ = held.save();
        let steps = self.chats.iter_mut().find(|c| c.known.id == ask.chat).and_then(|c| c.messages.last_mut()).map(|m| &mut m.tools);
        steps.into_iter().flatten().filter(|t| t.id == ask.call).for_each(|t| t.title += " · allowed by your rule");
        self.to_omp(&ask.chat, &omp::answer(ask, Some("Approve")));
        self.remeasure_last(&ask.chat, cx);
        cx.notify();
    }

    /// Says yes to a question, and to all like it in this folder from now on.
    fn permit(&mut self, ask: &Ask, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.chats.iter().find(|c| c.known.id == ask.chat).map(|c| c.known.project.clone()) else { return };
        let call = self.parts.permits.calls.get(&(ask.chat.clone(), ask.call.clone()));
        let Some((tool, text)) = call.and_then(|c| Some((c.tool.clone(), c.offer.clone()?))) else { return };
        let server = tools::behind(&self.parts.permits.held.now.seen, &tool).map(|(server, _)| server.to_string()).unwrap_or_default();
        let (ask, rule) = (ask.clone(), Rule { folder, tool, server, text, made: now(), ..Rule::default() });
        // Before the command runs, because it may change them.
        let files = cx.background_spawn({
            let rule = rule.clone();
            async move { rule::files(Path::new(&rule.folder), &rule.text) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let files = files.await;
            let _ = this.update_in(cx, |this, window, cx| this.permit_as(&ask, rule, files, window, cx));
        })
        .detach();
    }

    fn permit_as(&mut self, ask: &Ask, rule: Rule, files: Option<Files>, window: &mut Window, cx: &mut Context<Self>) {
        // It may have been answered meanwhile, such as by a second click or on the phone.
        if !self.questions().any(|(_, a)| (&a.chat, &a.id) == (&ask.chat, &ask.id)) {
            return;
        }
        let Some(files) = files else {
            return self.fail("Luma cannot tell which files decide what this command does, so it asks each time.".into(), window, cx);
        };
        let held = &mut self.parts.permits.held;
        let before = held.now.rules.clone();
        held.now.rules.retain(|r| !r.same(&rule));
        held.now.rules.push(Rule { files, ..rule.clone() });
        if let Err(why) = held.save() {
            held.now.rules = before;
            return self.fail(why, window, cx);
        }
        self.answer(ask, Some("Approve"), cx);
        let waiting: Vec<Ask> = self.questions().map(|(_, ask)| ask.clone()).collect();
        for ask in waiting {
            if self.rule_for(&ask).is_some_and(|r| r.same(&rule)) {
                self.answer(&ask, Some("Approve"), cx);
            }
        }
        self.say(format!("\"{}\" runs unasked in {} from now on. Take it back in Settings, Permissions.", self.ruled(&rule), folder(&rule.folder)), window, cx);
    }

    /// What a rule is about, for the person.
    fn ruled(&self, rule: &Rule) -> String {
        match tools::behind(&self.parts.permits.held.now.seen, &rule.tool) {
            Some((server, tool)) => format!("{tool} of {server}"),
            None if rule.text.is_empty() => rule.tool.clone(),
            None => rule.text.clone(),
        }
    }

    /// The same question, letter for letter, wherever it waits in the same folder with the same access. Who asks it, too.
    fn same_asks(&self, ask: &Ask) -> Vec<(String, Ask)> {
        let calls = &self.parts.permits.calls;
        let of = |ask: &Ask| calls.get(&(ask.chat.clone(), ask.call.clone())).map(|c| (&c.tool, &c.input));
        let Some(mine) = of(ask).filter(|(_, input)| !input.to_string().contains("$$")) else { return vec![] };
        let Some(known) = self.chats.iter().find(|c| c.known.id == ask.chat).map(|c| &c.known) else { return vec![] };
        let same = |(k, a): &(&crate::saved::Known, &Ask)| k.project == known.project && k.may() == known.may() && a.kind == Kind::Approval && a.text == ask.text && of(a) == Some(mine);
        self.questions().filter(same).map(|(k, a)| (k.title.clone(), a.clone())).collect()
    }

    /// More ways to say yes to a question about a tool, and what there is to know about them.
    pub fn permit_buttons(&self, ask: &Ask, cx: &mut Context<Self>) -> (Vec<Button>, Vec<String>) {
        let call = self.parts.permits.calls.get(&(ask.chat.clone(), ask.call.clone()));
        let (same, mut buttons, mut lines) = (self.same_asks(ask), vec![], vec![]);
        if let Some(text) = call.and_then(|c| c.offer.as_ref()) {
            let ask = ask.clone();
            let (label, what) = match text.is_empty() {
                true => ("Always approve this tool in this folder", "It then runs unasked there, whatever the model gives it"),
                false => ("Always approve in this folder", "Exactly this command then runs unasked there"),
            };
            buttons.push(button(SharedString::from(format!("always-{}", ask.id)), label).outline().tooltip(what).on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                if click.click_count() < 2 {
                    this.permit(&ask, window, cx);
                }
            })));
        }
        if same.len() > 1 {
            let short = |name: &str| if name.chars().count() > 40 { name.chars().take(39).collect::<String>() + "…" } else { name.into() };
            let who: Vec<_> = same.iter().filter(|(_, a)| a.id != ask.id || a.chat != ask.chat).map(|(who, _)| short(who)).collect();
            lines.push(format!("The same question also waits in: {}", names(&who)));
            let label = format!("Approve all {}", same.len());
            buttons.push(button(SharedString::from(format!("all-{}", ask.id)), label).outline().on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                if click.click_count() < 2 {
                    same.iter().for_each(|(_, ask)| this.answer(ask, Some("Approve"), cx));
                }
            })));
        }
        lines.extend(call.and_then(|c| c.but.clone()));
        (buttons, lines)
    }

    /// The server of a tool that changes something in IDA, by OMP's name for the tool.
    pub fn changes_ida(&self, name: &str) -> Option<&str> {
        tools::changes_ida(&self.parts.permits.held.now.seen, name)
    }

    /// Takes the yes for a whole chat out of a question about a tool that has to ask each time.
    pub fn permit_each(&self, ask: &mut Ask) {
        let tool = |o: &str| Some(o.strip_prefix("Approve ")?.strip_suffix(" for this session")?.to_string());
        ask.options.retain(|o| ask.kind != Kind::Approval || tool(o).is_none_or(|tool| tools::fits_chat(&self.parts.permits.held.now.seen, &tool)));
    }

    /// Tells OMP's part which tools run unasked. It reads that at each call, so it counts at once.
    fn give_looks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let held = &self.parts.permits.held.now;
        let looks: BTreeMap<_, _> = held.seen.iter().map(|(server, s)| (server, tools::lookers(s.known(), held.tools.get(server), held.strict(server)))).collect();
        // Those of IDA that change nothing, whatever the person chose: the others are held apart and written down.
        let ida: BTreeMap<_, _> = held.seen.iter().map(|(server, s)| (server, tools::brought(s.known()))).filter(|(_, tools)| !tools.is_empty()).collect();
        let all = json!({ "looks": looks, "ida": ida, "direct": tools::shown_directly(&held.seen, &held.tools, |server| held.strict(server)) });
        if let Err(why) = hub::put(&looks_file(), all.to_string().as_bytes()) {
            self.fail(format!("What runs unasked could not be written down, so chats go by what was there before: {why}"), window, cx);
        }
    }

    fn learn_tools(&mut self, told: BTreeMap<String, Vec<Tool>>, window: &mut Window, cx: &mut Context<Self>) {
        let guests = self.market_server_ids();
        let held = &mut self.parts.permits.held;
        let news: Vec<_> = told.into_iter().filter(|(server, tools)| held.now.seen.get(server).is_none_or(|s| s.tools != *tools || s.guest != guests.contains(server) || s.at + DAY < now())).collect();
        if news.is_empty() {
            return;
        }
        held.now.seen.extend(news.into_iter().map(|(server, tools)| { let guest = guests.contains(&server); (server, Seen { at: now(), tools, guest }) }));
        let _ = held.save();
        self.give_looks(window, cx);
        cx.notify();
    }

    /// Takes in what the servers are now, and what a test of one found, until a chat says more about it.
    pub fn learn_tested(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let servers = self.state.snapshot.mcps.iter().filter_map(|(id, m)| Some((id.clone(), (m.mark()?, m.far())))).collect();
        let held = &mut self.parts.permits.held;
        let (others, new) = held.now.meet(servers);
        if new {
            let _ = held.save();
            self.give_looks(window, cx);
        }
        for server in others {
            self.say(format!("{server} was changed, so its tools ask you again."), window, cx);
        }
        let seen = &self.parts.permits.held.now.seen;
        let new = self.state.snapshot.mcps.iter().filter(|(id, m)| !m.tools.is_empty() && !seen.contains_key(*id));
        let new = new.map(|(id, m)| (id.clone(), m.tools.iter().map(|t| Tool { name: t.name.clone(), about: crate::omp::plain(&t.description), ..Tool::default() }).collect())).collect();
        self.learn_tools(new, window, cx);
    }

    pub fn tools_of(&self, server: &str) -> &[Tool] {
        self.parts.permits.held.now.seen.get(server).map_or(&[], |s| &s.tools)
    }

    /// The tools of a server that run unasked.
    pub fn lookers_of(&self, server: &str) -> Vec<String> {
        let held = &self.parts.permits.held.now;
        held.seen.get(server).map_or(vec![], |s| tools::lookers(s.known(), held.tools.get(server), held.strict(server)))
    }

    /// A server works on something else now, though it runs as before. What was allowed goes when the state is read next.
    pub fn forget_mark(&mut self, server: &str) {
        self.parts.permits.held.now.marks.entry(server.into()).and_modify(String::clear);
    }

    /// Whether a server is on another computer.
    pub fn far_away(&self, server: &str) -> bool {
        self.parts.permits.held.now.far.contains(server)
    }

    /// The tools of a server that Luma knows to change nothing.
    pub fn brought_of(&self, server: &str) -> Vec<String> {
        self.parts.permits.held.now.seen.get(server).map_or(vec![], |s| tools::brought(s.known()))
    }

    /// Whether a server came with a plugin. All of its tools ask.
    pub fn is_guest(&self, server: &str) -> bool {
        self.market_server_ids().iter().any(|id| id == server)
    }

    /// Servers that chats found elsewhere, such as in OMP's own file.
    pub fn servers_elsewhere(&self) -> Vec<&str> {
        let guests = self.market_server_ids();
        self.parts.permits.held.now.seen.keys().filter(|id| self.loaded && !guests.contains(*id) && !self.state.snapshot.mcps.contains_key(*id)).map(String::as_str).collect()
    }

    pub fn choose_tools(&mut self, server: &str, chosen: &[String], look: bool, window: &mut Window, cx: &mut Context<Self>) {
        let held = &mut self.parts.permits.held;
        let direct = |held: &Held| tools::shown_directly(&held.seen, &held.tools, |server| held.strict(server));
        let (before, was) = (held.now.tools.clone(), direct(&held.now));
        held.now.tools.entry(server.into()).or_default().extend(chosen.iter().map(|t| (t.clone(), if look { Choice::Look } else { Choice::Ask })));
        if let Err(why) = held.save() {
            held.now.tools = before;
            self.fail(why, window, cx);
        } else if !was && direct(&held.now) {
            // A chat that runs still reaches the server's tools by a script, and OMP asks about that.
            self.say("This counts in chats you start from now on.", window, cx);
        }
        self.give_looks(window, cx);
        cx.notify();
    }

    pub fn forget_tools(&mut self, server: &str, window: &mut Window, cx: &mut Context<Self>) {
        let held = &mut self.parts.permits.held;
        held.now.seen.remove(server);
        held.now.tools.remove(server);
        held.now.marks.remove(server);
        held.now.far.remove(server);
        held.now.rules.retain(|r| r.server != server);
        let _ = held.save();
        self.give_looks(window, cx);
    }

    /// Takes back one yes for good, or all of them.
    fn unpermit(&mut self, which: Option<&Rule>, window: &mut Window, cx: &mut Context<Self>) {
        let held = &mut self.parts.permits.held;
        held.now.rules.retain(|r| which.is_some_and(|gone| !r.same(gone)));
        if let Err(why) = held.save() {
            self.fail(format!("It asks again now, but may not after Luma was closed. {why}"), window, cx);
        }
        cx.notify();
    }

    /// The end of the Agents part of Settings.
    fn permits_part(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let held = &self.parts.permits.held.now;
        let all = (held.rules.len() > 1).then(|| {
            button("unpermit-all", "Remove all").outline().on_click(cx.listener(|this, _, _, cx| {
                this.confirm("Ask about all of these again?", "Nothing on this list runs unasked after that.", "Remove all", |this, window, cx| this.unpermit(None, window, cx), cx);
            }))
        });
        let rules = held.rules.iter().rev().enumerate().map(|(i, r)| {
            let used = match r.used {
                0 => "not used yet".to_string(),
                1 => format!("used once, {}", ago(r.last)),
                n => format!("used {n} times, last {}", ago(r.last)),
            };
            let (what, gone): (SharedString, _) = (self.ruled(r).into(), r.clone());
            let remove = button(("unpermit", i), "Remove").outline().accessibility_label(format!("Remove {what}")).on_click(cx.listener(move |this, _, window, cx| this.unpermit(Some(&gone), window, cx)));
            let words = col().gap(px(2.)).min_w_0().child(div().font_family(MONO).text_size(px(12.5)).child(what)).child(say(format!("In {}, {used}", place(&r.folder, &held.rules))));
            labeled(words, remove).gap_x_6().py(px(12.)).border_t_1().border_color(rgb(LINE)).into_any_element()
        });
        let rules: Vec<_> = rules.collect();
        let approved = if rules.is_empty() { "Nothing yet." } else { "These run unasked, each in its folder." };
        let looks: Vec<_> = held.seen.keys().map(|id| (id, self.lookers_of(id).len())).filter(|(_, n)| *n > 0).map(|(id, n)| format!("{n} of {id}")).collect();
        let looks = if looks.is_empty() { "None yet.".into() } else { format!("{}.", names(&looks)) };
        let open = button("open-mcps", "Open MCPs").outline().on_click(cx.listener(|this, _, window, cx| this.go(Page::Mcps, window, cx)));
        let part = col()
            .child(entry_more("Tools that only look", looks, "They run without asking, also in chats that only read, and for agents. You choose them for each server on the MCPs page.", open))
            .child(entry_more("Files with keys", "A model always asks before it opens one, also with Full access.", "These are .env and key files, .ssh, browser profiles, and the keys of OMP and Luma. This is a net, not a wall: a command can still reach them.", div()))
            .child(entry_more("Approved for good", approved, "When a chat asks about a command or a tool, you can approve it for good in that folder. Chats that ask before changes then run it unasked.", div().children(all)))
            .children(rules);
        Some(part.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Held, names, place, rule::Rule, tools::{Seen, Tool}};
    use std::collections::BTreeMap;

    #[test]
    fn a_file_that_makes_no_sense_gives_no_rule() {
        let read = |text: &str| serde_json::from_str::<Held>(text);
        assert!(read(r#"{"rules":[{"folder":1}]}"#).is_err() && read("{").is_err());
        let held = read(r#"{"rules":[{"folder":"a","tool":"bash","text":"ls"}],"tools":{"s":{"t":"look"}}}"#).unwrap();
        assert!(held.rules.len() == 1 && held.tools["s"]["t"] == Choice::Look && read("{}").unwrap().rules.is_empty());
        assert!(read(r#"{"tools":{"s":{"t":"allow"}}}"#).is_err());
    }

    #[test]
    fn a_yes_is_for_the_server_that_was_there() {
        let rule = |tool: &str, server: &str| Rule { tool: tool.into(), server: server.into(), ..Rule::default() };
        let is = |mark: &str, far| BTreeMap::from([("s".to_string(), (mark.to_string(), far))]);
        let left = |held: &Held| (held.rules.iter().map(|r| r.tool.clone()).collect::<Vec<_>>(), held.tools["s"].keys().cloned().collect::<Vec<_>>());
        let choices = BTreeMap::from([("s".to_string(), BTreeMap::from([("a".to_string(), Choice::Look), ("b".into(), Choice::Ask)]))]);
        let mut held = Held { rules: vec![rule("bash", ""), rule("mcp__s_a", "s"), rule("mcp__t_a", "t")], tools: choices, ..Held::default() };
        // The first time nothing is known to have changed.
        assert_eq!([held.meet(is("one", false)), held.meet(is("one", false)), held.meet(BTreeMap::new())], [(vec![], true), (vec![], false), (vec![], false)]);
        assert_eq!(left(&held).0.len(), 3);
        assert_eq!(held.meet(is("two", false)), (vec!["s".to_string()], true));
        assert_eq!(left(&held), (vec!["bash".into(), "mcp__t_a".into()], vec!["b".into()]));
        // What it works on is another, though it runs as before.
        held.rules.push(rule("mcp__s_a", "s"));
        held.marks.entry("s".into()).and_modify(String::clear);
        assert_eq!((held.meet(is("two", false)), left(&held).0.len()), ((vec!["s".to_string()], true), 2));
        // With nothing to ask about again, nothing is said.
        assert_eq!(held.meet(is("three", true)), (vec![], true));
        assert!(held.strict("s") && !held.strict("t"));
        assert_eq!((held.meet(is("three", false)), held.strict("s")), ((vec![], true), false));
    }

    #[test]
    fn an_old_rule_learns_whose_tool_it_is_for() {
        let tool = Tool { name: "a".into(), omp: "mcp__s_a".into(), ..Tool::default() };
        let old = |tool: &str| Rule { tool: tool.into(), ..Rule::default() };
        let mut held = Held { rules: vec![old("bash"), old("mcp__s_a"), old("mcp__gone_a")], seen: BTreeMap::from([("s".into(), Seen { tools: vec![tool], ..Default::default() })]), ..Held::default() };
        held.fill();
        assert_eq!(held.rules.iter().map(|r| (r.tool.as_str(), r.server.as_str())).collect::<Vec<_>>(), [("bash", ""), ("mcp__s_a", "s")]);
    }

    #[test]
    fn two_folders_of_one_name_are_told_apart() {
        let path = |over: &str| ["C:", "x", over, "app"].join("\\");
        let rules = |all: &[&str]| all.iter().map(|over| Rule { folder: path(over), ..Rule::default() }).collect::<Vec<_>>();
        assert_eq!([place(&path("one"), &rules(&["one", "one"])), place(&path("one"), &rules(&["one", "two"])), place("C:\\", &rules(&["one"]))], ["app", "one\\app", "C:"]);
    }

    #[test]
    fn says_who_asks() {
        let all = |n: usize| (0..n).map(|i| format!("A{i}")).collect::<Vec<_>>();
        assert_eq!([names(&all(1)), names(&all(2)), names(&all(3)), names(&all(5))], ["A0", "A0 and A1", "A0, A1 and A2", "A0, A1 and 3 more"]);
    }
}
