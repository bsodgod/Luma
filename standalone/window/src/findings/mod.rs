//! The Findings page: a book of what was found out about programs, that every chat reads and writes. `findings.mjs`
//! keeps it, as a part of the history. A model only guesses. The person says what is right, or a model of another maker.

pub mod check;
mod form;
mod told;

use crate::features::{BARE, Call, Event, Feature, HostTool, Phone, Sheet};
use crate::goto::Place;
use crate::history::{Said, ago};
use crate::look::*;
use crate::menu::Rows;
use crate::refusals::too_long;
use crate::saved::Known;
use crate::{Page, Luma};
use check::Check;
use form::Form;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::text::TextView;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

const ID: &str = "findings";

pub const FEATURE: Feature = Feature {
    id: ID,
    page: Some(Sheet {
        name: "Findings",
        title: "Findings",
        about: "What chats found out about programs. Every chat of this folder looks here first.",
        icon: "crosshair",
        project: true,
        key: "",
        draw: Luma::findings_page,
        actions: Some(Luma::findings_actions),
        badge: Some(Luma::findings_badge),
        menu: Some(Luma::findings_menu),
        opened: Some(Luma::list_findings),
    }),
    start: Some(Luma::clear_checks),
    beat: Some(Luma::findings_beat),
    news: Some(Luma::findings_news),
    deeds: &[("new-finding", "Write down a finding", "", |this, window, cx| this.write_finding(None, window, cx))],
    under_answer: Some(Luma::findings_row),
    answer_menu: Some(|_, at, rows| rows.add("Keep as a finding…", move |this, window, cx| this.keep_answer(at, window, cx))),
    dialog: Some((Luma::finding_form, |this| this.parts.findings.put_aside())),
    loses: Some(|this, cx| this.parts.findings.form.iter().chain(&this.parts.findings.left).any(|f| f.typed(cx)).then(|| "The finding you are writing is not saved. Closing throws it away.".into())
        .or_else(|| this.why_typed(cx).filter(|(_, why)| too_long(why, LONGEST).is_some()).map(|_| "The reason you typed under a finding is too long to be kept. Closing throws it away.".into()))),
    closes: Some(|this, window, cx| {
        this.keep_why(window, cx);
    }),
    phone: Some(Phone { told: Luma::told_findings, act: Luma::findings_from_phone }),
    tools: &[
        HostTool {
            name: "finding_search",
            label: "Search findings",
            about: "Search the book of findings: what earlier chats and agents found out about programs, such as addresses, names, structures, constants and dead ends. Look here before you analyze a binary. Each line says whether it was checked or is only a guess. An address holds only for the build it names, never for another one.",
            takes: search_takes,
            looks: true,
            whose: |_| true,
            run: |this, call, args, window, cx| this.for_model(call, "finding_search", &["words", "program", "build", "kind", "near", "image_base"], args, window, cx),
        },
        HostTool {
            name: "finding_save",
            label: "Save finding",
            about: "Write down one thing you found out about a program, so that no other chat or agent has to find it again. Dead ends count too. Search first, then save each finding by itself, with what shows it. It is kept as a guess until somebody else has checked it. Give address and image_base exactly as your database shows them; never convert an address or take it over from another build.",
            takes: save_takes,
            looks: true,
            whose: |chat| !checks(chat) && !chat.plans,
            run: |this, call, args, window, cx| this.for_model(call, "finding_save", &["kind", "name", "claim", "program", "build", "address", "image_base", "proof"], args, window, cx),
        },
        HostTool {
            name: "finding_wrong",
            label: "Doubt finding",
            about: "Say that a finding in the book is wrong, and what you saw instead. The person decides about it.",
            takes: || json!({ "type": "object", "properties": { "finding": { "type": "string", "description": "Its number, such as finding:12" }, "why": { "type": "string" } }, "required": ["finding", "why"] }),
            looks: true,
            whose: |chat| !checks(chat) && !chat.plans,
            run: |this, call, args, window, cx| this.for_model(call, "finding_wrong", &["finding", "why"], args, window, cx),
        },
        check::VERDICT,
    ],
    asked: Some(Luma::asked_by_check),
    ..BARE
};

/// How long the reason under a finding may be, as `findings.mjs` has it.
const LONGEST: usize = 1000;
/// The kinds there are, as `findings.mjs` knows them.
const KINDS: [&str; 8] = ["function", "global", "structure", "field", "constant", "string", "behavior", "dead end"];
/// Which ones the list has. The last is there only when it has some.
const WHICH: [(&str, &str); 5] = [("", "All"), ("guess", "Guesses"), ("checked", "Checked"), ("wrong", "Wrong"), ("doubt", "Doubted")];

fn search_takes() -> Value {
    json!({ "type": "object", "properties": {
        "words": { "type": "string", "description": "Words of its name or of what was found out" },
        "program": { "type": "string", "description": "The program's file name, such as demo.exe" },
        "build": { "type": "string", "description": "The build you work on, as in finding_save" },
        "kind": { "type": "string", "enum": KINDS },
        "near": { "type": "string", "description": "An address in hex. Gives what is known around it, the nearest first" },
        "image_base": { "type": "string", "description": "Together with near: the image base your database shows" },
    } })
}

