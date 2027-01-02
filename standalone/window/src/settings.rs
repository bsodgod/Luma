//! Settings: a page that leads to its parts, and one part at a time. Whoever comes new sees few words: what a setting
//! does in one line, and the rest of it once "?" is pressed.

mod home;
mod told;

pub use home::Part;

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
    /// What else there is to know, for whoever asks.
    more: &'static str,
    /// Each as it is saved, and in words.
    all: &'static [(&'static str, &'static str)],
}

/// How hard an agent thinks.
pub const EFFORTS: [(&str, &str); 3] = [("fast", "Fast"), ("balanced", "Balanced"), ("deep", "Deep")];

/// Its answers are the `PERMISSIONS`.
const MAY: Item = Item { key: "defaultPermissionMode", title: "Agents in the background", about: "The most they may do. Nobody is there to ask, so the rest is refused.", more: "This is about agents from \"+ Run agent\". Each gets what you pick for it, up to this.", all: &[] };
/// The others that the backend keeps: two for all agents, then those of agents that run alone, and the last for swarms.
const AGENTS: [Item; 6] = [
    Item { key: "autoFallback", title: "Use the second model", about: "If a model fails or is used up, the route's second one takes over.", more: "It never does when a model refuses. One that is paid by use never takes over from a plan.", all: &[] },
    Item { key: "logUsage", title: "Keep a usage log", about: "For the Usage page. It stays on this PC.", more: "", all: &[] },
    Item { key: "defaultEffort", title: "Effort", about: "How hard they think.", more: "You can choose another one for each agent. Swarms use the effort of each route.", all: &EFFORTS },
    Item { key: "defaultTimeoutSeconds", title: "Time limit", about: "An agent that takes longer is stopped.", more: "Swarms have no time limit.", all: &[("180", "3 min"), ("600", "10 min"), ("1200", "20 min"), ("3600", "60 min")] },
    Item { key: "strictMcpScoping", title: "Only the tools they need", about: "Saves tokens.", more: "An agent gets the Vault and the MCP servers of its route. Agents of a swarm get all your servers.", all: &[] },
    Item { key: "defaultConcurrency", title: "Agents at once", about: "Each takes about 400 MB of memory.", more: "How many of a swarm work at the same time.", all: &[("2", "2"), ("4", "4"), ("6", "6"), ("8", "8"), ("12", "12"), ("16", "16"), ("24", "24"), ("fit", "As many as fit")] },
];
/// How many of them are for all agents, and how many after those for agents that run alone.
const EVERY: usize = 2;
const ALONE: usize = 3;
const MANY: &str = "defaultConcurrency";
/// These two the window keeps itself.
const NOTICES: Item = Item { key: "notices", title: "Notifications", about: "From chats that are not on screen.", more: "", all: &[("off", "Off"), ("asks", "When it needs me"), ("all", "All")] };
const AWAKE: Item = Item { key: "awake", title: "Keep the PC awake", about: "While a model works. The screen may still turn off.", more: "Also while something waits to go on by itself within a day. Phone access keeps the PC awake too, even with this off.", all: &[] };

/// What the backend calls it, what the page calls it, and what that means.
type May = (&'static str, &'static str, &'static str);
/// The backend's permission modes, the strictest last, and what each lets a background agent do. Nobody can be asked
/// there, so whatever would need a yes is refused.
const PERMISSIONS: [May; 3] = [
    ("bypassPermissions", "Everything", "Read, change files and run any command."),
    ("acceptEdits", "Read and change files", "No commands. Tools of MCP servers work too."),
    ("default", "Only read", "No changes and no commands."),
];

/// What stands for that part where a feature's page is asked for.
pub const DOORS: Page = Page::More("doors");

/// What this page remembers.
pub struct Settings {
    /// The part on screen. Without one it is the page that leads to them.
    part: Option<Part>,
    /// What is looked for there.
    find: Entity<InputState>,
    /// What was clicked and the state does not show yet.
    clicked: HashMap<&'static str, Value>,
    import: Option<(Entity<InputState>, Subscription)>,
    _typing: Subscription,
}

impl Defaults {
    /// One of them, by the backend's name for it.
    fn now(&self, key: &str) -> Value {
        json!(self)[key].take()
    }
}

impl Settings {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));
        let _typing = cx.subscribe_in(&find, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.open_found(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        Self { part: None, find, clicked: HashMap::new(), import: None, _typing }
    }

    /// Back to the page that leads to the parts.
    pub fn home(&mut self) {
        self.part = None;
    }

    pub fn on(&self, part: Part) -> bool {
        self.part == Some(part)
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
        Value::Number(_) if key == MANY => Some(word),
        _ => None,
    })))
}

/// An answer the way the backend takes it. Some are numbers.
fn answered(word: &str) -> Value {
    word.parse::<u64>().map_or_else(|_| word.into(), Into::into)
}

/// How wide a part is.
pub fn wide() -> f32 {
    Room::now().page - 44.
}

/// A line of the page: a setting under a rule.
pub fn entry_line(title: &'static str, about: impl Into<SharedString>, control: impl IntoElement) -> Div {
    entry_more(title, about, "", control)
}

