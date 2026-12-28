//! The project's documents: the list, the reader, and the dialogs. The link graph is in `graph.rs`.

mod told;

use crate::{Answer, Luma};
use crate::dialog::{body, foot};
use crate::folders::{Is, look};
use crate::graph::{Asked, Graph};
use crate::hub::{self, Doc, Hit};
use crate::look::*;
use crate::menu::{Aim, Rows, aimed};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Disableable as _, IconName, Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

const FOLDERS: [&str; 5] = ["", "02-Notes", "03-Sessions", "04-Decisions", "05-Contacts"];
/// What the search field says over the list, and over the graph.
const HINTS: [&str; 2] = ["Filter or Enter for full-text…", "Highlight doc…"];
const FOLDER_FIRST: &str = "Open a folder first. Documents belong to one.";
const TEMPLATES: [(&str, &str); 8] = [("blank", "Blank"), ("note", "Note"), ("session", "Session Log"), ("decision", "Decision ADR"), ("contact", "Contact"), ("worker-report", "Worker Report"), ("overview", "Overview"), ("active", "Active Context")];

pub struct Vault {
    /// The project whose documents these are.
    project: String,
    search: Entity<InputState>,
    folder: Option<String>,
    tag: Option<String>,
    /// The folders that are closed in the list.
    shut: HashSet<String>,
    /// What a search in the text of the documents found.
    hits: Option<Vec<Hit>>,
    /// The document asked for. A late answer for another one is dropped.
    wanted: Option<String>,
    doc: Option<Doc>,
    draft: Option<Draft>,
    form: Option<Form>,
    /// The form whose answer is not there yet.
    sent: Option<EntityId>,
    linking: bool,
    graph: Entity<Graph>,
    /// Tells whether the graph still matches the documents.
    mark: u64,
    _heard: [Subscription; 2],
}

struct Draft {
    text: Entity<TextareaState>,
    was: String,
    /// When the version this text continues was saved. A newer one is someone else's.
    known: String,
    saving: bool,
    _typing: Subscription,
}

enum Form {
    New { title: Entity<InputState>, folder: &'static str, template: &'static str, _typing: Subscription },
    Rename { from: String, to: Entity<InputState>, links: bool },
    Settings { from: Entity<InputState> },
}

impl Form {
    /// Tells this form from every other one, whatever is typed in it.
    fn number(&self) -> EntityId {
        match self {
            Self::New { title: field, .. } | Self::Rename { to: field, .. } | Self::Settings { from: field } => field.entity_id(),
        }
    }
}

/// The first folder of a path; a document at the root has none.
pub fn top(path: &str) -> &str {
    path.split_once('/').map_or("", |(top, _)| top)
}

pub fn folder_name(folder: &str) -> String {
    match folder {
        "" => "Root".into(),
        "01-Active-Context" => "Active Context".into(),
        _ => {
            let plain = folder.split_once('-').filter(|(n, _)| n.len() == 2 && n.bytes().all(|b| b.is_ascii_digit())).map_or(folder, |(_, name)| name);
            plain.replace(['-', '_'], " ")
        }
    }
}

/// Characters that Windows refuses in a name, or that no link can hold, become one dash. The backend takes a name with a
/// dot at its start for that of a hidden file.
fn file_name(title: &str) -> String {
    let mut out = String::new();
    for c in title.trim().trim_start_matches(['.', ' ']).chars() {
        match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '#' | '^' | '[' | ']' if out.ends_with('-') => {}
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '#' | '^' | '[' | ']' => out.push('-'),
            _ => out.push(c),
        }
    }
    out
}

/// Which Vault something goes into, or why there is none now. `open` is the folder that is open and where it is, and `read`
/// is its Vault, or why that is not known yet.
fn into_which(open: Option<(&str, Is)>, read: Result<&str, &str>) -> Result<String, String> {
    match open.ok_or(FOLDER_FIRST)? {
        (_, Is::There) => Ok(read?.into()),
        (path, is) => Err(is.why(path)),
    }
}

/// A link to a document that is not there yet may name its folder as well.
fn wished(title: &str) -> (&'static str, &str) {
    let folder = title.split_once('/').and_then(|(folder, name)| Some((*FOLDERS.iter().find(|f| !f.is_empty() && **f == folder)?, name)));
    folder.unwrap_or(("02-Notes", title))
}

/// Whether someone else changed a document since it was read, from what the backend says of it now.
fn changed(now: Result<Answer, String>, known: &str) -> Result<bool, String> {
    match now {
        Ok(now) => Ok(now.data["updatedAt"].as_str().is_some_and(|at| at != known)),
        // It was deleted meanwhile, so the text on screen is all there is of it.
        Err(why) if why.starts_with("Note not found") => Ok(false),
        Err(why) => Err(why),
    }
}

/// The document without the block of properties at its head. It stays if there is anything in it that is no property, for
/// two lines may also just stand above and below some text.
fn without_head(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("---\n").or(text.strip_prefix("---\r\n")) else { return text };
    let mut at = text.len() - rest.len();
    let mut list = false;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        let line = line.trim_end();
        let item = line.trim_start();
        if line == "---" {
            return text[at..].trim_start_matches(['\r', '\n']);
        }
        let below = item.len() < line.len() && property(item).is_some_and(|value| !matches!(value, "|" | ">"));
        if line.is_empty() || list && (item == "-" || item.starts_with("- ") || below) {
            continue;
        }
        match property(line) {
            // The lines below these are the value, and the backend does not read them.
            None | Some("|" | ">") => return text,
            Some(value) => list = value.is_empty(),
        }
    }
    text
}