fn save_takes() -> Value {
    json!({ "type": "object", "properties": {
        "kind": { "type": "string", "enum": KINDS },
        "name": { "type": "string", "description": "What to call it. For a dead end: what was tried" },
        "claim": { "type": "string", "description": "What you found out, in one or two sentences" },
        "program": { "type": "string", "description": "The program's file name, such as demo.exe" },
        "build": { "type": "string", "description": "Its version and the first 12 characters of the file's SHA-256, such as \"1.0.3 3f2a9c01b7de\". One of them is enough; \"unknown\" if you cannot find out either. For a program that you look at in an open IDA window Luma adds the characters by itself, so run nothing only to find them out" },
        "address": { "type": "string", "description": "Where it is, in hex as text, as your database shows it. Leave it out if it has no place. For a field write its offset into the claim, not here" },
        "image_base": { "type": "string", "description": "The image base of the same database, in hex as text. Without it nobody else can use the address" },
        "proof": { "type": "string", "description": "What shows it: instructions, strings, callers, or what you tried" },
    }, "required": ["kind", "name", "claim", "program", "build", "proof"] })
}

/// Whether this chat was started to check a finding.
fn checks(chat: &Known) -> bool {
    chat.hidden && chat.origin == ID
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Found {
    list: Vec<Brief>,
    /// How many match, for the list has only the first of them.
    found: usize,
    counts: Counts,
    total: usize,
    kinds: Vec<Tally>,
    programs: Vec<Tally>,
    builds: Vec<Tally>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
struct Counts {
    all: usize,
    guess: usize,
    checked: usize,
    wrong: usize,
    doubt: usize,
}

/// How many there are of something.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Tally {
    id: String,
    name: String,
    n: usize,
    newest: bool,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Brief {
    id: u64,
    kind: String,
    name: String,
    claim: String,
    program: String,
    build: String,
    /// "demo.exe+0x1A2B30", or "" without one.
    place: String,
    status: String,
    doubt: bool,
    by: String,
    /// About another build than the newest one.
    old: bool,
    /// The other folder it was found in.
    from: String,
}

/// One, with all that is known of it.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Finding {
    id: u64,
    kind: String,
    name: String,
    claim: String,
    program: String,
    build: String,
    newest: String,
    old: bool,
    place: String,
    /// How far it is from the start of the program.
    rva: String,
    /// The address as it was seen, if the image base is not known.
    seen: String,
    proof: String,
    status: String,
    judge: String,
    why: String,
    doubt: String,
    doubter: String,
    by: String,
    ts: u64,
    from: String,
    /// Where it was said, and whether that is this folder's history.
    said: Option<Said>,
    here: bool,
    others: Vec<Brief>,
    log: Vec<Logged>,
    /// A model refused to check it.
    refused: bool,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Logged {
    ts: u64,
    by: String,
    what: String,
    old: String,
    new: String,
}

/// What this page remembers.
pub struct Findings {
    find: Entity<InputState>,
    /// Why the person thinks so of the open one.
    why: Entity<InputState>,
    which: &'static str,
    kind: String,
    program: String,
    build: String,
    asked: usize,
    /// How often the list was read, for the page of a phone, which asks for its own.
    changed: u64,
    found: Found,
    /// The one that was picked last. It is `open` once the book has given it.
    picked: Option<u64>,
    open: Option<Finding>,
    form: Option<Form>,
    /// Those that were closed by a click beside them, or by Escape, each about something else.
    left: Vec<Form>,
    checks: Vec<Check>,
    /// Something was saved since the list was read.
    stale: bool,
    /// A reason on its way to the book, with the number of its finding. Enter and a click elsewhere send it once.
    sending: Option<(u64, String)>,
    _typing: [Subscription; 2],
}

impl Findings {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search findings…"));
        let why = cx.new(|cx| InputState::new(window, cx).placeholder("Why, in a few words. Models read it."));
        let _typing = [
            cx.subscribe_in(&find, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Change) { this.list_findings(window, cx) }),
            cx.subscribe_in(&why, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                this.keep_why(window, cx);
            }),
        ];
        Self { find, why, which: "", kind: String::new(), program: String::new(), build: String::new(), asked: 0, changed: 0, found: Found::default(), picked: None, open: None, form: None, left: vec![], checks: vec![], stale: true, sending: None, _typing }
    }

    fn put_aside(&mut self) {
        self.left.extend(self.form.take());
    }
}

/// The color of a finding: amber waits for the person.
fn color(status: &str, doubt: bool) -> u32 {
    match status {
        _ if doubt => WAIT,
        "checked" => GOOD,
        "wrong" => BAD,
        _ => DIM,
    }
}

/// Who it was, without the account the model came by.
fn who(by: &str) -> &str {
    if by == "you" { "you" } else { by.rsplit('/').next().unwrap_or(by) }
}

fn state(status: &str, judge: &str) -> String {
    match status {
        "checked" if judge == "you" => "Checked by you".into(),
        "checked" => format!("Checked by {}", who(judge)),
        "wrong" => "Wrong".into(),
        _ => "A guess".into(),
    }
}

