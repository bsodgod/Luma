#![windows_subsystem = "windows"]
//! Luma in its own window. Luma's backend and OMP do the work; this shows it.

mod afar;
mod ahead;
mod apart;
mod artex;
mod apikeys;
mod beside;
mod board;
mod bringin;
mod changed;
mod chat;
mod check;
mod chief;
mod code;
mod computer;
mod crash;
mod cyber;
mod desk;
mod dialog;
mod done;
mod doors;
mod features;
mod findings;
mod disasm;
mod folders;
mod form;
mod goto;
mod graph;
mod hand;
mod history;
mod hop;
mod helpers;
mod hub;
mod idalog;
mod instruct;
mod jobs;
mod keep;
mod keys;
mod knew;
mod layers;
mod link;
mod list;
mod lights;
mod look;
mod many;
mod market;
mod mcps;
mod menu;
mod net;
mod notes;
mod notice;
mod omp;
mod palette;
mod permits;
mod phone;
mod picker;
mod wisp;
mod providers;
mod quick;
mod question;
mod recipes;
mod refusals;
mod routing;
mod saved;
mod sessions;
mod settings;
mod share;
mod shelf;
mod skills;
mod spent;
mod squad;
mod steps;
mod swarm;
mod swarmwatch;
mod tray;
mod undo;
mod update;
mod usage;
mod vault;
mod versus;
mod voice;
mod work;

use chat::Chat;
use futures::StreamExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Icon, IconName, Selectable as _, Sizable as _, TitleBar, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use link::Link;
use menu::{Aim, aimed};
use look::*;
use notice::News;
use palette::Only;
use saved::Saved;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

actions!(luma, [CloseDialog]);

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Chat,
    Swarm,
    Vault,
    Providers,
    Routing,
    Disassembler,
    Mcps,
    Notes,
    Usage,
    Settings,
    /// That of a feature, by its id.
    More(&'static str),
}

