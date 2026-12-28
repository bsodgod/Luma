//! The notes given to chats and agents: the list, the reader, and the editor.

mod told;

use crate::Luma;
use crate::hub::only;
use crate::look::*;
use crate::menu::{Aim, Rows, aimed};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::text::TextView;
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;

/// What a chat or a worker gets of all the notes together.
const BUDGET: usize = 24_000;
/// What the backend accepts, counted like it counts.
const MOST_TITLE: usize = 80;
const MOST_TEXT: usize = 64_000;
const SCOPES: [(&str, &str); 7] = [("global", "Global (all)"), ("coding", "coding"), ("debugging", "debugging"), ("reversing", "reversing"), ("frontend", "frontend"), ("architecture", "architecture"), ("writing", "writing")];

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub title: String,
    pub scope: String,
    pub content: String,
    pub enabled: bool,
    pub updated_at: String,
}

/// What this page remembers.
pub struct Notes {
    filter: Entity<InputState>,
    selected: Option<String>,
    draft: Option<Draft>,
    /// Switches clicked that the state does not show yet.
    switched: HashMap<String, bool>,
    _typing: Subscription,
}

struct Draft {
    /// None for a note that is not made yet.
    id: Option<String>,
    title: Entity<InputState>,
    text: Entity<TextareaState>,
    scope: String,
    was: (String, String, String),
    saving: bool,
    _typing: [Subscription; 2],
}

impl Draft {
    fn now(&self, cx: &App) -> (String, String, String) {
        (self.title.read(cx).value().to_string(), self.text.read(cx).value().to_string(), self.scope.clone())
    }
}

impl Notes {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter notes…"));
        let _typing = cx.subscribe(&filter, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() });
        Self { filter, selected: None, draft: None, switched: HashMap::new(), _typing }
    }

    /// Closes the dialog of this page.
    pub fn close_form(&mut self) {}

    /// There is text that is not saved.
    pub fn unsaved(&self, cx: &App) -> bool {
        self.draft.as_ref().is_some_and(|d| d.now(cx) != d.was)
    }
}

/// The length the backend and the workers see: they count like JavaScript does.
fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// What a note takes of the budget: its heading line and its text.
fn block(title: &str, text: &str) -> usize {
    length(title) + length(text.trim()) + 5
}

/// Who goes without each note, and the size of all the notes of the one that has most.
/// A worker gets the global notes and those of its kind, in order, up to the first one that is too much.
/// A chat gets all of them, the global ones first (`notes` in `hub.rs`).
/// The notes are (scope, size), with 0 for one that is off or empty.
fn budget(notes: &[(&str, usize)]) -> (Vec<Option<String>>, usize) {
    let mut kinds = vec![""];
    kinds.extend(notes.iter().filter(|n| n.1 > 0 && n.0 != "global").map(|n| n.0));
    kinds.sort();
    kinds.dedup();
    let (mut missed, mut most) = (vec![vec![]; notes.len()], 0);
    for kind in &kinds {
        let (mut used, mut all, mut full) = (0, 0, false);
        for (i, (scope, size)) in notes.iter().enumerate() {
            if *size == 0 || *scope != "global" && scope != kind {
                continue;
            }
            all += size + if all > 0 { 2 } else { 0 };
            full = full || used + size + 2 > BUDGET;
            if full {
                missed[i].push(*kind);
            } else {
                used += size + if used > 0 { 2 } else { 0 };
            }
        }
        most = most.max(all);
    }
    let (mut used, mut chats) = (0, vec![false; notes.len()]);
    for global in [true, false] {
        let (mut all, mut full) = (used, false);
        for (i, (scope, size)) in notes.iter().enumerate().filter(|(_, n)| n.1 > 0 && (n.0 == "global") == global) {
            let size = size + 2 + length(&only(scope));
            all += size;
            full = full || used + size > BUDGET;
            chats[i] = full;
            used += if full { 0 } else { size };
        }
        most = most.max(all);
    }
    let marks = missed.into_iter().zip(chats).zip(notes).map(|((missed, chat), (scope, _))| {
        // A global note reaches every kind of worker, a scoped one only its own.
        let audience = if *scope == "global" { kinds.len() } else { 1 };
        let kinds = missed.iter().filter(|k| !k.is_empty()).copied().collect::<Vec<_>>().join(", ");
        match (missed.len(), chat) {
            (0, false) => None,
            (0, true) => Some("Does not fit in chats".to_string()),
            (n, true) if n == audience => Some("Does not fit".to_string()),
            (_, true) => Some(format!("Does not fit in chats and for {kinds}")),
            (_, false) => Some(format!("Does not fit for {kinds}")),
        }
    });
    (marks.collect(), most)
}