/// Who wrote an answer: the chat's model with its seller, unless another one answered in its place.
fn writer(chat: &str, answers: &str) -> String {
    let same = answers.is_empty() || chat.ends_with(&format!("/{answers}"));
    if same { chat } else { answers }.to_string()
}

/// The numbers of the findings that an answer saved, from what the tool said to the model.
fn saved_in<'a>(steps: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<u64> {
    let mut all = vec![];
    for (_, said) in steps.filter(|(title, _)| title.split(' ').next() == Some("finding_save")) {
        let rest = ["Saved as finding:", "Updated as finding:"].iter().find_map(|start| said.strip_prefix(start)).unwrap_or_default();
        let number = &rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())];
        if let Some(id) = number.parse().ok().filter(|id| !all.contains(id)) {
            all.push(id);
        }
    }
    all
}

/// A button with a list to pick from.
fn pick(id: &'static str, label: String, choices: Vec<(String, String)>, now: &str, view: &Entity<Luma>, set: fn(&mut Findings, String)) -> impl IntoElement + use<> {
    let (view, now) = (view.clone(), now.to_string());
    button(id, label).ghost().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
        choices.iter().fold(menu.scrollable(true).max_h(px(360.)), |menu, (value, name)| {
            let (view, value) = (view.clone(), value.clone());
            menu.item(PopupMenuItem::new(name.clone()).checked(value == now).on_click(move |_, window, cx| view.update(cx, |this, cx| {
                set(&mut this.parts.findings, value.clone());
                this.list_findings(window, cx);
            })))
        })
    })
}

impl Luma {
    /// Asks the book something about the open folder.
    fn ask_findings(&mut self, mut ask: Value, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Value, String>, &mut Window, &mut Context<Self>) + 'static) {
        if ask["cwd"].is_null() {
            ask["cwd"] = self.saved.project.clone().unwrap_or_default().into();
        }
        let Some(answer) = self.history.ask(ask) else { return then(self, Err("The findings are kept with the history, and that is not running.".into()), window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let said = match answer.await {
                Ok(mut answer) if answer["ok"] == true => Ok(answer["data"].take()),
                Ok(answer) => Err(answer["error"].as_str().unwrap_or("That did not work.").to_string()),
                Err(_) => Err("The history ended before it answered.".into()),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                then(this, said, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Does what a model asks with one of its tools. Only what the tool takes goes on.
    fn for_model(&mut self, call: Call, op: &str, takes: &[&str], args: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let Some(known) = self.chats.iter().map(|c| &c.known).find(|k| k.id == call.chat).cloned() else { return };
        let by = writer(&known.model, self.last_of(&known.id).map_or("", |m| &m.model));
        let mut ask = json!({ "op": op, "cwd": known.project, "chat": known.called(), "by": by });
        for name in takes {
            if let Some(value) = args.get(name) {
                ask[*name] = value.clone();
            }
        }
        if op == "finding_save" {
            let word = |name: &str| args[name].as_str().unwrap_or_default();
            ask["open_sum"] = self.goto_sum(&call.chat, word("program"), word("image_base"), cx).into();
        }
        let changes = op != "finding_search";
        self.ask_findings(ask, window, cx, move |this, said, _, _| {
            this.parts.findings.stale |= changes;
            this.answer_call(&call, said.map(|text| text.as_str().unwrap_or_default().to_string()));
        });
    }

    fn list_findings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let f = &mut self.parts.findings;
        f.asked += 1;
        f.stale = false;
        if self.saved.project.is_none() {
            self.parts.findings.found = Found::default();
            return;
        }
        let mut ask = self.filters(cx);
        ask["op"] = "findings".into();
        let asked = self.parts.findings.asked;
        self.ask_findings(ask, window, cx, move |this, said, window, cx| {
            if this.parts.findings.asked != asked {
                return;
            }
            // The history may not have started yet, so it is asked again.
            this.parts.findings.stale = said.is_err();
            this.parts.findings.changed += u64::from(said.is_ok());
            this.parts.findings.found = said.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            if let Some(id) = this.parts.findings.picked {
                this.open_finding(id, window, cx);
            }
        });
    }

    /// What the page shows now, as the book is asked for it.
    fn filters(&self, cx: &App) -> Value {
        let f = &self.parts.findings;
        json!({ "cwd": self.saved.project, "query": f.find.read(cx).value(), "status": f.which, "kind": f.kind, "program": f.program, "build": f.build })
    }

    fn open_finding(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        // What is typed about another one is kept first, and stays on the screen if it cannot be.
        if self.parts.findings.open.as_ref().is_some_and(|f| f.id != id) && !self.keep_why(window, cx) {
            return;
        }
        self.parts.findings.picked = Some(id);
        self.ask_findings(json!({ "op": "finding", "finding": id }), window, cx, move |this, said, window, cx| {
            // Another one was picked since, or another folder.
            if this.parts.findings.picked != Some(id) {
                return;
            }
            let Ok(said) = said else { return };
            let Ok(new) = serde_json::from_value::<Finding>(said) else { return this.close_finding(cx) };
            let reason = |f: &Finding| if f.judge == "you" { f.why.clone() } else { String::new() };
            let (f, why) = (&mut this.parts.findings, reason(&new));
            let old = f.open.replace(new);
            // What is being typed about it stays, but a reason that came from a phone shows.
            let typed = f.why.read(cx).value().trim().to_string();
            if typed != why && old.is_none_or(|old| old.id != id || typed == reason(&old)) {
                f.why.clone().update(cx, |input, cx| input.set_value(why, window, cx));
            }
        });
    }

    /// Closes it once the reason under it is kept. One that is too long would be lost, so then it stays.
    fn leave_finding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.keep_why(window, cx) {
            self.close_finding(cx);
        }
    }

    fn close_finding(&mut self, cx: &mut Context<Self>) {
        (self.parts.findings.picked, self.parts.findings.open) = (None, None);
        cx.notify();
    }

    /// Goes to one from somewhere else, whatever the page showed before.
    pub fn show_finding(&mut self, id: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let f = &mut self.parts.findings;
        (f.which, f.kind, f.program, f.build) = ("", String::new(), String::new(), String::new());
        f.find.clone().update(cx, |input, cx| input.set_value("", window, cx));
        self.go(Page::More(ID), window, cx);
        if let Some(id) = id {
            self.open_finding(id, window, cx);
        }
    }

    fn findings_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.findings.stale {
            self.list_findings(window, cx);
        }
        self.end_checks(window, cx);
    }

    fn findings_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        if let Event::Folder = event {
            let f = &mut self.parts.findings;
            (f.which, f.kind, f.program, f.build, f.found) = ("", String::new(), String::new(), String::new(), Found::default());
            f.find.update(cx, |find, cx| find.set_value("", window, cx));
            self.leave_finding(window, cx);
            self.list_findings(window, cx);
        }
        self.proof_news(event, window, cx);
    }

