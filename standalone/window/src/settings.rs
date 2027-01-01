//! Settings, a part at a time.

mod told;

use crate::{Answer, Luma, Page};
use crate::dialog::{body, foot};
use crate::features::ALL;
use crate::look::*;
use crate::notice::Notices;
use crate::menu::Rows;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

/// What new agents start with, as the backend keeps it.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Defaults {
    pub default_concurrency: u64,
    default_timeout_seconds: u64,
    default_permission_mode: String,
    pub default_effort: String,
    pub auto_fallback: bool,
    pub log_usage: bool,
    strict_mcp_scoping: bool,
}

/// A setting, as the page and a phone show it. One without answers is on or off.
struct Item {
    key: &'static str,
    title: &'static str,
    about: &'static str,
    /// Each as it is saved, and in words.
    all: &'static [(&'static str, &'static str)],
}

/// How hard an agent thinks.
pub const EFFORTS: [(&str, &str); 3] = [("fast", "Fast"), ("balanced", "Balanced"), ("deep", "Deep")];

/// Its answers are the `PERMISSIONS`.
const MAY: Item = Item { key: "defaultPermissionMode", title: "What an agent may do at most", about: "Each agent from \"+ Run agent\" gets what you pick for it, up to this.", all: &[] };
/// The others that the backend keeps.
const AGENTS: [Item; 6] = [
    Item { key: "defaultConcurrency", title: "Agents at once", about: "How many of a swarm work at once, at about 400 MB each.", all: &[("2", "2"), ("4", "4"), ("6", "6"), ("8", "8"), ("12", "12"), ("16", "16"), ("24", "24"), ("fit", "As many as fit")] },
    Item { key: "defaultTimeoutSeconds", title: "Longest time", about: "A \"+ Run agent\" run that takes longer is stopped. Swarms have no limit of time.", all: &[("180", "3 min"), ("600", "10 min"), ("1200", "20 min"), ("3600", "60 min")] },
    Item { key: "defaultEffort", title: "Effort", about: "How hard an agent from \"+ Run agent\" thinks unless you say otherwise. Swarms use the effort of each route.", all: &EFFORTS },
    Item { key: "strictMcpScoping", title: "Only the tools a route needs", about: "An agent from \"+ Run agent\" gets the Vault and the MCP servers of its route, which saves tokens. Agents of a swarm get all your servers.", all: &[] },
    Item { key: "autoFallback", title: "Use the fallback", about: "When a model fails or is out of quota, the route's second model takes over. It never does when a model refuses, and one that is paid by use never takes over from a plan.", all: &[] },
    Item { key: "logUsage", title: "Keep a usage log", about: "Writes what agents used to a file on this computer, for the Usage page.", all: &[] },
];
/// These two the window keeps itself.
const NOTICES: Item = Item { key: "notices", title: "Notices", about: "Windows tells you about chats that are not on screen.", all: &[("off", "Off"), ("asks", "When it needs me"), ("all", "All")] };
const AWAKE: Item = Item { key: "awake", title: "Stay awake", about: "The computer does not go to sleep while a model works, or while something waits to go on by itself within a day. The screen still may. Phone access keeps it awake too, also with this off.", all: &[] };

/// What the backend calls it, what the page calls it, and what that means.
type May = (&'static str, &'static str, &'static str);
/// The backend's permission modes, the strictest last, and what each lets a background agent do. Nobody can be asked
/// there, so whatever would need a yes is refused.
const PERMISSIONS: [May; 3] = [
    ("bypassPermissions", "Everything", "It reads, changes files and runs any command without asking."),
    ("acceptEdits", "Read and change files", "It runs no commands. The tools of its MCP servers work without asking."),
    ("default", "Only read", "Changing files and running commands is refused."),
];

/// The page shows one of these at a time.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Part {
    #[default]
    Agents,
    Instruct,
    Computer,
    Artex,
    Talking,
    Notices,
    Keys,
    Phone,
    Doors,
    Shortcuts,
    Kept,
    Share,
}

/// What stands for that part where a feature's page is asked for.
pub const DOORS: Page = Page::More("doors");