/// The title of a note saved without one.
fn title_from(text: &str) -> String {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let plain = first.trim_start_matches(|c: char| "#*>-".contains(c) || c.is_whitespace()).trim();
    let mut title = String::new();
    for c in plain.chars() {
        if length(&title) + c.len_utf16() > MOST_TITLE {
            break;
        }
        title.push(c);
    }
    if title.is_empty() { "Untitled Note".into() } else { title }
}

/// The title and the text as they are saved, or why they cannot be.
fn fit(title: &str, text: &str) -> Result<(String, String), String> {
    let (title, text) = (title.trim(), text.trim());
    if text.is_empty() {
        return Err("Write something first.".into());
    }
    let title = if title.is_empty() { title_from(text) } else { title.to_string() };
    if length(&title) > MOST_TITLE {
        return Err(format!("The title has {} characters. The most is {MOST_TITLE}.", length(&title)));
    }
    if length(text) > MOST_TEXT {
        return Err(format!("The text has {} characters. The most is {}.", thousands(length(text)), thousands(MOST_TEXT)));
    }
    Ok((title, text.to_string()))
}

/// 64000 as "64,000".
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn size(bytes: usize) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        _ => format!("{:.0} KB", bytes as f64 / 1024.),
    }
}

fn lines(text: &str) -> usize {
    if text.is_empty() { 0 } else { text.matches('\n').count() + 1 }
}

impl Luma {
    /// Does something that gives up the text being written, after asking if there is any.
    fn leaving_note(&mut self, window: &mut Window, cx: &mut Context<Self>, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        if !self.notes.unsaved(cx) {
            self.notes.draft = None;
            act(self, window, cx);
            return cx.notify();
        }
        self.confirm("Discard your changes?", "This note has changes that are not saved.", "Discard", move |this, window, cx| {
            this.notes.draft = None;
            act(this, window, cx);
        }, cx);
    }

    fn enabled(&self, note: &Note) -> bool {
        self.notes.switched.get(&note.id).copied().unwrap_or(note.enabled)
    }

    /// The note on screen: the chosen one, or the first.
    fn shown_note(&self) -> Option<&Note> {
        let notes = &self.state.snapshot.notes;
        notes.iter().find(|n| Some(&n.id) == self.notes.selected.as_ref()).or(notes.first())
    }

    /// Runs after the state was read again.
    pub fn sync_notes(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        let notes = &self.state.snapshot.notes;
        self.notes.switched.retain(|id, on| notes.iter().any(|n| n.id == *id && n.enabled != *on));
    }

