//! Handing routes and settings to someone else, and about Luma.

use crate::Luma;
use crate::dialog::{body, foot};
use crate::look::*;
use crate::mcps::{HIDDEN, looks_like_key, mask_args, mask_url};
use crate::menu::Rows;
use crate::notes::thousands;
use crate::settings::told;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Map, Value, json};

const FORMAT: &str = "ai-orchestrator-routing-v3";
/// The backend takes no more.
const MOST: usize = 512 * 1024;
/// What is left of a note's text in an export.
const NOTE_CUT: usize = 4_000;
/// The providers whose routes an import takes over.
const PROVIDERS: [&str; 4] = ["claude", "openai", "gemini", "custom"];
/// Stands in an export where a secret was.
const SECRET: &str = "[secret]";

/// What this page remembers.
#[derive(Default)]
pub struct Share {
    open: Option<Open>,
    /// Counts the dialogs, so that a late answer is not put into a newer one.
    asked: u64,
}

enum Open {
    /// The text once it is made, and how many notes it cuts short.
    Export(Option<(Entity<TextareaState>, usize)>),
    Import(Import),
}

struct Import {
    text: Entity<TextareaState>,
    /// What an export would hold now, to tell what differs.
    now: Option<Value>,
    replace: bool,
    settings: bool,
    notes: bool,
    sending: bool,
    _typing: Subscription,
}

impl Share {
    pub fn new(_window: &mut Window, _cx: &mut Context<Luma>) -> Self {
        Self::default()
    }

    /// Closes the dialog of this page.
    pub fn close_form(&mut self) {
        self.open = None;
    }
}

/// A name after which a secret follows, such as "--api-key" or "token".
fn labels_secret(word: &str) -> bool {
    let word = word.trim_end_matches([':', '=']).to_ascii_lowercase();
    ["key", "apikey", "token", "secret", "password", "passwd", "pwd", "authorization", "cookie", "credential", "credentials", "bearer"].iter().any(|end| word.ends_with(end))
}