    /// Keeps what the person says about one. A reason for something else no longer fits, and what is wrong wants one.
    fn judge_finding(&mut self, id: u64, status: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.keep_why(window, cx) {
            return;
        }
        // It shows at once, so that the line for the reason is there to type into.
        if let Some(f) = self.parts.findings.open.as_mut().filter(|f| f.id == id) {
            (f.status, f.judge, f.why) = (status.into(), if status == "guess" { "" } else { "you" }.into(), String::new());
        }
        self.parts.findings.why.update(cx, |input, cx| {
            input.set_value("", window, cx);
            if status == "wrong" {
                input.focus(window, cx);
            }
        });
        self.after_change(json!({ "op": "finding_judge", "finding": id, "status": status, "why": "" }), window, cx);
    }

    fn after_change(&mut self, ask: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_findings(ask, window, cx, |this, said, window, cx| match said {
            Ok(_) => this.list_findings(window, cx),
            Err(why) => {
                this.parts.findings.stale = true;
                this.fail(why, window, cx);
            }
        });
    }

    /// The reason that the person typed under what they said, and the finding it is about, unless it is the one that is kept.
    fn why_typed(&self, cx: &App) -> Option<(u64, String)> {
        let f = &self.parts.findings;
        let (open, why) = (f.open.as_ref().filter(|f| f.judge == "you" && f.status != "guess")?, f.why.read(cx).value().trim().to_string());
        (open.why != why).then_some((open.id, why))
    }

    /// Keeps that reason. If it is too long it stays where it was typed, and this says no.
    fn keep_why(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(new) = self.why_typed(cx) else { return true };
        if let Some(why) = too_long(&new.1, LONGEST) {
            self.fail(why, window, cx);
            return false;
        }
        let f = &mut self.parts.findings;
        if f.sending.as_ref() == Some(&new) {
            return true;
        }
        f.sending = Some(new.clone());
        let status = f.open.as_ref().map(|f| f.status.clone()).unwrap_or_default();
        let ask = json!({ "op": "finding_judge", "finding": new.0, "status": status, "why": new.1 });
        self.ask_findings(ask, window, cx, move |this, said, window, cx| {
            let f = &mut this.parts.findings;
            f.sending.take_if(|s| *s == new);
            if let Err(why) = said {
                return this.fail(format!("The reason was not kept: {why}"), window, cx);
            }
            f.open.iter_mut().filter(|f| f.id == new.0 && f.status == status).for_each(|f| f.why = new.1.clone());
            this.list_findings(window, cx);
        });
        true
    }

