//! What an answer knew from before: the old answers, notes and findings that came along with a message, or that the model
//! looked up. The person sees them, and says what is out of date. `knew.mjs` keeps that, and tells the chats that were told.

mod told;
mod view;

pub use told::{Record, count, records};

use crate::dialog::put_back;
use crate::features::{BARE, Feature, Phone};
use crate::history::{Said, ago};
use crate::phone::Back;
use crate::{Page, Luma};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use told::known;

pub const FEATURE: Feature = Feature {
    id: "knew",
    under_answer: Some(Luma::knew_line),
    answer_menu: Some(Luma::knew_rows),
    dialog: Some((Luma::knew_dialog, |this| this.parts.knew.put_aside())),
    phone: Some(Phone { told: |_, _| Value::Null, act: Luma::knew_from_phone }),
    ..BARE
};

/// The most letters of a sentence.
const LONGEST: usize = 500;
/// After so many days the day alone says too little.
const LONG_AGO: u64 = 300 * 24 * 60 * 60 * 1000;
const NOT_RUNNING: &str = "The history is not running, so nothing can be changed here.";

#[derive(Default)]
pub struct Knew {
    open: Option<Sheet>,
    /// Those that were closed with a sentence that is not saved.
    left: Vec<Sheet>,
}

impl Knew {
    fn put_aside(&mut self) {
        self.left.extend(self.open.take());
    }
}

/// The dialog: what one answer of a chat knew, or all that is struck in a folder.
struct Sheet {
    folder: String,
    /// The chat's name in the history, or nothing for all of a folder.
    chat: String,
    /// It works in a swarm, so no message of the person's follows.
    agent: bool,
    own: Vec<Record>,
    earlier: Vec<Record>,
    /// As the history has them now, by their names.
    things: HashMap<String, Thing>,
    /// It gave its answer, or cannot give one.
    read: bool,
    /// Those that show all of their text.
    whole: HashSet<String>,
    edit: Option<Edit>,
    /// What went wrong with which one.
    wrong: Option<(String, String)>,
}

struct Edit {
    id: String,
    input: Entity<InputState>,
    _typing: Subscription,
}

impl Sheet {
    fn typed(&self, cx: &App) -> bool {
        self.edit.as_ref().is_some_and(|e| !e.input.read(cx).value().trim().is_empty())
    }

    fn ids(&self) -> Vec<&str> {
        self.own.iter().chain(&self.earlier).map(|r| r.id.as_str()).collect()
    }
}

/// One as the history has it now.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Thing {
    #[serde(rename = "ref")]
    id: String,
    kind: String,
    title: String,
    model: Option<String>,
    when: u64,
    /// How a finding stands.
    state: String,
    said: Option<Said>,
    path: String,
    /// The program that an old chat is from.
    place: String,
    finding: Option<u64>,
    struck: Option<Struck>,
    /// The chat was told not to rely on it, and that is taken back.
    warned: bool,
    gone: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Struck {
    /// What is true now. Without words it is never to be used.
    now: String,
    ts: u64,
    /// The chat was told.
    heard: bool,
}

/// When something was. A day of last year would read like one of this year.
fn when(at: u64, now: u64) -> String {
    if now.saturating_sub(at) > LONG_AGO { ago(at) } else { crate::board::wait::clock(at, now) }
}

impl Thing {
    /// What it is, who said it, and when. The model stands apart, for its color.
    fn about(&self, now: u64) -> (String, Option<String>, String) {
        let kind = match (self.kind.as_str(), self.state.as_str()) {
            ("note", _) => "Vault note".into(),
            ("old", _) if !self.place.is_empty() => format!("Old chat from {}", self.place),
            ("old", _) => "Old chat".into(),
            ("finding", "checked") => "Finding, checked".into(),
            ("finding", "wrong") => "Finding, wrong".into(),
            ("finding", _) => "Finding, a guess".into(),
            _ => "Answer".into(),
        };
        let day = if self.when == 0 { String::new() } else { when(self.when, now) };
        (kind, self.model.clone().filter(|m| !m.is_empty()), if self.kind == "note" && !day.is_empty() { format!("changed {day}") } else { day })
    }

    /// What stands in place of its text once it is struck.
    fn became(&self, now: u64) -> Option<String> {
        let s = self.struck.as_ref()?;
        let (since, finding) = (if now.saturating_sub(s.ts) > LONG_AGO { String::new() } else { format!(" since {}", when(s.ts, now)) }, self.kind == "finding");
        Some(match s.now.is_empty() {
            _ if finding && s.now.is_empty() => format!("You called it wrong{since}."),
            _ if finding => format!("Wrong{since}:"),
            true => format!("Not used{since}."),
            false => format!("Out of date{since}. Models get this instead:"),
        })
    }
}

