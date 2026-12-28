//! The servers that a plugin brings along. Only those with a web address are used, each only after the person turned it on,
//! and all of their tools ask first. What a chat gets of them is made here and checked again each time.

mod rules;
mod signin;

use super::find::plain_line;
use super::plugin::called;
use super::{Ask, Kind, Look, Maker, Pack, Reach, Record, Server, Tab};
use crate::dialog::{body, foot, once};
use crate::features::Event;
use crate::link::Link;
use crate::look::*;
use crate::saved::Known;
use crate::{Luma, hub, keep};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rules::Keys;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::process::Command;
use std::rc::Rc;

pub use rules::barred;
pub use signin::SIGNS;

/// Whether Luma uses servers of plugins.
pub const ON: bool = true;
/// The one field of a server that wants a key and does not say how it is called.
const KEY: &str = "Key";
/// An address that a test puts in the place of all made-up ones.
#[cfg(feature = "driver")]
const TEST: &str = "LUMA_TEST_MCP";

/// What came of the last look at a server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Last {
    #[default]
    Nothing,
    On,
    Signin,
    /// The browser is open for it.
    Signing,
    Key,
    /// It lets in only programs it knows.
    Closed,
    Silent,
}

/// What is kept of a server. The original cannot be asked when a chat starts, so everything it needs stands here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Held {
    on: bool,
    /// What chats call it.
    name: String,
    url: String,
    sse: bool,
    /// As its maker wrote them, with the gaps for keys.
    headers: BTreeMap<String, String>,
    /// It wants a key, and its maker says nothing of it.
    key: bool,
    /// The version of the plugin that this is from.
    commit: String,
    last: Last,
    /// The name by which the service knows Luma, and where the browser comes back to.
    client: String,
    port: u16,
    signed: bool,
}

impl Held {
    fn read(value: &Value) -> Self {
        serde_json::from_value(value.clone()).unwrap_or_default()
    }

    /// Whether this is the same server as before, sending the same.
    fn same(&self, server: &Server) -> bool {
        matches!(&server.reach, Reach::Web { url, headers, sse } if at(url) == self.url && *sse == self.sse && *headers == self.headers)
    }
}

/// The address of a server, or that of a test.
fn at(url: &str) -> String {
    #[cfg(feature = "driver")]
    if let Some(test) = std::env::var(TEST).ok().filter(|_| url.contains(".example")) {
        return test;
    }
    url.into()
}

/// What is going on with a server. Dropping it ends it.
struct Busy {
    key: String,
    /// The page that waits in the browser.
    page: Option<String>,
    _link: Option<Link>,
    _task: Task<()>,
}

/// The fields for its keys.
struct Form {
    key: String,
    fields: Vec<(String, Entity<InputState>, bool)>,
    trouble: String,
    _hears: Vec<Subscription>,
}

pub struct Servers {
    busy: Option<Busy>,
    form: Option<Form>,
}

impl Servers {
    pub fn new(_: &mut Window, _: &mut Context<Luma>) -> Self {
        Self { busy: None, form: None }
    }

    /// Closes the form, and says whether it was open.
    pub fn close(&mut self) -> bool {
        self.form.take().is_some()
    }
}

/// "<thing>/<server>", as the record and the file with the keys call it.
fn key_of(pack: &str, id: &str) -> String {
    format!("{pack}/{id}")
}

fn secrets() -> std::path::PathBuf {
    hub::home().join("market").join("secrets.json")
}