/// Newer forms of keys. Names in code begin like some of them, so there nothing but letters and digits may follow.
/// `history.mjs` knows the same.
pub fn is_key(word: &str) -> bool {
    let (letters, more) = (|b: u8| b.is_ascii_alphanumeric(), |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let after = |start: &str, least: usize, fits: fn(u8) -> bool| word.strip_prefix(start).is_some_and(|rest| rest.len() >= least && rest.bytes().all(fits));
    let plain = [("xai-", 40), ("gsk_", 40), ("hf_", 30), ("npm_", 36), ("sk_live_", 20), ("rk_live_", 20)];
    let parts: Vec<_> = word.split('.').collect();
    plain.iter().any(|(start, least)| after(start, *least, letters))
        || after("AQ.", 30, more)
        || after("xapp-", 20, more)
        || word.len() == 20 && after("ASIA", 16, |b| b.is_ascii_uppercase() || b.is_ascii_digit())
        || word.starts_with("eyJ") && parts.len() == 3 && parts.iter().all(|p| p.len() >= 10 && p.bytes().all(more))
}

fn scrub_word(word: &str, after_label: bool) -> String {
    let bare = word.trim_matches(|c: char| "\"'`()<>,;.".contains(c));
    if bare.is_empty() {
        return word.into();
    }
    let known = ["sk-", "ghp_", "gho_", "github_pat_", "xoxb-", "xoxp-", "AIza", "eyJ", "AKIA"];
    let new = if after_label || known.iter().any(|k| bare.starts_with(k) && bare.len() >= 12) || is_key(bare) || looks_like_key(bare) && !bare.contains(['-', '_']) {
        SECRET.to_string()
    } else if bare.contains("://") {
        mask_url(bare).replace(HIDDEN, SECRET)
    } else {
        match bare.split_once(['=', ':']) {
            Some((name, value)) if !value.is_empty() && labels_secret(name) => format!("{name}{}{SECRET}", &bare[name.len()..=name.len()]),
            _ => return word.into(),
        }
    };
    word.replace(bare, &new)
}

/// A line without secrets. A path takes the rest of its line along: a space in a name would leave the rest of it.
fn scrub_line(line: &str) -> String {
    let path = ["[path]", "/home/", "/Users/", "\\Users\\"].iter().filter_map(|mark| line.find(mark)).min();
    let line = match path {
        Some(at) => {
            // Such a space can take more than one byte.
            let start = line[..at].char_indices().rfind(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8());
            format!("{}[path]{}", &line[..start], if line.ends_with('\n') { "\n" } else { "" })
        }
        None => line.to_string(),
    };
    let mut out = String::new();
    let mut label = false;
    for part in line.split_inclusive(char::is_whitespace) {
        let word = part.trim_end();
        if word.is_empty() {
            out.push_str(part);
            continue;
        }
        // "--token x", "Password: x" and "Bearer x" name the secret in the word before.
        let named = label && !word.starts_with('-');
        label = (word.starts_with('-') && !word.contains('=') || word.ends_with(':') || word == "Bearer") && labels_secret(word);
        out.push_str(&scrub_word(word, named && word != "Bearer"));
        label |= word == "Bearer";
        out.push_str(&part[word.len()..]);
    }
    out
}

/// Blanks what is private in every text of it.
pub fn scrub(value: &mut Value) {
    match value {
        Value::String(text) => *text = text.split_inclusive('\n').map(scrub_line).collect(),
        Value::Array(list) => list.iter_mut().for_each(scrub),
        Value::Object(map) => map.values_mut().for_each(scrub),
        _ => {}
    }
}

/// Names the accounts of routes the way an import takes them and keeps them. A route that was saved here has OMP's
/// names, and the backend's own export leaves them in. There is no such word for Google AI Ultra.
fn general(file: &mut Value) {
    for route in file.get_mut("categories").and_then(Value::as_object_mut).into_iter().flat_map(|all| all.values_mut()) {
        for half in ["primary", "fallback"] {
            let Some(half) = route.get_mut(half).and_then(Value::as_object_mut) else { continue };
            let word = match half.get("provider").and_then(Value::as_str) {
                Some("claude" | "anthropic") => "claude",
                Some("openai" | "openai-codex") => "openai",
                Some("gemini" | "google" | "antigravity-cli") => "gemini",
                _ => continue,
            };
            half.insert("provider".into(), word.into());
            half.insert("profile".into(), "".into());
        }
    }
}

/// The backend's export, once more without anything private: it lets tokens and parts of paths through.
fn clean(export: &str) -> Option<String> {
    let mut all: Value = serde_json::from_str(export).ok()?;
    general(&mut all);
    if let Some(mcps) = all["mcps"].as_object_mut() {
        for mcp in mcps.values_mut() {
            let args: Vec<String> = mcp["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(Into::into)).collect();
            if !args.is_empty() {
                mcp["args"] = mask_args(&args).iter().map(|a| a.replace(HIDDEN, SECRET)).collect::<Vec<_>>().into();
            }
        }
    }
    scrub(&mut all);
    serde_json::to_string_pretty(&all).ok()
}

fn id(text: &str, most: usize) -> bool {
    !text.is_empty() && text.len() <= most && text.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit()) && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Whether the backend takes a route's choice of model.
fn takes(route: &Value) -> bool {
    route["provider"].as_str().is_some_and(|p| PROVIDERS.contains(&p)) && route.get("model").is_none_or(Value::is_string)
}

/// The routes that get other models by an import. The others keep the accounts they have, since the file cannot tell
/// a plan from an API key.
fn bring(file: &mut Value, now: &Value) -> Vec<String> {
    let mut brought = vec![];
    for (id, route) in file.get_mut("categories").and_then(Value::as_object_mut).into_iter().flatten() {
        if !takes(&route["primary"]) || !(route["fallback"].is_null() || takes(&route["fallback"])) {
            continue;
        }
        let old = &now["categories"][id.as_str()];
        if ["primary", "fallback"].iter().all(|half| ["provider", "model"].iter().all(|part| route[*half][*part] == old[*half][*part])) {
            // Without a model in the file, the backend leaves both as they are.
            (route["primary"], route["fallback"]) = (Value::Null, Value::Null);
        } else {
            brought.push(id.clone());
        }
    }
    brought
}

/// Whether this is a name that older versions of Luma wrote and OMP does not know. The backend clears those.
pub fn short(route: &Value) -> bool {
    matches!(route["provider"].as_str(), Some("claude" | "anthropic" | "gemini" | "google" | "antigravity-cli")) && matches!(route["model"].as_str(), Some("sonnet" | "opus" | "haiku" | "pro" | "flash" | "flash_lite" | "image-generator" | "Gemini Neon (XHigh)"))
}

/// What an import would change, one line each, and whether that line overwrites or drops something.
struct Change {
    warns: bool,
    text: String,
}

/// What the window knows about what is there now.
struct Now<'a> {
    export: &'a Value,
    /// Each route: its id, its name, and whether it is built in.
    routes: Vec<(String, String, bool)>,
    /// Each note: its id, its title, the kind of task it is for, and its text.
    notes: Vec<[String; 4]>,
    mcps: Vec<String>,
}

fn some(list: &[String]) -> String {
    let more = list.len().saturating_sub(8);
    let shown = list[..list.len() - more].join(", ");
    if more > 0 { format!("{shown} and {more} more") } else { shown }
}

fn tell(out: &mut Vec<Change>, warns: bool, title: &str, list: Vec<String>) {
    if !list.is_empty() {
        out.push(Change { warns, text: format!("{title}: {}", some(&list)) });
    }
}

/// What the import does, told the way the backend does it.
fn preview(file: &Value, now: &Now, replace: bool, settings: bool, notes: bool) -> Result<Vec<Change>, String> {
    if file["format"] != FORMAT {
        return Err(format!("This is not a Luma export: its format is not \"{FORMAT}\"."));
    }
    let routes = file["categories"].as_object().ok_or("The text has no routes.")?;
    let mut out = vec![];
    let (mut new, mut built, mut own, mut skipped, mut taken, mut cleared) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    for (key, route) in routes {
        let there = now.routes.iter().find(|r| r.0 == *key);
        let bare = route["primary"].is_null();
        if !id(key, 32) || !route.is_object() || !(bare && there.is_some() || takes(&route["primary"])) || !(route["fallback"].is_null() || takes(&route["fallback"])) {
            skipped.push(key.clone());
            continue;
        }
        taken.push(key);
        let old = &now.export["categories"][key.as_str()];
        let mut route = route.clone();
        if bare {
            // Without a model in the file, the route keeps the ones it has.
            (route["primary"], route["fallback"]) = (old["primary"].clone(), old["fallback"].clone());
        } else if short(&route["primary"]) || short(&route["fallback"]) {
            cleared.push(there.map_or(key, |r| &r.1).clone());
            if short(&route["primary"]) {
                route["primary"] = Value::Null;
            }
            route["fallback"] = Value::Null;
        }
        match there {
            None => new.push(key.clone()),
            Some(_) if *old == route => {}
            Some((_, name, true)) => built.push(name.clone()),
            Some((_, name, false)) => own.push(name.clone()),
        }
    }
    tell(&mut out, false, "New routes", new);
    tell(&mut out, true, "Overwrites built-in routes", built);
    tell(&mut out, true, "Overwrites your routes", own);
    tell(&mut out, true, "Need a new model or fallback afterwards, because the file has an old short name that OMP does not know", cleared);
    tell(&mut out, false, "Routes left out (they are new without a model, damaged, or have one that is not from Claude, OpenAI, Gemini or a custom provider)", skipped);
    if replace {
        tell(&mut out, true, "Removes your routes that the file does not bring", now.routes.iter().filter(|r| !r.2 && !taken.contains(&&r.0)).map(|r| r.1.clone()).collect());
    }

    let (mut new, mut changed, mut skipped) = (vec![], vec![], vec![]);
    for (key, mcp) in file["mcps"].as_object().into_iter().flatten() {
        let hidden = |v: &Value| v.as_str().is_some_and(|t| t.contains("[path]") || t.contains(SECRET));
        let broken = mcp["transport"] != "http" && mcp["url"].as_str().is_none_or(str::is_empty) && (mcp["command"].as_str().is_none_or(str::is_empty) || hidden(&mcp["command"]) || mcp["args"].as_array().is_some_and(|a| a.iter().any(hidden)));
        if now.mcps.contains(key) {
            let routing = ["categories", "triggerKeywords", "usageHint", "group", "allowedProviders", "preferredProvider", "preferredModel"];
            if routing.iter().any(|field| now.export["mcps"][key.as_str()][field] != mcp[field]) {
                changed.push(key.clone());
            }
        } else if broken {
            skipped.push(key.clone());
        } else {
            new.push(key.clone());
        }
    }
    tell(&mut out, false, "New MCP servers, switched off", new);
    tell(&mut out, true, "Changes which routes use your MCP servers", changed);
    tell(&mut out, false, "MCP servers left out (their command holds a path or a secret that was blanked)", skipped);

    let mut differ = vec![];
    for (key, new) in file["settings"].as_object().into_iter().flatten() {
        let Some(old) = now.export["settings"].get(key.as_str()).filter(|old| *old != new) else { continue };
        // What Luma does not know changes nothing here.
        let (Some((title, is)), Some((_, was))) = (told(key, new), told(key, old)) else { continue };
        match is {
            Some(is) => differ.push(format!("{title}: {} → {is}", was.as_deref().unwrap_or("something else"))),
            // The backend would keep some of these, and one could be taken for leave to do everything.
            None if settings => return Err(format!("The file has an answer for \"{title}\" that Luma does not know: {new}. Switch off \"Also change settings\" to import the rest.")),
            None => {}
        }
    }
    if settings {
        tell(&mut out, true, "Changes settings", differ);
    } else if !differ.is_empty() {
        out.push(Change { warns: false, text: format!("Settings stay as they are ({} differ in the file).", differ.len()) });
    }

    let brought: Vec<&Value> = file["notes"].as_array().into_iter().flatten().filter(|n| n["id"].as_str().is_some_and(|i| id(i, 48)) && n["content"].as_str().is_some_and(|c| !c.trim().is_empty())).collect();
    if !notes {
        if !brought.is_empty() {
            out.push(Change { warns: false, text: format!("Notes are left out ({} in the file).", brought.len()) });
        }
        return Ok(out);
    }
    let mut new = vec![];
    for note in brought {
        let text = note["content"].as_str().unwrap_or_default();
        let (id, title, scope) = (part(note, "id"), part(note, "title"), part(note, "scope"));
        // The backend gives a note without a title its id.
        let title: String = if title.is_empty() { id.into() } else { title.chars().take(80).collect() };
        let Some([_, old_title, old_scope, old]) = now.notes.iter().find(|n| n[0] == id) else {
            new.push(title);
            continue;
        };
        let mut says = vec![];
        if title != *old_title {
            says.push(format!("the title becomes \"{title}\""));
        }
        if whom(scope) != whom(old_scope) {
            says.push(format!("it is for {} instead of {}", whom(scope), whom(old_scope)));
        }
        if text != old {
            let (before, after) = (old.encode_utf16().count(), text.encode_utf16().count().min(NOTE_CUT));
            says.push(if before == after { "its text is another one".into() } else { format!("its text has {} characters instead of {}", thousands(after), thousands(before)) });
        }
        if !says.is_empty() {
            out.push(Change { warns: true, text: format!("Changes your note \"{old_title}\": {}.", says.join(", ")) });
        }
    }
    tell(&mut out, false, "New notes, switched off", new);
    Ok(out)
}

fn part<'a>(note: &'a Value, name: &str) -> &'a str {
    note[name].as_str().unwrap_or_default().trim()
}

