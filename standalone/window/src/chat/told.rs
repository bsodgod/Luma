//! What a phone is shown of the chats, and how it writes in one. `from_phone` has the rest of what it may do.

use super::again::meaning;
use super::fill::Making;
use super::mind::progress;
use super::{Chat, End, MODEL_GONE, Message, Words};
use crate::form::{Field, Given, Kind as Asked, Part};
use crate::hub::{self, Quota};
use crate::look::{count, folder, maker};
use crate::omp::{self, Ask, Effort, Kind, Mode, Step};
use crate::phone::{Reply, Told, fingerprint};
use crate::saved::Known;
use crate::{Luma, board, features};
use gpui_kit::{Context, Image, Window};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Chats in the list.
const LISTED: usize = 200;
const LONGEST: usize = 20_000;

pub(super) fn color(model: &str) -> String {
    format!("#{:06x}", maker(model))
}

/// A model without the names of who sells it.
pub(super) fn short(model: &str) -> &str {
    model.rsplit('/').next().unwrap_or(model)
}

/// The start of a fingerprint is enough to tell a few things apart.
fn mark(text: &str) -> String {
    fingerprint(text).map(|f| f[..16].to_string()).unwrap_or_default()
}

/// What a folder goes by. Its path stays here, for it holds the name of the person's Windows account.
pub(super) fn folder_id(path: &str) -> String {
    mark(path)
}

/// Words of Luma's own, without that name.
pub fn mild(text: &str) -> String {
    without(text, &hub::user().display().to_string())
}

/// Words for the phone, without the person's own folder.
fn without(text: &str, home: &str) -> String {
    let home = home.split(['\\', '/']).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/");
    let names = match home.split_once(":/") {
        // A shell writes it as `/c/home/x`.
        Some((drive, path)) => vec![(format!("{drive}:"), path), (format!("/{drive}"), path)],
        None if home.is_empty() => return text.into(),
        None => vec![(String::new(), home.as_str())],
    };
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(c) = rest.chars().next() {
        let long = names.iter().find_map(|(drive, path)| begins(rest, drive, path));
        if long.is_some() { out.push('~') } else { out.push(c) }
        rest = &rest[long.unwrap_or(c.len_utf8())..];
    }
    out
}

/// How much of the text's start is this folder. A model and its commands write that in many ways, such as `C:\\home\\x y`,
/// `/c/home/x\ y` and `file:///C:/home/x%20y`, and a line can end in the middle of it.
fn begins(text: &str, drive: &str, path: &str) -> Option<usize> {
    let text = text.as_bytes();
    let sign = |at: usize| {
        let code = text.get(at..at + 3).filter(|code| code[0] == b'%').and_then(|code| u8::from_str_radix(std::str::from_utf8(&code[1..]).ok()?, 16).ok());
        code.map(|sign| (sign, 3)).or_else(|| Some((*text.get(at)?, 1)))
    };
    let stroke = |at: usize| sign(at).filter(|(sign, _)| matches!(sign, b'/' | b'\\')).map(|(_, long)| long);
    let cut = |at: usize| ["…", "\n…"].iter().any(|end| text[at..].starts_with(end.as_bytes()));
    // The folder of all accounts says nothing, so the line has to go on behind it.
    let tells = path.find('/').map_or(0, |at| at + 1);
    let mut at = 0;
    for (n, want) in drive.bytes().chain(*b"/").chain(path.bytes()).enumerate() {
        if n > drive.len() + 1 + tells && cut(at) {
            return Some(at);
        }
        if want == b'/' {
            at += stroke(at)?;
            // In a text of a program each of them stands twice, or more often.
            while let Some(long) = stroke(at) {
                at += long;
            }
            continue;
        }
        // A shell has a mark before a blank and the like.
        if !want.is_ascii_alphanumeric() && matches!(text.get(at), Some(b'\\' | b'`' | b'^')) && sign(at + 1).is_some_and(|(sign, _)| sign == want) {
            at += 1;
        }
        let (sign, long) = sign(at)?;
        if !sign.eq_ignore_ascii_case(&want) {
            return None;
        }
        at += long;
    }
    Some(at)
}

/// The chats of a phone's list, those kept on top first, and the ones that it leaves out.
pub(super) fn listed(chats: &[Known]) -> (Vec<&Known>, Vec<&Known>) {
    let (mut all, rest): (Vec<_>, Vec<_>) = chats.iter().filter(|c| c.own()).partition(|c| c.pinned);
    all.extend(rest);
    let left = all.split_off(all.len().min(LISTED));
    (all, left)
}

