//! What is built as a part of its own. Such a feature has its own files and a line in each list here. The window walks
//! through `ALL` and knows nothing else of it, so that many can be built at the same time.
//!
//! To add one: `mod it;` in main.rs, its state in `Parts`, its line in `ALL`, and its scripts in `FILES` if Node runs them.
//! What it keeps in the history's database is a line in `PARTS` of `history.mjs`. Its part on the phone is a script of
//! its own in `phone/page/`, listed in `phone/door.rs`, which adds to `SCREENS`, `MORE`, `ICONS` and `WIPES`.

use crate::keys::Do;
use crate::history;
use crate::menu::Rows;
use crate::omp::Ask;
use crate::phone::Back;
use crate::saved::Known;
use crate::settings::Part;
use crate::squad::Squad;
use crate::work::Row;
use crate::{Entry, Page, Luma};
use gpui_kit::*;
use serde_json::{Value, json};
use std::path::PathBuf;

pub type Act = fn(&mut Luma, &mut Window, &mut Context<Luma>);
type Draw = fn(&Luma, &mut Context<Luma>) -> Option<AnyElement>;

/// All that a feature can bring along. Take what it needs, and `..BARE` for the rest.
pub struct Feature {
    /// Its name in files, for shortcuts and for the phone. It must never change.
    pub id: &'static str,
    pub page: Option<Sheet>,
    /// Runs once, when the window is there.
    pub start: Option<Act>,
    /// Runs every two seconds, so it must be quick.
    pub beat: Option<Act>,
    /// Hears what happens in chats and swarms.
    pub news: Option<fn(&mut Luma, &Event, &mut Window, &mut Context<Luma>)>,
    /// What Ctrl+K offers, and what a key can be given to.
    pub deeds: &'static [Deed],
    /// Under an answer of the chat on screen, which it gets by its place.
    pub under_answer: Option<fn(&Luma, usize, &mut Context<Luma>) -> Option<AnyElement>>,
    /// More lines for the menu of an answer.
    pub answer_menu: Option<fn(&Luma, usize, Rows) -> Rows>,
    /// More lines for the menu of a chat in the sidebar, by its id.
    pub chat_menu: Option<fn(&Luma, &str, Rows) -> Rows>,
    /// The color of what it does now for a chat or a swarm, by its id. The sidebar shows that on every page.
    pub works_for: Option<fn(&Luma, &str) -> Option<u32>>,
    /// A strip above the message box, and a sign in it, left of Send.
    pub over_box: Option<Draw>,
    pub in_box: Option<Draw>,
    /// A bar at the head of the chat on screen, and a column at its right for where the page has room.
    pub over_chat: Option<Draw>,
    pub beside_chat: Option<Draw>,
    /// The ends of parts of Settings.
    pub settings: &'static [(Part, Draw)],
    /// Its dialog, and how that is closed.
    pub dialog: Option<(Draw, fn(&mut Luma))>,
    pub phone: Option<Phone>,
    /// On the page of a swarm, under its summary.
    pub on_swarm: Option<fn(&Luma, &Squad, &mut Context<Luma>) -> Option<AnyElement>>,
    /// On the card of one of its agents, by its place.
    pub on_agent: Option<fn(&Luma, &Squad, usize, &mut Context<Luma>) -> Option<AnyElement>>,
    /// Above the form that starts a swarm in the open folder.
    pub on_start: Option<Draw>,
    /// A button on one of its notices was pressed: the notice's tag, and what stands in the button's id after "name:".
    pub pressed: Option<fn(&mut Luma, &str, &str, &mut Window, &mut Context<Luma>)>,
    /// What it has at work or waiting that is neither a chat nor a swarm, for the page "Needs you". Such a row's id is that
    /// of its notice, begins with the feature's own and a stroke, and is given to `pressed` to open it.
    pub rows: Option<fn(&Luma) -> Vec<Row>>,
    /// Whether it tells the person about this chat or swarm itself, so that nobody else does.
    pub hushes: Option<fn(&Luma, &str) -> bool>,
    /// What would be lost if Luma ended now, as a sentence, and what to do when it does.
    pub loses: Option<fn(&Luma, &App) -> Option<String>>,
    /// Shows a chat that it hides, by its ID. Without this its page opens as it is.
    pub shows: Option<fn(&mut Luma, &str, &mut Window, &mut Context<Luma>)>,
    /// Whether its page, which is open, has this in sight: a chat that it hides, or one of its `rows`, by its ID.
    pub on_page: Option<fn(&Luma, &str) -> bool>,
    pub closes: Option<Act>,
    /// Tools for the models.
    pub tools: &'static [HostTool],
    /// What the person should know before they say yes to such a question, under it.
    pub about_ask: Option<fn(&Luma, &Ask) -> Option<String>>,
    /// May answer a question of OMP itself, with one of its options. The person is not asked then, so be strict.
    pub asked: Option<fn(&mut Luma, &str, &Ask) -> Option<String>>,
    /// Settings of OMP for a chat that starts in this folder, in OMP's own form. Luma's rules for safety win over them.
    pub omp: Option<fn(&std::path::Path) -> Option<Value>>,
    /// Like `asked`, for one that has to look at something first. If it says true, the question is its own: it answers with
    /// `to_omp`, or gives it to the person with `put`.
    pub takes: Option<fn(&mut Luma, &Ask, &mut Window, &mut Context<Luma>) -> bool>,
    /// What a chat's OMP gets in place of a message, or why that cannot be sent. Nothing leaves it as it is.
    pub worded: Option<fn(&Luma, &str) -> Result<Option<String>, String>>,
    /// Somebody answered a question here or on a phone, with one of its options or none. For questions that a feature gave
    /// to the person by itself: OMP does not know those.
    pub answered: Option<fn(&mut Luma, &Ask, Option<&str>, &mut Context<Luma>)>,
    /// What goes along under a message of the person's in this chat, or why it cannot be sent.
    pub brings: Option<fn(&Luma, &Known, &str) -> Option<Bring>>,
    /// Folders that a chat's OMP gets as plugins. Each was written by Luma. An error keeps the chat from starting.
    pub folders: Option<fn(&Known) -> Result<Vec<PathBuf>, String>>,
}