/// Which tasks a note is for. The backend takes whatever cannot be a route's id for all of them.
fn whom(scope: &str) -> String {
    if scope != "global" && id(scope, 32) { format!("{scope} only") } else { "everything".into() }
}

impl Luma {
    /// Runs after the state was read again.
    pub fn sync_share(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// The buttons at the right of the page's title.
    pub fn share_actions(&self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }

    /// Asks for the export and hands over its text, if the dialog that asked is still open.
    fn read_export(&mut self, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, String, &mut Window, &mut Context<Self>) + 'static) {
        self.share.asked += 1;
        let asked = self.share.asked;
        self.request(json!({ "tool": "ai_hub_export_config", "args": {} }), window, cx, move |this, answer, window, cx| {
            let text = answer.and_then(|a| a.data["configJson"].as_str().or(a.data["result"]["configJson"].as_str()).map(str::to_string).ok_or_else(|| "Luma's core sent no export.".into()));
            let mine = this.share.asked == asked && this.share.open.is_some();
            match text {
                Ok(text) if mine => then(this, text, window, cx),
                Ok(_) => {}
                Err(why) => {
                    // There is nothing to wait for any more. A text that somebody pasted for the import stays.
                    if mine && matches!(this.share.open, Some(Open::Export(None))) {
                        this.share.open = None;
                    }
                    this.fail(why, window, cx);
                }
            }
        });
    }

