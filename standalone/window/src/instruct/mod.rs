//! What the person tells every model, and some models alone: Settings, Instructions. `instruct.mjs` is the part that OMP runs.
//! It reads the file with each message, so nothing has to start anew.

use crate::Luma;
use crate::features::{BARE, Feature};
use crate::keep::Kept;
use crate::look::*;
use crate::omp::plain;
use crate::quick::secret;
use crate::saved::Known;
use crate::settings::{Part, entry_line, opening};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};

pub const SCRIPT: &[u8] = include_bytes!("instruct.mjs");

pub const FEATURE: Feature = Feature {
    id: "instruct",
    deeds: &[("instructions", "Instructions for models", "", |this, window, cx| this.open_settings(Part::Instruct, window, cx))],
    settings: Some(("Instructions", |this, cx| Some(this.instruct_page(cx).into_any_element()))),
    ..BARE
};

/// How much of a text a model gets. The same in `instruct.mjs`.
const MOST: usize = 16_000;
/// Lines to begin with. A click puts one in, and another takes it out.
const STARTS: [(&str, &str); 5] = [
    ("Short answers", "Keep answers short, with the result first."),
    ("Plain words", "Use plain words, and explain a technical term when you first use it."),
    ("Ask, don't guess", "If something important is unclear, ask me before you go on."),
    ("Say what is unsure", "Say plainly what you did not check or are not sure of."),
    ("Only what I asked", "Change only what I asked for, and leave everything else as it is."),
];

/// A text and the models that get it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Group {
    /// Each as "provider/model", as it was picked. Only the name counts.
    models: Vec<String>,
    text: String,
}

impl Group {
    fn has(&self, model: &str) -> bool {
        self.models.iter().any(|m| bare(m) == bare(model))
    }