/// The value of a line such as "tags: a, b". The backend knows only names in plain letters, but others are properties too.
fn property(line: &str) -> Option<&str> {
    let (name, value) = line.split_once(':')?;
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let named = name.starts_with(word) && name.chars().all(|c| word(c) || c.is_whitespace() || matches!(c, '.' | '-'));
    (named && (value.is_empty() || value.starts_with(char::is_whitespace))).then_some(value.trim())
}

/// Turns [[wikilinks]] into links that can be clicked. Code stays as it is.
fn with_links(text: &str) -> String {
    let (mut out, mut fence) = (String::with_capacity(text.len()), None);
    for line in text.split_inclusive('\n') {
        let start = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| start.starts_with(m));
        match (fence, mark) {
            (None, Some(m)) => fence = Some(m),
            (Some(open), Some(m)) if open == m => fence = None,
            _ => {}
        }
        if fence.is_some() || mark.is_some() {
            out.push_str(line);
            continue;
        }
        for (i, part) in line.split('`').enumerate() {
            if i > 0 {
                out.push('`');
            }
            if i % 2 == 1 {
                out.push_str(part);
                continue;
            }
            let mut rest = part;
            while let Some((before, link, after)) = rest.split_once("[[").and_then(|(b, r)| r.split_once("]]").map(|(l, a)| (b, l, a))) {
                let (target, name) = link.split_once('|').unwrap_or((link, link));
                out.push_str(before);
                out.push_str(&format!("[{}](<wiki:{}>)", name.trim(), target.split('#').next().unwrap_or(target).trim().replace(['<', '>'], "")));
                rest = after;
            }
            out.push_str(rest);
        }
    }
    out
}

impl Vault {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(HINTS[0]));
        let graph = cx.new(|cx| Graph::new(search.clone(), cx));
        let _heard = [
            cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.vault.hits = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } if !this.vault.linking => this.search_docs(window, cx),
                _ => {}
            }),
            cx.subscribe_in(&graph, window, |this, _, asked: &Asked, window, cx| match asked {
                Asked::Open(path) => {
                    this.set_linking(false, window, cx);
                    this.open_doc(path.clone(), false, window, cx);
                }
                Asked::Create(title) => this.new_doc(title, window, cx),
            }),
        ];
        Self { project: String::new(), search, folder: None, tag: None, shut: HashSet::new(), hits: None, wanted: None, doc: None, draft: None, form: None, sent: None, linking: false, graph, mark: 0, _heard }
    }

    pub fn close_form(&mut self) {
        self.form = None;
    }

    /// Whether the open form waits for the backend.
    fn sending(&self) -> bool {
        self.sent.is_some() && self.form.as_ref().map(Form::number) == self.sent
    }

    /// Another folder was opened. What is on screen is not that one's.
    pub fn leave(&mut self) {
        (self.wanted, self.doc, self.draft, self.hits) = (None, None, None, None);
    }

    /// There is text that is not saved.
    pub fn unsaved(&self, cx: &App) -> bool {
        self.draft.as_ref().is_some_and(|d| d.text.read(cx).value() != d.was.as_str())
    }
}

impl Luma {
    /// Does something that gives up the text being written, after asking if there is any.
    pub fn leaving_doc(&mut self, window: &mut Window, cx: &mut Context<Self>, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        if !self.vault.unsaved(cx) {
            self.vault.draft = None;
            return act(self, window, cx);
        }
        let name = self.vault.doc.as_ref().map_or("The document".into(), |d| d.title.clone());
        self.confirm("Discard your changes?", format!("{name} has changes that are not saved."), "Discard", move |this, window, cx| {
            this.vault.draft = None;
            act(this, window, cx);
        }, cx);
    }