/// A page in the sidebar: its name there, its title, and its icon.
type Entry = (Page, &'static str, &'static str, &'static str);

const PROJECT: [Entry; 3] = [
    (Page::Swarm, "Swarm", "Agents and swarms", "waypoints"),
    (Page::Vault, "Vault", "Vault", "library"),
    (Page::Disassembler, "Reversing", "Reversing", "binary"),
];
const GLOBAL: [Entry; 6] = [
    (Page::Providers, "Providers", "Providers", "key-round"),
    (Page::Routing, "Routing", "Routing", "split"),
    (Page::Mcps, "MCPs", "MCP servers", "plug"),
    (Page::Notes, "Notes", "Notes for every chat", "notebook-pen"),
    (Page::Usage, "Usage", "Usage and limits", "gauge"),
    (Page::Settings, "Settings", "Settings", "settings"),
];

/// Made from `docs/pages`.
pub const DOCS: &str = "https://bsodgod.github.io/Luma/";

/// What waits for the person stands right under the chats.
const FIRST: Page = Page::More("work");

/// The pages about programs. They share one line of the sidebar, and are its tabs.
const REVERSING: [(Page, &str); 4] = [(Page::More("code"), "Code"), (Page::Disassembler, "Disassembler"), (Page::More("findings"), "Findings"), (Page::More("idalog"), "IDA changes")];

/// The page whose line in the sidebar this one is found under.
fn seat(page: Page) -> Page {
    match page {
        _ if REVERSING.iter().any(|t| t.0 == page) => Page::Disassembler,
        settings::DOORS => Page::Settings,
        page => page,
    }
}

/// The groups of the sidebar. The pages that came with Luma keep their places, so those of the features come after them.
fn groups() -> [(&'static str, Vec<Entry>); 3] {
    [
        ("This project", PROJECT.into_iter().chain(features::pages(true)).filter(|p| seat(p.0) == p.0).collect()),
        ("Every project", GLOBAL.to_vec()),
        ("More", features::pages(false).filter(|p| p.0 != FIRST && seat(p.0) == p.0).collect()),
    ]
}

/// How far reading the state is. It keeps the backend busy for a second or more, so one is enough.
#[derive(Clone, Copy, PartialEq)]
enum Reading {
    No,
    Yes,
    /// Something changed since it began.
    Again,
}

/// A tool's answer: its words, and its data.
#[derive(Debug, PartialEq)]
pub struct Answer {
    pub text: String,
    pub data: Value,
}

const STOPPED: &str = "Luma's core is not running. Press Start again at the top, then try once more.";
const RESTARTED: &str = "Luma's core was started again before it answered. Try once more.";
/// Why nothing goes into the Vault of a folder that was only just opened.
pub const READING: &str = "Luma is still reading this folder. Try again in a moment.";
/// How old, in milliseconds, the figures of the plans may be when something starts by itself.
pub const FRESH: u64 = 60_000;
/// A core that ran for so long before it stopped is started again as if it never had.
const LASTS: Duration = Duration::from_secs(600);

/// A core that takes longer than this to say how things stand hangs. All that it waits for on the way gives up sooner.
const SILENT: Duration = Duration::from_secs(90);

/// Whether what was read at this time is too old by now. A time that is still to come is old too, for the clock was set back.
pub fn old(seen: u64, now: u64, most: u64) -> bool {
    seen > now || now - seen > most
}

/// How long after its end the core is started again, by how often that was done already. After the last time it is up to
/// the person.
fn again_after(tries: usize) -> Option<Duration> {
    [5, 30, 120].get(tries).map(|seconds| Duration::from_secs(*seconds))
}

/// The same in words.
fn when(wait: Duration) -> String {
    match wait.as_secs() {
        ..=10 => "in a moment".into(),
        seconds @ ..60 => format!("in {seconds} seconds"),
        seconds => format!("in {} minutes", seconds / 60),
    }
}

/// Whether the core hangs, by how long ago it was asked for a state that is not there yet.
fn hangs(asked: Option<Duration>) -> bool {
    asked.is_some_and(|since| since > SILENT)
}

/// Whether a state that was asked for with one folder open is about the folder that is open now.
fn about_here(loaded: bool, about: Option<&String>, now: Option<&String>) -> bool {
    loaded && about.is_some() && about == now
}

/// Whether this is why there was no answer, and not the backend's own no. Then nothing is decided.
pub fn unanswered(why: &str) -> bool {
    [STOPPED, RESTARTED].contains(&why)
}

/// The kind of notice that says so.
struct Unanswered;

/// How a notice ends that says that a skill is off. It goes when one is switched on.
pub const SWITCH_ON: &str = "Switch it on under Skills, plugins.";
struct SwitchedOff;

/// What the backend answered, or why there is no answer. Whoever asked waits for it, so there is always one of the two.
fn heard(answer: Option<Value>, same_run: bool) -> Result<Answer, String> {
    let mut answer = answer.ok_or(if same_run { STOPPED } else { RESTARTED })?;
    let text = |key: &str| answer[key].as_str().map(str::to_string);
    if answer["ok"] == true {
        return Ok(Answer { text: text("text").unwrap_or_default(), data: answer["data"].take() });
    }
    // What follows the first line is a long report about everything.
    let why = text("error").or(text("text")).unwrap_or_default();
    Err(why.lines().find(|l| !l.trim().is_empty()).unwrap_or("Luma's core refused that.").to_string())
}

pub struct Luma {
    hub: Option<Link>,
    /// Counts the backends started, so that the end of an old one is not taken for the new one's.
    run: usize,
    /// Why there is no backend.
    stopped: Option<SharedString>,
    /// How often it was started again by itself.
    tries: usize,
    /// It will be once more.
    returns: bool,
    state: hub::State,
    /// The state has arrived.
    loaded: bool,
    /// The folder it is about, and when it arrived.
    about: Option<String>,
    seen: u64,
    /// When the settings of OMP were changed that it was asked about last.
    settled: Option<SystemTime>,
    reading: Reading,
    /// When the backend was asked for it, until it answers.
    waits: Option<Instant>,
    /// Why the state could not be read last time.
    unread: Option<String>,
    /// The person pressed Refresh and is told when it is done.
    asked: bool,
    /// The next state is read without what the core remembers of OMP's answers.
    fresh: bool,
    page: Page,
    /// The tab of "Reversing" that was open last.
    reversing: Page,
    saved: Saved,
    chats: Vec<Chat>,
    /// The chat on screen.
    current: String,
    /// The message to go to, and the one that was found.
    goal: Option<chat::Goal>,
    found: Option<(String, usize)>,
    /// The divider next to the chat is being dragged.
    pulling: bool,
    scroller: Entity<MessageScrollerState>,
    input: Entity<TextareaState>,
    picker: picker::Picker,
    /// The forms being filled in, by the id of their question.
    sheets: HashMap<String, question::Sheet>,
    routing: routing::Routing,
    providers: providers::Providers,
    vault: vault::Vault,
    history: history::History,
    swarm: swarm::Swarm,
    board: board::Board,
    notes: notes::Notes,
    mcps: mcps::Mcps,
    usage: usage::Usage,
    parts: features::Parts,
    settings: settings::Settings,
    share: share::Share,
    disasm: disasm::Disasm,
    phone: phone::Phone,
    changes: chat::changes::Changes,
    /// "Are you sure?", while it is asked.
    confirm: Option<dialog::Confirm>,
    /// What the last right click was on.
    aim: Option<menu::Aim>,
    keys: keys::Keys,
    palette: Option<palette::Palette>,
    voice: voice::Voice,
    /// A dialog is on screen.
    dialog_open: bool,
    layers: layers::Layers,
    /// How far the sidebar is scrolled, and the page whose line was brought into sight last.
    nav: (ScrollHandle, Cell<Page>),
    naming: Option<list::Naming>,
    /// Keeps the computer awake for as long as it is here, and why.
    awake: Option<(&'static str, ActivityGuard)>,
    focus: FocusHandle,
    _typing: Subscription,
}

impl Luma {
    fn new(saved: Saved, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).placeholder("Message the model").auto_grow(1, 10).submit_on_enter(true));
        let _typing = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| if let InputEvent::PressEnter { shift: false, secondary } = event && !this.covered() { this.send(*secondary, window, cx) });
        let mut this = Self {
            hub: None,
            run: 0,
            stopped: None,
            tries: 0,
            returns: false,
            state: hub::State::default(),
            loaded: false,
            about: None,
            seen: 0,
            settled: None,
            reading: Reading::No,
            waits: None,
            unread: None,
            asked: false,
            fresh: false,
            page: Page::Chat,
            reversing: Page::Disassembler,
            saved,
            chats: vec![],
            current: String::new(),
            goal: None,
            found: None,
            pulling: false,
            scroller: cx.new(|cx| MessageScrollerState::new(0, cx).with_alignment(ListAlignment::Bottom)),
            input,
            picker: picker::Picker::new(window, cx),
            sheets: HashMap::new(),
            routing: routing::Routing::new(window, cx),
            providers: Default::default(),
            vault: vault::Vault::new(window, cx),
            history: history::History::new(window, cx),
            swarm: swarm::Swarm::new(window, cx),
            board: board::Board::new(window, cx),
            notes: notes::Notes::new(window, cx),
            mcps: mcps::Mcps::new(window, cx),
            usage: usage::Usage::new(window, cx),
            parts: features::Parts::new(window, cx),
            settings: settings::Settings::new(window, cx),
            share: share::Share::new(window, cx),
            disasm: disasm::Disasm::new(window, cx),
            phone: Default::default(),
            changes: Default::default(),
            confirm: None,
            aim: None,
            keys: keys::Keys::new(window, cx),
            palette: None,
            voice: voice::Voice::new(window, cx),
            dialog_open: false,
            layers: layers::Layers::new(cx),
            nav: (ScrollHandle::new(), Cell::new(Page::Chat)),
            naming: None,
            awake: None,
            focus: cx.focus_handle(),
            _typing,
        };
        // A closed dialog takes its fields along, and keys go nowhere until something else has them.
        cx.on_focus_lost(window, |this, window, cx| {
            let to = this.layers.floor().unwrap_or(&this.focus).clone();
            window.focus(&to, cx);
        })
        .detach();
        // The chats come last, for the last message lies on top.
        let unread: Vec<String> = keep::unread().into_iter().chain(this.saved.lost.clone()).collect();
        // Next to the clock, nobody sees the window.
        let unseen = std::env::args().any(|a| a == desk::QUIET) && notice::wanted(notice::News::Failed, false, this.saved.notices);
        if let Some(worst) = unread.last().filter(|_| unseen) {
            this.notice("unread", "Luma could not read everything", worst, vec![], cx);
        }
        // The window cannot show a message before it is built.
        cx.defer_in(window, |this, window, cx| unread.into_iter().for_each(|why| this.fail(why, window, cx)));
        this.tell_crash(unseen, window, cx);
        this.start(window, cx);
        this.start_history(window, cx);
        this.watch(window, cx);
        let swarms = this.board.all.iter().flat_map(|s| s.members().map(|m| &m.chat));
        let known: HashSet<_> = this.saved.chats.iter().map(|c| &c.id).chain(swarms).cloned().collect();
        let whole = this.saved.whole();
        cx.background_spawn(async move {
            omp::tidy(&hub::home(), &hub::package(), |chat| whole && !known.contains(chat));
            undo::tidy(&hub::home());
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                crash::seen();
            }
            this.seen(window, cx);
            cx.notify();
        })
        .detach();
        let (view, own) = (cx.weak_entity(), window.window_handle());
        cx.on_system_notification_response(move |clicked, cx| {
            let _ = own.update(cx, |_, window, cx| view.update(cx, |this, cx| this.notice_clicked(&clicked.tag, clicked.action_id.as_deref(), window, cx)));
        });
        // Windows ends what keeps it awake when the person puts it to sleep.
        let view = cx.weak_entity();
        cx.on_system_wake(move |cx| {
            let _ = view.update(cx, |this, cx| {
                this.awake = None;
                this.stay_awake(cx);
            });
        })
        .detach();
        this.new_chat(window, cx);
        this.start_phone(window, cx);
        this.start_sign(window, cx);
        this.each(|f| f.start, window, cx);
        this
    }

    fn project(&self) -> Option<PathBuf> {
        self.saved.project.as_ref().map(PathBuf::from).filter(|p| folders::there(p))
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run += 1;
        let run = self.run;
        (self.stopped, self.returns, self.loaded, self.about, self.reading, self.waits, self.unread, self.asked) = (None, false, false, None, Reading::No, None, None, false);
        if run > 1 {
            // It lies over the button that is to be clicked once more.
            window.remove_notification::<Unanswered>(cx);
        }
        if hub::untouched() {
            self.saved.first_routes = true;
            // There is no window yet to say so when this fails. The next time it is saved there is.
            let _ = self.saved.save();
        }
        let mut events = match hub::start() {
            Ok((link, events, lost)) => {
                self.hub = Some(link);
                // The window cannot show a message before it is built.
                cx.defer_in(window, |this, window, cx| lost.into_iter().for_each(|why| this.fail(why, window, cx)));
                events
            }
            Err(error) => {
                (self.hub, self.stopped) = (None, Some(error.into()));
                return;
            }
        };
        // So that the first chat does not have to wait for it.
        cx.background_spawn(async { hub::omp().map(|omp| hub::switched_off(&omp)) }).detach();
        let began = Instant::now();
        cx.spawn_in(window, async move |this, cx| {
            while events.next().await.is_some() {}
            let _ = this.update_in(cx, |this, window, cx| if this.run == run { this.core_ended(began, window, cx) });
        })
        .detach();
        self.refresh(window, cx);
    }

    /// The backend stopped, which it never does by itself. It only reads settings and starts what the person asked for, so
    /// a new one is started a few times unasked.
    fn core_ended(&mut self, began: Instant, window: &mut Window, cx: &mut Context<Self>) {
        self.hub = None;
        if began.elapsed() >= LASTS {
            self.tries = 0;
        }
        let (run, wait, log) = (self.run, again_after(self.tries), hub::home().join("backend.log"));
        let then = wait.map(|wait| format!(" Luma starts it again {}.", when(wait))).unwrap_or_default();
        self.stopped = Some(format!("Luma's core stopped.{then} Details are in {}.", log.display()).into());
        self.returns = wait.is_some();
        cx.notify();
        let Some(wait) = wait else { return };
        self.tries += 1;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // The person may have been quicker.
                if this.run == run && this.hub.is_none() {
                    this.start(window, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The Vault of the folder in use, once the state that was read is about that folder. Until then it is the one before's.
    pub fn vault_here(&self) -> Option<&hub::Vault> {
        about_here(self.loaded, self.about.as_ref(), self.saved.project.as_ref()).then_some(&self.state.snapshot.vault)
    }

    /// Whether what is about to go into the Vault would go into that of the folder before. It says so.
    pub fn vault_late(&self, window: &mut Window, cx: &mut App) -> bool {
        let late = self.project().is_some() && self.vault_here().is_none();
        if late {
            self.fail(if self.hub.is_none() { STOPPED } else { READING }.into(), window, cx);
        }
        late
    }

    /// Whether the figures of the plans are older than this, and cannot be read now either.
    pub fn blind(&self, most: u64) -> bool {
        old(self.seen, board::now(), most) && (self.hub.is_none() || self.unread.is_some() || self.silent())
    }

    /// Whether the core comes back only when the person starts it again, with the button at the top.
    pub fn stands_still(&self) -> bool {
        self.hub.is_none() && !self.returns || self.silent()
    }

    /// Whether there is a backend that does not answer.
    pub fn silent(&self) -> bool {
        self.hub.is_some() && hangs(self.waits.map(|at| at.elapsed()))
    }

    /// Sends the backend a request and hands over its answer, or why there is none.
    pub fn request(&self, request: Value, window: &Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<Answer, String>, &mut Window, &mut Context<Self>) + 'static) {
        let (run, answer) = (self.run, self.hub.as_ref().map(|hub| hub.call(request).1));
        cx.spawn_in(window, async move |this, cx| {
            let answer = match answer {
                Some(answer) => answer.await.ok(),
                None => None,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                then(this, heard(answer, this.run == run), window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The same, for when a refusal only has to be shown.
    pub fn ask(&self, request: Value, window: &Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Answer, &mut Window, &mut Context<Self>) + 'static) {
        self.request(request, window, cx, |this, answer, window, cx| match answer {
            Ok(answer) => then(this, answer, window, cx),
            Err(why) => this.fail(why, window, cx),
        });
    }

    pub fn tool(&self, name: &str, args: Value, window: &Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Answer, &mut Window, &mut Context<Self>) + 'static) {
        self.ask(json!({ "tool": name, "args": args }), window, cx, then);
    }

    /// Calls a tool that changes something, says how it went, and reads the state again.
    /// `done` runs only if it worked, so a refused form stays open.
    pub fn change(&self, name: &str, args: Value, window: &Window, cx: &mut Context<Self>, done: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        self.tool(name, args, window, cx, move |this, answer, window, cx| {
            done(this, window, cx);
            let line = answer.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("Saved").to_string();
            this.say(line, window, cx);
            this.refresh(window, cx);
        });
    }

    pub fn refresh(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.hub.is_none() || self.reading != Reading::No {
            self.reading = if self.hub.is_some() { Reading::Again } else { Reading::No };
            return;
        }
        self.reading = Reading::Yes;
        let run = self.run;
        if self.saved.project.as_ref().is_some_and(folders::unsure) {
            return self.refresh_later(window, cx);
        }
        let project = self.project();
        let about = self.saved.project.clone().filter(|_| project.is_some());
        self.waits = Some(Instant::now());
        let fresh = std::mem::take(&mut self.fresh);
        self.request(json!({ "op": "state", "args": { "project": project, "includeGraph": false, "fresh": fresh } }), window, cx, move |this, answer, window, cx| {
            if this.run != run {
                return;
            }
            this.waits = None;
            let again = std::mem::replace(&mut this.reading, Reading::No) == Reading::Again;
            match answer.and_then(|a| serde_json::from_value(a.data).map_err(|e| format!("Luma's state could not be read: {e}"))) {
                Ok(state) => {
                    (this.state, this.loaded, this.unread, this.about, this.seen) = (state, true, None, about, board::now());
                    this.apikeys_wall(window, cx);
                    // What is new and shows here is known to be taken.
                    this.routing.given.retain(|id| !this.state.snapshot.categories.contains_key(id));
                    this.mcps.given.retain(|id| !this.state.snapshot.mcps.contains_key(id));
                    if std::mem::take(&mut this.asked) {
                        this.retry_routes();
                        // Those of before may still be there, so nothing else would tell.
                        match this.state.snapshot.omp.models_failed {
                            true => this.fail(hub::UNLISTED.into(), window, cx),
                            false => this.say("Refreshed", window, cx),
                        }
                    }
                    this.sync_picker(window, cx);
                    this.sync_vault(window, cx);
                    this.sync_swarm(window, cx);
                    this.sync_notes(window, cx);
                    this.sync_mcps(window, cx);
                    cx.background_spawn(async { hub::pass_on_servers() }).detach();
                    this.sync_usage(window, cx);
                    this.sync_settings(window, cx);
                    this.sync_share(window, cx);
                    this.sync_disasm(window, cx);
                    // Something may have changed after this was read. Routes are not to be written by it then.
                    if !again {
                        this.sync_routes(window, cx);
                    }
                }
                Err(why) => {
                    // The pages say it themselves as long as they have nothing else to show.
                    let asked = std::mem::take(&mut this.asked);
                    // The line at the top says so already when the backend stopped.
                    if (this.loaded || asked) && why != STOPPED {
                        this.fail(why.clone(), window, cx);
                    }
                    this.unread = Some(why);
                }
            }
            if again {
                this.refresh(window, cx);
            }
        });
    }

    /// The same when the person asked for it: it says when it is done.
    pub fn refresh_asked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.asked, self.fresh) = (self.hub.is_some(), true);
        if let Page::More(id) = self.page
            && let Some(opened) = features::sheet(id).and_then(|p| p.opened)
        {
            opened(self, window, cx);
        }
        if self.page == Page::Settings {
            self.part_opened(window, cx);
        }
        self.refresh(window, cx);
    }

    /// Reads it once it is known whether the open folder is there, for the state is about that folder.
    fn refresh_later(&self, window: &Window, cx: &mut Context<Self>) {
        let run = self.run;
        cx.spawn_in(window, async move |this, cx| {
            let unsure = |this: &mut Self, _: &mut Context<Self>| this.saved.project.as_ref().is_some_and(folders::unsure);
            while this.update(cx, unsure).unwrap_or(false) {
                cx.background_executor().timer(Duration::from_millis(50)).await;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                if this.run == run {
                    this.reading = Reading::No;
                    this.refresh(window, cx);
                }
            });
        })
        .detach();
    }

    /// What a page says while it has nothing to show: `loading`, or why it stays empty.
    pub fn waiting(&self, loading: &str) -> String {
        match &self.unread {
            _ if self.hub.is_none() || self.silent() => "Nothing to show yet. The line at the top says why.".into(),
            Some(why) => format!("Nothing to show yet: {why}"),
            None => loading.into(),
        }
    }

    /// Reads the state again from time to time: often while agents work, seldom otherwise.
    fn watch(&self, window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let mut answering = false;
            for beat in 1u64.. {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let gone = this.update_in(cx, |this, window, cx| {
                    this.stay_awake(cx);
                    this.show_sign();
                    if desk::minimized() {
                        this.voice.out_of_sight();
                    }
                    // So that the next chat does not have to wait for OMP.
                    let settled = hub::settings_at();
                    if std::mem::replace(&mut this.settled, settled) != settled {
                        cx.background_spawn(async { hub::omp().map(|omp| hub::switched_off(&omp)) }).detach();
                    }
                    this.each(|f| f.beat, window, cx);
                    if folders::news() {
                        this.refresh(window, cx);
                        cx.notify();
                    }
                    if this.silent() {
                        cx.notify();
                    }
                    // What a chat did last, such as writing a note, shows once it is done.
                    let ended = std::mem::replace(&mut answering, this.chats.iter().any(Chat::running)) && !answering;
                    let busy = this.state.snapshot.runs_summary.active_count > 0 || this.page == Page::Swarm || answering || ended;
                    if this.reading == Reading::No && (ended || busy && beat % 2 == 0 || beat % 15 == 0) && (window.is_window_active() || busy || this.phone.looks()) {
                        this.refresh(window, cx);
                    }
                });
                if gone.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Most of these say what to do, so they stay until they are closed or a chat goes on. The same one shows only once.
    pub fn fail(&self, error: String, window: &mut Window, cx: &mut App) {
        let notice = Notification::error(error.clone()).autohide(false);
        let notice = match () {
            _ if unanswered(&error) => notice.id::<Unanswered>(),
            _ if error.ends_with(SWITCH_ON) => notice.id::<SwitchedOff>(),
            _ => notice.id1::<Self>(SharedString::from(error)),
        };
        window.push_notification(notice, cx);
    }

    /// Takes a notice away that says that a skill is off.
    pub fn switched_on(&self, window: &mut Window, cx: &mut App) {
        window.remove_notification::<SwitchedOff>(cx);
    }

    pub fn say(&self, text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        window.push_notification(Notification::success(text), cx);
    }

    pub fn copy(&self, text: String, window: &mut Window, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.say("Copied", window, cx);
    }

    fn save(&self, window: &mut Window, cx: &mut App) {
        if let Err(error) = self.saved.save() {
            self.fail(format!("Your last change could not be saved, and is gone when Luma closes unless a later save works: {error}"), window, cx);
        }
    }

    /// Opens a web address. A model can write any link, so nothing else is opened.
    pub fn open_link(&self, url: &str, window: &mut Window, cx: &mut App) {
        match url.split_once(':').map(|(kind, _)| kind.to_ascii_lowercase()).as_deref() {
            // A test of the window must not open the person's browser. It can have the address written down.
            #[cfg(feature = "driver")]
            Some("http" | "https" | "mailto") => if let Some(log) = std::env::var_os("LUMA_TEST_OPENS") {
                let _ = std::fs::OpenOptions::new().create(true).append(true).open(log).and_then(|mut f| std::io::Write::write_all(&mut f, format!("link {url}\n").as_bytes()));
            },
            #[cfg(not(feature = "driver"))]
            Some("http" | "https" | "mailto") => cx.open_url(url),
            _ => self.fail(format!("Only web links open from here: {url}"), window, cx),
        }
    }

    /// The same, for the links in a text.
    pub fn links(cx: &Context<Self>) -> impl Fn(&SharedString, &ClickEvent, &mut Window, &mut App) + Clone + use<> {
        let view = cx.weak_entity();
        move |url, _, window, cx| {
            let _ = view.update(cx, |this, cx| this.open_link(url, window, cx));
        }
    }

    /// Lets the person pick a folder, and writes its path into a field.
    pub fn browse_into(&self, field: Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.first().map(|p| p.display().to_string()) else { return };
            let _ = field.update_in(cx, |field, window, cx| field.set_value(path, window, cx));
        })
        .detach();
    }

    fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.first().map(|p| p.display().to_string()) else { return };
            let _ = this.update_in(cx, |this, window, cx| this.open_project(&path, window, cx));
        })
        .detach();
    }

    fn open_project(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let is = folders::look(path);
        if is == folders::Is::Gone {
            self.saved.projects.retain(|p| p != path);
        }
        if is != folders::Is::There {
            return self.fail(is.why(path), window, cx);
        }
        // What is open in the Vault stays there if this is the same folder.
        let other = self.saved.project.as_deref() != Some(path);
        if other && self.vault.unsaved(cx) {
            let path = path.to_string();
            return self.leaving_doc(window, cx, move |this, window, cx| this.open_project(&path, window, cx));
        }
        let page = self.page;
        self.saved.open(path);
        self.save(window, cx);
        if other {
            self.vault.leave();
        }
        self.leave_history(cx);
        self.refresh(window, cx);
        self.new_chat(window, cx);
        // The other pages show the new folder too, so there is no need to leave them.
        self.page = page;
        self.happened(features::Event::Folder, window, cx);
    }

    /// Whether Luma can end now. It asks first if that would stop something.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.may_end(false, window, cx)
    }

    /// The same, also for a `fresh` start with a new version.
    fn may_end(&mut self, fresh: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut busy = self.chats.iter().filter(|c| c.running() && !self.in_swarm(c)).map(|c| c.known.hidden).peekable();
        // A chat that a feature hides has no name the person knows, such as a second look at an answer.
        let chat = busy.peek().is_some().then(|| if busy.all(|hidden| hidden) { "A model still works in the background. Closing stops it." } else { "A chat is still answering. Closing stops it, and you can go on with it next time." });
        let text = self.vault.unsaved(cx) || self.notes.unsaved(cx) || self.chats.iter().any(|c| !c.known.own() && self.wrote(c, cx));
        let route = self.routing.wrote(cx).then_some("What you wrote for a route is not saved. Closing throws it away.");
        let server = self.mcps.wrote(cx).then_some("What you wrote for an MCP server is not saved. Closing throws it away.");
        let what = [self.swarm_loses(), chat, text.then_some("The text you are writing is not saved. Closing throws it away."), route, server];
        let more = features::ALL.iter().filter_map(|f| f.loses).filter_map(|loses| loses(self, cx));
        let what: Vec<String> = what.into_iter().flatten().map(String::from).chain(more).collect();
        if what.is_empty() {
            if fresh {
                self.update_next();
            }
            self.each(|f| f.closes, window, cx);
            return true;
        }
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if fresh {
                this.update_next();
            }
            this.each(|f| f.closes, window, cx);
            this.stop_all(window, cx);
            cx.spawn_in(window, async move |this, cx| {
                // The history needs a moment to write the last answers down, and Undo to see what they changed.
                cx.background_executor().timer(Duration::from_millis(700)).await;
                for _ in 0..50 {
                    if !this.update(cx, |this, _| this.comparing()).unwrap_or(false) {
                        break;
                    }
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                }
                let _ = cx.update(|window, _| window.remove_window());
            })
            .detach();
        };
        let (title, yes) = if fresh { ("Relaunch Luma?", "Relaunch") } else { ("Close Luma?", "Close Luma") };
        self.confirm(title, what.join(" "), yes, act, cx);
        false
    }

    /// Things let go over the window from the file manager.
    fn drop_paths(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        // A dialog belongs to the folder in use, so the folder stays until it is closed.
        if self.dialog_open {
            return self.say("Close the dialog first.", window, cx);
        }
        match dropped_folder(paths) {
            Some(folder) => self.open_project(&folder.display().to_string(), window, cx),
            None if self.page == Page::Chat || self.beside() => self.add_files(paths, window, cx),
            None => self.say("Drop a folder to open it, or files on the chat to talk about them.", window, cx),
        }
    }

    /// The folder in use, and a list of the ones used before.
    fn projects(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let (now, rows) = (self.saved.project.clone(), self.rows());
        let all: Vec<_> = self.saved.projects.iter().map(|p| (p.clone(), Self::news_in(&rows, p))).collect();
        let name = self.project().map_or("Open a folder".into(), |p| folder(&p.display().to_string()));
        let list = move |mut menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            for (path, news) in &all {
                let (view, path, shown, news) = (view.clone(), path.clone(), path.clone(), *news);
                let item = PopupMenuItem::element(move |_, _| col().max_w(px(380.)).child(row().gap_2().child(folder(&shown)).children(news.map(dot))).child(small().truncate().child(shown.clone())));
                menu = menu.item(item.checked(now.as_ref() == Some(&path)).on_click(move |_, window, cx| view.update(cx, |this, cx| this.open_project(&path, window, cx))));
            }
            let view = view.clone();
            let menu = if all.is_empty() { menu } else { menu.separator() };
            menu.item(PopupMenuItem::new("Open folder…").on_click(move |_, window, cx| view.update(cx, |this, cx| this.pick_folder(window, cx))))
        };
        let icons = Room::now().icons();
        // The button would grow with a long name, so the line gets what the sidebar leaves it.
        let label = row().when(!icons, |d| d.w(px(Room::now().rail() - 38.))).gap_2().child(Icon::new(IconName::Folder).small().text_color(rgb(SOFT))).when(!icons, |d| d.child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(name)).child(Icon::new(IconName::ChevronDown).xsmall().text_color(rgb(DIM))));
        div().flex_none().h(px(44.)).px_2().flex().items_center().when(icons, |d| d.px(px(5.))).child(Button::new("project").ghost().w_full().h(px(32.)).px(px(if icons { 9. } else { 10. })).child(label).dropdown_menu(list))
    }

    /// The number beside a page's name, and its color when it is about something going on.
    fn badge(&self, page: Page) -> (String, Option<u32>) {
        let s = &self.state.snapshot;
        if !self.loaded {
            return Default::default();
        }
        let text = match page {
            Page::Swarm if self.squad_asks() => return ("asks you".into(), Some(WAIT)),
            Page::Swarm if self.live() > 0 => return (format!("{} live", self.live()), Some(GOOD)),
            Page::Swarm => (s.runs_summary.counts.get("all").copied().unwrap_or(0) + self.team_runs(|_| true)).to_string(),
            // Not that of the folder before.
            Page::Vault if self.project().is_some() && self.vault_here().is_none() => String::new(),
            Page::Vault => s.vault.note_count.to_string(),
            Page::Providers => s.accounts().len().to_string(),
            Page::Routing => s.categories.len().to_string(),
            Page::Disassembler if !s.disassembler.open_units.is_empty() => format!("{} open", s.disassembler.open_units.len()),
            Page::Disassembler => s.disassembler.resolved_backend.clone().unwrap_or_else(|| "auto".into()),
            Page::Mcps => s.mcps.len().to_string(),
            Page::Notes => s.notes.iter().filter(|n| n.enabled).count().to_string(),
            Page::More(id) => return features::sheet(id).and_then(|p| p.badge).map(|badge| badge(self)).unwrap_or_default(),
            // Luma's core counts only its own agents, which are few beside the chats.
            Page::Chat | Page::Usage | Page::Settings => String::new(),
        };
        let works: Vec<_> = match page {
            Page::Chat => self.saved.chats.iter().filter_map(|c| self.works_for(&c.id)).collect(),
            Page::Swarm => self.board.all.iter().filter_map(|s| self.works_for(&s.id)).collect(),
            _ => vec![],
        };
        // One that waits for the person counts before the others.
        (text, works.iter().find(|color| **color == WAIT).or(works.first()).copied())
    }

    /// The same for a line of the sidebar. One that holds several pages has only the color, for each tells its own number.
    fn line_badge(&self, page: Page) -> (String, Option<u32>) {
        match page {
            Page::Disassembler => (String::new(), REVERSING.iter().find_map(|t| self.badge(t.0).1)),
            Page::Settings => (String::new(), self.badge(settings::DOORS).1),
            page => self.badge(page),
        }
    }

    /// The tabs of the pages about programs, with the open one under them.
    fn reversing(&self, page: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let tabs = REVERSING.map(|(page, name)| {
            let (badge, live) = self.badge(page);
            let more = if badge.is_empty() || badge == "0" { String::new() } else { format!(" · {badge}") };
            let tab = part(SharedString::from(format!("reversing-{name}")), name, self.page == page);
            keyed(tab.children((!more.is_empty()).then(|| div().text_color(rgb(live.unwrap_or(DIM))).child(more)))).flex().on_click(cx.listener(move |this, _, window, cx| this.go(page, window, cx)))
        });
        let tight = Room::now().tight();
        let tabs = row().flex_none().px(px(if tight { 10. } else { 22. })).pt(px(if tight { 6. } else { 14. })).child(segment().children(tabs));
        col().size_full().child(tabs).child(div().flex_1().min_h_0().child(page)).into_any_element()
    }

    fn nav(&self, page: Page, name: &'static str, picture: &'static str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (on, room) = (seat(self.page) == page, Room::now());
        let (badge, live) = self.line_badge(page);
        let icon = Icon::empty().path(format!("icons/{picture}.svg")).size(px(15.)).text_color(rgb(if on { LIGHT } else { DIM }));
        let line = row()
            .id(name)
            .test_support()
            .aria_label(name)
            .flex_none()
            .relative()
            .h(px(if room.tight() { 28. } else { 31. }))
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(rgb(if on { TEXT } else { SOFT }))
            .when(on, |d| d.bg(rgb(HOVER)).font_weight(FontWeight::MEDIUM))
            .hover(|d| d.bg(rgb(HOVER)).text_color(rgb(TEXT)))
            .on_click(cx.listener(move |this, _, window, cx| this.go(if page == Page::Disassembler { this.reversing } else { page }, window, cx)));
        if room.icons() {
            let mark = live.map(|color| div().absolute().top(px(4.)).right(px(4.)).child(dot(color)));
            return line.justify_center().child(icon).children(mark).tooltip(move |window, cx| Tooltip::new(name).build(window, cx));
        }
        let color = live.unwrap_or(DIM);
        // Without a number there is nothing to color.
        let mark = live.filter(|_| badge.is_empty()).map(dot);
        line.gap(px(9.)).px(px(10.)).child(icon).child(div().min_w_0().truncate().child(name)).children(mark).child(div().flex_1()).child(small().text_size(px(11.)).text_color(rgb(color)).when(live.is_some(), |d| d.font_weight(FontWeight::SEMIBOLD)).child(badge))
    }

    /// The way to the documentation, and which version this is. It stands below the pages, so that it is in sight however
    /// long their list is.
    fn docs_line(&self, icons: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let sign = |name: &str, size| Icon::empty().path(format!("icons/{name}.svg")).size(px(size)).text_color(rgb(DIM));
        let line = row()
            .id("docs")
            .test_support()
            .role(Role::Link)
            .aria_label("Documentation")
            .flex_none()
            .h(px(31.))
            .my(px(5.))
            .mx(px(if Room::now().tight() { 5. } else { 8. }))
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(rgb(SOFT))
            .hover(|d| d.bg(rgb(HOVER)).text_color(rgb(TEXT)))
            .tooltip(|window, cx| Tooltip::new(concat!("Opens in your browser. This is Luma ", env!("CARGO_PKG_VERSION"), ".")).build(window, cx))
            .on_click(cx.listener(|this, _, window, cx| this.open_link(DOCS, window, cx)))
            .child(sign("circle-question-mark", 15.).when(!icons, |d| d.ml(px(10.))));
        if icons { line.justify_center() } else { line.gap(px(9.)).pr(px(10.)).child(div().flex_1().min_w_0().truncate().child("Documentation")).child(small().text_size(px(11.)).child(env!("CARGO_PKG_VERSION"))) }
    }

    fn recent(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (here, all) = (self.listed_chats(8), self.chats_here());
        let more = (all > here.len()).then(|| {
            row()
                .id("all-chats")
                .test_support()
                .flex_none()
                .h(px(26.))
                .pl(px(34.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(rgb(DIM))
                .hover(|d| d.bg(rgb(HOVER)).text_color(rgb(TEXT)))
                .child(format!("All {all} chats…"))
                .on_click(cx.listener(|this, _, window, cx| this.open_palette(Only::Chats, window, cx)))
                .into_any_element()
        });
        here.into_iter()
            .enumerate()
            .map(|(i, known)| {
                let on = (self.page == Page::Chat || self.beside()) && self.current == known.id;
                let open = self.chats.iter().find(|c| c.known.id == known.id);
                let news = open.map_or_else(|| self.ended_color(&known.id), |c| c.news.map(News::color));
                let light = self.light_of(&known.id).draw("list", &known.id, cx);
                let (new, steps) = (news.is_some(), open.and_then(Chat::steps));
                aimed(row().id(("recent", i)), Aim::Chat(known.id.clone()), cx)
                    .test_support()
                    .aria_label(known.title.clone())
                    .flex_none()
                    .gap_2()
                    .h(px(26.))
                    .pl(px(12.))
                    .pr(px(10.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(rgb(if on || new { TEXT } else { DIM }))
                    .when(new, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .hover(|d| d.bg(rgb(HOVER)).text_color(rgb(TEXT)))
                    .child(light)
                    .child(div().flex_1().min_w_0().truncate().child(known.title.clone()))
                    .children(known.pinned.then(|| Icon::empty().path("pin.svg").size(px(11.)).text_color(rgb(DIM))))
                    .children(steps.map(|s| small().text_size(px(11.)).child(s)))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_chat(known.clone(), window, cx)))
                    .into_any_element()
            })
            .chain(more)
            .collect()
    }

    /// A group of the sidebar: its lines, and what page each opens. A click on its name folds it. The page that is open stays.
    fn group(&self, name: &'static str, pages: Vec<Entry>, cx: &mut Context<Self>) -> Vec<(Option<Page>, AnyElement)> {
        let icons = Room::now().icons();
        let folded = !icons && self.saved.folded.contains(name);
        let live = pages.iter().filter(|p| folded && p.0 != seat(self.page)).filter_map(|p| self.line_badge(p.0).1);
        // One that waits for the person counts before the others.
        let live = live.reduce(|a, b| if b == WAIT { b } else { a });
        let shown: Vec<_> = pages.into_iter().filter(|p| !folded || p.0 == seat(self.page)).map(|(page, name, _, icon)| (Some(page), self.nav(page, name, icon, cx).into_any_element())).collect();
        let head = if icons {
            // A gap says as much as the words.
            div().flex_none().h(px(10.)).into_any_element()
        } else {
            let sign = Icon::new(if folded { IconName::ChevronRight } else { IconName::ChevronDown }).xsmall();
            keyed(row().id(name))
                .test_support()
                .role(Role::Button)
                .aria_label(name)
                .aria_expanded(!folded)
                .group("fold")
                .flex_none()
                .gap_1()
                .mt(px(8.))
                .px(px(10.))
                .h(px(26.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(11.5))
                .text_color(rgb(DIM))
                .hover(|d| d.text_color(rgb(TEXT)))
                .child(name)
                .child(div().when(!folded, |d| d.invisible().group_hover("fold", |d| d.visible())).child(sign))
                .children(live.map(dot))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if !this.saved.folded.remove(name) {
                        this.saved.folded.insert(name.into());
                    }
                    this.save(window, cx);
                    cx.notify();
                }))
                .into_any_element()
        };
        std::iter::once((None, head)).chain(shown).collect()
    }

    fn rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let chats = col().id("recent").gap(px(2.)).children(self.recent(cx)).context_menu(move |menu, _, cx| Self::row_menu(&view, menu, cx));
        let icons = Room::now().icons();
        let new = (!icons).then(|| div().absolute().top(px(4.)).right(px(4.)).child(Button::new("rail-new").ghost().small().icon(IconName::Plus).tooltip("New chat").accessibility_label("New chat here").on_click(cx.listener(|this, _, window, cx| this.new_chat(window, cx)))));
        let mut lines = vec![(Some(Page::Chat), div().flex_none().relative().child(self.nav(Page::Chat, "Chat", "message-square", cx)).children(new).into_any_element())];
        if !icons {
            lines.push((None, chats.into_any_element()));
        }
        lines.extend(features::pages(false).find(|p| p.0 == FIRST).map(|(page, name, _, icon)| (Some(page), self.nav(page, name, icon, cx).into_any_element())));
        lines.extend(groups().into_iter().flat_map(|(name, pages)| self.group(name, pages, cx)));
        let (scroll, at) = &self.nav;
        if at.replace(self.page) != self.page
            && let Some(line) = lines.iter().position(|l| l.0 == Some(seat(self.page)))
        {
            // Down there it needs the next line in sight too, or it would stand in the part that fades out.
            let low = scroll.bounds_for_item(line).is_some_and(|b| b.bottom() + scroll.offset().y > scroll.bounds().bottom() - px(FADE));
            scroll.scroll_to_item(if low { (line + 1).min(lines.len() - 1) } else { line });
        }
        col()
            .flex_none()
            .w(px(Room::now().rail()))
            .h_full()
            .bg(rgb(RAIL))
            .border_r_1()
            .border_color(rgb(LINE))
            .child(self.projects(cx))
            .child(div().flex_1().min_h_0().relative().child(
                col()
                    .id("nav")
                    .size_full()
                    .track_scroll(scroll)
                    .overflow_y_scroll()
                    .map(|d| if Room::now().tight() { d.px(px(5.)).py(px(6.)) } else { d.px_2().py(px(8.)) })
                    .gap(px(2.))
                    .children(lines.into_iter().map(|l| l.1)),
            ).child(more_below(scroll)))
            .children(self.update_button(icons, cx))
            .child(self.docs_line(icons, cx))
    }

    /// The chat's name, with the other chats under it.
    fn chat_list(&self, title: Div, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (view, now) = (cx.entity(), self.current.clone());
        let chats: Vec<_> = self.listed_chats(12).into_iter().map(|known| (self.light_of(&known.id), known)).collect();
        let list = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            chats.iter().fold(menu, |menu, (light, known)| {
                let (view, known) = (view.clone(), known.clone());
                let (title, id, light) = (known.title.clone(), known.id.clone(), *light);
                let item = PopupMenuItem::element(move |_, cx| row().gap_2().max_w(px(320.)).child(light.draw("menu", &id, cx)).child(div().min_w_0().truncate().child(title.clone())));
                menu.item(item.checked(known.id == now).on_click(move |_, window, cx| view.update(cx, |this, cx| this.open_chat(known.clone(), window, cx))))
            })
        };
        let label = row().gap_1().max_w(px(220.)).child(title).child(Icon::new(IconName::ChevronDown).xsmall().text_color(rgb(DIM)));
        Button::new("chat-list").ghost().justify_start().h(px(28.)).px_1().child(label).disabled(self.saved.chats.is_empty()).dropdown_menu(list)
    }

    /// What the page is about, under its name. Only the pages made of cards and parts have a line.
    fn page_line(&self) -> Option<String> {
        let omp = &self.state.snapshot.omp;
        match self.page {
            Page::Providers if self.loaded && omp.installed => Some(format!("{} accounts with {} models. OMP {} keeps the sign-ins.", self.state.snapshot.accounts().len(), self.state.snapshot.choices().len(), omp.version.as_deref().unwrap_or(""))),
            Page::Providers => Some("The accounts your models come from.".into()),
            Page::Settings => self.settings.title().1,
            Page::Disassembler => Some("The programs in this folder, and what takes them apart.".into()),
            Page::More(id) => features::sheet(id).map(|p| p.about).filter(|a| !a.is_empty()).map(Into::into),
            _ => None,
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let room = Room::now();
        let chat = self.chat().map(|c| c.known.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| "New chat".into());
        let more = match self.page {
            Page::More(id) => features::sheet(id).map(|p| p.title),
            _ => None,
        };
        let title: SharedString = PROJECT.iter().chain(&GLOBAL).find(|p| p.0 == seat(self.page)).map(|p| p.2).filter(|_| self.page != Page::Settings).or(more).or(self.settings.title().0.filter(|_| self.page == Page::Settings)).map_or(chat.into(), Into::into);
        let line = self.page_line().filter(|_| !room.tight());
        let high = if room.tight() { 14. } else if line.is_some() { 23. } else { 18. };
        let title = div().min_w_0().truncate().font_family(SIGN).text_size(px(high)).child(title);
        // The sidebar has no room for the chats, so they hang on the name of this one.
        let title = if room.icons() && self.page == Page::Chat { self.chat_list(title, cx).into_any_element() } else { title.into_any_element() };
        let back = (self.page == Page::Settings && self.settings.inside()).then(|| {
            Button::new("settings-back").ghost().icon(IconName::ArrowLeft).tooltip("All settings").accessibility_label("All settings").on_click(cx.listener(|this, _, window, cx| this.go(Page::Settings, window, cx)))
        });
        let title = match back {
            Some(back) => row().gap(px(6.)).ml(px(-8.)).min_w_0().child(back).child(div().min_w_0().child(title)).into_any_element(),
            None => title,
        };
        // Beside its name stands whether it works or has ended.
        let begun = self.chat().filter(|c| self.page == Page::Chat && !c.messages.is_empty()).map(|c| (self.light_of(&c.known.id), c.known.id.clone()));
        let title = match begun {
            Some((light, id)) => row().gap_2().min_w_0().child(div().min_w_0().child(title)).child(row().flex_none().gap(px(5.)).child(light.draw("name", &id, cx)).when(!room.tight(), |d| d.child(small().text_color(rgb(light.color())).child(light.word())))).into_any_element(),
            None => title,
        };
        let actions = match self.page {
            Page::Chat => Some(row().gap(px(6.)).children(self.trail_button(cx)).child(button("new-chat", "+ New chat").on_click(cx.listener(|this, _, window, cx| this.new_chat(window, cx)))).into_any_element()),
            Page::Routing => Some(self.routing_actions(cx).into_any_element()),
            Page::Vault => self.vault_actions(cx),
            Page::Providers => Some(self.providers_actions(cx).into_any_element()),
            Page::Swarm => self.swarm_actions(cx),
            Page::Notes => self.notes_actions(cx),
            Page::Mcps => self.mcps_actions(cx),
            Page::Usage => self.usage_actions(cx),
            Page::More(id) => features::sheet(id).and_then(|p| p.actions).and_then(|actions| actions(self, cx)),
            Page::Settings => self.settings_actions(cx),
            Page::Disassembler => self.disasm_actions(cx),
        };
        let tight = Room::now().tight();
        // Next to the chat, the chat's own Close does the same.
        let beside = (self.page != Page::Chat && !self.beside() && beside::fits(Room::now())).then(|| button("beside", "Chat beside").ghost().on_click(cx.listener(|this, _, window, cx| this.toggle_beside(window, cx))));
        let refresh = Button::new("refresh").ghost().small().icon(IconName::RefreshCw).tooltip("Refresh").accessibility_label("Refresh").on_click(cx.listener(|this, _, window, cx| this.refresh_asked(window, cx)));
        row()
            .flex_none()
            .h(px(if tight { 38. } else if line.is_some() { 76. } else { 50. }))
            .px(px(if tight { 10. } else { 22. }))
            .gap(px(if tight { 6. } else { 10. }))
            .child(div().flex_1().min_w_0().child(title).children(line.map(|text| say(text).truncate())))
            .child(row().flex_none().gap(px(6.)).children(actions).children(beside).child(refresh))
    }
}