    /// Ticks these models, or takes them out if all of them are ticked.
    fn turn(&mut self, models: &[String]) {
        if models.iter().all(|m| self.has(m)) {
            self.models.retain(|had| !models.iter().any(|m| bare(m) == bare(had)));
        } else {
            for model in models {
                if !self.has(model) {
                    self.models.push(model.clone());
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// For every model.
    all: String,
    some: Vec<Group>,
    /// Helpers and the agents of swarms get them too.
    helpers: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Self { all: String::new(), some: vec![], helpers: true }
    }
}

/// A box to write in. The number of a text for some models stays while the window is open; 0 is the one for all.
struct Field {
    id: usize,
    text: Entity<TextareaState>,
    _typed: Subscription,
}

pub struct Instruct {
    kept: Kept<Saved>,
    all: Field,
    /// One for each of `some`, in the same order.
    own: Vec<Field>,
    /// The text whose list of models is open.
    picks: Option<usize>,
    find: Entity<InputState>,
    _found: Subscription,
}

impl Instruct {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let kept = Kept::<Saved>::load(FEATURE.id);
        let all = write_in(0, &kept.now.all, window, cx);
        let own = kept.now.some.iter().enumerate().map(|(i, one)| write_in(i + 1, &one.text, window, cx)).collect();
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find a model…"));
        let _found = cx.subscribe(&find, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self { kept, all, own, picks: None, find, _found }
    }
}

fn write_in(id: usize, text: &str, window: &mut Window, cx: &mut Context<Luma>) -> Field {
    let (hint, least) = if id > 0 { ("Only the models you tick get this. It counts more than the words above.", 3) } else { ("For example: Answer in German. I am new to programming, so explain what you do.", 6) };
    let state = cx.new(|cx| TextareaState::new(window, cx).placeholder(hint).auto_grow(least, 16).default_value(text.to_string()));
    let _typed = cx.subscribe_in(&state, window, move |this, state, event: &InputEvent, window, cx| {
        if matches!(event, InputEvent::Change) {
            let text = state.read(cx).value().to_string();
            this.instruct_set(id, text, window, cx);
        }
    });
    Field { id, text: state, _typed }
}

/// A model by its name alone: it is the same one on every account.
fn bare(model: &str) -> String {
    model.rsplit('/').next().unwrap_or(model).to_lowercase()
}

/// The models of each account that fit what is typed. One that several accounts have stands with the first of them.
fn offered(accounts: Vec<(String, Vec<String>)>, typed: &str) -> Vec<(String, Vec<String>)> {
    // "haiku 4.5" also finds "claude-haiku-4-5".
    let even = |text: &str| text.to_lowercase().replace('.', "-");
    let typed = even(typed);
    let mut had = std::collections::HashSet::new();
    let fits = |label: &str, model: &str| typed.split_whitespace().all(|word| even(&bare(model)).contains(word) || even(label).contains(word));
    let all = accounts.into_iter().map(|(label, models)| {
        let models = models.into_iter().filter(|m| had.insert(bare(m))).filter(|m| fits(&label, m)).collect();
        (label, models)
    });
    all.filter(|(_, models): &(String, Vec<String>)| !models.is_empty()).collect()
}

/// The text with this line at its end, or without it if it has it.
fn turned(text: &str, line: &str) -> String {
    if text.lines().any(|l| l.trim() == line) {
        return text.lines().filter(|l| l.trim() != line).collect::<Vec<_>>().join("\n");
    }
    let text = text.trim_end();
    if text.is_empty() { line.into() } else { format!("{text}\n{line}") }
}

/// What the person should know about a text, and whether something is wrong with it.
fn about(text: &str) -> Option<(String, bool)> {
    // Counted as the script does.
    let long = text.trim().encode_utf16().count();
    match long {
        0 => None,
        _ if secret(text) => Some(("This looks like it has a key or a password in it. It goes to the makers of the models.".into(), true)),
        _ if long > MOST => Some((format!("Too long. Models get only the first {} of {} characters.", crate::notes::thousands(MOST), crate::notes::thousands(long)), true)),
        _ => Some((format!("About {} tokens with each message. Saved.", crate::notes::thousands(long.div_ceil(4))), false)),
    }
}

/// What the script is told about a chat: whether the person talks there, or a model hands something out, or Luma itself
/// asks for something that it has to be able to read.
pub fn for_chat(chat: &Known, alone: bool) -> &'static str {
    match chat {
        _ if alone || chat.bare => "0",
        _ if !chat.swarm.is_empty() || chat.origin == crate::many::ID => "agent",
        _ => "1",
    }
}

impl Luma {
    /// Where a text for some models is now.
    fn instruct_at(&self, id: usize) -> Option<usize> {
        self.parts.instruct.own.iter().position(|f| f.id == id)
    }

    /// Keeps what was written in a box.
    fn instruct_set(&mut self, id: usize, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.instruct_at(id);
        let now = &mut self.parts.instruct.kept.now;
        match at {
            _ if id == 0 => now.all = text,
            Some(at) => now.some[at].text = text,
            None => return,
        }
        self.instruct_save(window, cx);
    }

    fn instruct_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.parts.instruct.kept.save() {
            self.fail(why, window, cx);
        }
        cx.notify();
    }

    /// A new text for these models. Without any, the list to tick them in is open.
    fn instruct_new(&mut self, models: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let id = self.parts.instruct.own.iter().map(|f| f.id).max().unwrap_or(0) + 1;
        let field = write_in(id, "", window, cx);
        let none = models.is_empty();
        // Right under the button, and not below what is already there, where it may be out of sight.
        self.parts.instruct.kept.now.some.insert(0, Group { models, text: String::new() });
        self.parts.instruct.own.insert(0, field);
        self.instruct_save(window, cx);
        if none {
            self.instruct_picks(Some(id), window, cx);
        }
        id
    }

    /// Opens the page at the words for this model alone, or at others that it gets, with a new box if it has none.
    pub fn instruct_for(&mut self, model: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(Part::Instruct, window, cx);
        self.instruct_picks(None, window, cx);
        let some = &self.parts.instruct.kept.now.some;
        let at = some.iter().position(|g| g.models.len() == 1 && g.has(&model)).or_else(|| some.iter().position(|g| g.has(&model)));
        let id = match at {
            Some(at) => {
                // First in the list, where the person sees it.
                let parts = &mut self.parts.instruct;
                parts.kept.now.some[..=at].rotate_right(1);
                parts.own[..=at].rotate_right(1);
                parts.own[0].id
            }
            None => self.instruct_new(vec![model], window, cx),
        };
        if let Some(at) = self.instruct_at(id) {
            self.parts.instruct.own[at].text.clone().update(cx, |text, cx| text.focus(window, cx));
        }
    }

    /// Opens the list of models of this text, or closes it.
    fn instruct_picks(&mut self, id: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.instruct.picks = id;
        self.parts.instruct.find.clone().update(cx, |find, cx| {
            find.set_value("", window, cx);
            if id.is_some() {
                find.focus(window, cx);
            }
        });
        cx.notify();
    }

    fn instruct_turn(&mut self, id: usize, models: &[String], window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = self.instruct_at(id) {
            self.parts.instruct.kept.now.some[at].turn(models);
            self.instruct_save(window, cx);
        }
    }

    fn instruct_drop(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.instruct_at(id) else { return };
        let parts = &mut self.parts.instruct;
        parts.kept.now.some.remove(at);
        parts.own.remove(at);
        parts.picks = parts.picks.filter(|open| *open != id);
        self.instruct_save(window, cx);
    }

    fn instruct_page(&self, cx: &mut Context<Self>) -> Div {
        let parts = &self.parts.instruct;
        let text = parts.all.text.read(cx).value().to_string();
        let starts = STARTS.iter().enumerate().map(|(i, (name, line))| {
            let on = text.lines().any(|l| l.trim() == *line);
            chip(("instruct-start", i), *name, on).on_click(cx.listener(move |this, _, window, cx| {
                let state = this.parts.instruct.all.text.clone();
                let new = turned(&state.read(cx).value(), line);
                state.update(cx, |state, cx| state.set_value(new.clone(), window, cx));
                this.instruct_set(0, new, window, cx);
            }))
        });
        let note = |text: &str| about(text).map(|(words, bad)| small().when(bad, |d| d.text_color(rgb(BAD))).child(words));
        let paper = |field: &Field, label: String| Textarea::new(&field.text).aria_label(label).bg(rgb(INSET));
        let all = col().gap(px(8.)).pb(px(18.)).child(div().font_weight(FontWeight::MEDIUM).child("For every model")).child(paper(&parts.all, "Instructions for every model".into())).child(chips().children(starts)).children(note(&text));
        let own: Vec<_> = parts.own.iter().zip(&parts.kept.now.some).map(|(field, group)| {
            let (id, open) = (field.id, parts.picks == Some(field.id));
            let text = field.text.read(cx).value().to_string();
            let names: Vec<String> = group.models.iter().map(|m| short(m)).collect();
            let whose = if names.is_empty() { "no model".to_string() } else { names.join(", ") };
            let empty = text.trim().is_empty();
            let out = button(("instruct-drop", id), "Remove").ghost().accessibility_label(format!("Remove the instructions for {whose}")).on_click(cx.listener(move |this, _, window, cx| {
                if empty {
                    return this.instruct_drop(id, window, cx);
                }
                this.confirm("Remove these instructions?", "What you wrote for these models is deleted.", "Remove", move |this, window, cx| this.instruct_drop(id, window, cx), cx);
            }));
            let pick = button(("instruct-pick", id), if open { "Done" } else { "Choose models" }).outline().on_click(cx.listener(move |this, _, window, cx| this.instruct_picks((!open).then_some(id), window, cx)));
            let chosen = group.models.iter().zip(&names).map(|(model, name)| row().gap(px(6.)).child(dot(maker(model))).child(div().font_weight(FontWeight::MEDIUM).child(name.clone())));
            let chosen = div().flex().flex_wrap().gap_x(px(14.)).gap_y(px(4.)).children(chosen).when(names.is_empty(), |d| d.child(small().text_color(rgb(BAD)).child("No model gets this yet. Tick one or more.")));
            let head = labeled(col().child(chosen), row().gap_1().child(pick).child(out));
            let list = open.then(|| self.instruct_list(id, group, cx));
            col().gap(px(8.)).py(px(14.)).border_t_1().border_color(rgb(LINE)).child(head).children(list).child(paper(field, format!("Instructions for {whose}"))).children(note(&text))
        }).collect();
        let add = button("instruct-add", "+ Add instructions").outline().on_click(cx.listener(|this, _, window, cx| {
            this.instruct_new(vec![], window, cx);
        }));
        let helpers = Switch::new("instruct-helpers").checked(parts.kept.now.helpers).on_click(cx.listener(|this, on: &bool, window, cx| {
            this.parts.instruct.kept.now.helpers = *on;
            this.instruct_save(window, cx);
        }));
        let notes = button("instruct-notes", "Open Notes").outline().on_click(cx.listener(|this, _, window, cx| this.go(crate::Page::Notes, window, cx)));
        col()
            .child(opening("Instructions", "What models always know and do, without you saying it again. Some call this a system prompt. It counts from your next message, also in chats that are open."))
            .child(all)
            .child(heading("For some models", "Write it once and tick the models that get it, on top of the words for every model.", add))
            .children(own)
            .child(entry_line("Helpers and swarms too", "Helpers of a chat and the agents of swarms get these words as well. With this off, only the chats you write in do.", helpers))
            .child(entry_line("Rules for some tasks only", "A note can count for coding, writing or debugging alone.", notes))
    }

    /// The models to tick for a text, account by account.
    fn instruct_list(&self, id: usize, group: &Group, cx: &mut Context<Self>) -> Div {
        let find = &self.parts.instruct.find;
        let snapshot = &self.state.snapshot;
        let accounts = snapshot.accounts().into_iter().map(|a| {
            let models = snapshot.models(&a.provider, &a.profile).iter().map(|m| format!("{}/{}", a.provider, m.id)).collect();
            // Without the number of its models, for some may stand with another account.
            (a.label.rsplit_once(" (").map_or(a.label.clone(), |l| l.0.to_string()), models)
        });
        let all = offered(accounts.collect(), &find.read(cx).value());
        let none = all.is_empty().then(|| say("No model fits."));
        let lists: Vec<_> = all.into_iter().enumerate().map(|(i, (label, models))| {
            let full = models.iter().all(|m| group.has(m));
            let chosen = models.iter().map(|model| {
                let one = [model.clone()];
                chip(SharedString::from(format!("instruct-{id}-{model}")), short(model), group.has(model)).on_click(cx.listener(move |this, _, window, cx| this.instruct_turn(id, &one, window, cx)))
            });
            let chosen = chips().children(chosen.collect::<Vec<_>>());
            let whole = button(("instruct-whole", i), if full { "None" } else { "All" }).ghost().accessibility_label(format!("{} of {label}", if full { "None" } else { "All" }));
            let whole = whole.on_click(cx.listener(move |this, _, window, cx| this.instruct_turn(id, &models, window, cx)));
            col().gap(px(4.)).child(row().gap_1().child(small().child(label)).child(whole)).child(chosen)
        }).collect();
        let list = div().id("instruct-models").max_h(px(300.)).overflow_y_scroll().child(col().gap(px(10.)).children(lists).children(none));
        panel().p_3().child(col().gap(px(10.)).child(Input::new(find).aria_label("Find a model")).child(list))
    }
}

/// What a model is called on the page.
fn short(model: &str) -> String {
    plain(model.rsplit('/').next().unwrap_or(model)).to_string()
}

#[cfg(test)]
mod tests {
    use super::{Group, MOST, Saved, about, bare, for_chat, offered, turned};
    use crate::saved::Known;