/// The same with more to know than its one line says. That comes up once the "?" after its name is pressed.
pub fn entry_more(title: &'static str, about: impl Into<SharedString>, more: impl Into<SharedString>, control: impl IntoElement) -> Div {
    labeled(col().child(Words { title, about: about.into(), more: more.into() }), control).gap_x_6().py(px(14.)).border_t_1().border_color(rgb(LINE))
}

/// What a setting is called and does.
#[derive(IntoElement)]
struct Words {
    title: &'static str,
    about: SharedString,
    more: SharedString,
}

impl RenderOnce for Words {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let title = div().font_weight(FontWeight::MEDIUM).child(self.title);
        if self.more.is_empty() {
            return col().gap(px(2.)).child(title).children((!self.about.is_empty()).then(|| say(self.about)));
        }
        let open = window.use_keyed_state(ElementId::from(SharedString::from(format!("more-{}", self.title))), cx, |_, _| false);
        let on = *open.read(cx);
        let ask = keyed(div().id(SharedString::from(format!("why-{}", self.title))))
            .test_support()
            .aria_label(format!("More about {}", self.title))
            .flex_none()
            .size(px(16.))
            .rounded_full()
            .border_1()
            .border_color(rgb(if on { DIM } else { EDGE }))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(10.5))
            .text_color(rgb(if on { TEXT } else { DIM }))
            .cursor_pointer()
            .hover(|d| d.text_color(rgb(TEXT)).border_color(rgb(DIM)))
            .child("?")
            .on_click(move |_, _, cx| open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            }));
        let more = on.then(|| div().pt(px(4.)).text_size(px(12.5)).text_color(rgb(SOFT)).child(self.more));
        col().gap(px(2.)).child(row().gap(px(7.)).child(title).child(ask)).children((!self.about.is_empty()).then(|| say(self.about))).children(more)
    }
}