/// The folders of these chats, and how many are in each.
fn by_folder<'a>(chats: &[&'a Known]) -> Vec<(&'a str, usize)> {
    let mut all: Vec<(&str, usize)> = vec![];
    for chat in chats {
        match all.iter_mut().find(|(path, _)| *path == chat.project) {
            Some((_, n)) => *n += 1,
            None => all.push((&chat.project, 1)),
        }
    }
    all
}

pub(super) fn title(known: &Known) -> &str {
    if known.title.is_empty() { "New chat" } else { &known.title }
}

/// A chat in a phone's list. `chat` is there while Luma has it at hand. `plan`: it waits for a yes to one.
pub(super) fn told_line(known: &Known, chat: Option<&Chat>, folder_id: &str, plan: bool) -> Value {
    let state = match chat {
        _ if plan => "asks",
        Some(c) if c.asking() => "asks",
        Some(c) if c.running() => "works",
        Some(c) => match c.messages.last().map(|m| m.end) {
            Some(End::Done) => "done",
            Some(End::Failed | End::CutOff) => "failed",
            _ => "",
        },
        None => "",
    };
    json!({
        "id": known.id, "title": title(known), "folder": folder(&known.project), "folder_id": folder_id, "model": short(&known.model), "color": color(&known.model),
        "pinned": known.pinned, "swarm": !known.swarm.is_empty(), "state": state, "doing": chat.map(|c| mild(&c.activity())).unwrap_or_default(), "steps": chat.and_then(Chat::steps).unwrap_or_default(),
    })
}

/// What a waiting message goes by. Its place would not do, for the others move up when one is sent.
pub(super) fn waiting_key(words: &Words) -> String {
    mark(&json!([words.text, words.pictures.iter().map(|p| p.id()).collect::<Vec<_>>()]).to_string())
}

fn unfit(text: &str, pictures: usize) -> Result<(), String> {
    match () {
        _ if text.trim().is_empty() && pictures == 0 => Err("There is nothing to send.".into()),
        _ if text.chars().count() > LONGEST => Err("This is too long for one message from a phone.".into()),
        _ => Ok(()),
    }
}

fn mode(mode: Mode) -> Value {
    json!({ "id": mode, "name": mode.name(), "about": mode.about() })
}

fn effort(effort: Effort) -> Value {
    json!({ "id": effort, "name": effort.name(), "about": effort.about() })
}

/// `account` is its number, if the provider has several.
fn limit(q: &Quota, account: Option<usize>) -> Value {
    let label = if q.label.is_empty() { &q.provider } else { &q.label };
    let label = account.map_or_else(|| label.clone(), |n| format!("{label} (account {n})"));
    let resets = if q.resets_in.is_empty() { String::new() } else { format!("in {}", q.resets_in) };
    json!({ "label": label, "whole": crate::usage::is_about(q, None), "age": crate::usage::age(q), "window": q.window_label, "used": q.used_pct.clamp(0., 100.).round() as u32, "resets": resets, "color": color(&q.provider) })
}

impl Luma {
    /// Whether OMP would take this as a command. The name of a skill is none, for the skill's own words go in its place. What
    /// is wrong with one is said when it is sent.
    pub(super) fn commands(&self, text: &str) -> bool {
        command(text) && self.worded(text).is_ok_and(|words| command(&words))
    }

    /// Why a message from a phone cannot be sent as it is.
    pub(super) fn unfit(&self, text: &str, pictures: usize) -> Result<(), String> {
        if self.commands(text) {
            return Err("What starts with / is a command, and those only work on the PC. Put a word before it.".into());
        }
        unfit(text, pictures)
    }
}

/// OMP takes what starts with a slash as a command to itself, and a phone gives no commands.
pub(super) fn command(text: &str) -> bool {
    text.trim_start_matches(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}')).starts_with('/')
}

fn field(field: &Field) -> Value {
    let mut out = match &field.kind {
        Asked::Choice { many, options, other } => json!({ "kind": "choice", "many": many, "other": other, "options": options.iter().map(|o| json!({ "label": o.label, "on": o.on, "off": o.off_limits })).collect::<Vec<_>>() }),
        Asked::Text { value, hint, number, long, secret } => json!({ "kind": "text", "value": value, "hint": hint, "number": number, "long": long, "secret": secret }),
        Asked::Card { yes, no } => json!({ "kind": "card", "yes": yes, "no": no }),
    };
    out["label"] = field.label.as_str().into();
    out
}