impl Luma {
    /// The name in the title bar, and the pin that keeps the window over others.
    fn title(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = row().gap_2().child(svg().path("luma.svg").size(px(18.)).text_color(rgb(wisp::shape::BODY))).child(div().font_family(SIGN).text_size(px(13.5)).child("Luma"));
        let on = self.saved.on_top;
        let pin = Button::new("on-top").ghost().small().icon(Icon::empty().path("pin.svg")).selected(on).tooltip(if on { "Always on top: on" } else { "Always on top" }).on_click(cx.listener(|this, _, window, cx| {
            this.saved.on_top = !this.saved.on_top;
            desk::on_top(this.saved.on_top, cx);
            this.save(window, cx);
            cx.notify();
        }));
        // Without this the title bar takes the press and drags the window.
        row().flex_1().justify_between().pr_2().child(name).child(div().occlude().child(pin.when(on, |b| b.text_color(rgb(LIGHT)))))
    }
}

/// How high the part of the sidebar is that fades out.
const FADE: f32 = 28.;

/// Lets the lower edge of a list fade out as long as there is more below it. The arrow says so when the edge lies between
/// two lines.
fn more_below(scroll: &ScrollHandle) -> impl IntoElement + use<> {
    let scroll = scroll.clone();
    // The room under the last line is not more of the list.
    let below = move |_: Bounds<Pixels>, _: &mut Window, _: &mut App| scroll.max_offset().y + scroll.offset().y > px(9.);
    let fade = |bounds: Bounds<Pixels>, below: bool, window: &mut Window, _: &mut App| {
        if below {
            let clear = Hsla { a: 0., ..rgb(RAIL).into() };
            window.paint_quad(fill(bounds, linear_gradient(180., linear_color_stop(clear, 0.), linear_color_stop(rgb(RAIL), 1.))));
            let (mid, low, mut arrow) = (bounds.center().x, bounds.bottom() - px(3.), PathBuilder::stroke(px(1.5)));
            arrow.move_to(point(mid - px(5.), low - px(5.)));
            arrow.line_to(point(mid, low));
            arrow.line_to(point(mid + px(5.), low - px(5.)));
            if let Ok(arrow) = arrow.build() {
                window.paint_path(arrow, rgb(SOFT));
            }
        }
    };
    canvas(below, fade).absolute().bottom_0().left_0().right_0().h(px(FADE))
}

