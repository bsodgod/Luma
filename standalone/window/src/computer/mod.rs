//! Lets the model of a chat use the apps of this computer, on the person's desktop or on a hidden second one. It is off until
//! the person switches it on in a chat. `computer.mjs` is the tool itself, runs in the chat's OMP and holds the rules; this keeps
//! the settings that it reads, and shows what it does.

pub mod hidden;
pub mod seat;

use crate::Luma;
use crate::features::{BARE, Event, Feature};
use crate::keep::Kept;
use crate::look::*;
use crate::omp::Mode;
use crate::saved::Known;
use crate::settings::{entry_line, entry_more};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, Selectable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const FEATURE: Feature = Feature {
    id: "computer",
    news: Some(|this, event, window, cx| this.computer_news(event, window, cx)),
    deeds: &[("computer", "Computer use, on or off in this chat", "", Luma::computer_turn)],
    in_box: Some(Luma::computer_button),
    over_box: Some(Luma::computer_strip),
    settings: &[(crate::settings::Part::Computer, Luma::computer_settings)],
    ..BARE
};

pub const SCRIPT: &[u8] = include_bytes!("computer.mjs");
const SIGN: &str = "icons/mouse-pointer-click.svg";

/// What the person set, as `computer.mjs` reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Set {
    /// It works on a desktop that the person does not see, and there in an account of its own.
    own: bool,
    account: bool,
    /// The person is asked about each app.
    ask: bool,
    /// It may move the person's mouse where nothing else works.
    borrow: bool,
    /// Apps that need no question, and those that no model gets.
    always: Vec<String>,
    blocked: Vec<String>,
}

impl Default for Set {
    fn default() -> Self {
        Self { own: false, account: false, ask: true, borrow: false, always: vec![], blocked: vec![] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Rule {
    Ask,
    Always,
    Never,
}

impl Set {
    fn rule(&mut self, app: &str, rule: Rule) {
        let app = app.trim();
        let other = |one: &String| one.to_lowercase() != app.to_lowercase();
        self.always.retain(other);
        self.blocked.retain(other);
        match rule {
            Rule::Always if !app.is_empty() => self.always.push(app.into()),
            Rule::Never if !app.is_empty() => self.blocked.push(app.into()),
            _ => {}
        }
    }

    fn apps(&self) -> Vec<(&str, Rule)> {
        let mut all: Vec<_> = self.always.iter().map(|app| (app.as_str(), Rule::Always)).chain(self.blocked.iter().map(|app| (app.as_str(), Rule::Never))).collect();
        all.sort_by_key(|(app, _)| app.to_lowercase());
        all
    }
}

/// What a chat does there now.
#[derive(Clone, Debug, Default, PartialEq)]
struct Doing {
    app: String,
    what: String,
    picture: Option<String>,
}

impl Doing {
    /// Takes in what `computer.mjs` told. Gives the app that the person wants to be asked about no more.
    fn hear(&mut self, told: &Value) -> Option<String> {
        let word = |key: &str| told[key].as_str().filter(|word| !word.is_empty()).map(String::from);
        word("app").into_iter().for_each(|app| self.app = app);
        word("doing").into_iter().for_each(|what| self.what = what);
        self.picture = word("picture").or(self.picture.take());
        word("always")
    }
}

pub struct Computer {
    set: Kept<Set>,
    /// By chat, while its answer runs.
    now: BTreeMap<String, Doing>,
    /// What is being done about its account.
    busy: Option<&'static str>,
    block: Entity<InputState>,
    _typing: Subscription,
}

impl Computer {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        // Pictures of the last run.
        let _ = std::fs::remove_dir_all(crate::hub::home().join("computer"));
        let block = cx.new(|cx| InputState::new(window, cx).placeholder("An app, such as Discord"));
        let _typing = cx.subscribe_in(&block, window, |this, _, event: &InputEvent, window, cx| if let InputEvent::PressEnter { .. } = event { this.computer_block(window, cx) });
        Self { set: Kept::load(FEATURE.id), now: BTreeMap::new(), busy: None, block, _typing }
    }
}

/// Whether a chat may have it at all. One that a feature started for its own ends, or that only looks, does not.
pub fn can(known: &Known) -> bool {
    known.own() && !known.bare && known.origin.is_empty() && known.agent.is_empty() && known.may() != Mode::Read
}

impl Luma {
    fn computer_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Frame { chat, raw } if raw["method"] == "setStatus" && raw["statusKey"] == "luma-desk" => {
                let told = raw["statusText"].as_str().and_then(|text| serde_json::from_str::<Value>(text).ok());
                let Some(told) = told else {
                    self.parts.computer.now.remove(*chat);
                    return cx.notify();
                };
                if let Some(app) = self.parts.computer.now.entry(chat.to_string()).or_default().hear(&told) {
                    self.computer_change(|set| set.rule(&app, Rule::Always), window, cx);
                }
                cx.notify();
            }
            Event::Ended { chat, .. } if self.parts.computer.now.remove(*chat).is_some() => cx.notify(),
            _ => {}
        }
    }