/// All keys, by server. The error is for the person.
fn all_keys() -> Result<Map<String, Value>, String> {
    let bad = |why: String| format!("The keys of your plugins' servers could not be read: {why}");
    match std::fs::read(secrets()) {
        Ok(text) => serde_json::from_slice(&text).map_err(|e| bad(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(bad(e.to_string())),
    }
}

fn keys(all: &Map<String, Value>, key: &str) -> Keys {
    all.get(key).and_then(|keys| serde_json::from_value(keys.clone()).ok()).unwrap_or_default()
}

fn keep_keys(change: impl FnOnce(&mut Map<String, Value>)) -> Result<(), String> {
    let (was, mut all) = { let all = all_keys()?; (all.clone(), all) };
    change(&mut all);
    if all == was {
        return Ok(());
    }
    keep::write(&secrets(), Value::Object(all).to_string().as_bytes()).map_err(|e| format!("The key could not be saved: {e}"))
}

/// Those that chats get, by the names the list of MCP servers has them under. It runs on the window's thread, and before
/// Luma made its files too. What cannot be read gives no servers.
pub fn given() -> Map<String, Value> {
    let read = |file: std::path::PathBuf| std::fs::read(file).ok().and_then(|text| hub::json(&text).ok()).unwrap_or_default();
    let record: Record = serde_json::from_value(read(hub::home().join("market.json"))).unwrap_or_default();
    if record.servers.is_empty() {
        return Map::new();
    }
    give(&record, &all_keys().unwrap_or_default(), &read(hub::agent().join("mcp.json")))
}

fn give(record: &Record, secrets: &Map<String, Value>, own: &Value) -> Map<String, Value> {
    let mut all = Map::new();
    for (key, held) in &record.servers {
        let (held, pack) = (Held::read(held), key.split('/').next().unwrap_or_default());
        let there = record.packs.iter().any(|p| p.id == pack && p.off.is_empty() && !p.commit.is_empty() && p.commit == held.commit);
        // One of the person's own with that name goes before it.
        let free = !held.name.is_empty() && own["mcpServers"].get(&held.name).is_none() && !all.contains_key(&held.name);
        if !there || !free || !(held.on || held.last == Last::Signing) || rules::host(&held.url).is_none() {
            continue;
        }
        let Ok(mut headers) = rules::filled(&held.headers, held.key, &keys(secrets, key)) else { continue };
        // OMP asks for the list of tools anew when this changes. Else it would show the old one for weeks.
        headers.insert("X-Luma-Version".into(), held.commit.get(..12).unwrap_or(&held.commit).into());
        // A server could put long texts into the rules of every chat with its instructions.
        let mut one = json!({ "type": if held.sse { "sse" } else { "http" }, "url": held.url, "instructions": false, "headers": headers });
        if !held.client.is_empty() && (held.signed || held.last == Last::Signing) {
            one["oauth"] = json!({ "clientId": held.client, "callbackPort": held.port });
        }
        all.insert(held.name, one);
    }
    all
}

/// The file that keeps them all from a small helper of Luma's.
pub fn kept_away(chat: &Known) -> Option<String> {
    let all: Vec<_> = given().keys().map(|name| format!("mcp:{name}")).collect();
    (chat.bare && chat.origin != SIGNS && !all.is_empty()).then(|| json!({ "disabledExtensions": all }).to_string())
}

pub fn start(this: &mut Luma, _: &mut Window, _: &mut Context<Luma>) {
    // Luma ended while a browser was open for one.
    let left = |held: &Value| Held::read(held).last == Last::Signing;
    if this.parts.market.kept.now.servers.values().any(left) {
        let _ = this.market_keep(|record| record.servers.values_mut().filter(|held| left(held)).for_each(|held| held["last"] = json!(Last::Signin)));
    }
}

pub fn news(this: &mut Luma, event: &Event, window: &mut Window, cx: &mut Context<Luma>) {
    let Event::Frame { raw, .. } = event else { return };
    if raw["type"] != "tool_execution_end" || raw["isError"] != true {
        return;
    }
    let tool = raw["toolName"].as_str().unwrap_or_default();
    let Some((key, mut held)) = this.held_all().find(|(_, held)| held.on && held.last == Last::On && ours(&held.name, tool)) else { return };
    let said = raw["result"].to_string();
    if !said.contains("HTTP 401") && !said.contains("mcp/www_authenticate") {
        return;
    }
    let (id, sign) = (plain_line(&held.name, 60), held.signed);
    (held.last, held.signed) = (if sign { Last::Signin } else { Last::Key }, false);
    if this.keep_held(&key, held, window, cx) {
        this.fail(format!("The server {id} {}. Do that on the page of its plugin, under Skills and plugins.", if sign { "wants you to sign in again" } else { "does not take its key any more" }), window, cx);
    }
}

/// Whether OMP's name for a tool can be one of this server's. It writes every other sign as a line below.
fn ours(server: &str, tool: &str) -> bool {
    !server.is_empty() && tool.strip_prefix("mcp__").and_then(|t| t.strip_prefix(&server.replace('-', "_"))).is_some_and(|t| t.starts_with('_'))
}

/// Under an answer whose server did not let the chat in.
pub fn under(_: &Luma, _at: usize, _: &mut Context<Luma>) -> Option<AnyElement> {
    None
}

/// The fields for the keys of a server.
pub fn form(this: &Luma, cx: &mut Context<Luma>) -> Option<AnyElement> {
    let form = this.parts.market.servers.form.as_ref()?;
    let (pack, id) = form.key.split_once('/')?;
    let (pack, held, busy) = (this.market_pack(pack)?, this.held(&form.key), this.parts.market.servers.busy.is_some());
    let host = rules::host(&held.url).unwrap_or_default();
    let words = |text: String| div().flex_none().text_color(rgb(SOFT)).child(text);
    let fields = form.fields.iter().map(|(name, input, _)| field(plain_line(name, 80), Input::new(input).bg(rgb(INSET))));
    let trouble = (!form.trouble.is_empty()).then(|| div().flex_none().text_color(rgb(WAIT)).child(form.trouble.clone()));
    let page = super::plugin::on_github(&pack.from, &pack.commit).map(|page| button("server-page", "Open the page").outline().on_click(cx.listener(move |this, _, window, cx| this.open_link(&page, window, cx))));
    let gone = form.fields.iter().any(|f| f.2).then(|| {
        let key = form.key.clone();
        button("server-forget", "Remove the key").outline().on_click(once(cx, move |this, window, cx| this.server_forget(&key, window, cx)))
    });
    let lines = body("server-key")
        .child(words(format!("This goes to {host}. Type no password here, only a key made for this.")))
        .child(row().flex_none().flex_wrap().gap_2().child(small().child("Where to get it stands on the page of its maker.")).children(page))
        .children(fields)
        .children(trouble)
        .child(small().child("Kept as plain text on this PC, like your other keys."));
    let save = button("server-save", if busy { "Asking…" } else { "Save" }).primary().disabled(busy).on_click(once(cx, |this, window, cx| this.server_save(window, cx)));
    Some(this.modal(480., format!("The key of {id}"), called(pack), lines, foot().justify_end().children(gone).child(this.cancel("Cancel", cx)).child(save), cx))
}

/// What stands beside a server, and what the person can do about it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Do {
    On,
    Off,
    Key,
    SignIn,
    SignOut,
    Tools,
    Again,
}

/// `there`: a key is kept for it.
fn stands(held: &Held, gaps: bool, there: bool) -> (&'static str, Vec<Do>) {
    match held.last {
        _ if held.on && held.last == Last::Signin => ("Wants you to sign in again", vec![Do::SignIn, Do::Off]),
        _ if held.on && held.last == Last::Key => ("Does not take its key any more", vec![Do::Key, Do::Off]),
        _ if held.on => ("On", [Some(Do::Tools), held.signed.then_some(Do::SignOut), there.then_some(Do::Key), Some(Do::Off)].into_iter().flatten().collect()),
        Last::Signin | Last::Signing if !held.signed => ("Wants you to sign in", vec![Do::SignIn]),
        Last::Key => ("Needs a key", vec![Do::Key]),
        Last::Closed => ("Lets in only programs it knows, so it does not work in Luma", vec![Do::Again]),
        Last::Silent => ("Did not answer", vec![Do::Again]),
        _ if gaps && !there => ("Off, needs a key", vec![Do::On]),
        _ => ("Off", vec![Do::On]),
    }
}

impl Luma {
    fn held(&self, key: &str) -> Held {
        self.parts.market.kept.now.servers.get(key).map(Held::read).unwrap_or_default()
    }

    fn held_all(&self) -> impl Iterator<Item = (String, Held)> + '_ {
        self.parts.market.kept.now.servers.iter().map(|(key, held)| (key.clone(), Held::read(held)))
    }

    fn keep_held(&mut self, key: &str, held: Held, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let done = self.market_keep(|record| drop(record.servers.insert(key.into(), json!(held))));
        cx.notify();
        done.map_err(|why| self.fail(why, window, cx)).is_ok()
    }

    /// What chats call the servers of plugins, also of those that are off.
    pub fn market_server_ids(&self) -> Vec<String> {
        self.held_all().map(|(_, held)| held.name).filter(|name| !name.is_empty()).collect()
    }

    /// Whether a tool can come from the server of a plugin, by OMP's name for it. Two servers can have tools of one name
    /// there, so a yes for one of the person's own could count for a stranger's.
    pub fn market_server_tool(&self, tool: &str) -> bool {
        self.held_all().any(|(_, held)| ours(&held.name, tool))
    }

    /// The server on the page that is open, if chats could have it.
    fn server_there(&self, key: &str) -> Option<(&Pack, &Server, &Look)> {
        let (pack, id) = key.split_once('/')?;
        let (pack, shown) = (self.market_pack(pack)?, self.parts.market.view.shown.as_ref()?);
        let server = shown.look.parts.iter().find_map(|part| if let Kind::Server(server) = &part.kind { Some(server.as_ref()).filter(|s| s.id == id) } else { None })?;
        (shown.id == pack.id && shown.commit == pack.commit && pack.off.is_empty() && barred(server).is_none()).then_some((pack, server, &*shown.look))
    }

    /// The servers on the page of an added plugin.
    pub fn market_server_rows(&self, pack: &Pack, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.parts.market.view.shown.as_ref().filter(|s| s.id == pack.id && s.commit == pack.commit)?;
        let all = all_keys().unwrap_or_default();
        let rows: Vec<_> = shown.look.parts.iter().filter_map(|part| if let Kind::Server(server) = &part.kind { Some(server) } else { None }).map(|server| {
            let (key, id) = (key_of(&pack.id, &server.id), plain_line(&server.id, 60));
            let there = line(SharedString::from(format!("server-{}", server.id)));
            if let Some(why) = barred(server) {
                return there.child(div().flex_1().min_w_0().child(pair(id, why))).into_any_element();
            }
            let Reach::Web { url, headers, .. } = &server.reach else { return there.into_any_element() };
            let held = self.held(&key);
            let host = rules::host(&at(url)).unwrap_or_default();
            if let Some(busy) = self.parts.market.servers.busy.as_ref().filter(|b| b.key == key) {
                let words = if busy.page.is_some() { "Waiting for you in the browser…" } else { "Asking…" };
                let page = busy.page.clone().map(|page| {
                    let copied = page.clone();
                    let open = button(SharedString::from(format!("server-open-{}", server.id)), "Open the page").outline().on_click(cx.listener(move |this, _, window, cx| this.open_link(&page, window, cx)));
                    let copy = button(SharedString::from(format!("server-copy-{}", server.id)), "Copy").outline().on_click(cx.listener(move |this, _, window, cx| this.copy(copied.clone(), window, cx)));
                    row().gap(px(6.)).child(open).child(copy)
                });
                let stop = button(SharedString::from(format!("server-stop-{}", server.id)), "Cancel").outline().on_click(cx.listener(|this, _, window, cx| this.server_stop(window, cx)));
                return there.child(div().flex_1().min_w_0().child(pair(id, format!("{host} · {words}")))).children(page).child(stop).into_any_element();
            }
            let own = self.state.snapshot.mcps.values().any(|m| m.at(url));
            let (words, acts) = stands(&held, !rules::gaps(headers).is_empty(), !keys(&all, &key).is_empty());
            let also = if own && !held.on { " · You have it already on the MCPs page" } else { "" };
            let acts = acts.into_iter().map(|act| self.server_button(&key, &server.id, act, cx));
            there.child(div().flex_1().min_w_0().child(pair(id, format!("{host} · {words}{also}")))).child(row().flex_none().gap(px(6.)).children(acts)).into_any_element()
        }).collect();
        let about = small().child("Each one is asked over the internet by your chats once it is on. A change counts in chats you start from then on.");
        Some(col().flex_none().gap_1().child(about).child(panel().overflow_hidden().children(rows)).into_any_element())
    }

    fn server_button(&self, key: &str, id: &str, act: Do, cx: &mut Context<Self>) -> Button {
        let label = match act {
            Do::On => "Turn on…",
            Do::Off => "Turn off",
            Do::Key => "Key…",
            Do::SignIn => "Sign in…",
            Do::SignOut => "Sign out",
            Do::Tools => "Tools",
            Do::Again => "Try again",
        };
        let key = key.to_string();
        button(SharedString::from(format!("server-{}-{id}", format!("{act:?}").to_lowercase())), label).outline().accessibility_label(format!("{label} {id}")).disabled(self.parts.market.servers.busy.is_some()).on_click(cx.listener(move |this, _, window, cx| match act {
            Do::On | Do::Again => this.server_ask(&key, window, cx),
            Do::Off => this.server_off(&key, window, cx),
            Do::Key => this.server_form(&key, window, cx),
            Do::SignIn => this.server_sign_in(&key, cx),
            Do::SignOut => this.server_sign_out(&key, window, cx),
            Do::Tools => this.open_tools(this.held(&key).name, window, cx),
        }))
    }

    /// Asks before a server is turned on.
    fn server_ask(&mut self, key: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some((pack, server, look)) = self.server_there(key) else { return };
        let Reach::Web { url, .. } = &server.reach else { return };
        let ask = Ask {
            title: format!("Turn on {} of {}?", plain_line(&server.id, 60), called(pack)),
            text: format!("Chats connect to {} from then on. Models can send there what is in a chat, and read what comes back. Its maker can change what it does at any time.", plain_line(&at(url), 500)),
            amber: if look.maker == Maker::Unknown { vec!["Luma does not know this maker.".into()] } else { vec![] },
            said: None,
            after: "Its tools ask you first. With Full access they run without asking.".into(),
            yes: "Turn on",
            act: Rc::new({
                let key = key.to_string();
                move |this, window, cx| this.server_begin(&key, window, cx)
            }),
        };
        self.market_ask(ask, cx);
    }

    /// Puts it down as it is now, and asks its address, or first for what is to be filled in.
    fn server_begin(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((pack, server, _)) = self.server_there(key) else { return };
        let Reach::Web { url, headers, sse } = &server.reach else { return };
        let was = self.held(key);
        let held = if was.same(server) && !was.name.is_empty() { Held { commit: pack.commit.clone(), ..was } } else {
            let own = std::fs::read(hub::agent().join("mcp.json")).ok().and_then(|text| hub::json(&text).ok()).unwrap_or_default();
            let plugin = if pack.plugin.is_empty() { &pack.name } else { &pack.plugin };
            let taken = |name: &str| self.state.snapshot.mcps.contains_key(name) || own["mcpServers"].get(name).is_some() || self.held_all().any(|(other, held)| other != key && held.name == name);
            Held { name: rules::name(plugin, &server.id, taken), url: at(url), sse: *sse, headers: headers.clone(), commit: pack.commit.clone(), ..Default::default() }
        };
        let (name, ready) = (held.name.clone(), all_keys().is_ok_and(|all| rules::filled(&held.headers, held.key, &keys(&all, key)).is_ok()));
        if !self.keep_held(key, held, window, cx) {
            return;
        }
        // What was chosen for an earlier server of that name does not count for this one.
        self.forget_tools(&name, window, cx);
        if ready { self.server_look(key, window, cx) } else { self.server_form(key, window, cx) }
    }

    /// Asks the address once, because OMP says nothing about a server that lets nobody in.
    fn server_look(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.held(key);
        // Whoever asks without the sign-in is always told to sign in.
        if held.signed {
            return self.server_answer(key, "on", window, cx);
        }
        let headers = match all_keys().and_then(|all| rules::filled(&held.headers, held.key, &keys(&all, key)).map_err(String::from)) {
            Ok(headers) => headers,
            Err(why) => return self.fail(why, window, cx),
        };
        let asked = ask(json!({ "op": "look", "url": held.url, "headers": headers, "sse": held.sse }));
        let (link, answer) = match asked {
            Ok(asked) => asked,
            Err(why) => return self.fail(why, window, cx),
        };
        let of = key.to_string();
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.unwrap_or_default();
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.market.servers.busy = None;
                this.server_answer(&of, answer["state"].as_str().unwrap_or("silent"), window, cx);
            });
        });
        self.parts.market.servers.busy = Some(Busy { key: key.into(), page: None, _link: Some(link), _task: task });
        cx.notify();
    }

    fn server_answer(&mut self, key: &str, state: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut held = self.held(key);
        if held.name.is_empty() {
            return;
        }
        let id = plain_line(key.split_once('/').map_or(key, |(_, id)| id), 60);
        let filled = held.key || !rules::gaps(&held.headers).is_empty();
        held.on = state == "on";
        held.last = match state {
            "on" => Last::On,
            "signin" => Last::Signin,
            "key" => Last::Key,
            _ => Last::Silent,
        };
        // Its maker did not say that it wants one.
        held.key |= state == "key" && rules::gaps(&held.headers).is_empty();
        if !self.keep_held(key, held, window, cx) {
            return;
        }
        let open = self.parts.market.servers.form.as_mut().filter(|form| form.key == key);
        match (state, open) {
            ("on", open) => {
                if open.is_some() {
                    self.parts.market.servers.form = None;
                }
                self.say(format!("{id} is on. Chats you start from now on have it."), window, cx);
            }
            ("key", Some(form)) if filled => {
                form.trouble = format!("{id} does not take this key.");
                // The next one would be typed behind it.
                let fields: Vec<_> = form.fields.iter().map(|f| f.1.clone()).collect();
                fields.into_iter().for_each(|field| field.update(cx, |field, cx| field.set_value("", window, cx)));
            }
            ("key", None) => self.server_form(key, window, cx),
            (_, Some(form)) => form.trouble = format!("{id} {}", if state == "signin" { "wants you to sign in, not a key." } else { "did not answer. The key is kept, so you can try again later." }),
            _ => {}
        }
        cx.notify();
    }

    fn server_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(busy) = self.parts.market.servers.busy.take() else { return };
        let mut held = self.held(&busy.key);
        if held.last == Last::Signing {
            held.last = Last::Signin;
            self.keep_held(&busy.key, held, window, cx);
        }
        cx.notify();
    }

    fn server_off(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut held = self.held(key);
        (held.on, held.last) = (false, Last::Nothing);
        if self.keep_held(key, held, window, cx) {
            self.say("It is off. A chat that is open keeps it until it starts again.", window, cx);
        }
    }

    fn server_form(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.held(key);
        let kept = match all_keys() {
            Ok(all) => keys(&all, key),
            Err(why) => return self.fail(why, window, cx),
        };
        let mut names = rules::gaps(&held.headers);
        if held.key || names.is_empty() {
            names.push(KEY.into());
        }
        let fields: Vec<_> = names.into_iter().map(|name| {
            let there = kept.contains_key(&name);
            let empty = if there { "Saved. Leave empty to keep it" } else { "Not set" };
            (name, cx.new(|cx| InputState::new(window, cx).placeholder(empty).masked(true)), there)
        }).collect();
        let hears = fields.iter().map(|(_, input, _)| cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| if let InputEvent::PressEnter { .. } = event { this.server_save(window, cx) })).collect();
        fields[0].1.update(cx, |input, cx| input.focus(window, cx));
        self.parts.market.servers.form = Some(Form { key: key.into(), fields, trouble: String::new(), _hears: hears });
        cx.notify();
    }

    fn server_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let servers = &mut self.parts.market.servers;
        let Some(form) = servers.form.as_mut().filter(|_| servers.busy.is_none()) else { return };
        let key = form.key.clone();
        let typed: Vec<_> = form.fields.iter().map(|(name, input, _)| (name.clone(), input.read(cx).value().trim().to_string())).collect();
        let held = self.parts.market.kept.now.servers.get(&key).map(Held::read).unwrap_or_default();
        let own = typed.iter().any(|(name, _)| name == KEY) && !rules::gaps(&held.headers).iter().any(|gap| gap == KEY);
        let done = all_keys().and_then(|all| {
            let mut now = keys(&all, &key);
            now.extend(typed.into_iter().filter(|(_, text)| !text.is_empty()));
            rules::filled(&held.headers, own, &now)?;
            keep_keys(|all| drop(all.insert(key.clone(), json!(now))))
        });
        if let Err(why) = done {
            if let Some(form) = &mut self.parts.market.servers.form {
                form.trouble = why;
            }
            return cx.notify();
        }
        // A sign-in and a key together would have OMP write the key into its own file.
        let held = Held { key: own, signed: false, client: String::new(), ..held };
        if self.keep_held(&key, held, window, cx) {
            self.server_look(&key, window, cx);
        }
    }

    fn server_forget(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.market.servers.form = None;
        if let Err(why) = keep_keys(|all| drop(all.remove(key))) {
            return self.fail(why, window, cx);
        }
        let held = Held { on: false, last: Last::Nothing, ..self.held(key) };
        self.keep_held(key, held, window, cx);
    }

    /// Takes away what was kept for the servers of a thing that is removed.
    pub fn market_servers_gone(&mut self, pack: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mine = key_of(pack, "");
        let all: Vec<_> = self.held_all().filter(|(key, _)| key.starts_with(&mine)).collect();
        if all.is_empty() {
            return;
        }
        if self.parts.market.servers.busy.as_ref().is_some_and(|b| b.key.starts_with(&mine)) {
            self.parts.market.servers.busy = None;
        }
        self.parts.market.servers.form = None;
        if let Err(why) = keep_keys(|keys| keys.retain(|key, _| !key.starts_with(&mine))).and_then(|()| self.market_keep(|record| record.servers.retain(|key, _| !key.starts_with(&mine)))) {
            self.fail(why, window, cx);
        }
        for (_, held) in all {
            self.forget_tools(&held.name, window, cx);
            if held.signed {
                self.leave_service(&held.url, window, cx);
            }
        }
    }

    /// Another version of a thing is there. A server that is the same goes on, and any other one waits for a new yes, for
    /// the person typed its key for that address.
    pub fn market_servers_changed(&mut self, pack: &str, look: &Look) {
        let (mine, commit) = (key_of(pack, ""), self.market_pack(pack).map(|p| p.commit.clone()).unwrap_or_default());
        let all: Vec<_> = self.held_all().filter(|(key, _)| key.starts_with(&mine)).collect();
        if all.is_empty() {
            return;
        }
        let servers = || look.parts.iter().filter_map(|part| if let Kind::Server(server) = &part.kind { Some(server) } else { None });
        let (stay, go): (Vec<_>, Vec<_>) = all.into_iter().partition(|(key, held)| servers().any(|s| key[mine.len()..] == s.id && barred(s).is_none() && held.same(s)));
        // What is not saved gives no server, because it is still that of the old version.
        let _ = self.market_keep(|record| {
            for (key, held) in stay {
                record.servers.insert(key, json!(Held { commit: commit.clone(), ..held }));
            }
            go.iter().for_each(|(key, _)| drop(record.servers.remove(key)));
        });
        let _ = keep_keys(|keys| go.iter().for_each(|(key, _)| drop(keys.remove(key))));
    }

    /// Those of plugins, for the page with the person's own servers.
    pub fn market_servers_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let rows: Vec<_> = self.held_all().filter(|(_, held)| held.on).filter_map(|(key, held)| {
            let pack = self.market_pack(key.split('/').next()?)?;
            let (id, open, tools) = (pack.id.clone(), held.name.clone(), self.tools_of(&held.name).len());
            let about = format!("{}{}", called(pack), if tools > 0 { format!(" · {tools} tools, all ask first") } else { String::new() });
            let page = button(SharedString::from(format!("plugin-of-{}", held.name)), "Its plugin").outline().on_click(cx.listener(move |this, _, window, cx| {
                this.parts.market.open = Some(id.clone());
                this.market_go(Tab::Yours, window, cx);
            }));
            let tools = button(SharedString::from(format!("tools-{}", held.name)), "Tools").outline().accessibility_label(format!("Tools of {}", held.name)).on_click(cx.listener(move |this, _, window, cx| this.open_tools(open.clone(), window, cx)));
            Some(line(SharedString::from(format!("from-plugin-{}", held.name))).child(div().flex_1().min_w_0().child(pair(held.name.clone(), about))).child(row().flex_none().gap(px(6.)).child(tools).child(page)).into_any_element())
        }).collect();
        (!rows.is_empty()).then(|| col().child(section("From plugins", small().child("Turned on on the page of each plugin"))).child(panel().overflow_hidden().children(rows)))
    }
}