/// What several parts of a feature would lose, as one text.
pub fn losses(all: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let all: Vec<_> = all.into_iter().flatten().collect();
    (!all.is_empty()).then(|| all.join(" "))
}

pub type Bring = futures::future::LocalBoxFuture<'static, Result<String, String>>;

/// A page. Without a name it has no place in the sidebar, and something else opens it.
pub struct Sheet {
    pub name: &'static str,
    pub title: &'static str,
    /// One line about it under the title, or "".
    pub about: &'static str,
    /// A name from the icons in main.rs.
    pub icon: &'static str,
    /// It is about the open folder, and not about all of them.
    pub project: bool,
    /// Its key out of the box, or "".
    pub key: &'static str,
    /// It is asked for the state of the backend each time it opens.
    pub draw: fn(&Luma, &mut Context<Luma>) -> AnyElement,
    pub actions: Option<Draw>,
    /// What stands beside its name, and the color if something is going on.
    pub badge: Option<fn(&Luma) -> (String, Option<u32>)>,
    pub menu: Option<fn(&Luma, Rows) -> Rows>,
    pub opened: Option<Act>,
}

/// Something to do: its name in `window.json`, its title, its key out of the box or "", and what it does.
pub type Deed = (&'static str, &'static str, &'static str, Act);

/// Its part on the phone.
pub struct Phone {
    /// What the page `id` or `id/more` shows, with what stands after the stroke.
    pub told: fn(&Luma, &str) -> Value,
    /// Does `id.what`, and answers through the last but two.
    pub act: fn(&mut Luma, &str, &Value, Back, &mut Window, &mut Context<Luma>),
}

/// A tool that the window gives to the models of its chats.
pub struct HostTool {
    pub name: &'static str,
    pub label: &'static str,
    /// What the model is told about it.
    pub about: &'static str,
    /// What it takes, as a JSON Schema.
    pub takes: fn() -> Value,
    /// It changes nothing, or its feature asks the person itself and looks at who called it. So OMP runs it unasked, also for
    /// agents and in chats that only read.
    pub looks: bool,
    /// Which chats have it.
    pub whose: fn(&Known) -> bool,
    /// Does it. `answer_call` gives the model its answer, now or later, but always once.
    pub run: fn(&mut Luma, Call, &Value, &mut Window, &mut Context<Luma>),
}

impl HostTool {
    pub fn told(&self) -> Value {
        json!({ "name": self.name, "label": self.label, "description": self.about, "parameters": (self.takes)(), "loadMode": "essential" })
    }
}

/// One use of such a tool.
pub struct Call {
    pub chat: String,
    pub id: String,
}

pub fn tools(chat: &Known) -> Vec<&'static HostTool> {
    // The one that reads a program gets nothing else, not even what other features offer to every chat.
    let only = crate::code::only_looks(chat);
    ALL.iter().filter(|f| !only || f.id == chat.origin).flat_map(|f| f.tools).filter(|t| (t.whose)(chat)).collect()
}

