//! The MCP servers that routes can use.

mod told;
mod tools;

use crate::{Answer, Luma, hub};
use crate::dialog::{body, foot, once, wrong};
use crate::look::*;
use crate::menu::{Aim, Rows, aimed};
use crate::routing::{UNREAD, free_id};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

const COLUMNS: [Column; 4] = [(1.2, 160.), (0.9, 120.), (1.1, 104.), (0., 230.)];
/// Stands where a secret is. Saving puts back what was there.
pub(crate) const HIDDEN: &str = "••••••";
/// The backend cuts longer lists and arguments without saying so.
const MOST_ARGS: usize = 50;
const MOST_ARG: usize = 500;
/// The backend leaves servers with these names out of every list, for it takes them for itself.
const OWN: [&str; 8] = ["luma", "ai-orchestrator_hub", "ai-orchestrator-hub", "ai-orchestrator", "hub", "ai-hub", "ai-vault", "obsidian-vault"];
/// What the switch, Delete and a change leave undone.
const STAYS: &str = "A server that is in OMP's own file, ~/.omp/agent/mcp.json, stays there as it is, and OMP and your chats keep loading that copy until you take it out of the file. Sync all writes your changes into it, but takes nothing out.";

/// A server Luma knows, or one of its catalog.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Mcp {
    pub id: String,
    pub name: Option<String>,
    /// The routes it is attached to; "*" is all of them.
    pub categories: Vec<String>,
    description: String,
    group: String,
    enabled: bool,
    transport: String,
    url: Option<String>,
    command: Option<String>,
    args: Vec<String>,
    secret_env_keys: Vec<String>,
    secret_env_status: BTreeMap<String, Secret>,
    trigger_keywords: Vec<String>,
    usage_hint: String,
    pub status: Option<String>,
    pub tool_count: Option<u64>,
    /// Those a test found.
    pub tools: Vec<Tested>,
}

impl Mcp {
    /// Whether it is at this address.
    pub fn at(&self, url: &str) -> bool {
        self.url.as_deref() == Some(url)
    }

    /// A fingerprint of what it runs or where it is. The text itself can hold a key.
    pub fn mark(&self) -> Option<String> {
        crate::phone::fingerprint(&json!([self.command, self.args, self.url]).to_string())
    }