const PARTS: [(Part, &str); 12] = [
    (Part::Agents, "Agents"),
    (Part::Instruct, "Instructions"),
    (Part::Computer, "Computer"),
    (Part::Artex, "Artex"),
    (Part::Talking, "Talking"),
    (Part::Notices, "Notices and power"),
    (Part::Keys, "API keys"),
    (Part::Phone, "Phone"),
    (Part::Doors, "Doors"),
    (Part::Shortcuts, "Shortcuts"),
    (Part::Kept, "OMP and Vault"),
    (Part::Share, "Share and about"),
];

/// What this page remembers.
pub struct Settings {
    part: Part,
    /// What was clicked and the state does not show yet.
    clicked: HashMap<&'static str, Value>,
    import: Option<(Entity<InputState>, Subscription)>,
}

impl Defaults {
    /// One of them, by the backend's name for it.
    fn now(&self, key: &str) -> Value {
        json!(self)[key].take()
    }
}

impl Settings {
    pub fn new(_window: &mut Window, _cx: &mut Context<Luma>) -> Self {
        Self { part: Part::default(), clicked: HashMap::new(), import: None }
    }

    /// Turns to the API keys.
    pub fn show_keys(&mut self) {
        self.part = Part::Keys;
    }

    pub fn on(&self, part: Part) -> bool {
        self.part == part
    }

    pub fn on_share(&self) -> bool {
        self.part == Part::Share
    }

    /// Closes the dialog of this page.
    pub fn close_form(&mut self) {
        self.import = None;
    }
}

/// A setting by the backend's name for it, in the words of this page: what it is called, and what this value of it means,
/// if it is one that the setting can have.
pub(crate) fn told(key: &str, value: &Value) -> Option<(&'static str, Option<String>)> {
    let item = std::iter::once(&MAY).chain(&AGENTS).find(|item| item.key == key)?;
    let word = value.as_str().map_or_else(|| value.to_string(), Into::into);
    let all = if key == MAY.key { PERMISSIONS.map(|p| (p.0, p.1)).to_vec() } else { item.all.to_vec() };
    let named = all.iter().find(|a| a.0 == word).map(|a| a.1.to_string());
    Some((item.title, named.or_else(|| match value {
        Value::Bool(on) if all.is_empty() => Some(if *on { "on" } else { "off" }.into()),
        Value::Number(_) if key == "defaultTimeoutSeconds" => Some(word + " s"),
        Value::Number(_) if key == "defaultConcurrency" => Some(word),
        _ => None,
    })))
}

/// An answer the way the backend takes it. Some are numbers.
fn answered(word: &str) -> Value {
    word.parse::<u64>().map_or_else(|_| word.into(), Into::into)
}

/// The list of parts, and what lies between it and the part.
const LIST: f32 = 170.;
const BETWEEN: f32 = 36.;

/// The list of parts does not fit beside the part, so it stands above.
fn narrow() -> bool {
    Room::now().page < 700.
}

/// How wide a part is.
pub fn wide() -> f32 {
    let page = Room::now().page - 44.;
    if narrow() { page } else { page - LIST - BETWEEN }
}

/// The head of a part. Under the list its name is in sight already.
pub fn opening(title: &'static str, about: &'static str) -> Div {
    if narrow() { say(about).pb(px(12.)) } else { heading(title, about, div()).pt_0() }
}

/// The same with a button at its right.
pub fn opening_with(title: &'static str, about: &'static str, control: impl IntoElement) -> Div {
    if narrow() { labeled(say(about), control).pb(px(12.)) } else { heading(title, about, control).pt_0() }
}

/// A line of the page: a setting under a rule.
pub fn entry_line(title: &'static str, about: impl Into<SharedString>, control: impl IntoElement) -> Div {
    let words = col().gap(px(2.)).child(div().font_weight(FontWeight::MEDIUM).child(title)).child(say(about));
    labeled(words, control).gap_x_6().py(px(14.)).border_t_1().border_color(rgb(LINE))
}

/// The mark in front of one of a few answers.
pub fn mark(on: bool) -> Div {
    div().flex_none().size(px(14.)).rounded_full().border_1().border_color(rgb(if on { LIGHT } else { DIM })).flex().items_center().justify_center().when(on, |d| d.child(dot(LIGHT)))
}