    /// The buttons at the right of the page's title.
    pub fn notes_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(button("new-note", "+ New note").primary().on_click(cx.listener(|this, _, window, cx| this.new_note(window, cx))).into_any_element())
    }

    fn switch_note(&mut self, id: String, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.notes.switched.insert(id.clone(), on);
        self.request(json!({ "tool": "ai_hub_set_note_enabled", "args": { "id": id, "enabled": on } }), window, cx, move |this, answer, window, cx| {
            match answer {
                Ok(_) => this.say(if on { "Note enabled" } else { "Note disabled" }, window, cx),
                Err(why) => {
                    this.notes.switched.remove(&id);
                    this.fail(why, window, cx);
                }
            }
            this.refresh(window, cx);
        });
        cx.notify();
    }

    fn delete_note(&mut self, id: String, cx: &mut Context<Self>) {
        let title = self.state.snapshot.notes.iter().find(|n| n.id == id).map_or(id.clone(), |n| n.title.clone());
        self.confirm("Delete note?", format!("Removes \"{title}\" from persistent notes."), "Delete", move |this, window, cx| {
            let gone = id.clone();
            this.change("ai_hub_delete_note", json!({ "id": id }), window, cx, move |this, _, _| this.let_go_of_note(&gone));
        }, cx);
    }

    /// Closes a note that is deleted.
    fn let_go_of_note(&mut self, id: &str) {
        self.notes.draft.take_if(|d| d.id.as_deref() == Some(id));
        self.notes.selected.take_if(|selected| selected == id);
    }

    fn select_note(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes.draft.as_ref().is_some_and(|d| d.id.as_ref() == Some(&id)) {
            return;
        }
        self.leaving_note(window, cx, move |this, _, _| this.notes.selected = Some(id.clone()));
    }

    fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leaving_note(window, cx, |this, window, cx| this.write_note(None, window, cx));
    }

    fn edit_note(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes.draft.as_ref().is_some_and(|d| d.id.as_ref() == Some(&id)) {
            return;
        }
        self.leaving_note(window, cx, move |this, window, cx| {
            this.notes.selected = Some(id.clone());
            this.write_note(Some(id.clone()), window, cx);
        });
    }

    /// Opens the editor with a new note, or with the note as it is saved.
    fn write_note(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let note = match &id {
            Some(id) => match self.state.snapshot.notes.iter().find(|n| n.id == *id) {
                Some(note) => note.clone(),
                None => return,
            },
            None => Note { scope: "global".into(), ..Note::default() },
        };
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Note title (auto-fills from # Heading if blank)…").default_value(note.title));
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("# Coding Style\n\nWrite Markdown rules, code examples, conventions, or preferences for every chat and agent…").default_value(note.content));
        let _typing = [
            cx.subscribe(&title, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }),
            // Tab indents the text, so the keyboard gets out of it this way.
            cx.subscribe_in(&text, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { secondary: true, .. } => this.save_note(window, cx),
                _ => {}
            }),
        ];
        match id {
            Some(_) => text.update(cx, |text, cx| text.focus(window, cx)),
            None => title.update(cx, |title, cx| title.focus(window, cx)),
        }
        let mut draft = Draft { id, title, text, scope: note.scope, was: Default::default(), saving: false, _typing };
        draft.was = draft.now(cx);
        self.notes.draft = Some(draft);
        cx.notify();
    }

    /// The editor stays until the backend has taken the text.
    fn save_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = &self.notes.draft else { return };
        if draft.saving {
            return;
        }
        let sent = draft.now(cx);
        let (title, content) = match fit(&sent.0, &sent.1) {
            Ok(fits) => fits,
            Err(why) => return self.fail(why, window, cx),
        };
        let (id, scope) = (draft.id.clone(), sent.2.clone());
        // Left out, the backend would turn a note that is off back on.
        let enabled = id.as_ref().and_then(|id| self.state.snapshot.notes.iter().find(|n| n.id == *id)).is_none_or(|n| self.enabled(n));
        let mut args = json!({ "title": title, "content": content, "scope": scope, "enabled": enabled });
        if let Some(id) = &id {
            args["id"] = id.clone().into();
        }
        let text = draft.text.entity_id();
        self.request(json!({ "tool": "ai_hub_upsert_note", "args": args }), window, cx, move |this, answer, window, cx| {
            let open = this.notes.draft.as_mut().filter(|d| d.text.entity_id() == text);
            match answer {
                Ok(answer) => {
                    let saved = answer.data["result"]["id"].as_str().or(answer.data["id"].as_str()).map(str::to_string).or(id);
                    if let Some(draft) = open {
                        (draft.saving, draft.id) = (false, saved.clone());
                        // What was typed since stays, and counts as not saved.
                        let same = draft.now(cx) == sent;
                        draft.was = sent;
                        if same {
                            this.notes.draft = None;
                        }
                        this.notes.selected = saved;
                    }
                    this.say("Saved", window, cx);
                    this.refresh(window, cx);
                }
                Err(why) => {
                    if let Some(draft) = open {
                        draft.saving = false;
                    }
                    this.fail(why, window, cx);
                }
            }
        });
        if let Some(draft) = &mut self.notes.draft {
            draft.saving = true;
        }
        cx.notify();
    }

    /// The marks for the notes as saved, or with the text being written in place of its note.
    fn fitting(&self, writing: Option<(&Draft, &App)>) -> (Vec<Option<String>>, usize) {
        let notes = &self.state.snapshot.notes;
        let mut all: Vec<(&str, usize)> = notes.iter().map(|n| (n.scope.as_str(), if self.enabled(n) && !n.content.trim().is_empty() { block(&n.title, &n.content) } else { 0 })).collect();
        let written;
        if let Some((draft, cx)) = writing {
            written = draft.now(cx);
            let title = match written.0.trim() {
                "" => title_from(&written.1),
                title => title.to_string(),
            };
            let at = notes.iter().position(|n| Some(&n.id) == draft.id.as_ref());
            let on = at.is_none_or(|i| self.enabled(&notes[i]));
            let new = (written.2.as_str(), if on && !written.1.trim().is_empty() { block(&title, &written.1) } else { 0 });
            match at {
                Some(i) => all[i] = new,
                None => all.push(new),
            }
        }
        budget(&all)
    }

    pub fn notes_page(&self, cx: &mut Context<Self>) -> AnyElement {
        // On a narrow page the list gives its height to the text being written.
        let list = (!Room::now().stacked() || self.notes.draft.is_none()).then(|| self.note_list(cx));
        studio().child(split().children(list).child(self.note_reader(cx))).into_any_element()
    }

    fn note_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (page, notes) = (&self.notes, &self.state.snapshot.notes);
        let find = page.filter.read(cx).value().trim().to_lowercase();
        let (marks, most) = self.fitting(None);
        let writing = page.draft.as_ref().map(|d| d.id.as_ref());
        let shown = writing.unwrap_or(self.shown_note().map(|n| &n.id));
        let mut rows: Vec<AnyElement> = vec![];
        for (i, n) in notes.iter().enumerate() {
            if !find.is_empty() && !format!("{} {} {}", n.title, n.scope, n.content).to_lowercase().contains(&find) {
                continue;
            }
            let (id, key, on) = (n.id.clone(), n.id.clone(), self.enabled(n));
            let switch = Switch::new(SharedString::from(format!("on-{}", n.id))).accessibility_label(format!("{} on or off", n.title)).checked(on).on_click(cx.listener(move |this, on: &bool, window, cx| {
                cx.stop_propagation();
                this.switch_note(key.clone(), *on, window, cx);
            }));
            let more = format!("{} · {}L · {}", n.scope, lines(&n.content), size(n.content.len()));
            let words = pair(n.title.clone(), more).flex_1().children(marks[i].clone().map(|m| small().text_color(rgb(BAD)).child(m)));
            let row_id = SharedString::from(format!("note-{}", n.id));
            let line = row().gap_2().child(words).child(div().flex_none().child(switch));
            rows.push(aimed(keyed(entry(row_id, shown == Some(&n.id))), Aim::Note(n.id.clone()), cx).aria_label(n.title.clone()).child(line).on_click(cx.listener(move |this, _, window, cx| this.select_note(id.clone(), window, cx))).into_any_element());
        }
        if rows.is_empty() {
            let why = if !self.loaded { self.waiting("Loading…") } else if notes.is_empty() { "No notes yet. Click + New note to write a .md guide.".into() } else { "No notes match filter.".into() };
            rows.push(small().p_4().text_center().child(why).into_any_element());
        }
        let cut = marks.iter().take(notes.len()).filter(|m| m.is_some()).count();
        let used = col()
            .flex_none()
            .gap(px(5.))
            .px(px(10.))
            .py_2()
            .border_t_1()
            .border_color(rgb(LINE))
            .child(small().child(format!("{} of {} characters", thousands(most), thousands(BUDGET))))
            .child(meter(most as f32 / BUDGET as f32, if cut > 0 { BAD } else { LIGHT }))
            .child(small().text_size(px(10.5)).child(match cut {
                0 => "What a chat or agent gets of the enabled notes.".to_string(),
                1 => "Too much: 1 note does not reach every chat and agent.".to_string(),
                n => format!("Too much: {n} notes do not reach every chat and agent."),
            }));
        let list = aside(&page.filter).child(col().id("notes").flex_1().min_h_0().overflow_y_scroll().p(px(6.)).gap(px(2.)).children(rows));
        if Room::now().stacked() { list } else { list.child(used) }
    }

    fn note_reader(&self, cx: &mut Context<Self>) -> AnyElement {
        let side = reader();
        let head = || row().flex_none().flex_wrap().gap_2().px_4().py(px(10.)).border_b_1().border_color(rgb(LINE));
        if let Some(draft) = &self.notes.draft {
            return self.note_editor(draft, side, head(), cx);
        }
        let Some(note) = self.shown_note() else {
            let why = "Create a Markdown note (e.g. Coding Style) to give every chat and agent the same rules.";
            return side.items_center().justify_center().p_6().child(small().text_center().max_w(px(380.)).child(why)).into_any_element();
        };
        let (edit, gone) = (note.id.clone(), note.id.clone());
        let at = self.state.snapshot.notes.iter().position(|n| n.id == note.id);
        let mark = at.and_then(|i| self.fitting(None).0.swap_remove(i));
        let modes = segment()
            .child(part("read", "Read", true).tab_stop(false))
            .child(part("edit-note", "Edit .md", false).on_click(cx.listener(move |this, _, window, cx| this.edit_note(edit.clone(), window, cx))));
        let more = format!("{} · {} lines · {}", note.scope, lines(&note.content), size(note.content.len()));
        let head = head()
            .child(div().flex_1().min_w(px(120.)).child(pair(note.title.clone(), more)))
            .child(row().flex_wrap().gap_2().children(mark.map(|m| tag(m).text_color(rgb(BAD)))).child(modes).child(button("delete-note", "Delete").danger().on_click(cx.listener(move |this, _, _, cx| this.delete_note(gone.clone(), cx)))));
        let view = cx.weak_entity();
        let id = SharedString::from(format!("note-text-{}-{}", note.id, note.updated_at));
        let text = TextView::markdown(id, note.content.clone()).selectable(true).on_link_click(move |url, _, window, cx| {
            let _ = view.update(cx, |this, cx| this.open_link(url, window, cx));
        });
        side.child(head).child(div().id(SharedString::from(format!("note-body-{}", note.id))).flex_1().min_h_0().overflow_y_scroll().px(px(18.)).py(px(14.)).child(text)).into_any_element()
    }

    fn note_editor(&self, draft: &Draft, side: Div, head: Div, cx: &mut Context<Self>) -> AnyElement {
        let new = draft.id.is_none();
        let modes = (!new).then(|| {
            segment()
                .child(part("read", "Read", false).on_click(cx.listener(|this, _, window, cx| this.leaving_note(window, cx, |_, _, _| {}))))
                .child(part("edit-note", "Edit .md", true).tab_stop(false))
        });
        let leave = button("discard-note", if new { "Cancel" } else { "Discard" }).outline().tab_index(3).on_click(cx.listener(|this, _, window, cx| this.leaving_note(window, cx, |_, _, _| {})));
        let label = if draft.saving { "Saving…" } else if new { "Create note" } else { "Save note" };
        let save = button("save-note", label).primary().tab_index(4).tooltip("Ctrl+Enter in the text").disabled(draft.saving).on_click(cx.listener(|this, _, window, cx| this.save_note(window, cx)));
        let head = head.child(div().flex_1().min_w(px(120.)).child(Input::new(&draft.title).bg(rgb(INSET)))).child(row().flex_wrap().gap_2().children(modes).child(leave).child(save));
        let scopes = SCOPES.map(|(id, name)| {
            keyed(chip(SharedString::from(format!("scope-{id}")), name, draft.scope == id)).tab_index(2).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(draft) = &mut this.notes.draft {
                    draft.scope = id.into();
                }
                cx.notify();
            }))
        });
        let scopes = row()
            .flex_none()
            .items_start()
            .gap_2()
            .px_4()
            .py_2()
            .bg(rgb(RAIL))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(small().flex_none().pt(px(5.)).text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child("Scope"))
            .child(chips().flex_1().min_w_0().children(scopes));
        let text = draft.text.read(cx).value();
        let count = length(text.trim());
        let at = self.state.snapshot.notes.iter().position(|n| Some(&n.id) == draft.id.as_ref()).unwrap_or(self.state.snapshot.notes.len());
        let cut = self.fitting(Some((draft, cx))).0.get(at).cloned().flatten();
        let amount = format!("Markdown (.md) · {} lines · {} of {} characters", lines(&text), thousands(count), thousands(MOST_TEXT));
        let reach = match cut {
            Some(mark) => small().text_color(rgb(BAD)).child(format!("{mark}: a chat or agent gets {} characters of notes.", thousands(BUDGET))),
            None if draft.scope == "global" => small().child("While it is on, chats opened from now on and their agents get it"),
            None => small().child(format!("While it is on, chats opened from now on and their agents get it, as a rule for {} only", draft.scope)),
        };
        let foot = row()
            .flex_none()
            .flex_wrap()
            .justify_between()
            .gap_x_4()
            .px_4()
            .py_2()
            .bg(rgb(RAIL))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(mono().when(count > MOST_TEXT, |d| d.text_color(rgb(BAD))).child(amount))
            .child(reach);
        let area = div().flex_1().min_h_0().p_2().child(Textarea::new(&draft.text).tab_index(1).h_full().font_family(MONO).text_size(px(12.)).bg(rgb(INSET)));
        // Tab goes from the title to the text first, wherever the buttons stand.
        side.tab_group().child(head).child(scopes).child(area).child(foot).into_any_element()
    }

    pub fn notes_form(&self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }

    /// What a right click anywhere on the page offers.
    pub fn notes_menu(&self, rows: Rows) -> Rows {
        rows.add("New note", |this, window, cx| this.new_note(window, cx))
    }

    /// What a right click on one of them offers.
    pub fn note_rows(&self, id: String, rows: Rows) -> Rows {
        let Some(note) = self.state.snapshot.notes.iter().find(|n| n.id == id) else { return rows };
        let on = self.enabled(note);
        let (edit, flip, delete) = (id.clone(), id.clone(), id);
        rows.add("Edit note", move |this, window, cx| this.edit_note(edit.clone(), window, cx))
            .add(if on { "Disable note" } else { "Enable note" }, move |this, window, cx| this.switch_note(flip.clone(), !on, window, cx))
            .danger("Delete note", move |this, _, cx| this.delete_note(delete.clone(), cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{budget, fit, thousands, title_from};

    #[test]
    fn what_no_longer_fits_is_marked() {
        let (marks, most) = budget(&[("global", 20_000), ("global", 5_000), ("global", 10), ("global", 0)]);
        assert_eq!(most, 25_016);
        // After the first note that is too much, nothing more is taken.
        assert_eq!(marks, [None, Some("Does not fit".into()), Some("Does not fit".into()), None]);
        let (marks, _) = budget(&[("coding", 23_000), ("global", 5_000), ("writing", 100)]);
        assert_eq!(marks, [Some("Does not fit in chats".into()), Some("Does not fit for coding".into()), Some("Does not fit in chats".into())]);
        let (marks, most) = budget(&[("global", 10_000), ("coding", 5_000), ("writing", 5_000)]);
        assert_eq!((marks, most), (vec![None, None, None], 20_000 + 6 + 2 * 31 + 6 + 7));
    }

    #[test]
    fn a_title_comes_from_the_text() {
        assert_eq!(title_from("\n## Style guide\nx"), "Style guide");
        assert_eq!(title_from("- > one"), "one");
        assert_eq!(title_from(&"é".repeat(100)).chars().count(), 80);
        assert_eq!(title_from("###"), "Untitled Note");
        assert_eq!(thousands(64_000), "64,000");
    }

    #[test]
    fn a_note_has_to_fit() {
        assert_eq!(fit(" ", " # Rules\nx \n"), Ok(("Rules".into(), "# Rules\nx".into())));
        assert_eq!(fit(" Mine ", "x"), Ok(("Mine".into(), "x".into())));
        assert_eq!(fit("Mine", " \n").unwrap_err(), "Write something first.");
        assert_eq!(fit(&"a".repeat(81), "x").unwrap_err(), "The title has 81 characters. The most is 80.");
        assert!(fit("a", &"x".repeat(64_001)).unwrap_err().contains("64,001") && fit("a", &"x".repeat(64_000)).is_ok());
    }
}