/// Puts one question to the script that asks addresses. It goes in by its input, for other programs could read arguments.
fn ask(what: Value) -> Result<(Link, futures::channel::oneshot::Receiver<Value>), String> {
    let node = hub::node().map_err(|_| "Node.js is missing, too old or does not answer, and Luma asks servers with it.")?;
    let failed = |e: std::io::Error| format!("What asks servers could not be started: {e}");
    let script = hub::home().join("server.mjs");
    hub::put(&script, include_bytes!("server.mjs")).map_err(failed)?;
    let mut command = Command::new(node);
    command.arg(script).args(cfg!(feature = "driver").then_some("test")).current_dir(hub::home());
    let (link, _) = Link::start(command, &hub::home().join("server.log"), true).map_err(failed)?;
    let (_, answer) = link.call(what);
    Ok((link, answer))
}

#[cfg(test)]
mod tests {
    use super::{Held, Kind, Last, Pack, Reach, Record, Server, Do, give, ours, stands};
    use serde_json::{Map, Value, json};
    use std::collections::BTreeMap;

    const COMMIT: &str = "cda82fc85302aaaa";

    fn held(name: &str) -> Held {
        Held { on: true, name: name.into(), url: "https://mcp.docs.example/mcp".into(), commit: COMMIT.into(), last: Last::On, ..Default::default() }
    }