/// A question with all its words, and a key made of them. An answer names the key, so it can only be the answer to what
/// was on the phone's screen.
pub fn asked(ask: &Ask) -> Value {
    let parts = ask.form.parts.iter().map(|part| match part {
        Part::Title(text) => json!({ "title": text }),
        Part::Text(text) => json!({ "text": text }),
        Part::Code(text) => json!({ "code": text }),
        Part::Field(i) => json!({ "field": i }),
    });
    let skip = match ask.kind {
        Kind::Form => "Stop instead",
        Kind::Text | Kind::Choice => "Skip",
        Kind::Approval | Kind::YesNo => "",
    };
    let allow = ask.kind == Kind::Approval || ask.text.starts_with("Allow tool: ");
    let mut out = json!({
        "id": ask.id, "allow": allow, "text": ask.text, "options": ask.options, "skip": skip, "fills": matches!(ask.kind, Kind::Form | Kind::Text),
        "parts": parts.collect::<Vec<_>>(), "fields": ask.form.fields.iter().map(field).collect::<Vec<_>>(),
    });
    out["key"] = fingerprint(&out.to_string()).into();
    out
}

/// Puts in what is only shown with a question. Its key was made without that, for a phone answers by the key.
fn beside(seen: &mut Value, says: Option<String>, about: &[String]) {
    seen["says"] = says.map(|claim| mild(&claim)).into();
    seen["about"] = about.iter().map(|text| mild(text)).collect();
}

/// Whether what was filled in fits the form.
fn fits(ask: &Ask, given: &[Given]) -> bool {
    given.len() == ask.form.fields.len()
        && ask.form.fields.iter().zip(given).all(|(field, given)| match (&field.kind, given) {
            (Asked::Choice { many, options, .. }, Given::Choice(on, _)) => on.len() == options.len() && (*many || on.iter().filter(|on| **on).count() < 2),
            (Asked::Text { .. }, Given::Text(_)) | (Asked::Card { .. }, Given::Card(_)) => true,
            _ => false,
        })
}

fn told(m: &Message) -> Told {
    let (new, cached, out) = m.tokens;
    Told {
        me: m.prompt.to_string(),
        pictures: m.pictures.len(),
        model: short(&m.model).into(),
        color: color(&m.model),
        reply: m.reply.clone(),
        steps: mild(&m.steps()),
        did: m.tools.len(),
        files: m.changes.told(),
        ran: None,
        knew: 0,
        crew: vec![],
        skills: String::new(),
        made: vec![],
        used: if new + cached + out > 0 { format!("{} in, {} out", count(new), count(out)) } else { String::new() },
        notes: m.notes.iter().map(|n| mild(n)).collect(),
        ask: m.asks.first().map(asked),
        rest: m.asks.len().saturating_sub(1),
        error: m.error.as_ref().map(|e| mild(e)).unwrap_or_default(),
        why: m.error.as_ref().filter(|_| m.end == End::Failed).map_or("", |error| meaning(m.code, error)),
        end: m.ending().unwrap_or_default(),
        live: m.end == End::Running,
    }
}

/// Reasons a phone is given.
pub(super) const OPENING: &str = "The chat is still opening. Try again in a moment.";
pub(super) const SWARM: &str = "Its swarm still needs this chat.";
pub(super) const NOT_LISTED: &str = "This chat is no longer in the list.";
pub(super) const NO_MODEL: &str = "Luma has no model to answer with yet.";
const UNLISTED: &str = "OMP on the PC did not list your models. Check the PC's internet connection, then press Refresh there.";
const KEYS_OFF: &str = "There is no model to ask. Sign in to a provider on the PC, or allow one of your API keys there.";

impl Luma {
    /// The folders Luma knows, those used last first. Some may be gone by now.
    pub(super) fn known_folders(&self) -> Vec<&str> {
        let mut seen = HashSet::new();
        self.saved.projects.iter().chain(self.saved.chats.iter().map(|c| &c.project)).map(String::as_str).filter(|p| !p.is_empty() && seen.insert(*p)).collect()
    }

    /// The access a phone may choose from, when a chat has `now`.
    pub(super) fn modes(&self, now: Mode) -> Vec<Mode> {
        Mode::ALL.into_iter().filter(|mode| *mode != Mode::Full || now == Mode::Full || self.phone_gives_all()).collect()
    }

    /// Whether using the model may cost money each time.
    pub(super) fn paid(&self, model: &str) -> bool {
        model.split_once('/').is_some_and(|(provider, _)| self.state.snapshot.may_cost(provider))
    }

    /// How many chats wait for the person, with a question or with a plan.
    pub fn to_decide(&self) -> usize {
        self.chats.iter().filter(|c| c.asking() && !self.later_hides(&c.known)).count() + self.ahead_all().filter(|id| !self.later_aside(id)).count()
    }