    fn computer_change(&mut self, change: impl FnOnce(&mut Set), window: &mut Window, cx: &mut Context<Self>) {
        change(&mut self.parts.computer.set.now);
        if let Err(why) = self.parts.computer.set.save() {
            self.fail(why, window, cx);
        }
        cx.notify();
    }

    /// Does something about the account of the AI beside the window.
    fn account_do(&mut self, busy: &'static str, work: fn() -> Result<(), String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.computer.busy.is_some() {
            return;
        }
        self.parts.computer.busy = Some(busy);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx.background_spawn(async move { work() }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.computer.busy = None;
                if let Err(why) = done {
                    this.fail(why, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn account_show(&self, place: &'static str, cx: &mut Context<Self>) -> Button {
        button(SharedString::from(format!("account-show-{place}")), "Show").outline().tooltip("Opens its screen in a window. Your mouse and keyboard work in there too, for example to sign in somewhere").on_click(cx.listener(|this, _, window, cx| this.account_do("Opening its screen…", seat::show, window, cx)))
    }

    fn account_line(&self, cx: &mut Context<Self>) -> AnyElement {
        let there = seat::there();
        let about = self.parts.computer.busy.unwrap_or(if there { "It is set up. It signs in by itself when a model needs it. For files that both of you need there is a shared folder." } else { "Luma makes a Windows account called LumaAI, with a password that nobody has to type, and switches on the part of Remote Desktop that this needs. Nothing on the network is opened. Windows asks you once for permission. Needs Windows Pro." });
        let free = self.parts.computer.busy.is_none();
        let ways = if there {
            vec![
                self.account_show("line", cx),
                button("account-files", "Shared folder").outline().on_click(cx.listener(|this, _, window, cx| if let Err(why) = std::process::Command::new("explorer.exe").arg(seat::shared()).spawn() { this.fail(why.to_string(), window, cx) })),
                button("account-off", "Turn off").outline().on_click(cx.listener(|this, _, _, cx| {
                    this.confirm("Turn the AI's session off?", "All programs in it are closed, and what is not saved there is lost. Yours stay as they are. It comes back when a model needs it.", "Turn off", |this, window, cx| this.account_do("Turning it off…", || { seat::stop(); Ok(()) }, window, cx), cx);
                })),
                button("account-remove", "Remove").ghost().on_click(cx.listener(|this, _, _, cx| {
                    this.confirm("Remove the AI's account?", "The account goes, with all files in it, its sign-ins and the shared folder. Windows is set back to how it was before.", "Remove", |this, window, cx| this.account_do("Removing it…", seat::remove, window, cx), cx);
                })),
            ]
        } else {
            vec![button("account-make", "Set up").primary().on_click(cx.listener(|this, _, window, cx| this.account_do("Setting it up…", seat::set_up, window, cx)))]
        };
        entry_line("Its account", about, row().flex_none().gap_2().children(ways.into_iter().map(|way| way.disabled(!free)))).into_any_element()
    }

    fn computer_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = self.parts.computer.block.read(cx).value().trim().to_string();
        if app.is_empty() {
            return;
        }
        self.parts.computer.block.update(cx, |block, cx| block.set_value("", window, cx));
        self.computer_change(|set| set.rule(&app, Rule::Never), window, cx);
    }

    fn computer_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (id, on) = (self.current.clone(), self.chat().is_some_and(|c| c.known.computer));
        if let Err(why) = self.computer_set(&id, !on, window, cx) {
            self.fail(why, window, cx);
        }
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn computer_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat().filter(|c| can(&c.known) && !c.running())?;
        let on = chat.known.computer;
        let turn = Button::new("desk").small().icon(Icon::empty().path(SIGN)).accessibility_label("Computer use").selected(on).disabled(chat.loading() || chat.shortening());
        let turn = turn.tooltip(if on { "Computer use is on in this chat. Press to switch it off" } else { "Computer use: the model may see and use apps on this PC. What it sees goes to its maker" }).on_click(cx.listener(|this, _, window, cx| this.computer_turn(window, cx)));
        Some(if on { turn.outline() } else { turn.ghost() }.into_any_element())
    }

    /// Over the message box, in every chat, so that the person always knows and can stop it.
    fn computer_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let lines: Vec<_> = self.parts.computer.now.iter().map(|(id, doing)| {
            let here = *id == self.current;
            let title = self.chats.iter().find(|c| c.known.id == *id).map(|c| c.known.title.clone()).filter(|title| !title.is_empty());
            let who = if here { "Using".to_string() } else { format!("“{}” uses", title.unwrap_or("Another chat".into())) };
            let place = if self.parts.computer.set.now.own { "on its own desktop" } else { "on your desktop" };
            let words = col().flex_1().min_w_0().child(div().truncate().child(format!("{who} {}, {place}", if doing.app.is_empty() { "the computer" } else { &doing.app }))).child(small().truncate().child(doing.what.clone()));
            let picture = doing.picture.clone().map(|file| div().flex_none().rounded(px(5.)).overflow_hidden().border_1().border_color(rgb(EDGE)).child(img(std::path::PathBuf::from(file)).h(px(46.)).max_w(px(90.)).object_fit(ObjectFit::Cover).with_fallback(|| div().into_any_element())));
            let stopped = id.clone();
            let stop = button(SharedString::from(format!("desk-stop-{id}")), "Stop").outline().on_click(cx.listener(move |this, _, window, cx| this.stop(stopped.clone(), window, cx)));
            let shows = (self.parts.computer.set.now.own && self.parts.computer.set.now.account && here).then(|| self.account_show("strip", cx));
            row().gap_3().py(px(4.)).child(dot(WAIT)).children(picture).child(words).children(shows).child(stop)
        }).collect();
        (!lines.is_empty()).then(|| col().w_full().children(lines).into_any_element())
    }

