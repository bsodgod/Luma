//! The page Doors: which ways in are open, how to set them up, and what came in.

use super::ida::There;
use super::{Came, State, explorer, ida};
use crate::Luma;
use crate::history::ago;
use crate::hub;
use crate::look::*;
use crate::settings::entry_line;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;

/// How many of those that came in are listed before the person asks for all.
const FEW: usize = 5;

/// Under the summary of a swarm: who wanted it.
pub fn from_line(came: &Came) -> AnyElement {
    small().child(format!("From {}", came.from)).into_any_element()
}

/// How it ended, and its color. Nothing is said of one that went well.
fn state(came: &Came, asks: bool) -> (&'static str, u32) {
    match came.state {
        State::Working if asks => ("needs your answer", WAIT),
        State::Working => ("at work", if came.swarm() { SOFT } else { maker(&came.model) }),
        State::Done if came.partly => ("may have refused a part", GOOD),
        State::Done => ("", GOOD),
        State::Failed => ("failed", BAD),
        State::Refused => ("refused", BAD),
        State::Stopped => ("stopped", DIM),
    }
}

/// A line to paste elsewhere.
fn paste(id: &'static str, name: &'static str, text: String) -> Div {
    let copy = Clipboard::new(id).value(text.clone()).tooltip("Copy").accessibility_label(format!("Copy the line for {name}"));
    let line = row().min_w_0().gap_2().pl(px(10.)).pr(px(4.)).py(px(4.)).rounded(px(7.)).bg(rgb(INSET)).border_1().border_color(rgb(LINE)).child(mono().flex_1().min_w_0().text_size(px(12.)).child(text)).child(div().flex_none().child(copy));
    col().gap(px(4.)).child(small().child(name)).child(line)
}