    fn drop_finding(&mut self, id: u64, cx: &mut Context<Self>) {
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.stop_proof(id, window, cx);
            this.close_finding(cx);
            this.parts.findings.left.retain(|form| !form.about(id));
            this.after_change(json!({ "op": "finding_drop", "finding": id }), window, cx);
        };
        self.confirm("Remove this finding?", "It is taken out of the book for good. If it is wrong, mark it as wrong instead, so that nobody finds it again.", "Remove", act, cx);
    }

    /// Puts a finding into the message box of a new chat. The person says what they want to know.
    fn ask_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = &self.parts.findings.open else { return };
        let text = format!("About the finding \"{}\" (finding:{}) in {}: ", f.name, f.id, f.program);
        self.new_chat(window, cx);
        self.input.update(cx, |input, cx| {
            // What was being written stays.
            let before = input.value().trim_end().to_string();
            input.set_value(if before.is_empty() { text } else { format!("{before}\n\n{text}") }, window, cx);
            input.focus(window, cx);
        });
    }

    fn export_findings(&mut self, form: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.saved.project.clone().unwrap_or_default();
        let name = format!("findings-{}.{form}", crate::look::folder(&folder));
        let picked = cx.prompt_for_new_path(Path::new(&folder), Some(&name));
        let mut ask = self.filters(cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            (ask["op"], ask["file"], ask["form"]) = ("finding_export".into(), path.display().to_string().into(), form.into());
            let _ = this.update_in(cx, |this, window, cx| {
                this.ask_findings(ask, window, cx, move |this, said, window, cx| match said.map(|v| v["saved"].as_u64().unwrap_or(0)) {
                    Ok(n) => {
                        this.say(format!("{} saved. Read the file through before you share it.", many(n as usize)), window, cx);
                        cx.reveal_path(&path);
                    }
                    Err(why) => this.fail(format!("The findings could not be saved: {why}"), window, cx),
                });
            });
        })
        .detach();
    }

    fn import_findings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Import".into()) });
        let folder = self.saved.project.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                this.ask_findings(json!({ "op": "finding_import", "cwd": folder, "file": path }), window, cx, |this, said, window, cx| match said {
                    Ok(done) => {
                        this.say(imported(&done), window, cx);
                        this.list_findings(window, cx);
                    }
                    Err(why) => this.fail(why, window, cx),
                });
            });
        })
        .detach();
    }

    fn findings_badge(&self) -> (String, Option<u32>) {
        let f = &self.parts.findings;
        if f.checks.iter().any(|c| Some(&c.folder) == self.saved.project.as_ref()) { ("checking".into(), Some(GOOD)) } else { (f.found.total.to_string(), None) }
    }

    fn findings_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.saved.project.as_ref()?;
        let (view, some) = (cx.entity(), self.parts.findings.found.found);
        let files = button("finding-files", "Files").ghost().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            let out = |menu: PopupMenu, form: &'static str, name: &str| {
                let view = view.clone();
                menu.item(PopupMenuItem::new(format!("Save as {name}…")).on_click(move |_, window, cx| view.update(cx, |this, cx| this.export_findings(form, window, cx))))
            };
            let hand = view.clone();
            let into = move |_: &ClickEvent, window: &mut Window, cx: &mut App| hand.update(cx, |this, cx| this.hand_shown(this.filters(cx), window, cx));
            let menu = if some == 0 { menu } else { [("json", "JSON"), ("csv", "a table (CSV)"), ("md", "Markdown")].iter().fold(menu.label(many(some)), |menu, (form, name)| out(menu, form, name)).item(PopupMenuItem::new("Put into IDA…").on_click(into)).separator() };
            let view = view.clone();
            menu.item(PopupMenuItem::new("Import JSON…").on_click(move |_, window, cx| view.update(cx, |this, cx| this.import_findings(window, cx))))
        });
        let new = button("new-finding", if Room::now().tight() { "+ New" } else { "+ New finding" }).on_click(cx.listener(|this, _, window, cx| this.write_finding(None, window, cx)));
        Some(row().gap(px(6.)).child(files).child(new).into_any_element())
    }

    fn findings_menu(&self, rows: Rows) -> Rows {
        rows.add("Write down a finding", |this, window, cx| this.write_finding(None, window, cx)).add("Import JSON…", |this, window, cx| this.import_findings(window, cx))
    }

    fn findings_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let f = &self.parts.findings;
        if let Some(why) = self.history.stopped.clone() {
            return scrolled(ID, empty(why));
        }
        if self.saved.project.is_none() {
            return scrolled(ID, empty("Open a folder first. Findings belong to one."));
        }
        if f.found.total == 0 {
            let about = "Nothing is written down here yet. When a chat finds out where something is in a program and what it does, it writes that down, and every later chat knows it. You can keep one from the menu of any answer, or write one yourself.";
            return scrolled(ID, empty(about));
        }
        let n = f.found.counts;
        let which = WHICH.iter().zip([n.all, n.guess, n.checked, n.wrong, n.doubt]).filter(|((id, _), n)| *id != "doubt" || *n > 0 || f.which == "doubt").map(|((id, name), n)| {
            chip(SharedString::from(format!("which-{name}")), format!("{name} {n}"), f.which == *id).on_click(cx.listener(move |this, _, window, cx| {
                this.parts.findings.which = id;
                this.list_findings(window, cx);
            }))
        });
        let view = cx.entity();
        let some = |all: &[Tally], any: &str| std::iter::once((String::new(), any.to_string())).chain(all.iter().map(|t| (if t.id.is_empty() { &t.name } else { &t.id }.clone(), format!("{} · {}{}", t.name, t.n, if t.newest { " · newest" } else { "" })))).collect::<Vec<_>>();
        let named = |now: &str, any: &str, all: &[Tally]| if now.is_empty() { any.to_string() } else { all.iter().find(|t| t.id == now).map_or(now, |t| &t.name).to_string() };
        let program = (f.found.programs.len() > 1 || !f.program.is_empty()).then(|| {
            pick("finding-program", named(&f.program, "Every program", &f.found.programs), some(&f.found.programs, "Every program"), &f.program, &view, |f, value| (f.program, f.build) = (value, String::new()))
        });
        let build = (f.found.builds.len() > 1 || !f.build.is_empty()).then(|| pick("finding-build", named(&f.build, "Every build", &[]), some(&f.found.builds, "Every build"), &f.build, &view, |f, value| f.build = value));
        let kind = pick("finding-kind", named(&f.kind, "Every kind", &[]), some(&f.found.kinds, "Every kind"), &f.kind, &view, |f, value| f.kind = value);
        let top = row().flex_none().flex_wrap().gap_x_3().gap_y_1().pb(px(if Room::now().tight() { 6. } else { 12. })).child(chips().children(which)).child(row().flex_wrap().child(kind).children(program).children(build));
        let list = f.found.list.iter().map(|b| self.finding_line(b, cx));
        let none = f.found.list.is_empty().then(|| small().p_4().text_center().child("None match."));
        let more = (f.found.found > f.found.list.len()).then(|| small().px_3().py_2().child(format!("The first {} of {}. Search to see the others.", f.found.list.len(), f.found.found)));
        let list = aside(&f.find).child(col().id("finding-list").flex_1().min_h_0().overflow_y_scroll().p(px(6.)).gap(px(2.)).children(list).children(none).children(more));
        // Where the list stands above the reader, it has the whole height until one is picked.
        let alone = Room::now().stacked() && f.open.is_none();
        let list = list.when(alone, |d| d.h_full().max_h(relative(1.)).border_b_0());
        studio().child(top).child(split().child(list).children((!alone).then(|| self.finding_view(cx)))).into_any_element()
    }

    fn finding_line(&self, b: &Brief, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = b.id;
        let place = if b.place.is_empty() { &b.program } else { &b.place };
        let about = [b.kind.as_str(), place, if b.old { "older build" } else { "" }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        keyed(entry(SharedString::from(format!("finding-{id}")), self.parts.findings.open.as_ref().is_some_and(|o| o.id == id)))
            .aria_label(b.name.clone())
            .child(row().gap_2().child(dot(color(&b.status, b.doubt))).child(div().flex_1().min_w_0().when(b.old || b.status == "wrong", |d| d.text_color(rgb(DIM))).child(pair(b.name.clone(), about))))
            .on_click(cx.listener(move |this, _, window, cx| this.open_finding(id, window, cx)))
    }

    fn finding_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let side = reader();
        let Some(f) = &self.parts.findings.open else {
            return side.items_center().justify_center().p_6().child(small().text_center().max_w(px(420.)).child("Pick one to read what shows it, and to say whether it is right. Chats go by what you checked first, and stay away from what is wrong."));
        };
        let id = f.id;
        let mark = |name: &'static str, label: &'static str, what: &'static str, cx: &mut Context<Self>| {
            let on = f.status == what && (f.judge == "you" || what == "wrong");
            let b = button(name, label);
            if on { b.primary() } else { b.outline() }.on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                // The second click of two fast ones would take it back.
                if click.click_count() < 2 {
                    this.judge_finding(id, if on { "guess" } else { what }, window, cx)
                }
            }))
        };
        let about = [f.kind.clone(), format!("found by {}", who(&f.by)), ago(f.ts)].join(" · ");
        // The list has all of a narrow page again once this one is closed.
        let back = Room::now().stacked().then(|| {
            Button::new("finding-close").ghost().small().icon(IconName::ArrowLeft).tooltip("Back to the list").accessibility_label("Back to the list").on_click(cx.listener(|this, _, window, cx| this.leave_finding(window, cx)))
        });
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .px_4()
            .py(px(10.))
            .border_b_1()
            .border_color(rgb(LINE))
            .children(back)
            .child(col().flex_1().min_w(px(160.)).child(div().line_clamp(2).font_weight(FontWeight::MEDIUM).child(f.name.clone())).child(small().truncate().child(about)))
            .child(mark("finding-right", "Checked by me", "checked", cx))
            .child(mark("finding-false", "Wrong", "wrong", cx));
        side.child(head).child(self.finding_text(f, cx)).child(self.finding_foot(f, cx))
    }

    fn finding_text(&self, f: &Finding, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = f.id;
        let part = |name: &str| small().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child(name.to_string());
        let (view, about) = (cx.weak_entity(), Place::of(&f.program, &f.build));
        let text = |what: &str, text: &str| {
            let (view, from) = (view.clone(), about.clone());
            let (text, places) = self.goto_linked(text, &about);
            let hint = Self::goto_told(places.clone());
            let go = move |url: &SharedString, _: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |this, cx| this.goto_follow(&places, url, &from, window, cx));
            };
            TextView::markdown(SharedString::from(format!("finding-{what}-{id}")), text).selectable(true).on_link_click(go).link_tooltip(hint)
        };
        let word = |label: &str, value: String, copy: bool| {
            let copy = copy.then(|| Clipboard::new(SharedString::from(format!("copy-{label}-{id}"))).value(value.clone()).tooltip(format!("Copy {}", label.to_lowercase())));
            row().gap_2().min_h(px(24.)).child(small().flex_none().w(px(64.)).child(label.to_string())).child(mono().min_w_0().text_color(rgb(SOFT)).child(value)).children(copy)
        };
        let build = if f.build.is_empty() { "unknown".into() } else { f.build.clone() };
        let place = col()
            // The head has no room for all of a long one.
            .when(f.name.chars().count() > 60, |d| d.child(word("Name", f.name.clone(), true)))
            .child(word("Program", f.program.clone(), false))
            .child(word("Build", build, false))
            .when(!f.rva.is_empty(), |d| d.child(word("Place", f.place.clone(), true)).child(word("Offset", f.rva.clone(), true)))
            .when(!f.seen.is_empty(), |d| d.child(word("Address", f.seen.clone(), true)));
        let hint = match () {
            _ if !f.seen.is_empty() => "The image base is not known, so chats are not given this address. You can add the base with Edit.".to_string(),
            _ if f.old && !f.rva.is_empty() => format!("This is about an older build. In {}, the newest one here, it can be somewhere else.", f.newest),
            _ if f.old => format!("This is about an older build than {}, the newest one here.", f.newest),
            _ => String::new(),
        };
        let doubt = (!f.doubt.is_empty()).then(|| {
            let trust = button("finding-trust", "It is right").outline().on_click(cx.listener(move |this, _, window, cx| this.judge_finding(id, "checked", window, cx)));
            col().flex_none().gap_1().pl_3().border_l_2().border_color(rgb(WAIT)).child(small().text_color(rgb(WAIT)).child(format!("{} says that this is wrong", who(&f.doubter)))).child(text("doubt", &f.doubt)).child(row().child(trust))
        });
        let judged = f.status != "guess";
        let why = match (judged, f.judge == "you") {
            (true, true) => Some(Input::new(&self.parts.findings.why).bg(rgb(INSET)).into_any_element()),
            (true, false) if !f.why.is_empty() => Some(col().flex_none().pl_3().border_l_2().border_color(rgb(color(&f.status, false))).child(text("why", &f.why)).into_any_element()),
            _ => None,
        };
        let from = (!f.from.is_empty()).then(|| tag(format!("From the folder {}", f.from)));
        let others: Vec<_> = f.others.iter().map(|b| self.finding_line(b, cx).into_any_element()).collect();
        // A reason that stands above is not said twice.
        let log: Vec<_> = f.log.iter().map(|l| small().flex_none().line_clamp(3).child(logged(l, l.new != f.why && l.new != f.doubt))).collect();
        col()
            .id(SharedString::from(format!("finding-text-{id}")))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .py_3()
            .gap_2()
            .child(chips().child(tag(state(&f.status, &f.judge)).text_color(rgb(color(&f.status, false)))).children(from))
            .child(text("claim", &f.claim))
            .children(why)
            .children(doubt)
            .children(self.proof_row(id, cx))
            .child(place)
            .children((!hint.is_empty()).then(|| small().flex_none().child(hint)))
            .child(part("What shows it").pt_2())
            .child(if f.proof.is_empty() { small().child("Nothing was given.").into_any_element() } else { text("proof", &f.proof).into_any_element() })
            .when(!others.is_empty(), |d| d.child(part("Others about the same").pt_2()).child(col().flex_none().mx(px(-9.)).children(others)))
            .when(!log.is_empty(), |d| d.child(part("What happened to it").pt_2()).children(log))
    }

    /// A field has its offset in a structure where others have their place.
    fn finding_place(&self, f: &Finding) -> Option<Place> {
        Place::finding(&f.name, &f.program, &f.build, &f.rva, &f.seen).filter(|_| f.kind != "field")
    }

    fn finding_foot(&self, f: &Finding, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = f.id;
        let there = f.said.clone().filter(|s| f.here || self.saved.chats.iter().any(|c| c.id == s.chat));
        row()
            .flex_none()
            .flex_wrap()
            .gap_1()
            .px_3()
            .py(px(8.))
            .border_t_1()
            .border_color(rgb(LINE))
            .children(self.goto_button("finding-goto", self.finding_place(f).into_iter().collect(), "", cx).map(|b| b.ghost()))
            .children(self.finding_place(f).filter(|_| f.status != "wrong").map(|_| self.hand_button(id, cx)))
            .children(self.check_button(f, cx))
            .child(button("finding-ask", "Ask about it").ghost().on_click(cx.listener(|this, _, window, cx| this.ask_about(window, cx))))
            .children(there.map(|said| button("finding-said", "Open the answer").ghost().on_click(cx.listener(move |this, _, window, cx| this.open_said(said.clone(), window, cx)))))
            .child(
                row()
                    .flex_1()
                    .justify_end()
                    .gap_1()
                    .child(button("finding-edit", "Edit").ghost().on_click(cx.listener(|this, _, window, cx| this.write_finding(this.parts.findings.open.clone(), window, cx))))
                    .child(button("finding-drop", "Remove").ghost().on_click(cx.listener(move |this, _, _, cx| this.drop_finding(id, cx)))),
            )
    }

    /// Under an answer that saved some.
    fn findings_row(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.chat()?.messages.get(at)?;
        let saved = saved_in(m.tools.iter().map(|t| (t.title.as_str(), t.said.as_str())));
        let first = *saved.first()?;
        let icon = Icon::empty().path("icons/crosshair.svg").size(px(13.)).text_color(rgb(DIM));
        let show = button(("findings-show", at), "Show").ghost().on_click(cx.listener(move |this, _, window, cx| this.show_finding(Some(first), window, cx)));
        Some(row().gap_1().pt_2().child(icon).child(small().px_1().child(format!("{} saved", many(saved.len())))).child(show).into_any_element())
    }
}