/// The folder to open of what was dropped, if there is one.
fn dropped_folder(paths: &[PathBuf]) -> Option<&PathBuf> {
    paths.iter().find(|p| p.is_dir())
}

impl Render for Luma {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let mut room = Room { window: size.width.into(), high: size.height.into(), page: 0. };
        room.set();
        room.page = room.window - room.rail() - self.beside_wide();
        room.set();
        self.watch_voice(window, cx);
        self.hop_saw();
        let side = self.chat_side(cx);
        let page = match self.page {
            Page::Chat => self.chat_page(cx),
            Page::Vault => self.vault_page(cx),
            Page::Routing => scrolled("routing", self.routing_page(cx)),
            Page::Providers => scrolled("providers", self.providers_page(cx)),
            Page::Swarm => self.swarm_page(cx),
            Page::Notes => self.notes_page(cx),
            Page::Mcps => self.mcps_page(cx),
            Page::Usage => self.usage_page(cx),
            Page::More(id) => features::sheet(id).map_or_else(|| div().into_any_element(), |p| (p.draw)(self, cx)),
            Page::Settings => self.settings_page(cx),
            Page::Disassembler => self.disasm_page(cx),
        };
        let page = if seat(self.page) == Page::Disassembler { self.reversing(page, cx) } else { page };
        if self.page != Page::Settings {
            self.keys.stop_recording();
        }
        let quoting = self.quoting(window, cx);
        let (layers, dialogs) = self.dialogs(cx);
        self.dialog_open = !dialogs.is_empty();
        self.settle_layers(layers, window, cx);
        let view = cx.entity();
        let page = div()
            .id("page")
            .flex_1()
            .min_h_0()
            .capture_any_mouse_down(cx.listener(|this, _, _, _| this.aim = None))
            .child(page)
            .context_menu(move |menu, _, cx| Self::menu(&view, menu, cx));
        let bar = |why: SharedString, again: Option<Button>| row().flex_none().gap_3().px_4().py_2().bg(rgb(RAISED)).border_b_1().border_color(rgb(LINE)).child(div().flex_1().min_w_0().child(why)).children(again);
        let silent = || self.silent().then(|| "Luma's core does not answer. What needs it waits until you start it again.".into());
        let stopped = self.stopped.clone().or_else(silent).map(|why| {
            let again = button("restart", "Start again").on_click(cx.listener(|this, _, window, cx| {
                this.start(window, cx);
                this.start_history(window, cx);
                cx.notify();
            }));
            bar(why, Some(again))
        });
        let forgetful = self.history.trouble().filter(|_| stopped.is_none()).map(|(why, ends)| {
            let again = (!ends).then(|| {
                button("restart-history", "Start again").on_click(cx.listener(|this, _, window, cx| {
                    this.start_history(window, cx);
                    cx.notify();
                }))
            });
            bar(why.clone(), again)
        });
        col()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseDialog, window, cx| if this.dialog_open || !this.leave_quote(window, cx) && !this.market_escape(window, cx) { this.close_dialogs(cx) }))
            .capture_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| this.voice_key_up(&event.keystroke.key, cx)))
            .capture_key_up(cx.listener(|this, event: &KeyUpEvent, _, _| this.hop_key_up(&event.keystroke.key)))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, window, cx| this.hop_let_go(event.modifiers, window, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.shelf_key(&event.keystroke, cx);
                this.type_on(&event.keystroke, window, cx);
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.drop_paths(paths.paths(), window, cx)))
            .drag_over::<ExternalPaths>(|style, _, _, _| style.border_2().border_color(rgb(LIGHT)))
            .relative()
            .size_full()
            .bg(rgb(BODY))
            .text_color(rgb(TEXT))
            .text_size(px(13.))
            .child(TitleBar::new().child(self.title(cx)))
            .children(stopped)
            .children(forgetful)
            .child(div().flex().flex_1().min_h_0().on_mouse_move(cx.listener(|this, e, window, cx| this.pull(e, window, cx))).on_mouse_up(MouseButton::Left, cx.listener(|this, _, window, cx| this.let_go(window, cx))).child(self.rail(cx)).map(|d| {
                let page = col().flex_1().min_w_0().h_full().child(self.header(cx)).child(page);
                let side = side.into_iter().flatten();
                if self.agent_side() { d.child(page).children(side) } else { d.children(side).child(page) }
            }))
            .children(quoting)
            .children(dialogs)
    }
}