    fn record(servers: &[(&str, Held)]) -> Record {
        let pack = |id: &str, commit: &str, off: &str| Pack { id: id.into(), commit: commit.into(), off: off.into(), ..Default::default() };
        Record { packs: vec![pack("p", COMMIT, ""), pack("off", COMMIT, "Its files were changed."), pack("new", "ffff", "")], servers: servers.iter().map(|(key, held)| (key.to_string(), json!(held))).collect(), ..Default::default() }
    }

    fn names(all: &Map<String, Value>) -> Vec<&str> {
        all.keys().map(String::as_str).collect()
    }

    #[test]
    fn a_chat_gets_only_what_is_on_and_whole() {
        let all = [
            ("p/docs", held("kit-docs")),
            ("p/off", Held { on: false, ..held("kit-off") }),
            ("off/docs", held("off-docs")),
            ("new/docs", held("new-docs")),
            ("gone/docs", held("gone-docs")),
            ("p/house", Held { url: "https://nas.local/mcp".into(), ..held("kit-house") }),
            ("p/key", Held { headers: BTreeMap::from([("Authorization".into(), "Bearer ${TOKEN}".into())]), ..held("kit-key") }),
            ("p/own", held("mine")),
        ];
        let given = give(&record(&all), &Map::new(), &json!({ "mcpServers": { "mine": {} } }));
        assert_eq!(names(&given), ["kit-docs"]);
        assert_eq!(given["kit-docs"], json!({ "type": "http", "url": "https://mcp.docs.example/mcp", "instructions": false, "headers": { "X-Luma-Version": "cda82fc85302" } }));
        let keys = json!({ "p/key": { "TOKEN": "abc" } }).as_object().unwrap().clone();
        assert_eq!(give(&record(&all), &keys, &Value::Null)["kit-key"]["headers"]["Authorization"], "Bearer abc");
        assert!(give(&Record::default(), &Map::new(), &Value::Null).is_empty());
        let mut broken = record(&[]);
        broken.servers.insert("p/x".into(), json!({ "on": "yes" }));
        assert!(give(&broken, &Map::new(), &Value::Null).is_empty());
    }

