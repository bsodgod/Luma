//! Skills and plugins from others: finding them, reading them before they are added, and what chats get of them. It is one
//! page with three parts, Find, Yours and Recipes, and the last two lie in `skills` and `recipes`.
//!
//! What was added waits until the person asks for it, a chat only gets a copy that Luma wrote, and programs stay packed
//! until the person allows them. A model can do none of that by itself: there is no tool for it.

mod ask;
mod change;
mod find;
mod judge;
mod kept;
mod known;
mod lines;
pub mod local;
mod make;
mod names;
mod odd;
mod offer;
mod picks;
mod own;
mod plain;
mod plugin;
mod read;
mod reader;
#[cfg(any(test, feature = "driver"))]
// The window in a test run needs only some of them.
#[cfg_attr(not(test), allow(dead_code))]
mod sample;
pub mod servers;
mod shelf;
mod told;
mod types;
mod wire;

pub use ask::{Ask, Said};
pub use judge::{Point, Verdict, Word};
pub use kept::second;
// One by one, because `gpui_kit` and `look` have a `List` and a `Maker` too.
pub use types::{Entry, File, Kind, Lent, License, List, Load, Look, Maker, Newest, Odd, OfferKept, Opened, Pack, Part, Pick, Reach, Ready, Record, Reply, Row, Rows, Server, Site, Source, Stuff, Taken, Trouble, Via, Want, What, now};

use crate::features::{BARE, Event, Feature, Phone};
use crate::hub;
use crate::keep::{self, Kept};
use crate::look::*;
use crate::saved::Known;
use crate::skills::When;
use crate::{Page, Luma};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// The page that has the three parts.
const PAGE: Page = Page::More("skills");

/// The parts of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Find,
    Yours,
    Recipes,
}

pub const FEATURE: Feature = Feature {
    id: "market",
    start: Some(Luma::market_begin),
    news: Some(Luma::market_news),
    deeds: &[("find-skill", "Find a skill or plugin", "", |this, window, cx| this.market_go(Tab::Find, window, cx)), ("make-plugin", "Make a plugin", "", |this, window, cx| this.plugin_new(window, cx))],
    under_answer: Some(Luma::market_under),
    settings: Some(("Agents", Luma::market_settings)),
    dialog: Some((Luma::market_dialog, Luma::market_put_aside)),
    phone: Some(Phone { told: Luma::market_told, act: Luma::market_from_phone }),
    folders: Some(kept::folders),
    ..BARE
};

pub struct Market {
    pub kept: Kept<Record>,
    /// Find while nothing was added, else Yours; then as the person left it.
    pub tab: Tab,
    /// The added thing whose page is open in Yours, by its id.
    pub open: Option<String>,
    /// What `/name` can start.
    pub ready: Vec<Ready>,
    pub ask: Option<Ask>,
    /// One line over Yours, such as that the record could not be read.
    pub trouble: String,
    /// The old list lies aside, and its originals stay as long as it does.
    pub lost: bool,
    /// Something was taken away, and the record could not be saved since.
    pub unsaved: bool,
    pub wire: wire::Wire,
    pub find: find::Find,
    pub view: plugin::View,
    pub change: change::Change,
    pub offer: offer::Offer,
    pub servers: servers::Servers,
    pub own: own::Own,
    pub judge: judge::Judge,
}

impl Market {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let kept = Kept::<Record>::load("market");
        Self {
            tab: if kept.now.packs.is_empty() { Tab::Find } else { Tab::Yours },
            open: None,
            ready: vec![],
            ask: None,
            trouble: String::new(),
            lost: false,
            unsaved: false,
            wire: wire::Wire::new(window, cx),
            find: find::Find::new(window, cx),
            view: plugin::View::new(window, cx),
            change: change::Change::new(window, cx),
            offer: offer::Offer::new(window, cx),
            servers: servers::Servers::new(window, cx),
            own: own::Own::default(),
            judge: judge::Judge::new(window, cx),
            kept,
        }
    }
}

/// Where a build for tests finds a made-up skills.sh and GitHub (`fake-store.mjs`). No other build looks at it.
pub fn test_store() -> Option<String> {
    std::env::var("LUMA_TEST_STORE").ok().filter(|_| cfg!(feature = "driver"))
}