impl Luma {
    fn knew_ask(&mut self, ask: Value, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Value, String>, &mut Window, &mut Context<Self>) + 'static) {
        let Some(answer) = self.history.ask(ask) else { return then(self, Err(NOT_RUNNING.into()), window, cx) };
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

    /// What the message at this place knew, and then what those before it did.
    fn knew_of(&self, chat: &str, at: usize) -> Option<(Vec<Record>, Vec<Record>)> {
        let chat = self.chats.iter().find(|c| c.known.id == chat)?;
        let agent = !chat.known.swarm.is_empty();
        let own = known(chat.messages.get(at)?, agent);
        let mut earlier: Vec<Record> = vec![];
        for one in chat.messages[..at].iter().flat_map(|m| known(m, agent)) {
            if !own.iter().chain(&earlier).any(|r| r.id == one.id) {
                earlier.push(one);
            }
        }
        Some((own, earlier))
    }

    fn knew_open(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((folder, chat, agent)) = self.chat().map(|c| (c.known.project.clone(), c.known.called().to_string(), !c.known.swarm.is_empty())) else { return };
        let Some((own, earlier)) = self.knew_of(&self.current, at) else { return };
        self.knew_show(Sheet { folder, chat, agent, own, earlier, things: HashMap::new(), read: false, whole: HashSet::new(), edit: None, wrong: None }, window, cx);
    }

    /// All that is struck in the open folder.
    pub fn knew_struck(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.saved.project.clone() else { return };
        self.knew_show(Sheet { folder, chat: String::new(), agent: false, own: vec![], earlier: vec![], things: HashMap::new(), read: false, whole: HashSet::new(), edit: None, wrong: None }, window, cx);
    }

    fn knew_show(&mut self, mut sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        let (folder, chat) = (sheet.folder.clone(), sheet.chat.clone());
        let before = put_back(&mut self.parts.knew.left, |s| s.typed(cx), |s| s.chat == chat && s.folder == folder);
        sheet.edit = before.and_then(|s| s.edit).filter(|e| chat.is_empty() || sheet.ids().contains(&e.id.as_str()));
        let ask = if chat.is_empty() { json!({ "op": "knew_all", "cwd": folder }) } else { json!({ "op": "knew_look", "cwd": folder, "chat": chat, "refs": sheet.ids() }) };
        self.parts.knew.open = Some(sheet);
        self.knew_ask(ask, window, cx, move |this, said, _, _| {
            let Some(sheet) = this.parts.knew.open.as_mut().filter(|s| s.chat == chat && s.folder == folder) else { return };
            sheet.read = true;
            match said.map(serde_json::from_value::<Vec<Thing>>) {
                Ok(Ok(all)) => {
                    if chat.is_empty() {
                        sheet.own = all.iter().map(|t| Record { id: t.id.clone(), head: t.title.clone(), text: String::new(), found: false }).collect();
                    }
                    sheet.things = all.into_iter().map(|t| (t.id.clone(), t)).collect();
                }
                Ok(Err(why)) => sheet.wrong = Some((String::new(), why.to_string())),
                Err(why) => sheet.wrong = Some((String::new(), why)),
            }
        });
        cx.notify();
    }

    /// Opens the field for what is true now, with what the person said before.
    fn knew_edit(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.parts.knew.open else { return };
        let had = sheet.things.get(&id).and_then(|t| t.struck.as_ref()).map(|s| s.now.clone()).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("One sentence").default_value(had));
        let _typing = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.knew_save(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        (sheet.edit, sheet.wrong) = (Some(Edit { id, input, _typing }), None);
        cx.notify();
    }