/// A drawing pin; the kit ships none.
const CLOCK: &str = r##"<svg viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><path d="M12 7v5l3.500 2"/></svg>"##;
const PIN: &str = r##"<svg viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5M9 4h6M10 4v7l-3 3v3h10v-3l-3-3V4"/></svg>"##;

// Those the kit leaves out unless they are asked for.
// Some lie ready for features to come.
#[rustfmt::skip]
assets::icon_assets!(More, [
    AlarmClock, AppWindow, AudioLines, Binary, Bot, BookOpen, CalendarClock, ChartNoAxesColumn, CircleCheck, CircleQuestionMark, Clipboard, Clock, Columns3, Cpu, Crosshair, DoorOpen, Eye, FileDiff,
    FileSearch, FlaskConical, FolderTree, Gauge, GitCompare, GitFork, HardDrive, Hourglass, Image, Inbox, Info, Keyboard, KeyRound, Layers, Library, Link, List, ListChecks, ListTodo, MessageCircleDashed,
    MessageSquare, Mic, MousePointerClick, NotebookPen, Package, Paperclip, Pause, Pencil, Play, Plug, Quote, Repeat, Reply, Rocket, Scale, ScanSearch, ScrollText, Send, Settings, Settings2, Share2, ShelvingUnit,
    ShieldBan, ShieldCheck, Smartphone, Square, SquareTerminal, Split, Star, StarFill, Table2, Target, TextCursorInput, Timer, Trash, Trophy, Users, Volume2, Waypoints, Workflow, Wrench, Zap,
]);