    /// Follows what the backend says the documents are now.
    pub fn sync_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Without the project's folder the backend names another project. The text being written waits until the folder is back.
        if self.vault.project != self.state.snapshot.vault.active_project && self.vault.unsaved(cx) && self.project().is_none() {
            return;
        }
        let now = &self.state.snapshot.vault;
        let v = &mut self.vault;
        if !v.project.is_empty() && v.project != now.active_project {
            // The words were for the documents of the other folder.
            v.search.update(cx, |search, cx| search.set_value("", window, cx));
        }
        if v.project != now.active_project {
            v.project = now.active_project.clone();
            (v.folder, v.tag, v.hits, v.wanted, v.doc, v.draft, v.mark) = (None, None, None, None, None, None, 0);
            v.shut.clear();
            v.graph.update(cx, |g, cx| {
                g.show(None, cx);
                g.clear(cx);
            });
        }
        if let (Some(doc), None) = (&v.doc, &v.draft) {
            match now.notes.iter().find(|n| n.path == doc.path) {
                Some(n) if n.updated_at != doc.updated_at => {
                    let path = doc.path.clone();
                    self.read_doc(path, false, window, cx);
                }
                // The list may be shortened, so a document that is not in it need not be gone.
                None if now.notes.len() as u64 == now.note_count => v.doc = None,
                _ => {}
            }
        }
        self.sync_graph(window, cx);
    }

    fn sync_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut hash = DefaultHasher::new();
        for n in &self.state.snapshot.vault.notes {
            (&n.path, &n.title, &n.updated_at).hash(&mut hash);
        }
        let mark = hash.finish();
        if !self.vault.linking || self.vault.mark == mark {
            return;
        }
        self.vault.mark = mark;
        let project = self.vault.project.clone();
        self.tool("vault_graph", json!({ "project": project }), window, cx, move |this, answer, _, cx| {
            if this.vault.project == project {
                let links = serde_json::from_value(answer.data).unwrap_or_default();
                this.vault.graph.update(cx, |g, cx| g.load(links, cx));
            }
        });
    }

    fn search_docs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.vault.search.read(cx).value().trim().to_string();
        if query.chars().count() < 2 {
            return;
        }
        self.tool("vault_search", json!({ "project": self.vault.project, "query": query, "limit": 30 }), window, cx, move |this, mut answer, _, cx| {
            if this.vault.search.read(cx).value().trim() == query {
                this.vault.hits = serde_json::from_value(answer.data["matches"].take()).ok();
            }
        });
    }

    fn open_doc(&mut self, path: String, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.leaving_doc(window, cx, move |this, window, cx| this.read_doc(path.clone(), edit, window, cx));
    }

    /// Opens a document in the list and reader, wherever the Vault was.
    pub(crate) fn show_doc(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.history.on = false;
        self.set_linking(false, window, cx);
        self.open_doc(path, false, window, cx);
    }

    /// Reads all of a document. The state only has its first lines, and saving those would lose the rest.
    fn read_doc(&mut self, path: String, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.vault.wanted = Some(path.clone());
        let args = json!({ "project": self.vault.project, "path": path });
        self.tool("vault_read", args, window, cx, move |this, answer, window, cx| {
            if this.vault.wanted.as_ref() != Some(&path) || this.vault.draft.is_some() {
                return;
            }
            match serde_json::from_value::<Doc>(answer.data) {
                Ok(doc) => {
                    this.vault.graph.update(cx, |g, cx| g.show(Some(doc.path.clone()), cx));
                    this.vault.doc = Some(doc);
                    if edit {
                        this.edit_doc(window, cx);
                    }
                }
                Err(why) => this.fail(format!("{path} could not be read: {why}"), window, cx),
            }
        });
    }

    fn edit_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.vault_late(window, cx) {
            return;
        }
        let Some(doc) = &self.vault.doc else { return };
        if doc.truncated {
            return self.fail("Only a part of this document arrived, so it cannot be edited here.".into(), window, cx);
        }
        let was = doc.content.clone();
        let text = cx.new(|cx| TextareaState::new(window, cx).default_value(was.clone()));
        text.update(cx, |text, cx| text.focus(window, cx));
        let _typing = cx.subscribe_in(&text, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::PressEnter { secondary: true, .. }) { this.save_doc(window, cx) });
        self.vault.draft = Some(Draft { was: text.read(cx).value().to_string(), known: doc.updated_at.clone(), text, saving: false, _typing });
        cx.notify();
    }

    /// Saves the text being written, but asks first if someone else changed the document meanwhile.
    fn save_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(doc), Some(draft)) = (&self.vault.doc, &mut self.vault.draft) else { return };
        if std::mem::replace(&mut draft.saving, true) {
            return;
        }
        let (path, known) = (doc.path.clone(), draft.known.clone());
        let request = json!({ "tool": "vault_read", "args": { "project": self.vault.project, "path": path, "lineLimit": 1 } });
        self.request(request, window, cx, move |this, answer, window, cx| {
            let changed = changed(answer, &known);
            if changed == Ok(false) {
                return this.write_doc(path, window, cx);
            }
            if let Some(draft) = &mut this.vault.draft {
                draft.saving = false;
            }
            if let Err(why) = changed {
                return this.fail(why, window, cx);
            }
            this.confirm("Replace the newer version?", format!("{path} was changed by someone else while you were editing. Saving replaces their version with yours."), "Replace", move |this, window, cx| this.write_doc(path.clone(), window, cx), cx);
        });
    }

    fn write_doc(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.vault.draft else { return };
        draft.saving = true;
        let content = draft.text.read(cx).value().to_string();
        // Reading leaves out the last line break, so it is put back.
        let args = json!({ "project": self.vault.project, "path": path, "content": format!("{}\n", content.trim_end_matches('\n')), "overwrite": true });
        self.request(json!({ "tool": "vault_write", "args": args }), window, cx, move |this, answer, window, cx| match answer {
            Ok(_) => {
                // Only a saved text may go; what was typed since stays.
                let same = this.vault.draft.as_ref().is_some_and(|d| d.text.read(cx).value() == content.as_str());
                this.say("Saved", window, cx);
                if same {
                    this.vault.draft = None;
                    this.read_doc(path, false, window, cx);
                } else if let Some(draft) = &mut this.vault.draft {
                    draft.was = content;
                    this.keep_writing(path, window, cx);
                }
                this.refresh(window, cx);
            }
            Err(why) => {
                if let Some(draft) = &mut this.vault.draft {
                    draft.saving = false;
                }
                this.fail(why, window, cx);
            }
        });
    }

    /// Learns when the text just saved was saved, so that the next save does not take it for someone else's.
    fn keep_writing(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let ask = json!({ "tool": "vault_read", "args": { "project": self.vault.project, "path": path, "lineLimit": 1 } });
        self.request(ask, window, cx, |this, answer, _, _| {
            let Some(draft) = &mut this.vault.draft else { return };
            draft.saving = false;
            if let Some(at) = answer.ok().and_then(|a| a.data["updatedAt"].as_str().map(str::to_string)) {
                draft.known = at;
            }
        });
    }

    fn delete_doc(&mut self, path: String, cx: &mut Context<Self>) {
        let title = format!("Delete {path}?");
        self.confirm(title, "Permanently removes this markdown document from this project's Vault.", "Delete", move |this, window, cx| {
            if this.vault_late(window, cx) {
                return;
            }
            let gone = path.clone();
            this.change("vault_delete", json!({ "project": this.vault.project, "path": path }), window, cx, move |this, _, _| {
                if this.vault.doc.as_ref().is_some_and(|d| d.path == gone) {
                    (this.vault.doc, this.vault.draft, this.vault.wanted) = (None, None, None);
                }
            });
        }, cx);
    }

    /// The Vault that something new goes into, or why there is none now.
    pub(crate) fn vault_id(&self) -> Result<String, String> {
        let open = self.saved.project.as_deref().map(|path| (path, if self.project().is_some() { Is::There } else { look(path) }));
        let read = self.vault_here().map(|v| v.active_project.as_str());
        into_which(open, read.ok_or(if self.hub.is_none() { crate::STOPPED } else { crate::READING }))
    }

    pub(crate) fn new_doc(&mut self, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.project().is_none() {
            return self.fail(FOLDER_FIRST.into(), window, cx);
        }
        if self.vault_late(window, cx) {
            return;
        }
        let (folder, title) = wished(title);
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Auth Token Architecture").default_value(title.to_string()));
        title.update(cx, |title, cx| title.focus(window, cx));
        let _typing = cx.subscribe_in(&title, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => this.create_doc(window, cx),
            _ => {}
        });
        self.vault.form = Some(Form::New { title, folder, template: "note", _typing });
        cx.notify();
    }

    fn create_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::New { title, folder, template, .. }) = &self.vault.form else { return };
        let title = title.read(cx).value().trim().to_string();
        let Some(path) = path_of(folder, &title) else { return };
        let args = json!({ "project": self.vault.project, "path": path, "template": template, "title": title, "overwrite": false });
        self.send_form("vault_write", args, window, cx, move |this, open, window, cx| {
            if open {
                this.set_linking(false, window, cx);
                this.open_doc(path, false, window, cx);
            }
        });
    }

    fn rename_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.vault_late(window, cx) {
            return;
        }
        let Some(Form::Rename { from, to, links }) = &self.vault.form else { return };
        let mut path = to.read(cx).value().trim().replace('\\', "/");
        if path.is_empty() || path == *from {
            return;
        }
        if !path.to_lowercase().ends_with(".md") {
            path.push_str(".md");
        }
        if path.contains([':', '*', '?', '"', '<', '>', '|']) {
            return self.fail("Windows does not allow : * ? \" < > | in a name.".into(), window, cx);
        }
        let (project, from) = (self.vault.project.clone(), from.clone());
        let args = json!({ "project": project, "from": from, "to": path, "updateLinks": links });
        self.send_form("vault_rename", args, window, cx, move |this, open, window, cx| {
            // The document on screen goes along, also if the form was closed meanwhile. What is being written in it, too.
            let shown = this.vault.doc.as_mut().filter(|d| this.vault.project == project && d.path == from);
            if open || shown.is_some() {
                shown.into_iter().for_each(|doc| doc.path = path.clone());
                this.read_doc(path, false, window, cx);
            }
        });
    }

    /// Has the backend do what the open form asks for. By the time it answers, that form may be closed and another one be
    /// open. Only the one that asked is closed, and `then` hears whether it was still there.
    fn send_form(&mut self, tool: &str, args: Value, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static) {
        let Some(number) = self.vault.form.as_ref().map(Form::number).filter(|_| !self.vault.sending()) else { return };
        self.vault.sent = Some(number);
        self.request(json!({ "tool": tool, "args": args }), window, cx, move |this, answer, window, cx| {
            this.vault.sent.take_if(|n| *n == number);
            let answer = match answer {
                Ok(answer) => answer,
                Err(why) => return this.fail(why, window, cx),
            };
            let open = this.vault.form.take_if(|f| f.number() == number).is_some();
            then(this, open, window, cx);
            this.say(answer.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("Saved").to_string(), window, cx);
            this.refresh(window, cx);
        });
        cx.notify();
    }

    fn doc_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = url.strip_prefix("wiki:") else { return self.open_link(url, window, cx) };
        // The address of a link comes with its spaces written as %20.
        let target = target.replace("%20", " ");
        let known = self.vault.doc.as_ref().and_then(|d| d.links.iter().find(|l| l.target.trim() == target.trim())).and_then(|l| l.resolved_path.clone());
        match known.filter(|p| !p.is_empty()) {
            Some(path) => self.open_doc(path, false, window, cx),
            None => self.new_doc(&target, window, cx),
        }
    }

    fn set_linking(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.vault.linking = on;
        self.vault.search.update(cx, |search, cx| search.set_placeholder(HINTS[usize::from(on)], window, cx));
    }

    fn show_links(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.history.on = false;
        self.set_linking(on, window, cx);
        self.sync_graph(window, cx);
        cx.notify();
    }

    pub fn vault_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.project()?;
        Some(button("new-doc", "+ New doc").primary().on_click(cx.listener(|this, _, window, cx| this.new_doc("", window, cx))).into_any_element())
    }

    /// What a right click on the page offers.
    pub fn vault_rows(&self, rows: Rows) -> Rows {
        let linking = self.vault.linking;
        let rows = if self.project().is_none() { rows } else { rows.add("New Vault doc", |this, window, cx| this.new_doc("", window, cx)) };
        rows.add(if linking { "Documents view" } else { "Link Graph view" }, move |this, window, cx| this.show_links(!linking, window, cx))
    }

    pub fn doc_rows(&self, path: String, rows: Rows) -> Rows {
        let (open, edit, delete) = (path.clone(), path.clone(), path.clone());
        rows.add("Open document", move |this, window, cx| this.open_doc(open.clone(), false, window, cx))
            .add("Edit Markdown", move |this, window, cx| this.open_doc(edit.clone(), true, window, cx))
            .copy("Copy note path", path)
            .danger("Delete document", move |this, _, cx| this.delete_doc(delete.clone(), cx))
    }

    pub fn graph_rows(&self, rows: Rows, cx: &App) -> Rows {
        let g = self.vault.graph.read(cx);
        rows.add("Fit graph to view", |this, _, cx| this.vault.graph.update(cx, |g, cx| g.fit(cx)))
            .add(if g.drifts() { "Pause graph drift" } else { "Resume graph drift" }, |this, _, cx| this.vault.graph.update(cx, |g, cx| g.toggle_drift(cx)))
            .add(if g.shows_missing() { "Hide unresolved links" } else { "Show unresolved links" }, |this, _, cx| this.vault.graph.update(cx, |g, cx| g.toggle_missing(cx)))
    }

    pub fn vault_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let (v, now, past) = (&self.vault, &self.state.snapshot.vault, self.history.on);
        let modes = segment()
            .flex_shrink_1()
            .flex_wrap()
            .child(part("documents", "Documents", !v.linking && !past).on_click(cx.listener(|this, _, window, cx| this.show_links(false, window, cx))))
            .child(part("link-graph", "Link Graph", v.linking && !past).on_click(cx.listener(|this, _, window, cx| this.show_links(true, window, cx))))
            .child(part("history", "Messages", past).on_click(cx.listener(|this, _, window, cx| this.leaving_doc(window, cx, |this, _, cx| this.show_history(cx)))));
        let filters = [v.folder.as_deref().map(|f| format!("Folder: {}", folder_name(f))), v.tag.as_ref().map(|t| format!("#{t}"))].into_iter().flatten().collect::<Vec<_>>();
        let filter = (!filters.is_empty() && !v.linking && !past).then(|| {
            chip("clear-filter", format!("{} ×", filters.join(", ")), true).on_click(cx.listener(|this, _, _, cx| {
                (this.vault.folder, this.vault.tag) = (None, None);
                cx.notify();
            }))
        });
        let s = |n: u64, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        let settings = button("vault-settings", "Vault settings").ghost().on_click(cx.listener(|this, _, window, cx| {
            let from = cx.new(|cx| InputState::new(window, cx).placeholder("Absolute path to folder with .md files"));
            this.vault.form = Some(Form::Settings { from });
            cx.notify();
        }));
        let head = row().flex_none().flex_wrap().gap_2().pb(px(if Room::now().tight() { 6. } else { 10. })).child(modes).children(filter);
        let right = row().ml_auto().flex_wrap().gap_2();
        if past {
            return studio().child(head.child(right.child(self.history_tools(cx)))).child(self.history_view(cx)).into_any_element();
        }
        // Until its own documents are there, those of the folder before are.
        if v.doc.is_none() && self.project().is_some() && self.vault_here().is_none() {
            return studio().child(head).child(empty(self.waiting("Loading…"))).into_any_element();
        }
        let counts = small().child([s(now.note_count, "doc"), s(now.link_count, "link"), s(now.tag_count, "tag")].join(", "));
        let head = head.child(right.child(counts).child(settings));
        let view = if v.linking {
            aimed(div().flex_1().min_h_0(), Aim::Graph, cx).child(v.graph.clone()).into_any_element()
        } else {
            // On a narrow page the list gives its height to the text being written.
            let list = (!Room::now().stacked() || v.draft.is_none()).then(|| self.doc_list(cx));
            split().children(list).child(self.reader(cx)).into_any_element()
        };
        studio().child(head).child(view).into_any_element()
    }

    fn doc_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (v, now) = (&self.vault, &self.state.snapshot.vault);
        let open = v.wanted.as_ref();
        let item = |id: SharedString, path: &str, title: String, more: String, cx: &mut Context<Self>| {
            let (on, to) = (open.is_some_and(|o| o == path), path.to_string());
            aimed(keyed(entry(id, on)), Aim::Doc(path.into()), cx).aria_label(title.clone()).child(pair(title, more)).on_click(cx.listener(move |this, _, window, cx| this.open_doc(to.clone(), false, window, cx))).into_any_element()
        };
        let mut rows: Vec<AnyElement> = vec![];
        if let Some(hits) = &v.hits {
            let clear = button("clear-hits", "Clear").ghost().on_click(cx.listener(|this, _, _, cx| {
                this.vault.hits = None;
                cx.notify();
            }));
            rows.push(row().justify_between().px(px(9.)).child(small().child(format!("BODY MATCHES · {}", hits.len()))).child(clear).into_any_element());
            for h in hits {
                let more = h.snippets.first().map_or(h.path.clone(), |s| s.text.clone());
                rows.push(item(format!("hit-{}", h.path).into(), &h.path, h.title.clone(), more, cx));
            }
            if hits.is_empty() {
                rows.push(small().p_4().text_center().child("No note bodies matched.").into_any_element());
            }
        } else {
            let find = v.search.read(cx).value().trim().to_lowercase();
            let filtering = !find.is_empty() || v.folder.is_some() || v.tag.is_some();
            // By the folder's own name, whose number says where it stands.
            let mut groups: BTreeMap<&str, Vec<&hub::Note>> = BTreeMap::new();
            for n in &now.notes {
                let folder = top(&n.path);
                let fits = v.folder.as_deref().is_none_or(|f| f == folder) && v.tag.as_ref().is_none_or(|t| n.tags.contains(t));
                if fits && format!("{} {} {}", n.title, n.path, n.tags.join(" ")).to_lowercase().contains(&find) {
                    groups.entry(folder).or_default().push(n);
                }
            }
            if groups.is_empty() {
                let why = if !self.loaded { self.waiting("Loading…") } else if now.note_count == 0 && self.project().is_none() { FOLDER_FIRST.into() } else if now.note_count == 0 { "No project docs yet. Click + New doc or let OMP save findings here.".into() } else { "No docs match. Press Enter to search note bodies.".into() };
                rows.push(small().p_4().text_center().child(why).into_any_element());
            }
            if let Some(other) = now.namesake().filter(|_| !filtering) {
                let text = format!("Another folder is called {} too, and each has a Vault of its own. What you miss here may be in the one of {}.", folder(&other.workspace_path), other.workspace_path);
                rows.push(small().px(px(9.)).py(px(6.)).child(text).into_any_element());
            }
            for (folder, notes) in groups {
                let shut = !filtering && v.shut.contains(folder);
                let (key, only) = (folder.to_string(), v.folder.as_deref() == Some(folder));
                let also = key.clone();
                let one = (!folder.is_empty()).then(|| {
                    button(SharedString::from(format!("only-{folder}")), if only { "All" } else { "Only" }).ghost().h(px(20.)).text_size(px(10.5)).on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.vault.folder = if only { None } else { Some(key.clone()) };
                        cx.notify();
                    }))
                });
                let head = row()
                    .id(SharedString::from(format!("folder-{folder}")))
                    .test_support()
                    .flex_none()
                    .h(px(26.))
                    .px(px(7.))
                    .gap(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(HOVER)))
                    .child(Icon::new(if shut { IconName::ChevronRight } else { IconName::ChevronDown }).xsmall().text_color(rgb(DIM)))
                    .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).child(folder_name(folder)))
                    .child(mono().flex_1().child(notes.len().to_string()))
                    .children(one)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.vault.shut.remove(&also) {
                            this.vault.shut.insert(also.clone());
                        }
                        cx.notify();
                    }));
                rows.push(head.into_any_element());
                if !shut {
                    rows.extend(notes.iter().map(|n| item(format!("doc-{}", n.path).into(), &n.path, n.title.clone(), n.path.clone(), cx)));
                }
            }
        }
        let tags = now.tags.iter().take(12).enumerate().map(|(i, t)| {
            let (on, tag) = (v.tag.as_ref() == Some(&t.tag), t.tag.clone());
            chip(("tag", i), format!("#{} {}", t.tag, t.count), on).on_click(cx.listener(move |this, _, _, cx| {
                this.vault.tag = if on { None } else { Some(tag.clone()) };
                this.vault.hits = None;
                cx.notify();
            }))
        });
        let room = Room::now();
        let foot = (!now.tags.is_empty() && !room.tight() && !room.stacked()).then(|| col().flex_none().gap(px(6.)).px(px(10.)).py_2().border_t_1().border_color(rgb(LINE)).child(small().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child("Tags")).child(chips().children(tags)));
        aside(&v.search).child(col().id("docs").flex_1().min_h_0().overflow_y_scroll().p(px(6.)).gap(px(2.)).children(rows)).children(foot)
    }

    fn reader(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let side = reader();
        let Some(doc) = &self.vault.doc else {
            let why = if self.project().is_none() { "Select a document to read it." } else { "Select a document to read it, or press + New doc." };
            return side.items_center().justify_center().p_6().child(small().child(why));
        };
        let act = |id: &'static str, label: &'static str| button(id, label);
        let buttons = match &self.vault.draft {
            Some(draft) => vec![
                act("save-doc", if draft.saving { "Saving…" } else { "Save" }).primary().disabled(draft.saving).on_click(cx.listener(|this, _, window, cx| this.save_doc(window, cx))),
                act("cancel-doc", "Cancel").ghost().on_click(cx.listener(|this, _, window, cx| {
                    this.leaving_doc(window, cx, |this, window, cx| {
                        // An earlier save may have changed the document that shows again now.
                        this.sync_vault(window, cx);
                        cx.notify();
                    });
                })),
            ],
            None => {
                let (from, gone) = (doc.path.clone(), doc.path.clone());
                vec![
                    act("edit-doc", "Edit").outline().on_click(cx.listener(|this, _, window, cx| this.edit_doc(window, cx))),
                    act("rename-doc", "Rename").ghost().on_click(cx.listener(move |this, _, window, cx| {
                        let to = cx.new(|cx| InputState::new(window, cx).placeholder("02-Notes/new-name.md").default_value(from.clone()));
                        to.update(cx, |to, cx| to.focus(window, cx));
                        this.vault.form = Some(Form::Rename { from: from.clone(), to, links: true });
                        cx.notify();
                    })),
                    act("delete-doc", "Delete").ghost().on_click(cx.listener(move |this, _, _, cx| this.delete_doc(gone.clone(), cx))),
                ]
            }
        };
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .px_4()
            .py(px(10.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(div().flex_1().min_w(px(120.)).child(pair(doc.title.clone(), format!("{} · {} lines · {}w", doc.path, doc.line_count, doc.word_count))))
            .child(row().flex_wrap().gap_2().children(buttons));
        let words = |v: &Value| match v {
            Value::Array(list) => list.iter().filter_map(plain).collect::<Vec<_>>().join(", "),
            v => plain(v).unwrap_or_default(),
        };
        let pills: Vec<_> = doc.frontmatter.iter().filter(|(k, _)| *k != "title").map(|(k, v)| (k, words(v))).filter(|(_, v)| !v.is_empty()).collect();
        let pills = (!pills.is_empty() && self.vault.draft.is_none()).then(|| {
            chips().flex_none().px_4().py_2().bg(rgb(RAIL)).border_b_1().border_color(rgb(LINE)).children(pills.into_iter().map(|(k, v)| tag("").flex().gap(px(5.)).child(div().text_color(rgb(DIM)).child(k.clone())).child(div().font_family(MONO).child(v))))
        });
        let content = match &self.vault.draft {
            Some(draft) => div().flex_1().min_h_0().p_2().child(Textarea::new(&draft.text).h_full().font_family(MONO).text_size(px(12.)).bg(rgb(INSET))).into_any_element(),
            None => {
                let view = cx.weak_entity();
                let text = with_links(without_head(&doc.content));
                let id = SharedString::from(format!("doc-text-{}-{}", doc.path, doc.updated_at));
                let text = TextView::markdown(id, text).selectable(true).on_link_click(move |url, _, window, cx| {
                    let _ = view.update(cx, |this, cx| this.doc_link(url, window, cx));
                });
                let text = div().px(px(18.)).py(px(14.)).child(text);
                let content = div().id(SharedString::from(format!("doc-body-{}", doc.path))).flex_1().min_h_0().overflow_y_scroll();
                if Room::now().stacked() {
                    // There is little height here, so all of it scrolls together.
                    return side.child(head).child(content.children(pills).child(text).children(self.doc_links(doc, cx)));
                }
                content.child(text).into_any_element()
            }
        };
        side.child(head).children(pills).child(content).children(self.doc_links(doc, cx))
    }

    fn doc_links(&self, doc: &Doc, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let title = |text: &'static str| small().flex_none().w(px(76.)).pt(px(4.)).text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child(text);
        let back = doc.backlinks.iter().enumerate().map(|(i, l)| {
            let path = l.source_path.clone();
            chip(("back", i), l.source_path.clone(), false).on_click(cx.listener(move |this, _, window, cx| this.open_doc(path.clone(), false, window, cx))).into_any_element()
        });
        let back: Vec<_> = back.collect();
        let mut seen = HashSet::new();
        let out: Vec<_> = doc.links.iter().filter(|l| seen.insert(l.target.clone())).enumerate().map(|(i, l)| {
            let (url, there) = (format!("wiki:{}", l.target), l.resolved_path.as_ref().is_some_and(|p| !p.is_empty()));
            let label = if there { l.target.clone() } else { format!("+ {}", l.target) };
            let chip = chip(("link", i), label, false).on_click(cx.listener(move |this, _, window, cx| this.doc_link(&url, window, cx)));
            if there { chip.into_any_element() } else { chip.border_dashed().into_any_element() }
        }).collect();
        if back.is_empty() && out.is_empty() {
            return None;
        }
        let line = |name: &'static str, chosen: Vec<AnyElement>| (!chosen.is_empty()).then(|| div().flex().gap_2().child(title(name)).child(chips().flex_1().children(chosen)));
        Some(col().id("doc-links").flex_none().max_h(px((Room::now().high * 0.2).min(150.))).overflow_y_scroll().gap(px(6.)).px_4().py_2().bg(rgb(RAIL)).border_t_1().border_color(rgb(LINE)).children(line("Linked from", back)).children(line("Links to", out)))
    }

    pub fn vault_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now = &self.state.snapshot.vault;
        Some(match self.vault.form.as_ref()? {
            Form::New { title, folder, template, .. } => {
                let path = path_of(folder, title.read(cx).value().trim()).unwrap_or_else(|| "Enter a title…".into());
                let folders = FOLDERS.map(|f| chip(SharedString::from(format!("into-{f}")), folder_name(f), *folder == f).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Form::New { folder, .. }) = &mut this.vault.form {
                        *folder = f;
                    }
                    cx.notify();
                })));
                let templates = TEMPLATES.map(|(id, name)| chip(SharedString::from(format!("template-{id}")), name, *template == id).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Form::New { template, .. }) = &mut this.vault.form {
                        *template = id;
                    }
                    cx.notify();
                })));
                let body = body("new-doc-form")
                    .child(field("Title", Input::new(title).bg(rgb(INSET))))
                    .child(field("Folder", chips().children(folders)).child(mono().child(format!("Path: {path}"))))
                    .child(field("Template", chips().children(templates)));
                let make = button("create-doc", if self.vault.sending() { "Creating…" } else { "Create document" }).primary().disabled(self.vault.sending()).on_click(cx.listener(|this, _, window, cx| this.create_doc(window, cx)));
                let foot = foot().justify_end().child(self.cancel("Cancel", cx)).child(make);
                self.modal(520., "New Vault Doc", format!("Creates a markdown document in {}'s isolated Vault.", now.called()), body, foot, cx)
            }
            Form::Rename { from, to, links } => {
                let switch = Switch::new("rename-links").checked(*links).on_click(cx.listener(|this, on: &bool, _, cx| {
                    if let Some(Form::Rename { links, .. }) = &mut this.vault.form {
                        *links = *on;
                    }
                    cx.notify();
                }));
                let body = body("rename-form").child(field("New path", Input::new(to).bg(rgb(INSET)).font_family(MONO))).child(setting("Update links", "Also changes the links to it in your other documents, and the title inside it if that is the old name.", switch));
                let go = button("rename", if self.vault.sending() { "Renaming…" } else { "Rename" }).primary().disabled(self.vault.sending()).on_click(cx.listener(|this, _, window, cx| this.rename_doc(window, cx)));
                self.modal(480., "Rename Document", from.clone(), body, foot().justify_end().child(self.cancel("Cancel", cx)).child(go), cx)
            }
            Form::Settings { from } => {
                let clean = button("clean", "Clean").outline().on_click(cx.listener(|this, _, window, cx| match this.vault_id() {
                    Ok(id) => this.change("vault_update_settings", json!({ "project": id, "cleanTemplates": true }), window, cx, |_, _, _| {}),
                    Err(why) => this.fail(why, window, cx),
                }));
                let into = from.clone();
                let browse = button("browse-import", "Browse…").outline().on_click(cx.listener(move |this, _, window, cx| this.browse_into(into.clone(), window, cx)));
                let body = body("vault-form")
                    .child(setting("Clean templates", "Removes template files that nobody changed. Your documents stay.", clean))
                    .child(field("Import folder (e.g. an Obsidian vault)", row().gap_2().child(div().flex_1().child(Input::new(from).bg(rgb(INSET)).font_family(MONO))).child(browse)).child(small().child("Files are copied into this project's Vault; originals are never modified.")));
                let go = button("import", if self.vault.sending() { "Importing…" } else { "Import notes" }).primary().disabled(self.vault.sending()).on_click(cx.listener(|this, _, window, cx| {
                    let Some(Form::Settings { from }) = &this.vault.form else { return };
                    let from = from.read(cx).value().trim().to_string();
                    match this.vault_id() {
                        _ if from.is_empty() => {}
                        Ok(id) => this.send_form("vault_update_settings", json!({ "project": id, "importFrom": from }), window, cx, |_, _, _, _| {}),
                        Err(why) => this.fail(why, window, cx),
                    }
                }));
                self.modal(560., "Project Vault Settings", format!("{} · {}", now.called(), now.path), body, foot().justify_end().child(self.cancel("Close", cx)).child(go), cx)
            }
        })
    }
}