    /// Whether it is on another computer.
    pub fn far(&self) -> bool {
        let Some(url) = self.url.as_deref().map(str::trim).filter(|url| !url.is_empty()) else { return false };
        let host = url.split_once("://").map_or(url, |(_, rest)| rest).split(['/', '\\', '?', '#']).next().unwrap_or_default();
        let host = host.rsplit('@').next().unwrap_or_default().to_lowercase();
        let host = host.strip_prefix('[').and_then(|h| h.split(']').next()).unwrap_or_else(|| host.split(':').next().unwrap_or_default());
        host != "localhost" && !host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Tested {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Secret {
    has_value: bool,
}

/// What this page remembers.
#[derive(Default)]
pub struct Mcps {
    open: Option<Open>,
    /// Forms that were put aside with something in them, by a click beside them or by Escape.
    left: Vec<Left>,
    /// Ids of new servers that the state does not show yet. A second one of that name would take the place of the first.
    pub given: HashSet<String>,
    /// Switches clicked that the state does not show yet.
    switched: HashMap<String, bool>,
    /// The servers being tried, which takes some seconds, each with the run of the backend that does it. One that ended
    /// never answers.
    probing: HashMap<String, usize>,
    /// Servers that are there but gave no answer to the last probe. The backend's own quick check calls them ready again.
    silent: HashSet<String>,
}

enum Open {
    Catalog,
    Server(Box<Form>),
    Tools(tools::Tools),
}

struct Form {
    /// None for a server that is not added yet.
    id: Option<String>,
    title: String,
    http: bool,
    name: Entity<InputState>,
    url: Entity<InputState>,
    command: Entity<InputState>,
    args: Entity<TextareaState>,
    routes: Entity<InputState>,
    words: Entity<InputState>,
    hint: Entity<InputState>,
    /// Each secret it needs: its name, the field, and whether one is saved.
    secrets: Vec<(String, Entity<InputState>, bool)>,
    /// What the fields show of the server as it is.
    was: Draft,
    /// OMP's own file has this server too.
    copied: bool,
    /// Tells it from every other one, also after it was put aside.
    number: EntityId,
    saving: bool,
    wrong: Option<String>,
}

/// What stands in the fields, without those for secrets.
#[derive(Clone, Debug, Default, PartialEq)]
struct Draft {
    http: bool,
    name: String,
    url: String,
    command: String,
    args: String,
    routes: String,
    words: String,
    hint: String,
}

/// A form that was put aside. No secret is in it.
struct Left {
    id: Option<String>,
    was: Draft,
    now: Draft,
    /// Whether a secret was typed, which is gone.
    cut: bool,
    number: EntityId,
    saving: bool,
}

impl Draft {
    /// What the form shows of a server, with its secrets hidden.
    fn of(from: &Mcp, new: bool) -> Self {
        // A field of one line leaves these out. That is no change of the person's.
        let line = |text: String| text.replace(['\n', '\r', '\t'], "");
        Self {
            http: new || from.transport == "http",
            name: line(from.name.clone().unwrap_or_default()),
            url: line(mask_url(from.url.as_deref().unwrap_or(""))),
            command: line(from.command.clone().unwrap_or_default()),
            args: mask_args(&from.args).join("\n"),
            routes: if new { "*".into() } else { line(from.categories.join(", ")) },
            words: line(from.trigger_keywords.join(", ")),
            hint: line(from.usage_hint.clone()),
        }
    }

    /// The same without the secrets that were typed into an address or an argument.
    fn hidden(&self) -> Self {
        let lines: Vec<_> = self.args.lines().map(String::from).collect();
        Self { url: mask_url(&self.url), args: mask_args(&lines).join("\n"), ..self.clone() }
    }
}

impl Form {
    fn draft(&self, cx: &App) -> Draft {
        let text = |field: &Entity<InputState>| field.read(cx).value().to_string();
        Draft {
            http: self.http,
            name: text(&self.name),
            url: text(&self.url),
            command: text(&self.command),
            args: self.args.read(cx).value().to_string(),
            routes: text(&self.routes),
            words: text(&self.words),
            hint: text(&self.hint),
        }
    }

    fn secret(&self, cx: &App) -> bool {
        self.secrets.iter().any(|(_, field, _)| !field.read(cx).value().is_empty())
    }

    fn changed(&self, cx: &App) -> bool {
        self.secret(cx) || self.draft(cx) != self.was
    }

    fn put_aside(self, cx: &App) -> Option<Left> {
        if !self.changed(cx) {
            return None;
        }
        let (typed, secret) = (self.draft(cx), self.secret(cx));
        let now = typed.hidden();
        Some(Left { cut: secret || now != typed, id: self.id, was: self.was, now, number: self.number, saving: self.saving })
    }
}

impl Left {
    /// What the person has to know when it opens again, over the server as it is now.
    fn says(&self, now: &Draft) -> Option<String> {
        let changed = (self.id.is_some() && self.was != *now).then_some("This server was changed since you typed this. Saving replaces it.");
        let all: Vec<_> = changed.into_iter().chain(self.cut.then_some("Type the keys again, they were not kept.")).collect();
        (!all.is_empty()).then(|| all.join(" "))
    }
}

impl Mcp {
    /// How many tools it has. The backend also says 0 of a server that nobody asked yet.
    fn tools(&self) -> Option<u64> {
        self.tool_count.filter(|n| *n > 0)
    }
}

impl Mcps {
    pub fn new(_window: &mut Window, _cx: &mut Context<Luma>) -> Self {
        Self::default()
    }

    /// Closes the dialog of this page. What was changed in a form is there again when it opens the next time.
    pub fn close_form(&mut self, cx: &App) {
        if let Some(Open::Server(form)) = self.open.take() {
            self.left.extend(form.put_aside(cx));
        }
    }

    /// Whether something stands in a form that is not saved.
    pub fn wrote(&self, cx: &App) -> bool {
        !self.left.is_empty() || matches!(&self.open, Some(Open::Server(form)) if form.changed(cx))
    }
}

fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["key", "token", "secret", "passw", "pwd", "auth", "bearer", "cookie", "credential"].iter().any(|w| name.contains(w))
}

/// A long run of letters and digits, as keys in an address look.
pub(crate) fn looks_like_key(part: &str) -> bool {
    part.len() >= 24 && part.bytes().any(|b| b.is_ascii_digit()) && part.bytes().any(|b| b.is_ascii_alphabetic()) && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// An address with its password, its values and anything like a key hidden.
pub(crate) fn mask_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.into() };
    let (rest, fragment) = rest.split_once('#').map_or((rest, None), |(a, b)| (a, Some(b)));
    let (rest, query) = rest.split_once('?').map_or((rest, None), |(a, b)| (a, Some(b)));
    let (host, path) = rest.find('/').map_or((rest, ""), |i| rest.split_at(i));
    let host = host.rsplit_once('@').map_or(host.to_string(), |(_, host)| format!("{HIDDEN}@{host}"));
    let path: Vec<_> = path.split('/').map(|p| if looks_like_key(p) { HIDDEN } else { p }).collect();
    let mut out = format!("{scheme}://{host}{}", path.join("/"));
    if let Some(query) = query {
        let values: Vec<_> = query.split('&').map(|v| v.split_once('=').map_or(v.to_string(), |(k, _)| format!("{k}={HIDDEN}"))).collect();
        out = format!("{out}?{}", values.join("&"));
    }
    if fragment.is_some() {
        out = format!("{out}#{HIDDEN}");
    }
    out
}

fn mask_arg(arg: &str) -> String {
    if let Some((name, _)) = arg.split_once('=').filter(|(name, value)| secret_name(name) && !value.is_empty() && !name.contains("://")) {
        return format!("{name}={HIDDEN}");
    }
    if arg.contains("://") {
        return mask_url(arg);
    }
    // A header such as "Authorization: Bearer x". One letter before the colon is a drive.
    if let Some((name, _)) = arg.split_once(':').filter(|(name, value)| name.len() > 1 && secret_name(name) && !value.trim().is_empty()) {
        return format!("{name}: {HIDDEN}");
    }
    let known = ["sk-", "ghp_", "gho_", "github_pat_", "xoxb-", "xoxp-", "AIza", "eyJ", "Bearer "];
    if known.iter().any(|k| arg.starts_with(k)) || looks_like_key(arg) { HIDDEN.into() } else { arg.into() }
}

/// The arguments with secrets hidden, also the one that follows a flag such as --token.
pub(crate) fn mask_args(args: &[String]) -> Vec<String> {
    let after_flag = |i: usize| i > 0 && args[i - 1].starts_with('-') && !args[i - 1].contains('=') && secret_name(&args[i - 1]) && !args[i].starts_with('-');
    args.iter().enumerate().map(|(i, arg)| if after_flag(i) { HIDDEN.into() } else { mask_arg(arg) }).collect()
}

/// What the lines of the field mean: a hidden one is the argument it stood for.
fn unmask(lines: &[String], args: &[String]) -> Option<Vec<String>> {
    let shown = mask_args(args);
    let real = |(i, line): (usize, &String)| {
        if !line.contains(HIDDEN) {
            return Some(line.clone());
        }
        if shown.get(i) == Some(line) {
            return Some(args[i].clone());
        }
        // Lines were added or taken out: the line before tells which one it is.
        let mut same = (0..shown.len()).filter(|&j| shown[j] == *line && (j == 0 || i > 0 && shown[j - 1] == lines[i - 1]));
        match (same.next(), same.next()) {
            (Some(j), None) => Some(args[j].clone()),
            _ => None,
        }
    };
    lines.iter().enumerate().map(real).collect()
}

/// Whether OMP's own file has a server of this name. Chats then use that one.
fn known_to_omp(id: &str) -> bool {
    let all = std::fs::read(hub::agent().join("mcp.json")).ok().and_then(|text| hub::json(&text).ok());
    all.is_some_and(|all| all["mcpServers"].get(id).is_some())
}

/// The id of a server with this name, or why it gets none.
fn new_id(name: &str, taken: impl Fn(&str) -> bool) -> Result<String, String> {
    match free_id(name, "server", taken)? {
        id if OWN.contains(&id.as_str()) => Err(format!("The name {id} is one Luma uses itself. Pick another name.")),
        id => Ok(id),
    }
}

/// A pasted path often has quotes around it.
fn unquoted(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text)
}