/// Whether there is an icon by that name.
#[cfg(test)]
fn has_icon(name: &str) -> bool {
    Assets.load(&format!("icons/{name}.svg")).is_ok_and(|icon| icon.is_some())
}

/// The kit's icons, and Luma's own.
struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        match path {
            "clock.svg" => Ok(Some(CLOCK.as_bytes().into())),
            "pin.svg" => Ok(Some(PIN.as_bytes().into())),
            "luma.svg" => Ok(Some(include_bytes!("../../../icons/luma.svg").into())),
            _ => More.load(path)?.map_or_else(|| assets::Assets.load(path), |icon| Ok(Some(icon))),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        assets::Assets.list(path)
    }
}

fn main() {
    if let Some(code) = computer::hidden::run().or_else(computer::seat::run) { std::process::exit(code) }
    if let Err(error) = std::fs::create_dir_all(hub::home()) {
        doors::cannot(&format!("Luma cannot make its folder {}: {error}", hub::home().display()));
        std::process::exit(1);
    }
    if let Some(code) = doors::said() { std::process::exit(code) }
    crash::listen();
    let desk::Claim::Ours(lock) = desk::claim() else { return };
    application().with_assets(Assets).run(move |cx| {
        // Windows started it, not the person, so it does not get in the way.
        let quiet = std::env::args().any(|a| a == desk::QUIET);
        cx.set_app_identity("Luma.Standalone", "Luma");
        init(cx);
        paint(cx);
        cx.bind_keys([KeyBinding::new("escape", CloseDialog, Some("!PopupMenu && !Combobox"))]);
        let bounds = Bounds::centered(None, size(px(1180.), px(820.)), cx);
        // Out of sight means next to the clock if Luma may stay there, and in the taskbar if not.
        let saved = Saved::load();
        let (hidden, small) = (quiet && saved.tray, quiet && !saved.tray);
        let options = WindowOptions { show: !hidden, window_bounds: Some(WindowBounds::Windowed(bounds)), window_min_size: Some(size(px(480.), px(400.))), ..TitleBar::window_options() };
        let main = Rc::new(Cell::new(None));
        let own = main.clone();
        // Small windows beside it end with it.
        cx.on_window_closed(move |cx, closed| if own.get() == Some(closed) || cx.windows().is_empty() { cx.quit() }).detach();
        open_window(options, cx, move |window, cx| {
            window.set_window_title("Luma");
            main.set(Some(window.window_handle().window_id()));
            desk::announce(lock, cx);
            let view = cx.new(|cx| {
                let luma = Luma::new(saved, window, cx);
                desk::on_top(luma.saved.on_top, cx);
                luma
            });
            // When Windows shuts down, `run` never returns. This can take seconds, so what Luma writes down then comes first.
            cx.on_app_quit(|_| { leave(); async {} }).detach();
            let luma = view.downgrade();
            if small {
                window.minimize_window();
            }
            window.on_window_should_close(cx, move |window, cx| luma.update(cx, |this, cx| this.closed(window, cx)).unwrap_or(true));
            view
        })
        .detach_and_log_err(cx);
        if !quiet {
            cx.activate(true);
        }
    });
    leave();
    update::finish();
}