    fn knew_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.parts.knew.open.as_ref().and_then(|s| s.edit.as_ref()) else { return };
        let (id, words) = (edit.id.clone(), edit.input.read(cx).value().trim().to_string());
        if !words.is_empty() {
            self.knew_strike(id, Some(words), window, cx);
        }
    }

    /// `now` is what is true in its place, without words it is never to be used, and with nothing it may be used again.
    fn knew_strike(&mut self, id: String, now: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.parts.knew.open else { return };
        sheet.wrong = None;
        let (folder, chat) = (sheet.folder.clone(), sheet.chat.clone());
        let ask = json!({ "op": "knew_strike", "cwd": folder, "chat": chat, "ref": id, "now": now });
        self.knew_ask(ask, window, cx, move |this, said, _, cx| {
            if said.is_ok() && this.history.on {
                this.list_turns(cx);
            }
            let Some(sheet) = this.parts.knew.open.as_mut().filter(|s| s.chat == chat && s.folder == folder) else { return };
            match said.and_then(|v| serde_json::from_value::<Thing>(v).map_err(|e| e.to_string())) {
                Ok(thing) => {
                    sheet.edit.take_if(|e| e.id == id);
                    sheet.things.insert(id, thing);
                }
                Err(why) => sheet.wrong = Some((id, why)),
            }
        });
    }

    /// Goes to where it is, in its own folder.
    fn knew_go(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((folder, thing)) = self.parts.knew.open.as_ref().and_then(|s| Some((s.folder.clone(), s.things.get(id)?.clone()))) else { return };
        self.close_dialogs(cx);
        self.in_folder(&folder, window, cx, move |this, window, cx| {
            if let Some(said) = thing.said.clone() {
                this.open_said(said, window, cx);
            } else if thing.finding.is_some() {
                this.show_finding(thing.finding, window, cx);
            } else {
                this.go(Page::Vault, window, cx);
                this.show_doc(thing.path.clone(), window, cx);
            }
        });
    }

    /// `list` gives what an answer knew, and `strike` strikes one of these. Nothing else can be struck from there.
    fn knew_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let at = with["at"].as_u64().unwrap_or_default() as usize;
        let found = with["chat"].as_str().and_then(|id| Some((self.chats.iter().find(|c| c.known.id == id)?.known.clone(), self.knew_of(id, at)?)));
        let Some((chat, (own, earlier))) = found else { return back.no("The PC has put this chat away. Open it again from the list.") };
        let (folder, name, agent) = (chat.project.clone(), chat.called().to_string(), !chat.swarm.is_empty());
        let own_many = own.len();
        let all: Vec<_> = own.into_iter().chain(earlier).collect();
        let row = move |r: &Record, t: &Thing, own: bool| view::told(r, t, own, agent);
        match what {
            "list" => {
                let ids: Vec<_> = all.iter().map(|r| r.id.clone()).collect();
                self.knew_ask(json!({ "op": "knew_look", "cwd": folder, "chat": name, "refs": ids }), window, cx, move |_, said, _, _| {
                    back.give(said.and_then(|v| serde_json::from_value::<Vec<Thing>>(v).map_err(|e| e.to_string())).map(|things| {
                        let rows = all.iter().enumerate().filter_map(|(i, r)| Some(row(r, things.iter().find(|t| t.id == r.id)?, i < own_many)));
                        json!({ "all": rows.collect::<Vec<_>>() })
                    }));
                });
            }
            "strike" => {
                let Some((i, record)) = all.into_iter().enumerate().find(|(_, r)| with["ref"] == r.id.as_str()) else { return back.no("This is not in the list any more. Open it again.") };
                let ask = json!({ "op": "knew_strike", "cwd": folder, "chat": name, "ref": record.id, "now": with["now"].as_str() });
                self.knew_ask(ask, window, cx, move |_, said, _, _| {
                    back.give(said.and_then(|v| serde_json::from_value::<Thing>(v).map_err(|e| e.to_string())).map(|t| row(&record, &t, i < own_many)));
                });
            }
            _ => back.no("Luma does not know this. Load the page again."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LONG_AGO, Struck, Thing};

    #[test]
    fn a_thing_says_what_it_is_and_what_became_of_it() {
        let now = LONG_AGO * 3;
        let thing = |kind: &str, struck: Option<&str>, ts| Thing { kind: kind.into(), struck: struck.map(|s| Struck { now: s.into(), ts, heard: false }), ..Default::default() };
        let old = |kind, struck| thing(kind, struck, 1).became(now);
        assert_eq!(old("turn", None), None);
        assert_eq!([old("turn", Some("x")), old("turn", Some("")), old("finding", Some("x"))].map(Option::unwrap), ["Out of date. Models get this instead:", "Not used.", "Wrong:"]);
        assert!(thing("turn", Some(""), now - 60_000).became(now).unwrap().starts_with("Not used since "));
        let note = Thing { kind: "note".into(), when: 1, ..Default::default() }.about(now);
        assert!(note.0 == "Vault note" && note.1.is_none() && note.2.starts_with("changed ") && note.2.ends_with("d ago"));
        let old = Thing { kind: "old".into(), place: "Codex".into(), model: Some("gpt".into()), ..Default::default() }.about(now);
        assert_eq!(old, ("Old chat from Codex".to_string(), Some("gpt".to_string()), String::new()));
    }
}