    fn computer_switch(&self, id: &'static str, on: bool, change: fn(&mut Set, bool), cx: &mut Context<Self>) -> Switch {
        Switch::new(id).checked(on).on_click(cx.listener(move |this, on: &bool, window, cx| this.computer_change(|set| change(set, *on), window, cx)))
    }

    fn computer_settings(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let set = &self.parts.computer.set.now;
        let place = segment().children([((false, false), "My desktop"), ((true, false), "Invisible desktop"), ((true, true), "Its own account")].map(|(to, name)| {
            keyed(part(name, name, (set.own, set.own && set.account) == to)).on_click(cx.listener(move |this, _, window, cx| this.computer_change(|set| (set.own, set.account) = to, window, cx)))
        }));
        let account = set.own && set.account;
        let short = if account { "On its own screen, in a Windows account of its own." } else if set.own { "On a desktop that nobody sees." } else { "In the windows you have open, in the background." };
        let about = if account { "It has a screen, a mouse and a keyboard of its own, and you keep yours. All kinds of apps work there. It cannot open your files, and is signed in nowhere until you do that there." } else if set.own { "It opens apps on a desktop that nobody sees and leaves yours alone. There is nothing to set up. They run as you, with your files. Its browser is a fresh one, without your sign-ins. Drawing and some store apps, such as Calculator, do not work there." } else { "It works in the background in the windows that you have open. Some apps do not go along with that." };
        let apps = set.apps().into_iter().enumerate().map(|(i, (app, now))| {
            let choice = segment().children([(Rule::Ask, "Ask"), (Rule::Always, "Always"), (Rule::Never, "Never")].map(|(rule, name)| {
                let app = app.to_string();
                keyed(part(SharedString::from(format!("desk-app-{i}-{name}")), name, now == rule)).on_click(cx.listener(move |this, _, window, cx| this.computer_change(|set| set.rule(&app, rule), window, cx)))
            }));
            labeled(div().min_w_0().truncate().child(app.to_string()), choice).gap_x_6().py(px(9.)).border_t_1().border_color(rgb(LINE)).into_any_element()
        }).collect::<Vec<_>>();
        let block = row().gap_2().child(div().w(px(210.)).child(Input::new(&self.parts.computer.block).small())).child(button("desk-block", "Block").outline().on_click(cx.listener(|this, _, window, cx| this.computer_block(window, cx))));
        let page = col()
            .child(entry_more("Where it works", short, about, place).border_t_0())
            .children(account.then(|| self.account_line(cx)))
            .child(entry_more("Ask about each app", "You say yes before a model sees or uses one.", "Once in each chat, or for good. If this is off, it may use every app that is not blocked.", self.computer_switch("desk-ask", set.ask, |set, on| set.ask = on, cx)))
            .when(!set.own, |d| d.child(entry_more("Borrow my mouse", "For apps that do not work in the background.", "It takes the mouse and keyboard for a moment, once you have not used them for a few seconds.", self.computer_switch("desk-borrow", set.borrow, |set, on| set.borrow = on, cx))))
            .child(entry_more("Apps", "Block the ones no model should touch.", "Password managers, sign-in windows of Windows and Luma itself are always blocked. So are terminals, except with Full access.", block))
            .children(apps);
        Some(page.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{Doing, Rule, Set, can};
    use crate::omp::Mode;
    use crate::saved::Known;
    use serde_json::json;

    #[test]
    fn an_app_has_one_rule() {
        let mut set = Set::default();
        set.rule("Discord", Rule::Always);
        set.rule(" discord ", Rule::Never);
        set.rule("Paint", Rule::Always);
        set.rule("  ", Rule::Never);
        assert_eq!(set.apps(), [("discord", Rule::Never), ("Paint", Rule::Always)]);
        set.rule("PAINT", Rule::Ask);
        assert_eq!(set.apps(), [("discord", Rule::Never)]);
    }

    #[test]
    fn out_of_the_box_it_asks_and_leaves_the_mouse_alone() {
        let set: Set = serde_json::from_str("{}").unwrap();
        assert_eq!(set, Set::default());
        assert!(set.ask && !set.borrow && !set.own);
        // The names that the script reads.
        assert_eq!(json!(set), json!({ "own": false, "account": false, "ask": true, "borrow": false, "always": [], "blocked": [] }));
    }

    #[test]
    fn only_a_chat_of_the_person_that_may_change_things_has_it() {
        let ask = Known { mode: Mode::Ask, ..Default::default() };
        assert!(can(&ask) && !ask.computer);
        for no in [Known { mode: Mode::Read, ..ask.clone() }, Known { plans: true, ..ask.clone() }, Known { hidden: true, ..ask.clone() }, Known { swarm: "a/1".into(), ..ask.clone() }, Known { bare: true, ..ask.clone() }, Known { origin: "jobs".into(), ..ask.clone() }, Known { agent: "a".into(), ..ask.clone() }] {
            assert!(!can(&no));
        }
    }

    #[test]
    fn the_last_picture_stays_while_it_goes_on() {
        let mut doing = Doing::default();
        assert_eq!(doing.hear(&json!({ "app": "Paint", "doing": "Looking", "picture": "a.png" })), None);
        assert_eq!(doing.hear(&json!({ "app": "Paint", "doing": "Typing" })), None);
        assert_eq!(doing, Doing { app: "Paint".into(), what: "Typing".into(), picture: Some("a.png".into()) });
        assert_eq!(doing.hear(&json!({ "always": "Paint" })), Some("Paint".into()));
    }
}