/// The old list of what was added lies here if it could not be read, or was gone.
const OLD_LIST: &str = "market.broken.json";
/// This stands in its place if it was gone.
const NO_LIST: &[u8] = b"{}";

/// What stands over Yours as long as the old list lies aside. Nothing in it works, and only the person knows what it was.
fn lost(home: &std::path::Path) -> Option<String> {
    let old = std::fs::read(home.join(OLD_LIST)).ok()?;
    let why = if old == NO_LIST { "is gone" } else { "could not be read, and is kept aside" };
    Some(format!("The list of what you added {why}, so nothing of it works now. Its files are still in {}. Add the things again under Find.", home.join("market").join("kept").display()))
}

/// Makes the places that hold what was added, each only if it is not there. They have to be there before a chat starts,
/// because what is not there cannot be guarded (`permits::key_places`). An empty file would pass for a broken one.
fn places(home: &std::path::Path) -> Result<(), String> {
    for name in ["kept", "lists"] {
        let place = home.join("market").join(name);
        std::fs::create_dir_all(&place).map_err(|e| format!("{} cannot be made: {e}", place.display()))?;
    }
    // The originals of what was added stay only as long as an old list lies there (`kept::tidy`).
    let full = || std::fs::read_dir(home.join("market").join("kept")).is_ok_and(|mut all| all.any(|file| file.is_ok_and(|file| file.path().extension().is_some_and(|end| end == "json"))));
    if !home.join("market.json").exists() && !home.join(OLD_LIST).exists() && full() {
        keep::write(&home.join(OLD_LIST), NO_LIST).map_err(|e| format!("{} cannot be written: {e}", home.join(OLD_LIST).display()))?;
    }
    let empty = serde_json::to_vec_pretty(&Record::default()).map_err(|e| e.to_string())?;
    for (name, text) in [("market.json", empty.as_slice()), ("market\\secrets.json", b"{}"), ("skills-seen.json", b"{}"), ("market-read.json", b"{}")] {
        let file = home.join(name);
        if !file.exists() {
            keep::write(&file, text).map_err(|e| format!("{} cannot be written: {e}", file.display()))?;
        }
    }
    Ok(())
}

/// What a model must not change by itself: what was added, what the person chose for it, the keys of servers, and what was
/// said of a thing by the model that read it. The copies for chats are not among them, because models read there, and
/// nothing that lies there is believed.
pub fn guarded(home: &std::path::Path) -> [std::path::PathBuf; 6] {
    ["market.json", "market\\kept", "market\\lists", "market\\secrets.json", "skills-seen.json", "market-read.json"].map(|name| home.join(name))
}

/// Whether this is the chat in which a model reads a thing before it is added. All it has to read stands in its message,
/// and a stranger wrote it, so it gets no tools, no servers and nothing else that such a text could make use of.
pub fn reads_alone(chat: &Known) -> bool {
    chat.hidden && chat.origin == FEATURE.id
}

/// What a single one of these hooks reaches in several parts. Each part fills its own.
impl Luma {
    fn market_begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = places(&hub::home()) {
            self.fail(why, window, cx);
        }
        if let Some(words) = lost(&hub::home()) {
            (self.parts.market.trouble, self.parts.market.lost) = (words, true);
        }
        self.market_start(window, cx);
        offer::start(self, window, cx);
        servers::start(self, window, cx);
        judge::start(self, window, cx);
    }

    fn market_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        offer::news(self, event, window, cx);
        plugin::news(self, event, window, cx);
        servers::news(self, event, window, cx);
        judge::news(self, event, window, cx);
    }

    fn market_settings(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let all: Vec<_> = [self.market_offer_setting(cx), self.market_judge_setting(cx)].into_iter().flatten().collect();
        (!all.is_empty()).then(|| col().children(all).into_any_element())
    }

    fn market_under(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.market_wanted(at, cx).or_else(|| servers::under(self, at, cx))
    }

    fn market_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match &self.parts.market.ask {
            Some(ask) => Some(self.market_question(ask, cx)),
            None => self.market_change_form(cx).or_else(|| servers::form(self, cx)).or_else(|| self.plugin_form(cx)),
        }
    }

    /// One lies over the other, so only the upper one goes.
    fn market_put_aside(&mut self) {
        let market = &mut self.parts.market;
        if market.ask.take().is_none() && !market.change.close() && !market.servers.close() {
            market.own.close();
        }
    }
}