impl Luma {
    pub fn doors_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let (doors, narrow) = (&self.parts.doors, Room::now().page < 620.);
        let shut = doors.shut.as_ref().map(|why| div().pb(px(12.)).text_color(rgb(BAD)).child(format!("Nothing can come in: {why} Quit Luma and start it again.")));
        let on = &doors.kept.now.on;
        let switch = |id: &'static str, title: &'static str, now: bool, cx: &mut Context<Self>, set: fn(&mut Self, bool) -> Result<(), String>| {
            let click = cx.listener(move |this, on: &bool, window, cx| {
                if let Err(why) = set(this, *on).and_then(|()| this.parts.doors.kept.save()) {
                    this.fail(why, window, cx);
                }
                this.parts.doors.look();
                cx.notify();
            });
            Switch::new(id).accessibility_label(title).checked(now).on_click(click).into_any_element()
        };
        let explorer = switch("door-explorer", "Files and folders", doors.explorer, cx, |_, on| explorer::switch(on).map_err(|e| format!("Explorer's menu cannot be changed: {e}")));
        let programs = switch("door-programs", "Other programs", on.programs, cx, |this, on| { this.parts.doors.kept.now.on.programs = on; Ok(()) });
        let more = on.programs.then(|| {
            let paid = switch("door-paid", "Models paid by use", on.paid, cx, |this, on| { this.parts.doors.kept.now.on.paid = on; Ok(()) });
            let search = switch("door-search", "Search your messages", on.search, cx, |this, on| { this.parts.doors.kept.now.on.search = on; Ok(()) });
            let serve = hub::home().join("serve.mjs").display().to_string();
            col()
                .child(entry_line("Models paid by use", "When this is off, they only get models of your plans.", paid))
                .child(entry_line("Search your messages", "Lets them look through what you and the models said, in every chat about a folder.", search))
                .child(
                    col()
                        .gap(px(12.))
                        .py(px(14.))
                        .border_t_1()
                        .border_color(rgb(LINE))
                        .child(col().gap(px(2.)).child(div().font_weight(FontWeight::MEDIUM).child("Set up")).child(say("Run the line for your program once, in a terminal. Luma does not change its settings itself.")))
                        .child(paste("copy-claude", "Claude Code", format!("claude mcp add --scope user luma -- node \"{serve}\"")))
                        .child(paste("copy-codex", "Codex", format!("codex mcp add luma -- node \"{serve}\""))),
                )
        });
        let settings = col()
            .child(entry_line("Files and folders", "Adds \"Ask Luma\" to the right click menu in Explorer. In Windows 11 it is under \"Show more options\".", explorer).border_t_0())
            .child(entry_line("IDA", self.ida_words(), self.plugin_buttons(["ida-install", "ida-remove"], self.parts.doors.ida, ida::put, cx)))
            .child(entry_line("Put names into IDA", self.hand_words(), self.plugin_buttons(["hand-install", "hand-remove"], self.parts.doors.hand, |on| ida::HAND.put(on), cx)))
            .child(entry_line("Other programs", "Claude Code and Codex can start chats and swarms. These read, or ask you before they change something.", programs))
            .children(more);
        let page = col().w_full().max_w(px(760.)).children(shut);
        // Once they are set up, what came in by them is what the person comes for.
        scrolled("doors", match doors.kept.now.started.is_empty() {
            true => page.child(settings).child(heading("Started from other programs", "", div())).child(empty("What other programs start in Luma shows up here.")),
            false => page.child(self.came_list(narrow, cx)).child(heading("Ways in", "", div()).pb(px(4.))).child(settings),
        })
    }

    /// The latest that came in and all that are at work, or all of them.
    fn came_list(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let (all, came) = (self.parts.doors.all, &self.parts.doors.kept.now.started);
        let rows: Vec<_> = came.iter().enumerate().filter(|(i, c)| all || *i < FEW || c.state == State::Working).map(|(_, c)| self.came_row(c, cx)).collect();
        let more = (came.len() > FEW).then(|| {
            button("doors-all", if all { "Show fewer".into() } else { format!("Show all {}", came.len()) }).ghost().on_click(cx.listener(|this, _, _, cx| {
                this.parts.doors.all = !this.parts.doors.all;
                cx.notify();
            }))
        });
        let list = col().when(!narrow, |d| d.mx(px(-9.))).gap(px(2.)).children(rows).child(row().children(more));
        col().child(heading("Started from other programs", "", div()).pt(px(4.))).child(list)
    }

    fn ida_words(&self) -> String {
        let what = "Adds \"Ask Luma about this function\" to the right click menu of the code. It fills in a message, and you send it. A click on an address in Luma shows it in IDA, and @ida in a message means the place where your cursor stands there.";
        match self.parts.doors.ida {
            There::Nowhere => "IDA was not started on this PC yet, so there is nothing to add to.".into(),
            There::No => what.into(),
            There::Old => format!("{what} The one in IDA is from another version of Luma."),
            There::Yes => format!("{what} It is there the next time IDA starts."),
        }
    }

    fn hand_words(&self) -> String {
        let what = "Luma writes names and comments that you ticked into the database that is open. As long as IDA runs, the plugin also remembers what stood somewhere before it changed, so you can take that back. It is a plugin of its own, so the one above still changes nothing.";
        match self.parts.doors.hand {
            There::Nowhere => "IDA was not started on this PC yet, so there is nothing to add to.".into(),
            There::No => what.into(),
            There::Old => format!("{what} The one in IDA is from another version of Luma."),
            There::Yes => format!("{what} It is there the next time IDA starts."),
        }
    }

    fn plugin_buttons(&self, [install, remove]: [&'static str; 2], there: There, change: fn(bool) -> Result<(), String>, cx: &mut Context<Self>) -> AnyElement {
        let put = |id: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>| {
            button(id, label).outline().on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                // One button takes the place of the other, and the second half of a double click would undo the first.
                if click.click_count() > 1 {
                    return;
                }
                if let Err(why) = change(on) {
                    this.fail(why, window, cx);
                }
                this.parts.doors.look();
                cx.notify();
            }))
        };
        let add = match there {
            There::No => Some("Install"),
            There::Old => Some("Update"),
            _ => None,
        };
        let add = add.map(|label| put(install, label, true, cx));
        let remove = matches!(there, There::Old | There::Yes).then(|| put(remove, "Remove", false, cx));
        row().gap_2().children(add).children(remove).into_any_element()
    }

    fn came_row(&self, came: &Came, cx: &mut Context<Self>) -> AnyElement {
        let (words, color) = state(came, self.door_asks(came));
        let model = came.model.rsplit('/').next().unwrap_or_default();
        let model = match () {
            _ if came.swarm() => "swarm".into(),
            _ if super::paid(&self.state.snapshot, &came.model) => format!("{model} (API key)"),
            _ => model.to_string(),
        };
        // The state is first, because a long name of a model would push it off a small window.
        let about = [words.into(), format!("from {}", came.from), model, ago(came.at)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        let id = came.id.clone();
        keyed(entry(SharedString::from(format!("came-{id}")), false))
            .aria_label(format!("{}, {about}", came.title))
            .child(row().gap_2().child(dot(color)).child(div().flex_1().min_w_0().child(pair(came.title.clone(), about))))
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.saved.chats.iter().any(|c| c.id == id) || this.board.find(&id).is_some() {
                    this.open_work(&id, window, cx);
                } else {
                    this.say("This one was removed from the list.", window, cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }
}