/// What the end of Luma must not leave behind. The sign goes first, as the way out of Tailscale can take seconds.
fn leave() {
    tray::sign::leave();
    phone::leave();
    crash::ended_well();
}

#[cfg(test)]
mod tests {
    use super::{FIRST, REVERSING, features, groups, seat, settings, Answer, FRESH, RESTARTED, SILENT, STOPPED, about_here, again_after, dropped_folder, hangs, heard, old, unanswered, when};
    use serde_json::json;
    use std::path::PathBuf;

    #[test]
    fn the_line_to_the_documentation_has_its_icon() {
        assert!(super::has_icon("circle-question-mark"));
    }

    #[test]
    fn whoever_asks_the_backend_hears_of_it_when_there_is_no_answer() {
        assert_eq!(heard(None, true), Err(STOPPED.into()));
        assert_eq!(heard(None, false), Err(RESTARTED.into()));
        assert!(unanswered(STOPPED) && unanswered(RESTARTED) && !unanswered("Luma's core refused that."));
        assert_eq!(heard(Some(json!({ "ok": true, "text": "Saved", "data": 1 })), true), Ok(Answer { text: "Saved".into(), data: json!(1) }));
        assert_eq!(heard(Some(json!({ "ok": false, "error": "\nNo such note\nand much more" })), true), Err("No such note".into()));
    }