fn plain(v: &Value) -> Option<String> {
    match v {
        Value::Null | Value::Object(_) | Value::Array(_) => None,
        Value::String(s) => Some(s.clone()),
        v => Some(v.to_string()),
    }
}

fn path_of(folder: &str, title: &str) -> Option<String> {
    let name = file_name(title);
    match (name.is_empty(), folder) {
        (true, _) => None,
        (_, "") => Some(format!("{name}.md")),
        _ => Some(format!("{folder}/{name}.md")),
    }
}

#[cfg(test)]
mod tests {
    use super::{FOLDER_FIRST, changed, folder_name, into_which, path_of, wished, with_links, without_head};
    use crate::Answer;
    use crate::folders::Is;
    use serde_json::json;

    #[test]
    fn a_document_is_only_written_over_when_it_is_known_to_be_the_same() {
        let now = |at: &str| Ok(Answer { text: String::new(), data: json!({ "updatedAt": at }) });
        assert_eq!([changed(now("1"), "1"), changed(now("2"), "1")], [Ok(false), Ok(true)]);
        assert_eq!(changed(Err("Note not found: 02-Notes/a.md".into()), "1"), Ok(false));
        assert_eq!(changed(Err("Luma's core is not running.".into()), "1"), Err("Luma's core is not running.".into()));
    }