    /// Why a chat has no model to answer with, for a phone.
    pub fn no_model_here(&self) -> &'static str {
        match self.state.snapshot.choices().is_empty() {
            true if self.state.snapshot.unlisted() => UNLISTED,
            true if self.apikeys_could() => KEYS_OFF,
            true => NO_MODEL,
            false => MODEL_GONE,
        }
    }

    /// Why no chat can start now.
    pub fn no_start(&self, model: bool, folders: bool) -> &'static str {
        match () {
            _ if !model && self.hub.is_none() => "Luma's core is not running. Press Start again on the page Chats first.",
            _ if !model && !self.loaded => "Luma is still asking OMP for your models.",
            _ if !model && !self.state.snapshot.omp.installed => "OMP is not installed on the PC.",
            _ if !model && self.state.snapshot.unlisted() => UNLISTED,
            _ if !model && self.apikeys_could() => KEYS_OFF,
            _ if !model => "There are no models yet. Sign in to a provider on the PC first.",
            _ if !folders => "Luma has no folder to work in yet. Open one on the PC first.",
            _ => "",
        }
    }

    /// The chats of every folder, those kept on top first, and before them those of a swarm that wait for an answer.
    /// With them comes what a new chat would start with, and what is worth a look everywhere.
    pub fn told_list(&self) -> Value {
        let open: HashMap<&str, &Chat> = self.chats.iter().map(|c| (c.known.id.as_str(), c)).collect();
        // Many chats share a folder.
        let mut ids: HashMap<&str, String> = HashMap::new();
        let mut id_of = |path| ids.entry(path).or_insert_with(|| folder_id(path)).clone();
        let folders: Vec<_> = self.known_folders().into_iter().map(|path| json!({ "id": id_of(path), "name": folder(path) })).collect();
        let first = self.saved.project.as_deref().filter(|p| !p.is_empty()).map(&mut id_of).or_else(|| folders.first().and_then(|f| f["id"].as_str().map(Into::into)));
        let team = self.chats.iter().filter(|c| !c.known.swarm.is_empty() && c.asking() && !self.later_hides(&c.known)).map(|c| &c.known);
        let (own, left) = listed(&self.saved.chats);
        let chats: Vec<_> = team.chain(own).map(|known| {
            let mut line = told_line(known, open.get(known.id.as_str()).copied(), &id_of(&known.project), self.ahead_waits(&known.id));
            line["new"] = self.later_new(&known.id).into();
            if let Some(until) = self.later_until(&known.id) {
                (line["state"], line["until"]) = ("aside".into(), until.into());
            }
            line
        }).collect();
        let model = self.model_of(None);
        let why = self.no_start(model.is_some(), !folders.is_empty());
        let (model, quotas) = (model.unwrap_or_default(), &self.state.snapshot.omp.quotas);
        json!({
            "chats": chats,
            "older": by_folder(&left).into_iter().map(|(path, n)| json!({ "folder_id": id_of(path), "folder": folder(path), "n": n })).collect::<Vec<_>>(),
            "start": {
                "folders": folders, "folder": first, "model": model, "name": short(&model), "paid": self.paid(&model), "color": color(&model), "effort": self.saved.effort, "fast": Self::fast_new(&model), "mode": Mode::default(),
                "modes": self.modes(Mode::default()).into_iter().map(mode).collect::<Vec<_>>(), "efforts": Effort::ALL.map(effort), "why": why,
            },
            "limits": quotas.iter().map(|q| {
                let account = crate::usage::account(quotas, q);
                let mut line = limit(q, account);
                line["of"] = crate::usage::part_of(quotas, q).map(|(whole, model)| json!([limit(whole, account)["label"], model])).into();
                line
            }).collect::<Vec<_>>(),
            "teams": self.board.all.iter().filter(|s| s.active()).count(),
            "asks": self.to_decide(),
            "rings": self.told_rings(),
            "resume": self.resume_told(),
            "wrong": self.stopped.as_ref().map(|why| mild(why)).unwrap_or_default(),
            "loaded": self.loaded,
            "version": env!("CARGO_PKG_VERSION"),
        })
    }

    /// One chat: what stands above it, and its messages.
    pub fn told_chat(&self, id: &str) -> (Value, Vec<Told>) {
        let Some(chat) = self.chats.iter().find(|c| c.known.id == id) else {
            return (json!({ "id": id, "closed": true, "gone": !self.saved.chats.iter().any(|c| c.id == id) }), vec![]);
        };
        let known = &chat.known;
        let (model, in_swarm) = (self.model_of(Some(chat)), self.in_swarm(chat));
        let why = match &model {
            _ if in_swarm => SWARM,
            None => self.no_model_here(),
            Some(_) => "",
        };
        // With models to choose from, the chip that lists them stays.
        let name = if why == MODEL_GONE { "Pick a model" } else { short(model.as_deref().unwrap_or_default()) }.to_string();
        let model = model.unwrap_or_default();
        let (squad, who) = board::place(&known.swarm).map_or(("", None), |(id, who)| (id, self.board.find(id).and_then(|s| s.member(who)).map(|m| m.title.as_str())));
        let who = who.unwrap_or(if squad.is_empty() { "" } else { &known.title });
        let step = |step: Step| match step {
            Step::Open => "open",
            Step::Now => "now",
            Step::Done => "done",
            Step::Dropped => "dropped",
        };
        let todo = progress(&chat.todo, chat.running()).filter(|_| !chat.apart()).map(|line| json!({ "line": line, "about": super::list::ABOUT, "can": self.list_can(chat).into_iter().map(super::list::Act::name).collect::<Vec<_>>(), "all": chat.todo.iter().map(|t| json!({ "text": t.text, "step": step(t.step) })).collect::<Vec<_>>() }));
        let waiting = chat.next.waiting.iter().map(|w| json!({ "key": waiting_key(w), "text": w.text, "pictures": w.pictures.len(), "now": !in_swarm && chat.may_go(w) }));
        let aside = chat.aside.as_ref().map(|a| json!({ "question": a.question, "answer": a.answer.trim(), "busy": a.busy, "error": mild(&a.error) }));
        let ways = self.ways(chat).filter(|_| !chat.shortening).map(|w| {
            let other = w.other.map(|(model, paid)| json!({ "model": model, "name": short(&model), "paid": paid }));
            let limit = w.limit.map(|l| json!({ "text": l.text, "can": l.can, "waits": l.waits }));
            json!({ "at": chat.messages.len() - 1, "again": w.again, "other": other, "go_on": w.go_on, "sign_in": w.sign_in, "key": w.key, "limit": limit })
        });
        let head = json!({
            "id": id, "title": if known.title.is_empty() { "New chat" } else { &known.title }, "folder": folder(&known.project), "pinned": known.pinned, "swarm": squad, "who": who,
            "model": model, "name": name, "paid": self.paid(&model), "color": color(&model),
            "effort": known.effort, "efforts": self.efforts(chat).into_iter().map(effort).collect::<Vec<_>>(),
            "fast": self.fast_told(chat),
            "mode": known.mode, "mode_name": known.mode.name(), "modes": self.modes(known.mode).into_iter().map(mode).collect::<Vec<_>>(),
            "plans": crate::ahead::can(known).then_some(known.plans), "plan": self.ahead_told(id),
            "running": chat.running(), "loading": chat.loading, "shortening": chat.shortening, "clearing": chat.making == Some(Making::Clears), "by_use": self.fill_costs(&model), "cost": self.fill_cost(&model), "why": why, "notice": mild(&chat.earlier().map_or(chat.notice.clone(), |e| e.0)),
            "full": chat.full.filter(|_| !chat.messages.is_empty() && !chat.apart()).map(|f| f.round() as u32), "todo": todo,
            "given": chat.next.on_way().map(Words::line).collect::<Vec<_>>(), "waiting": waiting.collect::<Vec<_>>(), "paused": chat.next.paused,
            "aside": aside, "side": self.no_side(chat).is_none(), "left": chat.left.as_ref().map_or(0, |l| l.messages.len()), "ways": ways,
        });
        let mut messages: Vec<_> = chat.messages.iter().map(told).collect();
        if let (Some(ask), Some(seen)) = (chat.asks().first(), messages.last_mut().and_then(|m| m.ask.as_mut())) {
            *seen = self.asked_with(ask);
        }
        for (told, m) in messages.iter_mut().zip(&chat.messages).filter(|(_, m)| m.end != End::Running) {
            told.knew = crate::knew::count(m, !known.swarm.is_empty());
        }
        for (told, m) in messages.iter_mut().zip(&chat.messages).filter(|(_, m)| !m.crew.is_empty()) {
            told.crew = self.crew_told(id, &m.crew);
        }
        self.ran_told(chat, &mut messages);
        chat.messages.iter().zip(&mut messages).for_each(|(m, told)| (told.skills, told.made) = (self.went_by(m).0, self.shelf_made(chat, m)));
        (head, messages)
    }

    /// A question, what the model says that its call is for, and what the features say about it.
    pub fn asked_with(&self, ask: &Ask) -> Value {
        let mut seen = asked(ask);
        beside(&mut seen, self.claim(ask), &features::about_ask(self, ask));
        seen
    }

    /// Reads a chat again for a phone. The window goes on showing what it shows.
    pub fn open_unseen(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if self.chat_mut(id).is_none() {
            let known = self.saved.chats.iter().find(|c| c.id == id).cloned().ok_or(NOT_LISTED)?;
            self.open_kept(known, window, cx);
        }
        Ok(())
    }

    /// The same for one that is known but not in the list, such as an agent's.
    pub fn open_kept(&mut self, known: Known, window: &mut Window, cx: &mut Context<Self>) {
        self.keep(Chat { known: known.clone(), loading: true, ..Default::default() });
        self.load(known, window, cx);
        cx.notify();
    }

    /// Sends a message, or puts it in line while an answer runs.
    pub fn send_from_phone(&mut self, id: &str, text: &str, pictures: Vec<Arc<Image>>, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let text = text.trim();
        let chat = self.shown_chat(id)?;
        self.unfit(text, pictures.len())?;
        if chat.loading {
            return Err(OPENING.into());
        }
        if self.in_swarm(chat) {
            return Err(SWARM.into());
        }
        self.can_answer(chat)?;
        self.accept(id, Words { text: text.into(), pictures, ..Default::default() }, window, cx).map_err(|why| mild(&why))?;
        cx.notify();
        Ok(())
    }

    /// Stops the answer at this place, not one that began since.
    pub fn stop_from_phone(&mut self, id: &str, at: usize, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let running = self.chats.iter().find(|c| c.known.id == id && c.running());
        if running.is_none_or(|c| c.messages.len() != at + 1) {
            return Err("That answer is over. If another one began, press Stop again.".into());
        }
        self.stop(id.into(), window, cx);
        Ok(())
    }

    /// Answers a question for a phone, if it still is the one the phone showed.
    pub fn answer_from_phone(&mut self, id: &str, key: &str, reply: &Reply, cx: &mut Context<Self>) -> Result<(), String> {
        let ask = self.chats.iter().find(|c| c.known.id == id).and_then(|c| c.asks().iter().find(|a| asked(a)["key"] == key)).cloned();
        let ask = ask.ok_or("This question was answered already, or it changed.")?;
        let odd = "That is no answer to this question.";
        match (reply, ask.kind) {
            (Reply::Choice(i), _) => {
                let choice = ask.options.get(*i).ok_or(odd)?;
                self.answer(&ask, Some(choice), cx);
            }
            (Reply::Skip, Kind::Form | Kind::Text | Kind::Choice) => self.answer(&ask, None, cx),
            (Reply::Given(given), Kind::Form | Kind::Text) if fits(&ask, given) => {
                let reply = omp::filled(&ask, given)?;
                self.reply(&ask, &reply, cx);
            }
            _ => return Err(odd.into()),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{LISTED, asked, beside, by_folder, command, fits, limit, listed, mild, told, unfit, waiting_key, without};
    use crate::chat::{End, Message, Tool, ToolState, Words};
    use crate::form::{Form, Given};
    use crate::hub::Quota;
    use crate::omp::{Ask, Kind};
    use crate::saved::Known;
    use gpui_kit::{Image, ImageFormat};
    use std::sync::Arc;
    use std::time::Instant;

    fn ask(id: &str, text: &str, kind: Kind, form: Form) -> Ask {
        let options = if kind == Kind::Approval { vec!["Approve".into(), "Deny".into()] } else { vec![] };
        Ask { id: id.into(), chat: String::new(), at: Instant::now(), text: text.into(), options, kind, call: String::new(), form }
    }

    #[test]
    fn a_key_stands_for_every_word_of_a_question() {
        let long = format!("Allow tool: bash\nCommand: {}rm -rf x", "echo a\n".repeat(3000));
        let one = asked(&ask("1", &long, Kind::Approval, Form::default()));
        assert_eq!((one["text"].as_str(), one["allow"].as_bool(), one["skip"].as_str()), (Some(long.as_str()), Some(true), Some("")));
        assert!(one["key"].as_str().is_some_and(|k| k.len() == 64));
        let key = |id: &str, text: &str| asked(&ask(id, text, Kind::Approval, Form::default()))["key"].clone();
        assert_eq!(key("1", &long), one["key"]);
        assert!(key("2", &long) != one["key"] && key("1", &long.replace("rm -rf x", "rm -rf y")) != one["key"]);
        // What stands beside it is no part of it.
        let mut seen = one.clone();
        beside(&mut seen, Some("\"Removing x\"".into()), &["It cannot be undone.".into()]);
        assert_eq!((&seen["key"], &seen["says"], &seen["about"][0]), (&one["key"], &"\"Removing x\"".into(), &"It cannot be undone.".into()));
        beside(&mut seen, None, &[]);
        assert!(seen["key"] == one["key"] && seen["says"].is_null());
    }

    #[test]
    fn a_list_has_an_end_and_says_what_it_leaves_out() {
        let mut all: Vec<Known> = (0..LISTED + 5).map(|n| Known { id: n.to_string(), ..Default::default() }).collect();
        all[LISTED + 4].pinned = true;
        (all[0].hidden, all[1].swarm) = (true, "team-1/2".into());
        let (own, left) = listed(&all);
        assert_eq!((own.len(), own[0].id.as_str(), own[1].id.as_str()), (LISTED, "204", "2"));
        assert_eq!(left.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["201", "202", "203"]);
        assert!(listed(&all[..9]).1.is_empty());
        let of = |project: &str| Known { project: project.into(), ..Default::default() };
        let all = [of("D:/a"), of("D:/b"), of("D:/a")];
        assert_eq!(by_folder(&all.iter().collect::<Vec<_>>()), [("D:/a", 2), ("D:/b", 1)]);
    }

    #[test]
    fn a_phone_gives_no_commands() {
        for text in ["/model x", " \n/share", "\u{FEFF}/login", "\u{200B} /exit", "/"] {
            assert!(command(text), "{text:?}");
        }
        assert!(!command("look at /etc") && !command("./run"));
    }

    #[test]
    fn what_is_filled_in_has_to_fit() {
        let form = Form::read(r#"<form><label><input type="radio" name="a" value="1"> One</label><label><input type="radio" name="a" value="2"> Two</label><input name="b"></form>"#);
        let ask = ask("1", "", Kind::Form, form);
        let text = || Given::Text("x".into());
        assert!(fits(&ask, &[Given::Choice(vec![false, true], String::new()), text()]));
        for odd in [vec![], vec![text()], vec![text(), text()], vec![Given::Choice(vec![true], String::new()), text()], vec![Given::Choice(vec![true, true], String::new()), text()]] {
            assert!(!fits(&ask, &odd), "{odd:?}");
        }
    }

    #[test]
    fn a_phone_sees_the_first_question_and_how_many_wait() {
        let asks = vec![ask("1", "a", Kind::Approval, Form::default()), ask("2", "b", Kind::Approval, Form::default())];
        let seen = told(&Message { prompt: "hi".into(), reply: "<b>x</b>".into(), asks, ..Default::default() });
        assert!(seen.ask.is_some_and(|a| a["text"] == "a") && seen.rest == 1 && seen.live && seen.reply == "<b>x</b>");
        assert_eq!(told(&Message { end: End::Stopped, taken: Some("".into()), ..Default::default() }).end, "Stopped.");
    }

    #[test]
    fn a_phone_reads_what_a_step_is_for() {
        let step = |says: &str, state| Tool { id: "t".into(), title: "read ~/a.txt".into(), says: says.into(), args: Default::default(), state, said: String::new(), step: Default::default() };
        let steps = |tools: Vec<Tool>| told(&Message { tools, ..Default::default() }).steps;
        let home = crate::hub::user().display().to_string();
        assert_eq!(steps(vec![step("", ToolState::Done), step(&format!("Looking into {home}"), ToolState::Running)]), "\"Looking into ~\"");
        assert_eq!(steps(vec![step("", ToolState::Running)]), "Reading a.txt");
        assert_eq!((steps(vec![]), steps(vec![step("Reading", ToolState::Failed)])), (String::new(), "1 step, 1 failed".into()));
        // Long words can end in the middle of a name, and the half of it goes too.
        let home = ["C:", "Users", "x y"].join("\\");
        let long = crate::steps::words("read", &format!("{} {home}\\notes-of-the-day.txt", "Looking".repeat(10)).into());
        assert!(long.ends_with("\\x…") && without(&crate::steps::quoted(&long), &home).ends_with(" ~…\""));
    }

    #[test]
    fn a_failure_comes_with_its_meaning_and_what_was_used() {
        let failed = told(&Message { end: End::Failed, error: Some("no".into()), code: 429, tokens: (12_000, 9, 3_100), ..Default::default() });
        assert!(failed.why.contains("limit") && failed.error == "no" && failed.used == "12.0k in, 3.1k out");
        let stopped = told(&Message { end: End::CutOff, error: Some("no".into()), ..Default::default() });
        assert_eq!((stopped.why, stopped.used.as_str()), ("", ""));
    }

    #[test]
    fn what_a_phone_sends_has_to_be_words() {
        assert!(unfit("hi", 0).is_ok() && unfit("", 1).is_ok() && unfit(&"ü".repeat(20_000), 0).is_ok());
        for (text, pictures) in [("", 0), (" \n", 0), (&*"a".repeat(20_001), 0)] {
            assert!(unfit(text, pictures).is_err());
        }
    }

    #[test]
    fn a_waiting_message_goes_by_what_is_in_it() {
        let words = |text: &str, pictures: &[&[u8]]| Words { text: text.into(), pictures: pictures.iter().map(|p| Arc::new(Image::from_bytes(ImageFormat::Png, p.to_vec()))).collect(), ..Default::default() };
        let key = |text: &str, pictures: &[&[u8]]| waiting_key(&words(text, pictures));
        assert!(key("a", &[]).len() == 16 && key("a", &[]) == key("a", &[]) && key("a", &[b"1"]) == key("a", &[b"1"]));
        assert!(key("a", &[]) != key("b", &[]) && key("", &[b"1"]) != key("", &[b"2"]));
    }

    #[test]
    fn a_limit_is_a_whole_share_and_never_more_than_all() {
        let quota = |used: f32, resets: &str| limit(&Quota { provider: "openai-codex".into(), used_pct: used, resets_in: resets.into(), ..Default::default() }, None);
        let one = quota(0.6, "3h 2m");
        assert_eq!((one["used"].as_u64(), one["resets"].as_str(), one["label"].as_str(), one["window"].is_null()), (Some(1), Some("in 3h 2m"), Some("openai-codex"), true));
        assert_eq!((quota(130., "")["used"].as_u64(), quota(130., "")["resets"].as_str()), (Some(100), Some("")));
    }

    #[test]
    fn the_name_of_the_account_stays_here() {
        let home = crate::hub::user().display().to_string();
        assert_eq!(mild(&format!("Details are in {home}\\a.log.")), "Details are in ~\\a.log.");
        assert_eq!(mild("nothing"), "nothing");
    }

    #[test]
    fn a_phone_does_not_learn_the_name_of_the_account() {
        let home = "C:\\People\\x yz";
        let told = |text: &str| without(text, home);
        assert_eq!(told("cd \"/c/People/x yz/work\" && dir c:\\people\\X YZ\\é C:/People/x yz"), "cd \"~/work\" && dir ~\\é ~");
        assert_eq!((told("read C:/People/x y…"), told("cd /c/People/x…"), told("read C:/People/…")), ("read ~…".into(), "cd ~…".into(), "read C:/People/…".into()));
        assert_eq!((told("as it is"), without("as it is…", "")), ("as it is".into(), "as it is…".into()));
        // As shells and programs write it.
        assert_eq!(told("cat /c/People/x\\ yz/a.txt; dir C:\\People\\x` yz"), "cat ~/a.txt; dir ~");
        assert_eq!(told("open('C:\\\\People\\\\x yz\\\\a.txt') {\"a\":\"c:\\\\\\\\people//x yz\"}"), "open('~\\\\a.txt') {\"a\":\"~\"}");
        assert_eq!(told("curl file:///C:/People/x%20yz/a.txt file%3A%2F%2F%2FC%3A%2FPeople%2Fx%20yz"), "curl file:///~/a.txt file%3A%2F%2F%2F~");
        assert_eq!((told("\"cd C:\\People\\x…\""), told("dir C:\\People\\x y\n…")), ("\"cd ~…\"".into(), "dir ~\n…".into()));
        // What only looks like it, and signs of several bytes.
        assert_eq!(told("50% of C:/People/ä é… /c 100%"), "50% of C:/People/ä é… /c 100%");
        assert_eq!(without("dir C:/People/J\u{f6}rg D:\\People\\J%C3%B6rg\\a", "D:\\People\\J\u{f6}rg"), "dir C:/People/J\u{f6}rg ~\\a");
        assert_eq!((without("\\\\nas\\x\\a", "\\\\nas\\x"), without("D:/one/two/x…", "D:\\one\\two\\xy")), ("~\\a".into(), "~…".into()));
    }

    #[test]
    fn a_long_command_is_told_at_once() {
        let home = "C:\\People\\x yz";
        let (long, from) = (format!("echo {home} ").repeat(20_000), Instant::now());
        assert_eq!(without(&long, home), "echo ~ ".repeat(20_000));
        assert!(from.elapsed().as_secs() < 5);
    }
}