impl Luma {
    /// Opens the page on one of its parts. Whenever that is Yours, newer versions are looked for (`market_look_newer`); `opened`
    /// of the page does it too, for whoever comes from elsewhere.
    pub fn market_go(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.market.tab = tab;
        if self.page != PAGE {
            self.go(PAGE, window, cx);
        } else if tab == Tab::Yours {
            self.market_look_newer(window, cx);
        }
        cx.notify();
    }

    /// What stands over all three parts of the page.
    pub fn market_tabs(&self, cx: &mut Context<Self>) -> Div {
        let now = self.parts.market.tab;
        let one = |(id, name, tab): (&'static str, &'static str, Tab)| keyed(part(id, name, now == tab)).on_click(cx.listener(move |this, _, window, cx| this.market_go(tab, window, cx)));
        let parts = segment().children([("show-find", "Find", Tab::Find), ("show-skills", "Yours", Tab::Yours), ("show-recipes", "Recipes", Tab::Recipes)].map(one));
        row().flex_none().pb(px(if Room::now().tight() { 6. } else { 10. })).child(parts)
    }

    /// Changes the record and saves it. If that does not work, all is as it was.
    pub fn market_keep(&mut self, change: impl FnOnce(&mut Record)) -> Result<(), String> {
        let market = &mut self.parts.market;
        let before = market.kept.now.clone();
        change(&mut market.kept.now);
        let done = market.kept.save();
        if done.is_err() {
            market.kept.now = before;
        } else {
            market.unsaved = false;
        }
        done
    }

    /// The person does not need the old list any more. It stays under another name, and its originals go at the next start.
    pub fn market_forget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old = hub::home().join(OLD_LIST);
        if let Err(why) = std::fs::rename(&old, old.with_file_name("market.old.json")) {
            return self.fail(format!("{} could not be moved: {why}", old.display()), window, cx);
        }
        (self.parts.market.trouble, self.parts.market.lost) = (String::new(), false);
        cx.notify();
    }

    /// An added thing, by its id.
    pub fn market_pack(&self, id: &str) -> Option<&Pack> {
        self.parts.market.kept.now.packs.iter().find(|p| p.id == id)
    }

    /// Opens a new chat with `/name` and an example in the box, and sends nothing. Without a key it is the first skill or
    /// command of it that is not off.
    pub fn market_try(&mut self, pack: &str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let ready = self.market_ready().iter().find(|r| r.pack == pack && r.when != When::Off && (key.is_empty() || r.key == key));
        let name = match to_try(ready, self.market_pack(pack), |ready| self.added_typed(ready)) {
            Ok(name) => name,
            Err(why) => return self.fail(why, window, cx),
        };
        // The example is for the whole thing, and not for each part of a plugin.
        let from = self.market_pack(pack).filter(|p| key.is_empty() || p.what == What::Skill);
        let example = from.and_then(|p| picks::pick(&p.from).filter(|pick| pick.commit == p.commit)).map(|p| p.example.clone()).unwrap_or_default();
        self.new_chat(window, cx);
        // A chat without a message is as good as a new one, so there may be words in its box.
        let text = begun(&name, &example, &self.input.read(cx).value());
        self.write(text, window, cx);
    }
}

/// The name by which a part of an added thing is started, or why that cannot be. `typed`: what starts it here, for its own
/// name can mean something else.
fn to_try(ready: Option<&Ready>, pack: Option<&Pack>, typed: impl Fn(&Ready) -> Option<String>) -> Result<String, String> {
    match (ready, pack) {
        (Some(ready), _) if ready.problem.is_empty() => typed(ready).ok_or_else(|| format!("/{} means something else here, so it cannot be started by that.", ready.name)),
        (Some(ready), _) => Err(ready.problem.clone()),
        (_, None) => Err("This is gone.".into()),
        (_, Some(pack)) if !pack.off.is_empty() => Err(pack.off.clone()),
        _ => Err("It is off, or not ready yet.".into()),
    }
}