/// A few lines that belong together, under a name. The first of a part has no room above it.
pub fn group(name: &'static str, about: &'static str) -> Div {
    heading(name, about, div()).pb(px(8.))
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
    pub fn settings_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.settings.on(Part::Keys).then(|| self.apikeys_again(cx))
    }

    /// A setting as the person last chose it.
    fn chosen(&self, key: &str) -> Value {
        // The backend takes no more than 8, so the window keeps the rest itself.
        if let Some(many) = self.parts.swarmwatch.many().filter(|_| key == MANY) {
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
        if key == MANY {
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
        self.keys.stop_recording();
        self.go(Page::Settings, window, cx);
        self.settings.part = Some(part);
        self.settings.find.update(cx, |find, cx| find.set_value("", window, cx));
        self.part_opened(window, cx);
        cx.notify();
    }

    /// What the part on screen shows is read anew.
    pub fn part_opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.settings.part {
            Some(Part::Keys) => self.apikeys_opened(window, cx),
            Some(Part::Voice) => self.speech_opened(cx),
            Some(Part::Doors) => self.parts.doors.look(),
            Some(Part::Artex) => self.artex_tune(window, cx),
            _ => {}
        }
    }

    pub fn settings_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(now) = self.settings.part else { return self.settings_home(cx) };
        let page = match now {
            Part::Permissions | Part::Agents | Part::About if !self.loaded => empty(self.waiting("Loading Luma…")),
            Part::General => self.general_part(cx),
            Part::Permissions => self.permissions_part(cx),
            Part::Agents => self.agents_part(cx),
            // All of it is the feature's own.
            Part::Instruct | Part::Computer | Part::Artex => col(),
            Part::Voice => self.voice_part(cx),
            Part::Keys => self.apikeys_part(cx),
            Part::Phone => self.phone_part(cx),
            Part::Shortcuts => self.shortcuts_part(cx),
            Part::About => self.about_part(cx),
            Part::Storage => self.storage_part(cx),
            Part::Doors => self.doors_page(cx),
            Part::Share => self.share_page(cx),
        };
        let more: Vec<_> = ALL.iter().flat_map(|f| f.settings).filter(|s| s.0 == now).filter_map(|(_, draw)| draw(self, cx)).collect();
        // Each part has its own place to scroll, so a new one starts at its top. A line under the pointer is a little wider than its text.
        let edge = px(if Room::now().tight() { 10. } else { 22. });
        let page = page.children(more).w_full().max_w(px(760.));
        div().id(("settings", now as usize)).size_full().overflow_y_scroll().px(edge).pt(px(6.)).pb(px(40.)).child(page).into_any_element()
    }

    fn item_lines(&self, items: &[Item], cx: &mut Context<Self>) -> Vec<Div> {
        let lines = items.iter().enumerate().map(|(i, item)| {
            let control = if item.all.is_empty() { self.toggle(item.key, cx).into_any_element() } else { self.choice(item, cx).into_any_element() };
            entry_more(item.title, item.about, item.more, control).when(i == 0, |d| d.border_t_0())
        });
        lines.collect()
    }

    fn agents_part(&self, cx: &mut Context<Self>) -> Div {
        let (every, rest) = AGENTS.split_at(EVERY);
        let (alone, swarms) = rest.split_at(ALONE);
        col()
            .children(self.item_lines(every, cx))
            .child(group("One agent alone", "Those you start with \"+ Run agent\"."))
            .children(self.item_lines(alone, cx))
            // What features add is about swarms too.
            .child(group("Swarms", ""))
            .children(self.item_lines(swarms, cx))
    }

    fn permissions_part(&self, cx: &mut Context<Self>) -> Div {
        let now = self.chosen(MAY.key);
        let may = PERMISSIONS.map(|(id, name, what)| {
            answer(SharedString::from(format!("{}-{id}", MAY.key)), now == id, name, what).on_click(cx.listener(move |this, _, window, cx| this.set_default(MAY.key, id.into(), window, cx)))
        });
        col()
            .child(entry_line("Your chats", "You choose in each chat, beside the message box: Read only, Ask, or Full access.", div()).border_t_0())
            .child(entry_more(MAY.title, MAY.about, MAY.more, div()).pb(px(6.)))
            .child(col().gap(px(2.)).mx(px(-10.)).pb(px(14.)).children(may))
    }

    fn general_part(&self, cx: &mut Context<Self>) -> Div {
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
        let scale = button("text-size", "Windows display settings").outline().on_click(|_, _, cx| cx.open_url("ms-settings:display"));
        col()
            // A phone does not get this one: it has no window to close.
            .child(entry_more("Keep running in the background", "Closing the window leaves Luma next to the clock.", "Chats, swarms and phone access go on. Right-click it there to quit. With this off, closing the window ends Luma.", tray).border_t_0())
            .child(entry_more(AWAKE.title, AWAKE.about, AWAKE.more, awake))
            .child(entry_more("Text size", "Luma follows the scale you set in Windows.", "A larger scale makes everything in Luma larger.", scale))
            .child(entry_more(NOTICES.title, NOTICES.about, NOTICES.more, self.notice_choice(cx)))
    }

    fn about_part(&self, cx: &mut Context<Self>) -> Div {
        let omp = &self.state.snapshot.omp;
        let state = if omp.installed { format!("Version {}, with {} models.", omp.version.as_deref().unwrap_or("?"), omp.total_models) } else { "Not installed, so no model can answer.".into() };
        let more = match &omp.binary {
            Some(path) if omp.installed => format!("The program that talks to the models for Luma. It is at {path}."),
            _ => "The program that talks to the models for Luma. START.txt in the Luma folder has the line that gets it, or see omp.sh. Then press Refresh.".into(),
        };
        let read = button("set-catalog", "Refresh").outline().on_click(cx.listener(|this, _, window, cx| this.read_catalog(window, cx)));
        let luma = format!("Version {}, with core {}. Made by bsodgod. MIT license.", env!("CARGO_PKG_VERSION"), self.state.version);
        col()
            .child(entry_line("Luma", luma, div()).border_t_0())
            .child(entry_more("OMP", state, more, dot(if omp.installed { GOOD } else { BAD })))
            .child(entry_line("New models", "Asks your providers which models they have now.", read))
    }

    fn storage_part(&self, cx: &mut Context<Self>) -> Div {
        let root = self.state.snapshot.vault.root_path.clone();
        let clean = button("clean-templates", "Clean up").outline().on_click(cx.listener(|this, _, window, cx| match this.vault_id() {
            Ok(id) => this.change("vault_update_settings", json!({ "project": id, "cleanTemplates": true }), window, cx, |_, _, _| {}),
            Err(why) => this.fail(why, window, cx),
        }));
        let place = div().font_family(MONO).text_size(px(12.)).text_color(rgb(SOFT)).child(root);
        col()
            .child(col().pb(px(14.)).child(entry_line("Vault", "The documents of all your projects are in this folder.", div()).border_t_0().pb(px(4.))).child(place))
            .child(entry_line("Old templates", "Removes template files of the Vault that nobody changed.", clean))
    }

    /// Copies what somebody wrote elsewhere into the Vault.
    pub fn import_line(&self, cx: &mut Context<Self>) -> Div {
        let import = button("import-folder", "Choose a folder…").outline().on_click(cx.listener(|this, _, window, cx| this.import_folder(window, cx)));
        entry_line("Notes from a folder", "Copies Markdown files, such as an Obsidian vault, into this project's Vault.", import)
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
        assert_eq!(is(MAY.key, json!("acceptEdits")), "Agents in the background: Read and change files");
        assert_eq!([is("defaultTimeoutSeconds", json!(600)), is("defaultTimeoutSeconds", json!(75))], ["Time limit: 10 min", "Time limit: 75 s"]);
        assert_eq!([is("autoFallback", json!(true)), is("defaultConcurrency", json!(5)), is("other", json!(1))], ["Use the second model: on", "Agents at once: 5", ""]);
        assert_eq!([is(MAY.key, json!("Read-only")), is("defaultEffort", json!("most")), is("autoFallback", json!("yes"))], ["Agents in the background: ?", "Effort: ?", "Use the second model: ?"]);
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