    #[test]
    fn something_new_goes_into_the_open_folders_vault_or_says_why_not() {
        let open = |is| Some((r"D:\one", is));
        assert_eq!(into_which(open(Is::There), Ok("one")), Ok("one".into()));
        // The Vault that is known then is that of no folder.
        assert_eq!(into_which(None, Ok("general")), Err(FOLDER_FIRST.into()));
        assert_eq!(into_which(open(Is::There), Err("still reading")), Err("still reading".into()));
        assert_eq!(into_which(open(Is::Gone), Ok("one")), Err(r"The folder D:\one is gone.".into()));
        assert!(into_which(open(Is::Away), Err("still reading")).unwrap_err().contains("does not answer"));
    }

    #[test]
    fn links_outside_code_can_be_clicked() {
        assert_eq!(with_links("See [[A b|that]] and [[C#Head]].\n"), "See [that](<wiki:A b>) and [C#Head](<wiki:C>).\n");
        let code = "`[[A]]`\n```\n[[B]]\n```\n";
        assert_eq!(with_links(code), code);
        assert_eq!(with_links("[[open and more"), "[[open and more");
    }

    #[test]
    fn the_head_is_left_out() {
        assert_eq!(without_head("---\ntitle: A\n---\n\n# A\n"), "# A\n");
        assert_eq!(without_head("---\nno end\n"), "---\nno end\n");
        assert_eq!(without_head("# A\n---\n"), "# A\n---\n");
        assert_eq!(without_head("---\r\ntags:\r\n  - a\r\n- b\r\n\r\nmy-id.2: x: y\r\n---\r\ntext"), "text");
        assert_eq!(without_head("---\ntitle: A\nPriorität: hoch\nlinks:\n  up: b\n---\n# A\n"), "# A\n");
        // Text between two lines, and values that go on below their name.
        for whole in ["---\nJust a thought.\n---\nmore", "---\nNote:this\n---\n", "---\nsummary: |\n  long\n---\nmore", "---\ntitle: A\n- b\n---\nmore", "---\ntitle: A\n  b: c\n---\nmore", "---\n# A: b\n---\nmore", "---\nSee https://a.b\n---\n"] {
            assert_eq!(without_head(whole), whole);
        }
    }

    #[test]
    fn names_are_fit_for_windows() {
        assert_eq!(path_of("02-Notes", " a/b?: c ").as_deref(), Some("02-Notes/a-b- c.md"));
        assert_eq!(path_of("", "  "), None);
        assert_eq!(["C# notes", ".NET notes", "a [b]^", "..."].map(|title| path_of("", title)), [Some("C- notes.md".into()), Some("NET notes.md".into()), Some("a -b-.md".into()), None]);
        assert_eq!([wished("04-Decisions/Auth"), wished("TCP/IP"), wished("/x"), wished("")], [("04-Decisions", "Auth"), ("02-Notes", "TCP/IP"), ("02-Notes", "/x"), ("02-Notes", "")]);
        assert_eq!(folder_name("02-My_Notes"), "My Notes");
    }
}