    #[test]
    fn the_vault_of_another_folder_is_not_this_ones() {
        let (a, b) = (String::from("C:\\work\\a"), String::from("C:\\work\\b"));
        assert!(about_here(true, Some(&a), Some(&a)));
        // Another folder was opened since it was asked for, or none was open then.
        assert!(!about_here(true, Some(&a), Some(&b)) && !about_here(true, None, Some(&a)) && !about_here(true, None, None));
        assert!(!about_here(false, Some(&a), Some(&a)));
    }

    #[test]
    fn every_page_has_a_line_in_the_sidebar_that_leads_to_it() {
        let lines: Vec<_> = groups().into_iter().flat_map(|(_, pages)| pages).map(|p| p.0).chain([FIRST]).collect();
        for page in features::pages(true).chain(features::pages(false)).map(|p| p.0).chain(REVERSING.map(|t| t.0)) {
            assert_eq!(lines.iter().filter(|line| **line == seat(page)).count(), 1);
        }
        assert!(lines.iter().all(|line| seat(*line) == *line) && !lines.contains(&settings::DOORS));
    }

    #[test]
    fn a_core_that_takes_too_long_hangs() {
        assert!(!hangs(None) && !hangs(Some(SILENT)) && hangs(Some(SILENT + std::time::Duration::from_millis(1))));
    }

    #[test]
    fn old_figures_and_those_of_the_future_do_not_count() {
        let now = 1_800_000_000_000;
        assert!(!old(now, now, FRESH) && !old(now - FRESH, now, FRESH) && old(now - FRESH - 1, now, FRESH) && old(0, now, FRESH));
        // The clock was set back since.
        assert!(old(now + 1, now, FRESH) && old(now + 86_400_000, now, FRESH));
    }

    #[test]
    fn a_core_that_stops_is_started_again_three_times() {
        assert_eq!([0, 1, 2, 3, 9].map(|n| again_after(n).map(|d| d.as_secs())), [Some(5), Some(30), Some(120), None, None]);
        assert_eq!([0, 1, 2].map(|n| when(again_after(n).unwrap())), ["in a moment", "in 30 seconds", "in 2 minutes"]);
    }

    #[test]
    fn a_dropped_folder_is_opened_and_a_file_is_not() {
        let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let (file, folder) = (here.join("Cargo.toml"), here.join("src"));
        assert_eq!(dropped_folder(&[file.clone(), folder.clone()]), Some(&folder));
        assert_eq!(dropped_folder(&[file, here.join("not there")]), None);
        assert_eq!(dropped_folder(&[]), None);
    }
}