fn many(n: usize) -> String {
    format!("{n} finding{}", if n == 1 { "" } else { "s" })
}

/// What came of an import. One that was known already can be doubted because of the file, too.
fn imported(done: &Value) -> String {
    let n = |key: &str| done[key].as_u64().unwrap_or(0) as usize;
    let more = [(n("wrong"), "marked as doubtful"), (n("known"), "known already"), (n("bad"), "left out, because something in them is missing")];
    let more: String = more.into_iter().filter(|(n, _)| *n > 0).map(|(n, what)| format!(", {n} {what}")).collect();
    format!("{} added as guesses{more}.", many(n("added")))
}

/// Something that happened to a finding, in a line, with its reason if that is wanted.
fn logged(l: &Logged, reason: bool) -> String {
    let by = who(&l.by);
    let what = match l.what.as_str() {
        "checked" if by == "you" => "you checked it".to_string(),
        "checked" => format!("{by} checked it, and it holds"),
        "wrong" => format!("{by} marked it as wrong"),
        "guess" => format!("{by} took that back"),
        "kept" => format!("{by} kept it from an answer"),
        "doubted" => format!("{by} said that it is wrong"),
        "changed" => format!("{by} changed it. Before: {}", l.old.split_whitespace().collect::<Vec<_>>().join(" ")),
        "imported" => "imported from a file".into(),
        check::REFUSED => format!("{by} {}, so no other model is asked", check::REFUSED),
        // What a check came to, which has its own words.
        other => format!("{by} {other}"),
    };
    let why = if l.what == "changed" || l.new.is_empty() || !reason { String::new() } else { format!(": {}", l.new) };
    format!("{} · {what}{why}", ago(l.ts))
}