/// One of a few answers under each other, each with what it means. The caller says what a click does.
pub fn answer(id: impl Into<ElementId>, on: bool, title: impl Into<SharedString>, about: impl Into<SharedString>) -> impl StatefulInteractiveElement + IntoElement {
    let title = title.into();
    keyed(row().id(id))
        .test_support()
        .aria_label(title.clone())
        .items_start()
        .gap(px(12.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(9.))
        .cursor_pointer()
        .when(on, |d| d.bg(rgb(HOVER)))
        .hover(|d| d.bg(rgb(HOVER)))
        .child(mark(on).mt(px(3.)))
        .child(col().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).child(title)).child(say(about)))
}

/// What the form of such an agent offers when it may do this at most, and which of them it starts with. That one never
/// runs commands: whoever wants that picks it.
fn offered(most: &str) -> (&'static [May], &'static May) {
    let from = PERMISSIONS.iter().position(|p| p.0 == most).unwrap_or(PERMISSIONS.len() - 1);
    (&PERMISSIONS[from..], &PERMISSIONS[from.max(1)])
}

impl Luma {
    /// Runs after the state was read again.
    pub fn sync_settings(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        let now = &self.state.snapshot.settings;
        self.settings.clicked.retain(|key, value| now.now(key) != *value);
    }

    /// The buttons at the right of the page's title.
    pub fn settings_actions(&self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }

    /// A setting as the person last chose it.
    fn chosen(&self, key: &str) -> Value {
        // The backend takes no more than 8, so the window keeps the rest itself.
        if let Some(many) = self.parts.swarmwatch.many().filter(|_| key == AGENTS[0].key) {
            return many;
        }
        self.settings.clicked.get(key).cloned().unwrap_or_else(|| self.state.snapshot.settings.now(key))
    }

    /// What an agent of "+ Run agent" can be given, and what it gets if `picked` is none of that.
    pub fn agent_may(&self, picked: &str) -> (&'static [May], &'static May) {
        let (all, first) = offered(self.chosen(MAY.key).as_str().unwrap_or_default());
        (all, all.iter().find(|p| p.0 == picked).unwrap_or(first))
    }

    /// One choice out of a few numbers or words.
    fn choice(&self, &Item { key, all, .. }: &Item, cx: &mut Context<Self>) -> Div {
        let now = self.chosen(key);
        segment().children(all.iter().map(|&(word, label)| {
            keyed(part(SharedString::from(format!("{key}-{word}")), label, now == answered(word))).on_click(cx.listener(move |this, _, window, cx| this.set_default(key, answered(word), window, cx)))
        }))
    }

    fn notice_choice(&self, cx: &mut Context<Self>) -> Div {
        segment().children([Notices::Off, Notices::Asks, Notices::All].into_iter().zip(NOTICES.all).map(|(value, &(_, label))| {
            keyed(part(SharedString::from(format!("notices-{label}")), label, self.saved.notices == value)).on_click(cx.listener(move |this, _, window, cx| {
                this.saved.notices = value;
                this.save(window, cx);
                cx.notify();
            }))
        }))
    }

    fn toggle(&self, key: &'static str, cx: &mut Context<Self>) -> Switch {
        Switch::new(key).checked(self.chosen(key) == true).on_click(cx.listener(move |this, on: &bool, window, cx| this.set_default(key, (*on).into(), window, cx)))
    }