pub fn tool(name: &str) -> Option<&'static HostTool> {
    ALL.iter().flat_map(|f| f.tools).find(|t| t.name == name)
}

/// What happens in chats and swarms.
pub enum Event<'a> {
    /// The person's message, or a feature's, is on its way.
    Sent { chat: &'a str },
    /// A message that was written while an answer ran went into the chat, and what follows answers it.
    Joined { chat: &'a str },
    /// Something came from a chat's OMP, as it is. The window has done its own part with it.
    Frame { chat: &'a str, raw: &'a Value },
    /// Something about a swarm changed.
    Swarm { swarm: &'a str },
    /// An answer ended and is on its way to the history, where the message has this number. It is 0 if the history does not
    /// know the message.
    Ended { chat: &'a str, turn: u64, status: &'static str },
    /// The history found that this answer was a refusal, whether that is sure or a guess, and whether it is sure and nothing
    /// else was in it. That comes a moment after it ended.
    Refused { chat: &'a str, turn: u64, sure: bool, whole: bool },
    /// A chat or an agent of a swarm asks the person something.
    Asks { chat: &'a str },
    /// This chat is on screen now, or its past messages are.
    Shown { chat: &'a str },
    /// A swarm ended, well or not.
    SwarmEnded { swarm: &'a str, well: bool },
    /// Another folder was opened.
    Folder,
}

pub const BARE: Feature = Feature {
    id: "",
    page: None,
    start: None,
    beat: None,
    news: None,
    deeds: &[],
    under_answer: None,
    answer_menu: None,
    chat_menu: None,
    works_for: None,
    over_box: None,
    in_box: None,
    over_chat: None,
    beside_chat: None,
    settings: &[],
    dialog: None,
    phone: None,
    on_swarm: None,
    on_agent: None,
    on_start: None,
    pressed: None,
    rows: None,
    hushes: None,
    loses: None,
    closes: None,
    tools: &[],
    about_ask: None,
    shows: None,
    on_page: None,
    asked: None,
    omp: None,
    takes: None,
    worded: None,
    answered: None,
    brings: None,
    folders: None,
};

pub static ALL: &[&Feature] = &[
    &crate::work::FEATURE,
    &crate::refusals::FEATURE,
    &crate::chat::quote::FEATURE,
    &crate::phone::bell::FEATURE,
    &crate::usage::FEATURE,
    &crate::bringin::FEATURE,
    // Its line stands over that of the check.
    &crate::knew::FEATURE,
    &crate::check::FEATURE,
    &crate::findings::FEATURE,
    &crate::code::FEATURE,
    &crate::doors::FEATURE,
    &crate::permits::FEATURE,
    &crate::apikeys::FEATURE,
    &crate::cyber::FEATURE,
    &crate::helpers::FEATURE,
    &crate::board::wait::FEATURE,
    &crate::idalog::FEATURE,
    &crate::versus::FEATURE,
    &crate::skills::FEATURE,
    &crate::market::FEATURE,
    &crate::quick::FEATURE,
    &crate::instruct::FEATURE,
    &crate::changed::FEATURE,
    &crate::chat::ran::FEATURE,
    &crate::chat::fill::FEATURE,
    &crate::chat::fork::FEATURE,
    &crate::ahead::FEATURE,
    &crate::computer::FEATURE,
    &crate::done::FEATURE,
    &crate::board::plan::FEATURE,
    &crate::many::FEATURE,
    &crate::chief::FEATURE,
    &crate::jobs::FEATURE,
    &crate::recipes::FEATURE,
    &crate::shelf::FEATURE,
    &crate::sessions::FEATURE,
    &crate::chat::resume::FEATURE,
    // After `changed`, which knows who wrote what.
    &crate::swarmwatch::FEATURE,
    &crate::spent::FEATURE,
    &crate::goto::FEATURE,
    &crate::hand::FEATURE,
    &crate::artex::FEATURE,
    // After the lists over the message box, which have their keys before it.
    &crate::chat::trail::FEATURE,
    // Its keys give way to those that the person gave to something else.
    &crate::hop::FEATURE,
    &crate::wisp::FEATURE,
    &crate::update::FEATURE,
];

/// The feature whose own thing this is, by the id of its row or its notice.
pub fn owner(id: &str) -> Option<&'static Feature> {
    ALL.iter().copied().find(|f| id.strip_prefix(f.id).is_some_and(|rest| rest.starts_with('-')) && f.pressed.is_some())
}

/// What the features want the person to know before they answer a question.
pub fn about_ask(luma: &Luma, ask: &Ask) -> Vec<String> {
    ALL.iter().filter_map(|f| f.about_ask?(luma, ask)).collect()
}

/// What the features remember while the window is open.
pub struct Parts {
    pub work: crate::work::Work,
    pub refusals: crate::refusals::Refusals,
    pub quoting: crate::chat::quote::Quoting,
    pub bringin: crate::bringin::Bringin,
    pub knew: crate::knew::Knew,
    pub check: crate::check::Check,
    pub findings: crate::findings::Findings,
    pub code: crate::code::Code,
    pub doors: crate::doors::Doors,
    pub permits: crate::permits::Permits,
    pub apikeys: crate::apikeys::Apikeys,
    pub cyber: crate::cyber::Cyber,
    pub helpers: crate::helpers::Helpers,
    pub idalog: crate::idalog::Idalog,
    pub versus: crate::versus::Versus,
    pub skills: crate::skills::Skills,
    pub market: crate::market::Market,
    pub quick: crate::quick::Quick,
    pub instruct: crate::instruct::Instruct,
    pub changed: crate::changed::Changed,
    pub ran: crate::chat::ran::Ran,
    pub fill: crate::chat::fill::Fill,
    pub ahead: crate::ahead::Ahead,
    pub computer: crate::computer::Computer,
    pub done: crate::done::Done,
    pub many: crate::many::Many,
    pub chief: crate::chief::Chiefs,
    pub jobs: crate::jobs::Jobs,
    pub recipes: crate::recipes::Recipes,
    pub shelf: crate::shelf::Shelf,
    pub sessions: crate::sessions::Sessions,
    pub resume: crate::chat::resume::Resume,
    pub swarmwatch: crate::swarmwatch::Swarmwatch,
    pub goto: crate::goto::Goto,
    pub hand: crate::hand::Hand,
    pub artex: crate::artex::Artex,
    pub trail: crate::chat::trail::Trail,
    pub hop: crate::hop::Hop,
    pub wisp: crate::wisp::Wisp,
    pub update: crate::update::Update,
    pub spent: crate::spent::Spent,
}

impl Parts {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        Self {
            work: crate::work::Work::new(window, cx),
            spent: Default::default(),
            refusals: crate::refusals::Refusals::new(window, cx),
            quoting: crate::chat::quote::Quoting::new(window, cx),
            bringin: crate::bringin::Bringin::new(window, cx),
            knew: Default::default(),
            check: crate::check::Check::new(),
            findings: crate::findings::Findings::new(window, cx),
            code: crate::code::Code::new(window, cx),
            doors: crate::doors::Doors::new(window, cx),
            permits: crate::permits::Permits::new(),
            apikeys: crate::apikeys::Apikeys::new(window, cx),
            cyber: crate::cyber::Cyber::new(),
            helpers: crate::helpers::Helpers::new(window, cx),
            idalog: crate::idalog::Idalog::new(window, cx),
            versus: crate::versus::Versus::new(),
            skills: crate::skills::Skills::new(window, cx),
            market: crate::market::Market::new(window, cx),
            quick: crate::quick::Quick::new(window, cx),
            instruct: crate::instruct::Instruct::new(window, cx),
            changed: crate::changed::Changed::new(),
            ran: crate::chat::ran::Ran::new(),
            fill: Default::default(),
            ahead: crate::ahead::Ahead::new(window, cx),
            computer: crate::computer::Computer::new(window, cx),
            done: crate::done::Done::new(),
            many: crate::many::Many::new(window, cx),
            chief: crate::chief::Chiefs::new(window),
            jobs: crate::jobs::Jobs::new(window, cx),
            recipes: crate::recipes::Recipes::new(window, cx),
            shelf: crate::shelf::Shelf::new(window, cx),
            sessions: crate::sessions::Sessions::new(),
            resume: crate::chat::resume::Resume::new(),
            swarmwatch: crate::swarmwatch::Swarmwatch::new(window, cx),
            goto: crate::goto::Goto::new(),
            hand: Default::default(),
            artex: crate::artex::Artex::new(window, cx),
            trail: crate::chat::trail::Trail::new(window, cx),
            hop: crate::hop::Hop::new(window, cx),
            wisp: Default::default(),
            update: crate::update::Update::new(),
        }
    }
}

/// Scripts that lie beside `history.mjs`, which loads them.
pub static FILES: &[(&str, &[u8])] = &[
    ("secrets.mjs", include_bytes!("secrets.mjs")),
    ("spent.mjs", include_bytes!("spent.mjs")),
    ("folders.mjs", include_bytes!("folders.mjs")),
    ("move.mjs", include_bytes!("move.mjs")),
    ("mend.mjs", include_bytes!("mend.mjs")),
    ("refusals.mjs", include_bytes!("refusals.mjs")),
    ("usage.mjs", include_bytes!("usage.mjs")),
    ("outside.mjs", include_bytes!("outside.mjs")),
    ("brought.mjs", include_bytes!("brought.mjs")),
    ("check.mjs", include_bytes!("check.mjs")),
    ("findings/findings.mjs", include_bytes!("findings/findings.mjs")),
    ("doors.mjs", include_bytes!("doors.mjs")),
    ("idalog/ida.mjs", include_bytes!("idalog/ida.mjs")),
    ("many/many.mjs", include_bytes!("many/many.mjs")),
    ("serve.mjs", include_bytes!("doors/serve.mjs")),
    ("versus/versus.mjs", include_bytes!("versus/versus.mjs")),
    ("chief.mjs", include_bytes!("chief.mjs")),
    ("jobs/jobs.mjs", include_bytes!("jobs/jobs.mjs")),
    ("shelf/shelf.mjs", include_bytes!("shelf/shelf.mjs")),
    ("goto/known.mjs", include_bytes!("goto/known.mjs")),
    ("hand/hand.mjs", include_bytes!("hand/hand.mjs")),
    ("knew/knew.mjs", include_bytes!("knew/knew.mjs")),
];

/// The pages of the features, those about the open folder or the others.
pub fn pages(project: bool) -> impl Iterator<Item = Entry> {
    ALL.iter().filter_map(|f| Some((f.id, f.page.as_ref()?))).filter(move |(_, p)| p.project == project && !p.name.is_empty()).map(|(id, p)| (Page::More(id), p.name, p.title, p.icon))
}

pub fn sheet(id: &str) -> Option<&'static Sheet> {
    ALL.iter().find(|f| f.id == id)?.page.as_ref()
}

/// Their shortcuts, in the form the window has its own in.
pub fn shortcuts() -> Vec<(&'static str, &'static str, &'static str, Do)> {
    let pages = ALL.iter().filter_map(|f| f.page.as_ref().map(|p| (f.id, p.title, p.key, Do::Go(Page::More(f.id)))));
    pages.chain(ALL.iter().flat_map(|f| f.deeds).map(|d| (d.0, d.1, d.2, Do::Run(d.3)))).collect()
}

impl Luma {
    pub fn answer_call(&mut self, call: &Call, said: Result<String, String>) {
        let answer = match said {
            Ok(text) => json!({ "ok": true, "data": text }),
            Err(why) => json!({ "ok": false, "error": why }),
        };
        self.to_omp(&call.chat, &history::result(&call.id, Some(&answer)));
    }

    pub fn happened(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        for feature in ALL {
            if let Some(hear) = feature.news {
                hear(self, &event, window, cx);
            }
        }
    }

    pub fn each(&mut self, which: fn(&Feature) -> Option<Act>, window: &mut Window, cx: &mut Context<Self>) {
        for act in ALL.iter().filter_map(|f| which(f)) {
            act(self, window, cx);
        }
    }

    /// A message as OMP gets it.
    pub fn worded(&self, text: &str) -> Result<String, String> {
        for change in ALL.iter().filter_map(|f| f.worded) {
            if let Some(new) = change(self, text)? {
                return Ok(new);
            }
        }
        Ok(text.into())
    }

    /// Whether one of them tells the person about this chat or swarm itself.
    pub fn hushed(&self, id: &str) -> bool {
        ALL.iter().filter_map(|f| f.hushes).any(|hushes| hushes(self, id))
    }

    /// All that goes along under a message.
    pub fn brings(&self, chat: &Known, text: &str) -> impl Future<Output = Result<String, String>> + use<> {
        let all: Vec<_> = ALL.iter().filter_map(|f| f.brings?(self, chat, text)).collect();
        async move { futures::future::try_join_all(all).await.map(|all| all.concat()) }
    }

    /// What they draw in one place.
    pub fn drawn(&self, which: fn(&Feature) -> Option<Draw>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        ALL.iter().filter_map(|f| which(f)).filter_map(|draw| draw(self, cx)).collect()
    }

    /// The color of what a feature does now for a chat or a swarm.
    pub fn works_for(&self, id: &str) -> Option<u32> {
        ALL.iter().filter_map(|f| f.works_for).find_map(|works| works(self, id))
    }
}

#[cfg(test)]
mod tests {
    use super::ALL;
    use std::collections::HashSet;

    #[test]
    fn no_two_have_the_same_name_or_key() {
        let shortcuts = &*crate::keys::SHORTCUTS;
        let names: HashSet<_> = shortcuts.iter().map(|s| s.0).collect();
        assert_eq!(names.len(), shortcuts.len());
        let keys: Vec<_> = shortcuts.iter().map(|s| s.2).filter(|k| !k.is_empty()).collect();
        assert_eq!(keys.iter().collect::<HashSet<_>>().len(), keys.len());
        assert_eq!(ALL.iter().map(|f| f.id).collect::<HashSet<_>>().len(), ALL.len());
    }

    #[test]
    fn every_page_has_its_icon() {
        for page in ALL.iter().filter_map(|f| f.page.as_ref()) {
            assert!(crate::has_icon(page.icon), "{}", page.icon);
        }
    }
}