    #[test]
    fn a_line_goes_in_and_out() {
        assert_eq!(turned("", "Be short."), "Be short.");
        assert_eq!(turned("Mine.\n", "Be short."), "Mine.\nBe short.");
        assert_eq!(turned("Mine.\nBe short.\nMore.", "Be short."), "Mine.\nMore.");
    }

    #[test]
    fn a_model_is_the_same_on_every_account() {
        assert_eq!(bare("openrouter/anthropic/Claude-X"), bare("anthropic/claude-x"));
    }

    #[test]
    fn models_are_ticked_alone_and_by_account() {
        let [one, two, again] = ["a/one", "a/two", "b/One"].map(String::from);
        let mut group = Group::default();
        group.turn(std::slice::from_ref(&one));
        group.turn(&[one.clone(), two.clone()]);
        assert_eq!(group.models, [one.clone(), two.clone()]);
        // The same model on another account is the same tick.
        group.turn(std::slice::from_ref(&again));
        assert_eq!(group.models, [two.clone()]);
        group.turn(std::slice::from_ref(&two));
        assert!(group.models.is_empty());
        let all = || vec![("Plan".to_string(), vec![one.clone(), two.clone()]), ("Key".to_string(), vec![again.clone(), "b/three".into()])];
        assert_eq!(offered(all(), ""), [("Plan".to_string(), vec![one.clone(), two.clone()]), ("Key".to_string(), vec!["b/three".to_string()])]);
        assert_eq!(offered(all(), "KEY th"), [("Key".to_string(), vec!["b/three".to_string()])]);
        assert!(offered(all(), "four").is_empty());
        assert_eq!(offered(vec![("Claude".into(), vec!["a/claude-haiku-4-5".into()])], "haiku 4.5").len(), 1);
    }