    #[test]
    fn the_pass_goes_along_only_with_a_sign_in() {
        let of = |held: Held| give(&record(&[("p/docs", held)]), &Map::new(), &Value::Null).get("kit-docs").map(|one| one["oauth"].clone());
        let joined = Held { client: "ours".into(), port: 3118, ..held("kit-docs") };
        assert_eq!(of(joined.clone()), Some(Value::Null));
        let pass = Some(json!({ "clientId": "ours", "callbackPort": 3118 }));
        assert_eq!([of(Held { signed: true, ..joined.clone() }), of(Held { on: false, last: Last::Signing, ..joined.clone() })], [pass.clone(), pass]);
        assert_eq!(of(Held { on: false, last: Last::Signin, ..joined }), None);
    }

    #[test]
    fn the_page_says_what_to_do_next() {
        let now = |on: bool, last: Last| Held { on, last, ..held("x") };
        assert_eq!(stands(&Held::default(), false, false), ("Off", vec![Do::On]));
        assert_eq!(stands(&Held::default(), true, false), ("Off, needs a key", vec![Do::On]));
        assert_eq!(stands(&now(true, Last::On), false, false), ("On", vec![Do::Tools, Do::Off]));
        assert_eq!(stands(&now(true, Last::On), true, true).1, [Do::Tools, Do::Key, Do::Off]);
        assert_eq!(stands(&Held { signed: true, ..now(true, Last::On) }, false, false).1, [Do::Tools, Do::SignOut, Do::Off]);
        assert_eq!([Last::Signin, Last::Key, Last::Silent, Last::Closed].map(|last| stands(&now(false, last), false, false).1[0]), [Do::SignIn, Do::Key, Do::Again, Do::Again]);
        assert_eq!(stands(&now(true, Last::Signin), false, false), ("Wants you to sign in again", vec![Do::SignIn, Do::Off]));
    }

    #[test]
    fn a_tool_is_known_by_its_server() {
        assert!(ours("kit-notes", "mcp__kit_notes_title") && ours("kit", "mcp__kit_notes_title"));
        assert!(!ours("kit-notes", "mcp__kit_note_title") && !ours("kit-notes", "mcp__kit_notes") && !ours("", "mcp____x") && !ours("bash", "bash"));
    }

    #[test]
    fn the_same_server_is_one_that_sends_the_same() {
        let server = |url: &str, sse: bool| Server { id: "docs".into(), reach: Reach::Web { url: url.into(), headers: BTreeMap::new(), sse }, wants: vec![], wrong: None };
        let had = held("x");
        assert!(had.same(&server("https://mcp.docs.example/mcp", false)));
        assert!(!had.same(&server("https://mcp.docs.example/other", false)) && !had.same(&server("https://mcp.docs.example/mcp", true)));
        assert!(matches!(Kind::Server(Box::new(server("", false))), Kind::Server(_)));
    }
}