fn list(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|t| !t.is_empty()).map(Into::into).collect()
}

/// It is there, but a test got no answer from it.
fn no_answer(answer: &Answer) -> bool {
    answer.data["result"]["status"] == "unknown"
}

impl Luma {
    fn mcp_on(&self, id: &str, saved: bool) -> bool {
        self.mcps.switched.get(id).copied().unwrap_or(saved)
    }

    /// How it is, in a word or two.
    fn mcp_state<'a>(&self, id: &str, m: &'a Mcp) -> &'a str {
        if self.mcps.silent.contains(id) { "no answer" } else { m.status.as_deref().filter(|s| !s.is_empty()).unwrap_or("unchecked") }
    }

    /// Runs after the state was read again.
    pub fn sync_mcps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = &self.state.snapshot.mcps;
        self.mcps.switched.retain(|id, on| now.get(id).is_some_and(|m| m.enabled != *on));
        self.learn_tested(window, cx);
    }

    fn switch_mcp(&mut self, id: String, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let said = format!("MCP \"{id}\" {}.", if on { "enabled" } else { "disabled" });
        self.put_mcp(id, on, window, cx, |this, answer, window, cx| match answer {
            Ok(_) => this.say(said, window, cx),
            Err(why) => this.fail(why, window, cx),
        });
    }

    /// Has the backend switch a server. `then` hears how it went.
    fn put_mcp(&mut self, id: String, on: bool, window: &Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Answer, String>, &mut Window, &mut Context<Self>) + 'static) {
        self.mcps.switched.insert(id.clone(), on);
        self.request(json!({ "tool": "ai_hub_set_mcp_enabled", "args": { "id": id, "enabled": on } }), window, cx, move |this, answer, window, cx| {
            if answer.is_err() {
                this.mcps.switched.remove(&id);
            }
            then(this, answer, window, cx);
            this.refresh(window, cx);
        });
        cx.notify();
    }

    fn probe_mcp(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.try_mcp(id, window, cx, |this, answer, window, cx| match answer {
            Ok(answer) => {
                let line = answer.text.lines().next().unwrap_or("Done").to_string();
                if no_answer(&answer) { this.fail(line, window, cx) } else { this.say(line, window, cx) }
            }
            Err(why) => this.fail(why, window, cx),
        });
    }

    /// Has the backend start or call a server and ask for its tools. `then` hears how it went.
    fn try_mcp(&mut self, id: String, window: &Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Answer, String>, &mut Window, &mut Context<Self>) + 'static) {
        self.mcps.probing.insert(id.clone(), self.run);
        self.request(json!({ "tool": "ai_hub_test_mcp", "args": { "id": id } }), window, cx, move |this, answer, window, cx| {
            this.mcps.probing.remove(&id);
            this.mcps.silent.remove(&id);
            if answer.as_ref().is_ok_and(no_answer) {
                this.mcps.silent.insert(id);
            }
            then(this, answer, window, cx);
            this.refresh(window, cx);
        });
        cx.notify();
    }

    fn tries_mcp(&self, id: &str) -> bool {
        self.mcps.probing.get(id) == Some(&self.run)
    }

    fn delete_mcp(&mut self, id: String, cx: &mut Context<Self>) {
        let title = format!("Delete {id}?");
        self.confirm(title, format!("Removes it from Luma, with its saved secrets. {STAYS}"), "Delete", move |this, window, cx| {
            let gone = id.clone();
            this.change("ai_hub_delete_mcp", json!({ "id": id }), window, cx, move |this, window, cx| {
                this.mcps.silent.remove(&gone);
                this.mcps.left.retain(|l| l.id.as_ref() != Some(&gone));
                this.forget_tools(&gone, window, cx);
            });
        }, cx);
    }

    /// The dialog for a server of one's own, filled from `from`.
    fn edit_mcp(&mut self, id: Option<String>, from: Mcp, window: &mut Window, cx: &mut Context<Self>) {
        let field = |placeholder: &str, value: String, window: &mut Window, cx: &mut Context<Self>| {
            let placeholder = placeholder.to_string();
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value))
        };
        let was = Draft::of(&from, id.is_none());
        self.mcps.close_form(cx);
        let left = self.mcps.left.iter().position(|l| l.id == id).map(|at| self.mcps.left.remove(at));
        let now = left.as_ref().map_or(&was, |l| &l.now).clone();
        let name = field("e.g. Blender 3D MCP", now.name, window, cx);
        let args = cx.new(|cx| TextareaState::new(window, cx).placeholder("-y\n@upstash/context7-mcp").auto_grow(4, 4).default_value(now.args));
        let secrets: Vec<(String, Entity<InputState>, bool)> = from
            .secret_env_keys
            .iter()
            .map(|key| {
                let saved = from.secret_env_status.get(key).is_some_and(|s| s.has_value);
                let placeholder = if saved { "Saved. Leave empty to keep it" } else { "Not set" };
                let value = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).masked(true));
                (key.clone(), value, saved)
            })
            .collect();
        // One that waits for a token starts there, not at its name.
        let first = secrets.iter().find(|s| !s.2).map_or(&name, |s| &s.1);
        first.update(cx, |first, cx| first.focus(window, cx));
        let form = Form {
            title: id.as_ref().map_or("Custom MCP Server".into(), |id| format!("Edit MCP · {}", if was.name.is_empty() { id } else { &was.name })),
            http: now.http,
            number: left.as_ref().map_or(name.entity_id(), |l| l.number),
            saving: left.as_ref().is_some_and(|l| l.saving),
            wrong: left.and_then(|l| l.says(&was)),
            name,
            url: field("http://127.0.0.1:8888/mcp", now.url, window, cx),
            command: field("npx", now.command, window, cx),
            args,
            routes: field("3d, frontend, testing", now.routes, window, cx),
            words: field("blender, mesh, shader", now.words, window, cx),
            hint: field("When should workers use this MCP?", now.hint, window, cx),
            secrets,
            was,
            copied: id.as_deref().is_some_and(known_to_omp),
            id,
        };
        self.mcps.open = Some(Open::Server(Box::new(form)));
        cx.notify();
    }

    fn edit_known(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mcp) = self.state.snapshot.mcps.get(id).cloned() {
            self.edit_mcp(Some(id.to_string()), mcp, window, cx);
        }
    }

    /// What the form says, as the backend takes it, and the secrets typed; or why it cannot be saved.
    fn read_mcp_form(&self, form: &Form, cx: &App) -> Result<(String, Value, Vec<(String, String)>), String> {
        let text = |field: &Entity<InputState>| field.read(cx).value().trim().to_string();
        let name = text(&form.name);
        let id = match &form.id {
            Some(id) => id.clone(),
            None if name.is_empty() => return Err("Give the server a name first.".into()),
            None if !self.loaded => return Err(UNREAD.into()),
            None => new_id(&name, |id| self.state.snapshot.mcps.contains_key(id) || self.mcps.given.contains(id))?,
        };
        let mut routes = list(&text(&form.routes));
        if routes.is_empty() {
            routes.push("*".into());
        }
        let transport = if form.http { "http" } else { "stdio" };
        let mut args = json!({ "id": id, "name": if name.is_empty() { &id } else { &name }, "transport": transport, "categories": routes, "triggerKeywords": list(&text(&form.words)), "usageHint": text(&form.hint), "syncTargets": { "omp": true } });
        let known = self.state.snapshot.mcps.get(&id);
        let gallery = self.state.snapshot.mcp_gallery.iter().find(|g| g.id == id);
        let saved = known.or(gallery);
        if form.http {
            let url = text(&form.url);
            args["url"] = match saved.and_then(|m| m.url.as_ref()) {
                Some(real) if url == form.was.url => real.clone(),
                _ if url.contains(HIDDEN) => return Err(format!("Type the whole address again, without {HIDDEN}.")),
                _ => url,
            }
            .into();
        } else {
            let command = unquoted(&text(&form.command)).to_string();
            if command.is_empty() {
                return Err("Give the program to start.".into());
            }
            let unchanged = saved.and_then(|m| m.command.as_ref()) == Some(&command);
            if !unchanged && command.contains(char::is_whitespace) && !Path::new(&command).is_file() {
                return Err("Put only the program in Command, and each argument on its own line.".into());
            }
            let old = saved.map_or(&[][..], |m| &m.args);
            let typed = form.args.read(cx).value().to_string();
            // A line left as it was is the argument exactly; a new one may carry quotes around it.
            let lines: Vec<String> = typed.lines().filter(|l| !l.trim().is_empty()).map(|l| if form.was.args.lines().any(|w| w == l) { l.into() } else { unquoted(l).into() }).collect();
            let lines = unmask(&lines, old).ok_or(format!("Type the secret again where {HIDDEN} stands."))?;
            if lines.len() > MOST_ARGS || lines.iter().any(|a| a.encode_utf16().count() > MOST_ARG) {
                return Err(format!("At most {MOST_ARGS} arguments of {MOST_ARG} characters each."));
            }
            args["command"] = command.into();
            args["args"] = lines.into();
        }
        let typed = form.secrets.iter().map(|(key, field, _)| (key.clone(), text(field))).filter(|(_, v)| !v.is_empty()).collect();
        Ok((id, args, typed))
    }

    /// The dialog stays until the backend has taken everything.
    fn save_mcp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open::Server(form)) = &self.mcps.open else { return };
        if form.saving {
            return;
        }
        let (asked, new, read) = (form.number, form.id.is_none(), self.read_mcp_form(form, cx));
        if let Some(Open::Server(form)) = &mut self.mcps.open {
            (form.saving, form.wrong) = (read.is_ok(), read.as_ref().err().cloned());
        }
        cx.notify();
        let Ok((id, args, secrets)) = read else { return };
        let done = format!("{} MCP \"{id}\".", if new { "Added" } else { "Updated" });
        if new {
            self.mcps.given.insert(id.clone());
        }
        self.request(json!({ "tool": "ai_hub_upsert_mcp", "args": args }), window, cx, move |this, answer, window, cx| match answer {
            Ok(_) => this.store_secrets(asked, id, secrets, done, window, cx),
            Err(why) => {
                this.mcps.given.remove(&id);
                this.mcp_refused(asked, why, window, cx);
            }
        });
    }

    fn mcp_refused(&mut self, asked: EntityId, why: String, window: &mut Window, cx: &mut Context<Self>) {
        // It can have been put aside meanwhile, and another one be open.
        self.mcps.left.iter_mut().filter(|l| l.number == asked).for_each(|l| l.saving = false);
        match &mut self.mcps.open {
            Some(Open::Server(form)) if form.number == asked => (form.saving, form.wrong) = (false, Some(why)),
            _ => self.fail(why, window, cx),
        }
        self.refresh(window, cx);
    }

    /// Saves the secrets one after the other, then closes the dialog.
    fn store_secrets(&mut self, asked: EntityId, id: String, mut left: Vec<(String, String)>, done: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, value)) = left.pop() else {
            if matches!(&self.mcps.open, Some(Open::Server(form)) if form.number == asked) {
                self.mcps.open = None;
            }
            self.mcps.left.retain(|l| l.number != asked);
            self.mcps.silent.remove(&id);
            let copy = if known_to_omp(&id) { " Chats use the copy in OMP's mcp.json, which stays as it was. Press Sync all, with the server on, to update it." } else { "" };
            self.say(done + copy, window, cx);
            return self.refresh(window, cx);
        };
        // A new key opens the same door. Anything else, such as the address of a database, can lead to another one.
        let other = !secret_name(&key);
        self.request(json!({ "tool": "ai_hub_set_mcp_secret", "args": { "id": id, "key": key, "value": value } }), window, cx, move |this, answer, window, cx| match answer {
            Ok(_) => {
                if other {
                    this.forget_mark(&id);
                }
                this.store_secrets(asked, id, left, done, window, cx);
            }
            Err(why) => this.mcp_refused(asked, why, window, cx),
        });
    }

    fn add_from_catalog(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.state.snapshot.mcp_gallery.iter().find(|g| g.id == id).cloned() else { return };
        let routes = if entry.categories.is_empty() { vec!["*".to_string()] } else { entry.categories.clone() };
        let mut args = json!({ "id": entry.id, "name": entry.name, "description": entry.description, "group": entry.group, "transport": entry.transport, "categories": routes, "triggerKeywords": entry.trigger_keywords, "usageHint": entry.usage_hint, "syncTargets": { "omp": true } });
        if entry.transport == "http" {
            args["url"] = entry.url.clone().into();
        } else {
            args["command"] = entry.command.clone().into();
            args["args"] = entry.args.clone().into();
        }
        if !entry.secret_env_keys.is_empty() {
            args["secretEnvKeys"] = entry.secret_env_keys.clone().into();
        }
        self.mcps.open = None;
        self.change("ai_hub_upsert_mcp", args, window, cx, move |this, window, cx| {
            // One that needs a token asks for it right away.
            if !entry.secret_env_keys.is_empty() {
                let mcp = Mcp { categories: routes, ..entry };
                this.edit_mcp(Some(mcp.id.clone()), mcp, window, cx);
            }
        });
        cx.notify();
    }

    /// The buttons at the right of the page's title.
    pub fn mcps_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let catalog = button("catalog", "Catalog").outline().on_click(cx.listener(|this, _, _, cx| {
            this.mcps.open = Some(Open::Catalog);
            cx.notify();
        }));
        let custom = button("custom-mcp", "+ Custom MCP").primary().on_click(cx.listener(|this, _, window, cx| this.edit_mcp(None, Mcp::default(), window, cx)));
        Some(row().gap(px(6.)).child(catalog).child(custom).into_any_element())
    }

    pub fn mcps_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let scan = button("scan-mcps", "Scan local").outline().on_click(cx.listener(|this, _, window, cx| this.change("ai_hub_scan_mcps", json!({}), window, cx, |_, _, _| {})));
        let sync = button("sync-mcps", "Sync all").outline().on_click(cx.listener(|this, _, window, cx| this.change("ai_hub_sync_mcps", json!({}), window, cx, |_, _, _| {})));
        let about = "New chats get the servers that are on. Sync all also writes them into OMP's mcp.json, for every other OMP on this computer. Binary reversing needs none: OMP has its own disassembler.";
        let toolbar = labeled(small().child(about), row().gap(px(6.)).child(scan).child(sync)).mb(px(10.));
        let rows = self.state.snapshot.mcps.iter().map(|(id, m)| self.mcp_row(id, m, cx)).collect();
        let none = if self.loaded { "No MCP servers yet. Pick one from the Catalog, or add your own with + Custom MCP.".into() } else { self.waiting("Loading…") };
        let list = if Room::now().stacked() { numbers(&COLUMNS[..2], &["Server", "Status"], &[], rows, none) } else { table(&COLUMNS, &["Server", "Status", "Routes", "Actions"], rows, none) };
        scrolled("mcps", col().child(toolbar).child(list).children(self.market_servers_view(cx)).children(self.servers_elsewhere_view(cx)))
    }

    fn mcp_row(&self, id: &str, m: &Mcp, cx: &mut Context<Self>) -> AnyElement {
        let name = m.name.as_deref().filter(|n| !n.is_empty()).unwrap_or(id).to_string();
        let more = m.url.as_deref().map(mask_url).or(m.command.clone()).unwrap_or_else(|| id.to_string());
        let status = self.mcp_state(id, m);
        let color = match status {
            "online" | "ready" => GOOD,
            "missing" | "no answer" => BAD,
            _ => DIM,
        };
        let status = m.tools().filter(|_| status != "no answer").map_or(status.to_string(), |n| format!("{status} · {n} tools"));
        let act = |what: &str, label: &'static str| button(SharedString::from(format!("{what}-{id}")), label).ghost().px(px(6.));
        let key = id.to_string();
        let switch = Switch::new(SharedString::from(format!("on-{id}"))).checked(self.mcp_on(id, m.enabled)).on_click(cx.listener(move |this, on: &bool, window, cx| this.switch_mcp(key.clone(), *on, window, cx)));
        let (tools, edit, probe, delete) = (id.to_string(), id.to_string(), id.to_string(), id.to_string());
        let probing = self.tries_mcp(id);
        let actions = row()
            .justify_end()
            .gap_1()
            .child(switch)
            .child(act("tools", "Tools").on_click(cx.listener(move |this, _, window, cx| this.open_tools(tools.clone(), window, cx))))
            .child(act("edit", "Edit").on_click(cx.listener(move |this, _, window, cx| this.edit_known(&edit, window, cx))))
            .child(act("probe", if probing { "Probing…" } else { "Probe" }).disabled(probing).on_click(cx.listener(move |this, _, window, cx| this.probe_mcp(probe.clone(), window, cx))))
            .child(act("delete", "Delete").on_click(cx.listener(move |this, _, _, cx| this.delete_mcp(delete.clone(), cx))));
        let row = aimed(line(SharedString::from(format!("mcp-{id}"))), Aim::Mcp(id.to_string()), cx).child(cell(COLUMNS[0]).child(pair(name, more))).child(cell(COLUMNS[1]).child(mono().text_color(rgb(color)).child(status)));
        if Room::now().stacked() {
            return row.flex_wrap().child(actions.w_full()).into_any_element();
        }
        row.child(cell(COLUMNS[2]).child(mono().truncate().child(m.categories.join(", ")))).child(cell(COLUMNS[3]).child(actions)).into_any_element()
    }

    pub fn mcps_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match self.mcps.open.as_ref()? {
            Open::Catalog => self.mcp_catalog(cx),
            Open::Server(form) => self.mcp_server(form, cx),
            Open::Tools(tools) => self.mcp_tools(tools, cx),
        })
    }

    fn mcp_catalog(&self, cx: &mut Context<Self>) -> AnyElement {
        let tiles: Vec<_> = self
            .state
            .snapshot
            .mcp_gallery
            .iter()
            .map(|g| {
                let added = self.state.snapshot.mcps.contains_key(&g.id);
                let (id, name) = (g.id.clone(), g.name.clone().unwrap_or_else(|| g.id.clone()));
                let mark = if added { tag("Added").text_color(rgb(GOOD)) } else { tag(g.group.clone()) };
                let tile = panel()
                    .id(SharedString::from(format!("add-{id}")))
                    .test_support()
                    .aria_label(name.clone())
                    .min_w_0()
                    .px_3()
                    .py(px(10.))
                    .gap_1()
                    .child(row().justify_between().gap_2().child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(name)).child(mark))
                    .child(small().truncate().child(g.description.clone()));
                if added {
                    return tile.into_any_element();
                }
                choice(tile).cursor_pointer().hover(|d| d.border_color(rgb(LIGHT))).on_click(cx.listener(move |this, _, window, cx| this.add_from_catalog(&id, window, cx))).into_any_element()
            })
            .collect();
        let body = body("catalog-body").child(div().grid().grid_cols(if Room::now().stacked() { 1 } else { 2 }).gap_2().children(tiles));
        let foot = foot().child(small().flex_1().child("New chats get what you add.")).child(self.cancel("Close", cx));
        self.modal(580., "MCP Catalog", "Add popular MCP servers with smart category routing.", body, foot, cx)
    }

    fn mcp_server(&self, form: &Form, cx: &mut Context<Self>) -> AnyElement {
        // What is changed while it is being saved would be lost.
        let input = |state: &Entity<InputState>| Input::new(state).disabled(form.saving).bg(rgb(INSET));
        let transport = |http: bool, label: &'static str, cx: &mut Context<Self>| {
            chip(label, label, form.http == http).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Open::Server(form)) = &mut this.mcps.open && !form.saving {
                    form.http = http;
                }
                cx.notify();
            }))
        };
        let chips = chips().child(transport(true, "HTTP", cx)).child(transport(false, "Stdio", cx));
        let mut body = body("mcp-form").child(field("Name", input(&form.name))).child(field("Transport", chips));
        body = if form.http {
            body.child(field("Server URL", input(&form.url).font_family(MONO)))
        } else {
            body.child(field("Command", input(&form.command).font_family(MONO)).child(small().child("The program only. A path with spaces needs no quotes.")))
                .child(field("Arguments, one per line", Textarea::new(&form.args).disabled(form.saving).font_family(MONO).text_size(px(12.)).bg(rgb(INSET))))
        };
        let secrets = form.secrets.iter().map(|(key, state, saved)| {
            let about = if *saved { "Kept by Luma as plain text on this computer, and never shown. Leave it empty to keep it." } else { "Kept by Luma as plain text on this computer, and never shown." };
            field(key.clone(), input(state)).child(small().child(about))
        });
        let body = body
            .children(secrets)
            .child(field("Kinds of task that get it (names with commas between, or * for all)", input(&form.routes).font_family(MONO)))
            .child(field("Words in a task that bring it in (optional)", input(&form.words).font_family(MONO)))
            .child(field("Usage hint (optional)", input(&form.hint)))
            .child(small().flex_none().child(format!("Switching a server off keeps it from agents and new chats. {STAYS}")));
        let label = match (form.saving, &form.id) {
            (true, _) => "Saving…",
            (_, None) => "Add MCP",
            _ => "Save changes",
        };
        let save = button("save-mcp", label).primary().disabled(form.saving).on_click(cx.listener(|this, _, window, cx| this.save_mcp(window, cx)));
        let cancel = button("close-dialog", "Cancel").outline().on_click(once(cx, |this, _, cx| {
            this.mcps.open = None;
            cx.notify();
        }));
        let foot = foot().flex_wrap().justify_end().children(wrong(form.wrong.clone())).child(cancel).child(save);
        let about = if form.copied { "Saved in Luma, for its agents. Chats use the copy in OMP's mcp.json until you press Sync all." } else { "Saved in Luma, for its agents and new chats." };
        self.modal(560., form.title.clone(), about, body, foot, cx)
    }

    /// What a right click anywhere on the page offers.
    pub fn mcps_menu(&self, rows: Rows) -> Rows {
        rows.add("Add custom MCP", |this, window, cx| this.edit_mcp(None, Mcp::default(), window, cx)).add("MCP catalog", |this, _, cx| {
            this.mcps.open = Some(Open::Catalog);
            cx.notify();
        })
    }

    /// What a right click on one of them offers.
    pub fn mcp_rows(&self, id: String, rows: Rows) -> Rows {
        let Some(m) = self.state.snapshot.mcps.get(&id) else { return rows };
        let on = self.mcp_on(&id, m.enabled);
        let name = m.name.clone().unwrap_or_else(|| id.clone());
        let (flip, tools) = (id.clone(), id.clone());
        rows.add("Tools…", move |this, window, cx| this.open_tools(tools.clone(), window, cx)).add(format!("Test {name}"), move |this, window, cx| this.probe_mcp(id.clone(), window, cx))
            .add(if on { "Disable MCP" } else { "Enable MCP" }, move |this, window, cx| this.switch_mcp(flip.clone(), !on, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Draft, HIDDEN, Left, Mcp, mask_args, mask_url, new_id, unmask};
    use gpui_kit::EntityId;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_server_elsewhere_is_known_by_its_address() {
        let of = |url: &str| Mcp { url: Some(url.into()), command: None, ..Mcp::default() };
        for url in ["", "http://127.0.0.1:8888/mcp", "http://LOCALHOST", "https://localhost:1/x", "http://[::1]:1/mcp", "http://127.9.9.9"] {
            assert!(!of(url).far(), "{url}");
        }
        for url in ["https://x.example", "http://10.0.0.1:1", "http://localhost@x.example/", "http://127.0.0.1.x.example", "http://localhost.x.example:80", "http://[2001:db8::1]/", "http://x.example#@localhost"] {
            assert!(of(url).far(), "{url}");
        }
        assert!(!Mcp::default().far());
        let run = |args: &[&str]| Mcp { command: Some("npx".into()), args: words(args), ..Mcp::default() }.mark();
        assert!(run(&["a"]).is_some() && run(&["a"]) == run(&["a"]) && run(&["a"]) != run(&["b"]) && of("http://localhost:1").mark() != of("http://localhost:2").mark());
    }

    #[test]
    fn no_server_gets_a_name_of_lumas_own() {
        assert_eq!(new_id("Hub", |_| false).unwrap_err(), "The name hub is one Luma uses itself. Pick another name.");
        assert_eq!([new_id("Hub 2", |_| false), new_id("ida-pro-mcp", |_| false)], [Ok("hub-2".into()), Ok("ida-pro-mcp".into())]);
    }

    #[test]
    fn a_form_put_aside_holds_no_secret() {
        let typed = Draft { url: "https://me:pw@host/mcp?key=abc".into(), args: "-y\n--api-key=abc\n--token\nxyz".into(), name: "Mine".into(), ..Default::default() };
        let kept = typed.hidden();
        assert_eq!((kept.url.as_str(), kept.args.as_str(), kept.name.as_str()), ("https://••••••@host/mcp?key=••••••", "-y\n--api-key=••••••\n--token\n••••••", "Mine"));
        // Put aside once more, it stays as it is.
        assert_eq!(kept.hidden(), kept);
        let plain = Draft { url: "http://127.0.0.1:8888/mcp".into(), args: "-y\n\n@upstash/context7-mcp".into(), ..Default::default() };
        assert_eq!(plain.hidden(), plain);
    }

    #[test]
    fn a_form_says_what_happened_since_it_was_put_aside() {
        let was = Draft::of(&Mcp { name: Some("Mine".into()), transport: "stdio".into(), args: words(&["--token", "xyz"]), ..Default::default() }, false);
        assert_eq!((was.http, was.args.as_str()), (false, "--token\n••••••"));
        // One line in the field, so opening and closing the form changes nothing.
        assert_eq!(Draft::of(&Mcp { usage_hint: "For\r\nmeshes".into(), ..Default::default() }, false).hint, "Formeshes");
        let left = |id: Option<&str>, cut| Left { id: id.map(String::from), was: was.clone(), now: Draft::default(), cut, number: EntityId::from(1), saving: false };
        let other = Draft { hint: "Changed".into(), ..was.clone() };
        assert_eq!((left(Some("mine"), false).says(&was), left(None, false).says(&other)), (None, None));
        assert_eq!(left(Some("mine"), true).says(&was).as_deref(), Some("Type the keys again, they were not kept."));
        assert_eq!(left(Some("mine"), true).says(&other).as_deref(), Some("This server was changed since you typed this. Saving replaces it. Type the keys again, they were not kept."));
    }

    #[test]
    fn secrets_are_hidden() {
        let args = words(&["-y", "--api-key=abc", "--token", "xyz", "C:\\my dir\\auth.js", "Authorization: Bearer q", "ghp_1234", "plain words"]);
        let shown = words(&["-y", "--api-key=••••••", "--token", HIDDEN, "C:\\my dir\\auth.js", "Authorization: ••••••", HIDDEN, "plain words"]);
        assert_eq!(mask_args(&args), shown);
        assert_eq!(mask_url("https://me:pw@host/mcp?key=abc&x=1"), "https://••••••@host/mcp?key=••••••&x=••••••");
        assert_eq!(mask_url("http://127.0.0.1:8888/mcp"), "http://127.0.0.1:8888/mcp");
        assert_eq!(mask_url("https://host/a1b2c3d4e5f6a7b8c9d0e1f2a3/sse"), "https://host/••••••/sse");
    }

    #[test]
    fn hidden_lines_keep_what_they_stood_for() {
        let args = words(&["--token", "xyz", "--secret", "abc"]);
        assert_eq!(unmask(&mask_args(&args), &args), Some(args.clone()));
        let moved = words(&["-v", "--token", HIDDEN, "--secret", "new"]);
        assert_eq!(unmask(&moved, &args), Some(words(&["-v", "--token", "xyz", "--secret", "new"])));
        assert_eq!(unmask(&words(&[HIDDEN, "other"]), &args), None);
    }
}