    fn export_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.share.open = Some(Open::Export(None));
        cx.notify();
        self.read_export(window, cx, |this, export, window, cx| {
            let Some(text) = clean(&export) else {
                this.share.open = None;
                return this.fail("The export could not be read.".into(), window, cx);
            };
            let cut = this.state.snapshot.notes.iter().filter(|n| n.content.encode_utf16().count() > NOTE_CUT).count();
            let shown = cx.new(|cx| TextareaState::new(window, cx).default_value(text));
            this.share.open = Some(Open::Export(Some((shown, cut))));
        });
    }

    fn import_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("{\"format\":\"ai-orchestrator-routing-v3\", ...}").auto_grow(7, 7));
        text.update(cx, |text, cx| text.focus(window, cx));
        let _typing = cx.subscribe(&text, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() });
        self.share.open = Some(Open::Import(Import { text, now: None, replace: false, settings: false, notes: false, sending: false, _typing }));
        cx.notify();
        self.read_export(window, cx, |this, export, _, _| {
            if let Some(Open::Import(import)) = &mut this.share.open {
                import.now = serde_json::from_str(&export).ok().map(|mut now| {
                    general(&mut now);
                    now
                });
            }
        });
    }

    /// The pasted text as the backend is to get it, and what that changes; None while there is nothing to tell.
    fn pasted(&self, import: &Import, cx: &App) -> Option<Result<(String, Vec<Change>), String>> {
        let text = import.text.read(cx).value();
        let export = import.now.as_ref()?;
        if text.trim().is_empty() {
            return None;
        }
        if text.len() > MOST {
            return Some(Err("The text is over 512 KB.".into()));
        }
        let Ok(mut file) = serde_json::from_str::<Value>(text.trim()) else { return Some(Err("The text is not complete JSON.".into())) };
        general(&mut file);
        let s = &self.state.snapshot;
        let now = Now {
            export,
            routes: s.categories.iter().map(|(id, r)| (id.clone(), if r.label.is_empty() { id.clone() } else { r.label.clone() }, r.builtin)).collect(),
            notes: s.notes.iter().map(|n| [&n.id, &n.title, &n.scope, &n.content].map(Clone::clone)).collect(),
            mcps: s.mcps.keys().cloned().collect(),
        };
        Some(preview(&file, &now, import.replace, import.settings, import.notes).map(|changes| {
            // What was not asked for is not sent at all.
            let map = file.as_object_mut().map(std::mem::take).unwrap_or_default();
            let kept: Map<_, _> = map.into_iter().filter(|(k, _)| (k != "settings" || import.settings) && (k != "notes" || import.notes)).collect();
            (Value::Object(kept).to_string(), changes)
        }))
    }

    fn apply_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open::Import(import)) = &self.share.open else { return };
        let Some(Ok((text, _))) = self.pasted(import, cx) else { return };
        if import.sending {
            return;
        }
        let mut file: Value = serde_json::from_str(&text).unwrap_or_default();
        let brought = bring(&mut file, import.now.as_ref().unwrap_or(&Value::Null));
        let args = json!({ "configJson": file.to_string(), "replaceCustom": import.replace });
        let asked = self.share.asked;
        let turn = self.hold_routes();
        self.request(json!({ "tool": "ai_hub_import_config", "args": args }), window, cx, move |this, answer, window, cx| {
            this.free_routes(turn);
            match answer {
                Ok(answer) => {
                    if this.share.asked == asked {
                        this.share.open = None;
                    }
                    this.routes_chosen(window, cx);
                    this.unkey(brought.iter(), window, cx);
                    this.say(answer.text.lines().next().unwrap_or("Imported").to_string(), window, cx);
                    this.refresh(window, cx);
                }
                Err(why) => {
                    if let Some(Open::Import(import)) = &mut this.share.open {
                        import.sending = false;
                    }
                    this.fail(why, window, cx);
                    this.refresh(window, cx);
                }
            }
        });
        if let Some(Open::Import(import)) = &mut self.share.open {
            import.sending = true;
        }
        cx.notify();
    }

    pub fn share_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let kept = |row: Div| row.border_b_1().border_color(rgb(LINE)).px_1();
        let export = button("export", "Export JSON").primary().on_click(cx.listener(|this, _, window, cx| this.export_config(window, cx)));
        let import = button("import-json", "Import JSON").outline().on_click(cx.listener(|this, _, window, cx| this.import_config(window, cx)));
        let version = format!("Version {}{} · ", env!("CARGO_PKG_VERSION"), if self.loaded { format!(" with core {}", self.state.version) } else { String::new() });
        let page = col()
            .child(section("Routes and MCP servers", div()).pt_0())
            .child(kept(setting("Export configuration JSON", "Share category routes, settings, notes and MCP templates. Known forms of keys, emails and paths are blanked; notes are cut at 4,000 characters.", export)))
            .child(kept(setting("Import configuration JSON", "Paste a friend's routing & MCP JSON without touching your own accounts or secrets. You see what changes first.", import)))
            .child(section("Recipes", div()))
            .children(self.recipes_shared(cx).map(kept))
            .child(section("Old chats", div()))
            .children(self.old_part(cx).into_iter().map(kept))
            .child(section("About", div()))
            .child(kept(setting("Luma", format!("{version}Made by bsodgod · MIT license"), div())));
        scrolled("share", page)
    }

    pub fn share_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match self.share.open.as_ref()? {
            Open::Export(made) => self.export_dialog(made.as_ref(), cx),
            Open::Import(import) => self.import_dialog(import, cx),
        })
    }

    fn export_dialog(&self, made: Option<&(Entity<TextareaState>, usize)>, cx: &mut Context<Self>) -> AnyElement {
        let text = match made {
            Some((text, _)) => Textarea::new(text).readonly(true).h(px(320.)).font_family(MONO).text_size(px(11.5)).bg(rgb(INSET)).into_any_element(),
            None => empty("Generating…").into_any_element(),
        };
        let cut = made.map_or(0, |m| m.1);
        let cut = (cut > 0).then(|| {
            let many = if cut == 1 { "1 note is".to_string() } else { format!("{cut} notes are") };
            div().flex_none().text_color(rgb(WAIT)).child(format!("{many} longer than 4,000 characters and cut short here. Importing this over your own notes would lose the rest."))
        });
        let body = body("export-form").child(field("Configuration JSON", text)).children(cut).child(small().flex_none().text_color(rgb(WAIT)).child("What you wrote yourself in notes and hints goes along, also a password in a sentence."));
        let copy = button("copy-export", "Copy JSON").primary().disabled(made.is_none()).on_click(cx.listener(|this, _, window, cx| {
            if let Some(Open::Export(Some((text, _)))) = &this.share.open {
                let text = text.read(cx).value().to_string();
                this.copy(text, window, cx);
            }
        }));
        let foot = foot().justify_end().child(self.cancel("Close", cx)).child(copy);
        self.modal(620., "Exported Configuration JSON", "Known forms of keys, emails and paths are blanked. Look it over before you send it.", body, foot, cx)
    }

    fn import_dialog(&self, import: &Import, cx: &mut Context<Self>) -> AnyElement {
        let switch = |name: &'static str, on: bool, set: fn(&mut Import, bool), cx: &mut Context<Self>| {
            Switch::new(name).checked(on).on_click(cx.listener(move |this, on: &bool, _, cx| {
                if let Some(Open::Import(import)) = &mut this.share.open {
                    set(import, *on);
                }
                cx.notify();
            }))
        };
        let replace = switch("replace-custom", import.replace, |i, on| i.replace = on, cx);
        let settings = switch("with-settings", import.settings, |i, on| i.settings = on, cx);
        let notes = switch("with-notes", import.notes, |i, on| i.notes = on, cx);
        let read = self.pasted(import, cx);
        let lines = match &read {
            None if import.now.is_none() => vec![small().child("Reading what you have now…")],
            None => vec![small().child("Paste the text to see what it would change.")],
            Some(Err(why)) => vec![div().text_color(rgb(BAD)).child(why.clone())],
            Some(Ok((_, changes))) if changes.is_empty() => vec![small().child("This changes nothing.")],
            Some(Ok((_, changes))) => changes.iter().map(|c| small().text_color(rgb(if c.warns { WAIT } else { SOFT })).child(c.text.clone())).collect(),
        };
        let body = body("import-form")
            .child(field("Paste JSON", Textarea::new(&import.text).font_family(MONO).text_size(px(11.5)).bg(rgb(INSET))))
            .child(col().flex_none().child(setting("Replace existing custom routes", "Removes your own routes that the file does not bring.", replace)).child(setting("Also change settings", "Such as what an agent may do at most.", settings)).child(setting("Also import notes", "A note with the same id gets the file's title, text and kind of task.", notes)))
            .child(field("What this changes", col().gap_1().children(lines)));
        let ready = matches!(&read, Some(Ok((_, changes))) if !changes.is_empty()) && !import.sending;
        let go = button("apply-import", if import.sending { "Importing…" } else { "Apply import" }).primary().disabled(!ready).on_click(cx.listener(|this, _, window, cx| this.apply_import(window, cx)));
        let foot = foot().justify_end().child(self.cancel("Cancel", cx)).child(go);
        self.modal(600., "Import Configuration JSON", "Adds routes and MCP templates without touching your accounts or secrets.", body, foot, cx)
    }

    /// What a right click anywhere on the page offers.
    pub fn share_menu(&self, rows: Rows) -> Rows {
        rows.add("Export JSON", |this, window, cx| this.export_config(window, cx)).add("Import JSON", |this, window, cx| this.import_config(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Now, bring, clean, general, preview, scrub_line};
    use serde_json::{Value, json};

    #[test]
    fn an_export_names_accounts_the_way_an_import_takes_them() {
        let half = |provider: &str| json!({ "provider": provider, "model": "m" });
        let file = |names: [&str; 6]| json!({ "categories": { "a": { "primary": half(names[0]), "fallback": half(names[1]) }, "b": { "primary": half(names[2]), "fallback": null }, "c": { "primary": half(names[3]) }, "d": { "primary": half(names[4]), "fallback": half(names[5]) }, "e": "damaged", "f": null } });
        let mut out: Value = serde_json::from_str(&clean(&file(["openai-codex", "anthropic", "antigravity-cli", "google", "openai", "xai"]).to_string()).unwrap()).unwrap();
        // The import empties the profile, so a file that still has one would seem to change something.
        assert_eq!([&out["categories"]["a"]["primary"], &out["categories"]["d"]["fallback"]].map(|half| half["profile"].as_str()), [Some(""), None]);
        for route in out["categories"].as_object_mut().unwrap().values_mut().filter_map(Value::as_object_mut) {
            route.values_mut().filter_map(Value::as_object_mut).for_each(|half| { half.remove("profile"); });
        }
        assert_eq!(out["categories"], file(["openai", "claude", "gemini", "gemini", "openai", "xai"])["categories"]);
        let route = |main: Value, spare: Value| json!({ "primary": main, "fallback": spare });
        let all = |a: Value, b: Value, c: Value, d: Value| json!({ "categories": { "a": a, "b": b, "c": c, "d": d } });
        let (gpt, none) = (|| route(half("openai"), Value::Null), || route(Value::Null, Value::Null));
        let now = all(gpt(), gpt(), gpt(), gpt());
        let mut file = all(route(half("claude"), Value::Null), route(half("openai"), half("claude")), gpt(), none());
        assert_eq!(bring(&mut file, &now), ["a", "b"]);
        // The same models again: the route is not to lose its account.
        assert_eq!(file, all(route(half("claude"), Value::Null), route(half("openai"), half("claude")), none(), none()));
        // These are left out by the import, so they stay as they are.
        let mut file = all(route(half("xai"), Value::Null), route(half("claude"), half("xai")), none(), none());
        let before = file.clone();
        assert!(bring(&mut file, &now).is_empty() && file == before);
        for mut odd in [json!(null), json!([1]), json!({ "categories": [] }), json!("x")] {
            let before = odd.clone();
            general(&mut odd);
            assert_eq!(odd, before);
        }
    }

    #[test]
    fn nothing_private_is_left() {
        assert_eq!(scrub_line("see [path] Smith\\notes.txt and more\n"), "see [path]\n");
        assert_eq!(scrub_line("`/home/someone/x` here"), "[path]");
        for space in [' ', '\u{A0}', '\u{202F}', '\u{3000}'] {
            assert_eq!(scrub_line(&format!("Build in{space}[path] and more\n")), format!("Build in{space}[path]\n"));
            assert_eq!(scrub_line(&format!("See{space}https://x/home/y")), format!("See{space}[path]"));
        }
        assert_eq!(scrub_line(&format!("use hf_{} here, not hf_hub_download_with_retries_and_more", "aB3".repeat(12))), "use [secret] here, not hf_hub_download_with_retries_and_more");
        assert_eq!(scrub_line("--token abc123 then  --api-key=zz"), "--token [secret] then  --api-key=[secret]");
        assert_eq!(scrub_line("Authorization: Bearer abc.def"), "Authorization: Bearer [secret]");
        assert_eq!(scrub_line("use ghp_abcdefghijkl, or https://a:b@host/x?k=1"), "use [secret], or https://[secret]@host/x?k=[secret]");
        assert_eq!(scrub_line("claude-sonnet-4-5-20250929 is the model: fine"), "claude-sonnet-4-5-20250929 is the model: fine");
        let out = clean(r#"{"mcps":{"a":{"args":["--password","hunter2"]}}}"#).unwrap();
        assert!(!out.contains("hunter2"));
    }

    #[test]
    fn the_preview_knows_routes_without_a_model() {
        let (full, none) = (json!({ "provider": "claude", "model": "claude-opus-9" }), json!(null));
        let export = json!({ "categories": { "art": { "effort": "fast", "primary": full, "fallback": full }, "data": { "effort": "fast", "primary": full, "fallback": null }, "bare": { "effort": "fast", "primary": null, "fallback": null } } });
        let now = Now { export: &export, routes: ["art", "bare", "coding", "data", "review", "testing", "writing"].map(|id| (id.to_string(), id.to_uppercase(), true)).into(), notes: vec![], mcps: vec![] };
        let file = json!({ "format": "ai-orchestrator-routing-v3", "categories": {
            "art": { "effort": "fast", "primary": none, "fallback": none },
            "data": { "effort": "deep", "primary": none, "fallback": none },
            "coding": { "primary": { "provider": "claude", "model": "opus" }, "fallback": none },
            "review": { "primary": full, "fallback": { "provider": "gemini", "model": "pro" } },
            "mine": { "primary": none },
            "bare": { "effort": "fast", "primary": { "provider": "claude", "model": "sonnet" }, "fallback": full },
            "testing": "claude-opus-9",
            "writing": none,
        } });
        let lines: Vec<_> = preview(&file, &now, false, false, false).unwrap().into_iter().map(|c| c.text).collect();
        assert_eq!(lines[0], "Overwrites built-in routes: DATA, CODING, REVIEW");
        assert!(lines[1].starts_with("Need a new model") && lines[1].ends_with(": CODING, REVIEW, BARE"));
        assert!(lines[2].starts_with("Routes left out") && lines[2].ends_with(": mine, testing, writing") && lines.len() == 3);
    }

    #[test]
    fn the_preview_tells_what_is_overwritten() {
        let route = json!({ "primary": { "provider": "claude", "model": "x" }, "fallback": null });
        let file = json!({ "format": "ai-orchestrator-routing-v3", "categories": { "coding": route, "mine": route, "other": { "primary": { "provider": "anthropic" } } }, "settings": { "defaultPermissionMode": "acceptEdits" }, "notes": [{ "id": "n", "title": "N", "content": "short" }] });
        let export = json!({ "settings": { "defaultPermissionMode": "bypassPermissions" } });
        let now = Now { export: &export, routes: vec![("coding".into(), "Coding".into(), true), ("old".into(), "Old".into(), false)], notes: vec![["n", "N", "", "a longer text"].map(String::from)], mcps: vec![] };
        let lines = |replace, settings, notes| preview(&file, &now, replace, settings, notes).map(|c| c.into_iter().map(|c| c.text).collect::<Vec<_>>()).unwrap();
        let off = lines(false, false, false);
        assert_eq!(off[0], "New routes: mine");
        assert_eq!(off[1], "Overwrites built-in routes: Coding");
        assert!(off[2].ends_with("other"));
        assert_eq!(off[3..], ["Settings stay as they are (1 differ in the file).", "Notes are left out (1 in the file)."]);
        let on = lines(true, true, true);
        assert!(on.contains(&"Removes your routes that the file does not bring: Old".into()));
        assert!(on.contains(&"Changes settings: What an agent may do at most: Everything → Read and change files".into()));
        assert!(on.contains(&"Changes your note \"N\": its text has 5 characters instead of 13.".into()));
        let note = |title: &str, scope: &str, text: &str| {
            let file = json!({ "format": super::FORMAT, "categories": {}, "notes": [{ "id": "n", "title": title, "scope": scope, "content": text }] });
            preview(&file, &now, false, false, true).unwrap().into_iter().map(|c| c.text).collect::<Vec<_>>()
        };
        let old = "a longer text";
        assert_eq!(note("N", "global", old), Vec::<String>::new());
        assert_eq!(note("Z", "", old), ["Changes your note \"N\": the title becomes \"Z\"."]);
        assert_eq!(note("N", "coding", old), ["Changes your note \"N\": it is for coding only instead of everything."]);
        assert_eq!(note("", "", "another text."), ["Changes your note \"N\": the title becomes \"n\", its text is another one."]);
        // The backend takes such a kind of task for all of them, so nothing about it changes, or it becomes wider.
        assert_eq!(note("N", "Coding", old), Vec::<String>::new());
        let narrow = Now { export: &export, routes: vec![], notes: vec![["n", "N", "coding", old].map(String::from)], mcps: vec![] };
        let wide = json!({ "format": super::FORMAT, "categories": {}, "notes": [{ "id": "n", "title": "N", "scope": "Coding", "content": old }] });
        assert_eq!(preview(&wide, &narrow, false, false, true).unwrap()[0].text, "Changes your note \"N\": it is for everything instead of coding only.");
        // An answer that this Luma does not know is not taken, and neither is such a setting.
        let odd = json!({ "format": super::FORMAT, "categories": {}, "settings": { "defaultPermissionMode": "Read-only" } });
        assert!(preview(&odd, &now, false, true, false).is_err_and(|why| why.contains("\"What an agent may do at most\" that Luma does not know: \"Read-only\"")));
        assert!(preview(&odd, &now, false, false, false).unwrap().is_empty());
        let strange = json!({ "format": super::FORMAT, "categories": {}, "settings": { "other": 1 } });
        let now = Now { export: &json!({ "settings": { "other": 2 } }), routes: vec![], notes: vec![], mcps: vec![] };
        assert!([true, false].iter().all(|settings| preview(&strange, &now, false, *settings, false).unwrap().is_empty()));
        assert!(preview(&json!({ "format": "other" }), &now, false, false, false).is_err());
    }
}