    fn set_default(&mut self, key: &'static str, value: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.put_default(key, value, window, cx, |this, answer, window, cx| match answer {
            Ok(answer) => this.say(answer.text.lines().next().unwrap_or("Saved").to_string(), window, cx),
            Err(why) => this.fail(why, window, cx),
        });
    }

    /// Has the backend save a setting. `then` hears how it went.
    fn put_default(&mut self, key: &'static str, value: Value, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Answer, String>, &mut Window, &mut Context<Self>) + 'static) {
        if key == AGENTS[0].key {
            match self.parts.swarmwatch.keep_many(&value) {
                Ok(false) => {}
                all => {
                    then(self, all.map(|_| Answer { text: String::new(), data: Value::Null }), window, cx);
                    return cx.notify();
                }
            }
        }
        self.settings.clicked.insert(key, value.clone());
        self.request(json!({ "tool": "ai_hub_update_settings", "args": { key: value } }), window, cx, move |this, answer, window, cx| {
            if answer.is_err() {
                this.settings.clicked.remove(key);
            }
            then(this, answer, window, cx);
            this.refresh(window, cx);
        });
        cx.notify();
    }

    /// Opens the page at this part.
    pub fn open_settings(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.part = part;
        self.keys.stop_recording();
        self.go(Page::Settings, window, cx);
    }

    /// What the part on screen shows is read anew.
    pub fn part_opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.settings.part {
            Part::Keys => self.apikeys_opened(window, cx),
            Part::Talking => self.speech_opened(cx),
            Part::Doors => self.parts.doors.look(),
            Part::Artex => self.artex_tune(window, cx),
            _ => {}
        }
    }

    pub fn settings_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let (room, now) = (Room::now(), self.settings.part);
        let page = match now {
            Part::Agents if !self.loaded => empty(self.waiting("Loading Luma…")),
            Part::Agents => self.agents_part(cx),
            // All of it is the feature's own.
            Part::Instruct | Part::Computer | Part::Artex => col(),
            Part::Talking => self.voice_part(cx),
            Part::Notices => self.notices_part(cx),
            Part::Keys => self.apikeys_part(cx),
            Part::Phone => col().child(opening("Phone", "Read your chats, write, and answer questions while you are away.")).child(self.phone_part(cx)),
            Part::Shortcuts => self.shortcuts_part(cx),
            Part::Kept if !self.loaded => empty(self.waiting("Loading Luma…")),
            Part::Kept => self.kept_part(cx),
            Part::Doors => col().child(opening("Doors", "Start chats from other programs on this PC.")).child(self.doors_page(cx)),
            Part::Share => col().child(opening("Share and about", "Hand your setup to a friend, take one in, or bring in old chats.")).child(self.share_page(cx)),
        };
        let name = PARTS.iter().find(|p| p.0 == now).map_or("", |p| p.1);
        let more: Vec<_> = ALL.iter().filter_map(|f| f.settings.filter(|s| s.0 == name)).filter_map(|(_, draw)| draw(self, cx)).collect();
        let page = page.children(more);
        let open = |to: Part| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.settings.part = to;
                this.part_opened(window, cx);
                this.keys.stop_recording();
                cx.notify();
            })
        };
        // Something that came in by a door asks the person.
        let doors = self.badge(DOORS).1;
        let live = |to: Part| doors.filter(|_| to == Part::Doors);
        // Each part has its own place to scroll, so a new one starts at its top. A line under the pointer is a little wider than its text.
        let at = PARTS.iter().position(|p| p.0 == now).unwrap_or_default();
        let page = div().id(("settings", at)).flex_1().min_w_0().min_h_0().overflow_y_scroll().mx(px(-10.)).px(px(10.)).pb(px(40.)).child(page.w_full().max_w(px(760.)));
        if narrow() {
            let parts = PARTS.map(|(to, name)| keyed(part(SharedString::from(format!("settings-{name}")), if to == Part::Notices { "Notices" } else { name }, to == now)).on_click(open(to)));
            let edge = px(if room.tight() { 10. } else { 22. });
            return col().size_full().px(edge).child(row().flex_none().pt(px(10.)).pb(px(16.)).child(segment().flex_wrap().flex_shrink(1.).children(parts))).child(page).into_any_element();
        }
        let parts = PARTS.map(|(to, name)| keyed(entry(SharedString::from(format!("settings-{name}")), to == now)).aria_label(name).text_color(rgb(if to == now { TEXT } else { SOFT })).when(to == now, |d| d.font_weight(FontWeight::MEDIUM)).child(row().gap_2().child(name).children(live(to).map(dot))).on_click(open(to)));
        div().flex().size_full().px(px(22.)).pt(px(18.)).gap(px(BETWEEN)).child(col().flex_none().w(px(LIST)).gap(px(2.)).children(parts)).child(page).into_any_element()
    }

    fn agents_part(&self, cx: &mut Context<Self>) -> Div {
        let now = self.chosen(MAY.key);
        let may = PERMISSIONS.map(|(id, name, what)| {
            answer(SharedString::from(format!("{}-{id}", MAY.key)), now == id, name, what).on_click(cx.listener(move |this, _, window, cx| this.set_default(MAY.key, id.into(), window, cx)))
        });
        let lines = AGENTS.iter().enumerate().map(|(i, item)| {
            let control = if item.all.is_empty() { self.toggle(item.key, cx).into_any_element() } else { self.choice(item, cx).into_any_element() };
            entry_line(item.title, item.about, control).when(i == 0, |d| d.border_t_0())
        });
        col()
            .child(opening("Agents", "For agents that work in the background. Chats in this window still ask you."))
            .child(col().gap(px(4.)).p(px(8.)).mb(px(14.)).rounded(px(12.)).bg(rgb(RAISED)).child(div().px(px(12.)).pt(px(6.)).pb(px(2.)).font_weight(FontWeight::MEDIUM).child(MAY.title)).child(say(MAY.about).px(px(12.)).pb(px(4.))).children(may))
            .children(lines)
    }

    fn notices_part(&self, cx: &mut Context<Self>) -> Div {
        let awake = Switch::new("awake").checked(self.saved.awake).on_click(cx.listener(|this, on: &bool, window, cx| {
            this.saved.awake = *on;
            this.stay_awake(cx);
            this.save(window, cx);
            cx.notify();
        }));
        let tray = Switch::new("tray").checked(self.saved.tray).on_click(cx.listener(|this, on: &bool, window, cx| {
            this.saved.tray = *on;
            this.show_sign();
            this.save(window, cx);
            cx.notify();
        }));
        let scale = button("text-size", "Open Windows' display page").outline().on_click(|_, _, cx| cx.open_url("ms-settings:display"));
        col()
            .child(opening("Notices and power", "What happens while you do something else."))
            .child(entry_line(NOTICES.title, NOTICES.about, self.notice_choice(cx)))
            .child(entry_line(AWAKE.title, AWAKE.about, awake))
            // A phone does not get this one: it has no window to close.
            .child(entry_line("Keep running when the window is closed", "Luma stays next to the clock, and chats, swarms and phone access go on. Right-click it there to quit. With this off, closing the window ends Luma.", tray))
            .child(entry_line("Size of the text", "Luma follows the display scale of Windows. A larger scale makes everything in Luma larger.", scale))
    }

    fn kept_part(&self, cx: &mut Context<Self>) -> Div {
        let (omp, root) = (&self.state.snapshot.omp, self.state.snapshot.vault.root_path.clone());
        let place = |path: String| div().min_w_0().font_family(MONO).text_size(px(12.)).text_color(rgb(SOFT)).child(path);
        let state = if omp.installed { format!("Version {}, with {} models", omp.version.as_deref().unwrap_or("?"), omp.total_models) } else { "Not installed. START.txt in the Luma folder has the line that gets it, or see omp.sh. Then press Refresh catalog.".into() };
        let state = row().items_start().gap_2().child(div().pt(px(7.)).child(dot(if omp.installed { GOOD } else { BAD }))).child(div().flex_1().min_w_0().child(state));
        let read = button("set-catalog", "Refresh catalog").outline().on_click(cx.listener(|this, _, window, cx| this.read_catalog(window, cx)));
        let clean = button("clean-templates", "Clean templates").outline().on_click(cx.listener(|this, _, window, cx| match this.vault_id() {
            Ok(id) => this.change("vault_update_settings", json!({ "project": id, "cleanTemplates": true }), window, cx, |_, _, _| {}),
            Err(why) => this.fail(why, window, cx),
        }));
        let import = button("import-folder", "Import folder…").outline().on_click(cx.listener(|this, _, window, cx| this.import_folder(window, cx)));
        col()
            .child(heading("OMP", "The program that talks to the models for Luma.", div()).pt_0())
            .child(col().gap(px(4.)).pb(px(14.)).child(state).children(omp.binary.clone().filter(|_| omp.installed).map(|path| place(path).pl(px(15.)))))
            .child(entry_line("Models", "Asks the providers again which models they have.", read))
            .child(heading("Vault", "The documents of all your projects.", div()))
            .child(place(root).pb(px(14.)))
            .child(entry_line("Import notes", "Copies the Markdown files of a folder, such as an Obsidian vault, into this project's Vault.", import))
            .child(entry_line("Clean templates", "Removes old template files that nobody changed. Your documents stay.", clean))
    }

    fn import_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let from = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\path\to\obsidian-vault"));
        from.update(cx, |from, cx| from.focus(window, cx));
        let heard = cx.subscribe_in(&from, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.import_notes(window, cx);
            }
        });
        self.settings.import = Some((from, heard));
        cx.notify();
    }

    fn import_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((from, _)) = &self.settings.import else { return };
        let from = from.read(cx).value().trim().to_string();
        match self.vault_id() {
            _ if from.is_empty() => {}
            Ok(id) => self.change("vault_update_settings", json!({ "project": id, "importFrom": from }), window, cx, |this, _, _| this.settings.import = None),
            Err(why) => self.fail(why, window, cx),
        }
    }

    pub fn settings_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (from, _) = self.settings.import.as_ref()?;
        let into = from.clone();
        let browse = button("browse-notes", "Browse…").outline().on_click(cx.listener(move |this, _, window, cx| this.browse_into(into.clone(), window, cx)));
        let content = body("import-form").child(field("Folder", row().gap_2().child(div().flex_1().child(Input::new(from).bg(rgb(INSET)).font_family(MONO))).child(browse)).child(say("The files in the folder stay as they are.")));
        let go = button("import-notes", "Import notes").primary().on_click(cx.listener(|this, _, window, cx| this.import_notes(window, cx)));
        let foot = foot().justify_end().child(self.cancel("Cancel", cx)).child(go);
        Some(self.modal(520., "Import notes", "Copies every Markdown file of a folder, such as an Obsidian vault, into this project's Vault.", content, foot, cx))
    }

    /// What a right click anywhere on the page offers.
    pub fn settings_menu(&self, rows: Rows) -> Rows {
        rows.add("Run agent", |this, window, cx| this.run_agent(Default::default(), window, cx)).add("Search Vault", |this, window, cx| this.open_palette(crate::palette::Only::Vault, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{AGENTS, Defaults, MAY, offered, told};
    use serde_json::{from_value, json};

    #[test]
    fn an_agent_runs_commands_only_if_that_is_picked() {
        let all = |most: &str| (offered(most).0.len(), offered(most).1.0);
        assert_eq!([all("bypassPermissions"), all("acceptEdits"), all("default"), all("")], [(3, "acceptEdits"), (2, "acceptEdits"), (1, "default"), (1, "default")]);
    }

    #[test]
    fn a_setting_is_told_in_the_words_of_the_page() {
        let is = |key, value| told(key, &value).map(|(title, value)| format!("{title}: {}", value.unwrap_or("?".into()))).unwrap_or_default();
        assert_eq!(is(MAY.key, json!("acceptEdits")), "What an agent may do at most: Read and change files");
        assert_eq!([is("defaultTimeoutSeconds", json!(600)), is("defaultTimeoutSeconds", json!(75))], ["Longest time: 10 min", "Longest time: 75 s"]);
        assert_eq!([is("autoFallback", json!(true)), is("defaultConcurrency", json!(5)), is("other", json!(1))], ["Use the fallback: on", "Agents at once: 5", ""]);
        assert_eq!([is(MAY.key, json!("Read-only")), is("defaultEffort", json!("most")), is("autoFallback", json!("yes"))], ["What an agent may do at most: ?", "Effort: ?", "Use the fallback: ?"]);
        // Everything the backend keeps has its words here.
        let all = json!(Defaults::default());
        assert!(all.as_object().unwrap().keys().all(|key| told(key, &all[key]).is_some()) && all.as_object().unwrap().len() == AGENTS.len() + 1);
    }

    #[test]
    fn a_setting_is_read_by_the_name_it_is_saved_under() {
        for (key, value) in [("strictMcpScoping", json!(true)), ("autoFallback", json!(true)), ("logUsage", json!(true)), ("defaultConcurrency", json!(6)), ("defaultTimeoutSeconds", json!(180)), ("defaultPermissionMode", json!("default")), ("defaultEffort", json!("deep"))] {
            assert_eq!(from_value::<Defaults>(json!({ key: value })).unwrap().now(key), value);
            assert_ne!(Defaults::default().now(key), value);
        }
    }
}