    #[test]
    fn what_is_too_long_or_a_key_is_said() {
        assert!(about(" \n").is_none());
        assert_eq!(about("Be short."), Some(("About 3 tokens with each message. Saved.".into(), false)));
        assert!(about(&"word ".repeat(4000)).is_some_and(|a| a.1 && a.0.contains("16,000")));
        assert!(about(&format!("My key is {}{}", "ghp_", "a1B2".repeat(9))).is_some_and(|a| a.1));
        assert!(include_str!("instruct.mjs").contains(&format!("MOST = {MOST};")));
    }

    #[test]
    fn a_small_helper_of_luma_gets_none() {
        let chat = Known::default();
        assert_eq!([for_chat(&chat, false), for_chat(&chat, true)], ["1", "0"]);
        assert_eq!(for_chat(&Known { bare: true, hidden: true, ..chat.clone() }, false), "0");
        assert_eq!(for_chat(&Known { swarm: "team-1/2".into(), ..chat.clone() }, false), "agent");
        // A job is the person's own message at another time.
        assert_eq!(for_chat(&Known { hidden: true, origin: crate::jobs::ID.into(), ..chat }, false), "1");
    }

    #[test]
    fn who_never_chose_gets_them_for_helpers_too() {
        assert!(serde_json::from_str::<Saved>(r#"{"all":"x"}"#).unwrap().helpers);
    }
}