/// What the box holds to start with a skill: the words that stood there, or else the example. A lone `/word` only led here.
fn begun(name: &str, example: &str, before: &str) -> String {
    let before = Some(before.trim()).filter(|b| !(b.starts_with('/') && !b.contains(char::is_whitespace))).unwrap_or_default();
    match (before, example) {
        ("", "") => format!("/{name} "),
        ("", example) if example.ends_with(':') => format!("/{name} {example} "),
        ("", example) => format!("/{name} {example}"),
        _ => format!("/{name} {before}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{Pack, Ready, Record, begun, guarded, lost, places, sample, to_try};

    #[test]
    fn a_try_goes_by_the_name_that_starts_it() {
        let pack = sample::pack("x", &sample::load("minutes"), &sample::look("minutes"));
        let ready = Ready { name: "minutes".into(), second: "minutes-notes".into(), ..sample::ready(&Record { packs: vec![pack.clone()], ..Default::default() }).remove(0) };
        let taken = |ready: &Ready| Some(ready.second.clone()).filter(|second| second != "minutes");
        assert_eq!(to_try(Some(&ready), Some(&pack), taken), Ok("minutes-notes".into()));
        assert_eq!(to_try(Some(&Ready { second: "minutes".into(), ..ready.clone() }), Some(&pack), taken), Err("/minutes means something else here, so it cannot be started by that.".into()));
        assert_eq!(to_try(Some(&Ready { problem: "The disk is full.".into(), ..ready }), Some(&pack), taken), Err("The disk is full.".into()));
        let off = Pack { off: "Its maker is blocked.".into(), ..pack.clone() };
        assert_eq!([to_try(None, Some(&off), taken), to_try(None, Some(&pack), taken), to_try(None, None, taken)].map(Result::unwrap_err), ["Its maker is blocked.", "It is off, or not ready yet.", "This is gone."]);
    }

    #[test]
    fn a_try_keeps_what_was_being_written() {
        assert_eq!(begun("minutes", "Make minutes from these notes:", ""), "/minutes Make minutes from these notes: ");
        assert_eq!(begun("draft", "", " \n"), "/draft ");
        assert_eq!([begun("minutes", "Make minutes:", "/min"), begun("minutes", "Make minutes:", "/")], ["/minutes Make minutes: ", "/minutes Make minutes: "]);
        assert_eq!(begun("minutes", "Make minutes:", "The call with the bank"), "/minutes The call with the bank");
        assert_eq!(begun("minutes", "Make minutes:", "/other these words"), "/minutes /other these words");
        assert_eq!(begun("table-page", "What is in @", ""), "/table-page What is in @");
    }

    #[test]
    fn a_list_that_is_gone_is_said_and_costs_no_original() {
        let home = std::env::temp_dir().join(format!("luma-market-lost-{}", std::process::id()));
        places(&home).unwrap();
        // Nothing was ever added.
        std::fs::remove_file(home.join("market.json")).unwrap();
        places(&home).unwrap();
        assert_eq!(lost(&home), None);
        std::fs::write(home.join("market\\kept\\a1b2c3d4-7387f09303e1.json"), "{}").unwrap();
        places(&home).unwrap();
        assert_eq!(lost(&home), None);
        std::fs::remove_file(home.join("market.json")).unwrap();
        // Also at each later start, for nothing of it works.
        for _ in 0..2 {
            places(&home).unwrap();
            assert!(lost(&home).unwrap().starts_with("The list of what you added is gone, so nothing of it works now.") && home.join("market.broken.json").exists());
        }
        std::fs::write(home.join("market.broken.json"), "[1,").unwrap();
        assert!(lost(&home).unwrap().starts_with("The list of what you added could not be read, and is kept aside, so nothing of it works now."));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn the_places_are_made_once_and_stay() {
        let home = std::env::temp_dir().join(format!("luma-market-{}", std::process::id()));
        places(&home).unwrap();
        for name in ["market.json", "market\\secrets.json", "skills-seen.json", "market-read.json"] {
            let text = std::fs::read(home.join(name)).unwrap();
            assert_eq!(serde_json::from_slice::<Record>(&text).unwrap(), Record::default(), "{name}");
        }
        assert!(home.join("market\\kept").is_dir() && home.join("market\\lists").is_dir());
        std::fs::write(home.join("market.json"), "{\"looked\": 7}").unwrap();
        places(&home).unwrap();
        assert_eq!(std::fs::read(home.join("market.json")).unwrap(), b"{\"looked\": 7}");
        // OMP asks about each of them, also with Full access.
        assert!(guarded(&home).iter().all(|place| place.exists()), "{:?}", guarded(&home));
        std::fs::remove_dir_all(home).unwrap();
    }
}