#[cfg(test)]
mod tests {
    use super::{KINDS, LONGEST, Logged, imported, logged, saved_in, state, writer};

    #[test]
    fn an_import_says_what_came_of_it() {
        let said = |added: u8, wrong: u8, known: u8, bad: u8| imported(&serde_json::json!({ "added": added, "wrong": wrong, "known": known, "bad": bad }));
        assert_eq!(said(12, 3, 2, 0), "12 findings added as guesses, 3 marked as doubtful, 2 known already.");
        assert_eq!([said(0, 1, 1, 0), said(1, 0, 0, 0)], ["0 findings added as guesses, 1 marked as doubtful, 1 known already.", "1 finding added as guesses."]);
    }

    #[test]
    fn an_answer_knows_what_it_saved() {
        let steps = [("finding_save", "Saved as finding:12. It is a guess"), ("finding_save", "Updated as finding:12."), ("finding_save", "Say what shows it"), ("read a.txt", "Saved as finding:9"), ("finding_save", "Saved as finding:13."), ("finding_save", "That is known already: [finding:3]"), ("finding_save demo.exe", "Saved as finding:14."), ("finding_save", "Saved as finding:")];
        assert_eq!(saved_in(steps.into_iter()), [12, 13, 14]);
    }

    #[test]
    fn a_finding_names_the_model_that_wrote_it() {
        assert_eq!([writer("maker/one", ""), writer("maker/one", "maker/one"), writer("maker/one", "one")], ["maker/one"; 3]);
        assert_eq!(writer("seller/maker/one", "maker/one"), "seller/maker/one");
        assert_eq!([writer("maker/one", "two"), writer("maker/one", "other/two")], ["two", "other/two"]);
    }

    #[test]
    fn the_kinds_are_those_of_the_book() {
        let line = include_str!("findings.mjs").lines().find(|l| l.starts_with("export const KINDS")).unwrap();
        assert_eq!(line.matches('"').count() / 2, KINDS.len());
        assert!(KINDS.iter().all(|k| line.contains(&format!("\"{k}\""))));
    }

    #[test]
    fn a_reason_may_be_as_long_as_the_book_has_it() {
        assert!(include_str!("findings.mjs").contains(&format!("why: {LONGEST} }};")));
    }

    #[test]
    fn who_said_what_reads_well() {
        assert_eq!([state("checked", "you"), state("checked", "a/two"), state("wrong", "you"), state("guess", "")], ["Checked by you", "Checked by two", "Wrong", "A guess"]);
        let l = |by: &str, what: &str, new: &str| logged(&Logged { by: by.into(), what: what.into(), old: "old".into(), new: new.into(), ts: u64::MAX }, true);
        assert_eq!(l("a/two", "doubted", "no caller"), "just now · two said that it is wrong: no caller");
        assert_eq!(l("you", "changed", "new"), "just now · you changed it. Before: old");
        assert_eq!(l("a/two", "could not tell", "not open"), "just now · two could not tell: not open");
    }
}
