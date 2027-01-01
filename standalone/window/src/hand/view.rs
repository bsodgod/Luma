//! The dialogs "Put into IDA" and "Take back in IDA": what would go in, how far it is, and what came of it.

use super::back::{shown, within};
use super::lines::{self, Line, Want};
use super::{Left, Said, Sheet, Source, Step, Which, now};
use crate::Luma;
use crate::dialog::{foot, once};
use crate::doors::ida::{HAND, There};
use crate::goto::Here;
use crate::history::ago;
use crate::look::{self, *};
use crate::omp::plain;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::ops::Range;

/// How high a line is, and one of what was left out.
const HIGH: f32 = 52.;
/// The room on both sides of a line.
const BESIDE: f32 = 8.;
const LOW: f32 = 40.;

fn many(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

pub fn places(n: usize) -> String {
    many(n, "place")
}

fn counted(names: usize, comments: usize) -> String {
    match (names, comments) {
        (n, 0) => many(n, "name"),
        (0, c) => many(c, "comment"),
        (n, c) => format!("{} and {}", many(n, "name"), many(c, "comment")),
    }
}

/// What is ticked, by its kind.
fn sorts(lines: &[Line]) -> String {
    let n = |kind: &str| lines.iter().filter(|l| l.on && l.can && l.kind == kind).count();
    let all = [(n("name"), "name"), (n("comment"), "comment"), (n("type"), "type"), (n("bytes"), "patch")];
    all.into_iter().filter(|(n, _)| *n > 0).map(|(n, one)| if one == "patch" && n > 1 { format!("{n} patches") } else { many(n, one) }).collect::<Vec<_>>().join(", ")
}

/// How it went, in one line.
pub fn told(said: &Said, there: bool) -> String {
    let (n, all) = if said.taken { (said.places, places(said.places)) } else { (said.names + said.comments, counted(said.names, said.comments)) };
    let are = if n == 1 { "is" } else { "are" };
    match () {
        _ if n == 0 && said.open > 0 => "It is not known yet what is in IDA".into(),
        _ if n == 0 && said.taken && said.back.is_none() => "Nothing was taken back".into(),
        _ if n > 0 && said.taken && said.back.is_some() => format!("{all} {are} as before you took them back"),
        _ if n > 0 && said.taken => format!("{all} {are} as before"),
        _ if n == 0 && said.back.is_some() => "Nothing was put back".into(),
        _ if n == 0 => "Nothing was put into IDA".into(),
        _ if said.back.is_some() => format!("{all} {are} as before"),
        _ if !there => format!("{all} went into IDA"),
        _ => format!("{all} {are} in IDA now"),
    }
}

/// What is left to do. A database that is closed was saved before, or not, and Luma cannot tell.
pub fn save(to: &Here, there: bool) -> String {
    if there { "Save the database in IDA, with Ctrl+W. Until then this is only in the open window.".into() } else { format!("{} is not open in IDA now. What was not saved there is gone.", called(to, &[])) }
}

/// Why it ended before all was in, and what that means for the rest, or "".
pub fn ended(said: &Said) -> String {
    let what = if said.back.is_some() { "put back" } else if said.taken { "taken back" } else { "written" };
    let rest = match said.rest {
        0 => String::new(),
        1 => format!("One was not {what}."),
        n => format!("{n} were not {what}."),
    };
    format!("{} {rest}", said.early).trim().into()
}

/// A name for a button, which must not push others out of a small window.
fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most { text.into() } else { format!("{}…", text.chars().take(most - 1).collect::<String>().trim_end()) }
}

/// The question whether this is the right database for a list, of whose addresses only some begin a function there.
fn doubtful(starts: usize, places: usize, to: &str) -> String {
    let which = match (starts, places) {
        (0, 1) => "The address does not begin".into(),
        (0, n) => format!("None of {n} addresses begin"),
        (1, n) => format!("Only 1 of {n} addresses begins"),
        (some, n) => format!("Only {some} of {n} addresses begin"),
    };
    format!("{which} a function in {to}. Is this the right database?")
}

/// What a want would be called, also where that is no name for an address.
fn proposed(want: &Want) -> String {
    let name = want.name.as_deref().or(want.from.as_ref().map(|f| &*f.title)).unwrap_or_default();
    flat(name)
}

fn flat(text: &str) -> String {
    plain(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a line would say then, or nothing if it only says why it cannot.
fn becomes(line: &Line) -> Option<String> {
    line.name.as_ref().filter(|_| line.will.is_empty()).map(|set| plain(&set.new)).or_else(|| Some(line.will.clone()).filter(|will| !will.is_empty()))
}

/// What was left out, as the dialog showed it before.
fn meant(left: &Left) -> String {
    let kind = match left.kind.as_str() {
        "names" => "name",
        "types" => "type",
        "bytes" => "bytes",
        _ => "cmt",
    };
    shown(kind, &left.new, "IDA's own name")
}

/// All about a line that there may be no room for: the whole names, what there is to say, the note, and the comment that it
/// would replace.
fn whole(line: &Line, want: &Want) -> String {
    let new = becomes(line).unwrap_or_else(|| proposed(want));
    let names = match (line.shown.is_empty(), new.is_empty() || new == line.shown) {
        (false, false) => format!("{} → {new}", line.shown),
        (false, true) => line.shown.clone(),
        _ => new,
    };
    let was = line.note.as_ref().filter(|set| !set.was.is_empty() && line.will.is_empty()).map(|set| format!("The comment there now: {}", flat(&set.was)));
    [names, line.why.clone(), flat(&want.note), was.unwrap_or_default()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")
}

/// The file of a database, and its folder where another one that is open is called the same.
pub fn called(h: &Here, open: &[Here]) -> String {
    let name = |h: &Here| look::folder(&h.database);
    let above = h.database.trim_end_matches(&name(h)).to_string();
    let twice = open.iter().filter(|o| name(o).eq_ignore_ascii_case(&name(h))).count() > 1;
    plain(&if twice { format!("{} in {}", name(h), look::folder(&above)) } else { name(h) })
}

impl Luma {
    pub(super) fn hand_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sheet = self.parts.hand.sheet.as_ref()?;
        Some(match &sheet.step {
            Step::Look | Step::Pick | Step::Not(_) => self.hand_ticks(sheet, cx),
            Step::Save(before) => self.hand_save(sheet, *before, cx),
            Step::Work { back, done, of, busy, stop } => {
                let words = format!("{}: {done} of {of}", if *back { "Putting them back" } else if sheet.taking() { "Taking them back" } else { "Putting them in" });
                let stops = stop.get();
                let waits = if stops { if sheet.taking() { "What is on its way ends first. What is back stays so." } else { "What is on its way ends first. What is in stays in." } } else if *busy { "IDA is analysing, or shows a question. This goes on by itself." } else { "" };
                let content = inside().gap_3().child(div().child(words)).child(meter(*done as f32 / (*of).max(1) as f32, GOOD)).children((!waits.is_empty()).then(|| row().gap_2().child(Spinner::new().small()).child(small().child(waits))));
                let stop = stop.clone();
                let end = button("hand-stop", if stops { "Stopping…" } else { "Stop" }).outline().disabled(stops).on_click(once(cx, move |_, _, cx| {
                    stop.set(true);
                    cx.notify();
                }));
                self.modal(520., sheet.title(), "", content, foot().justify_end().child(self.cancel("Close", cx)).child(end), cx)
            }
            Step::Said(said) => self.hand_end(sheet, said, cx),
        })
    }

    /// Why there is nothing to tick yet, and what the person can do about it.
    fn hand_lacks(&self, sheet: &Sheet) -> Option<(String, Option<&'static str>)> {
        let what = "To write into IDA, Luma needs a small plugin there. It only sets what you ticked, and never saves.";
        if sheet.taking() && sheet.wants.is_empty() && !matches!(sheet.step, Step::Not(_)) {
            return None;
        }
        Some(match (self.parts.doors.hand, &sheet.step) {
            (There::Nowhere, _) => ("IDA was not started on this PC yet.".into(), None),
            (There::No, _) => (what.into(), Some("Install")),
            (There::Old, _) => (format!("{what} The one in IDA is from another version of Luma."), Some("Update")),
            (There::Yes, Step::Not(why)) => (why.clone(), Some("Try again")),
            (There::Yes, Step::Look) if sheet.looked && sheet.to.is_none() && sheet.taking() => (sheet.back.window(&self.parts.hand.here).err()?, None),
            (There::Yes, Step::Look) if sheet.looked && sheet.to.is_none() => (
                match self.parts.hand.here.is_empty() {
                    true if sheet.installed => "Start IDA again and open the program. This goes on by itself then.",
                    true => "No database is open in IDA. Open the one this is about. If it is open already, start IDA again once: only then is Luma's plugin in it.",
                    false => "Several databases are open in IDA. Pick the one this is about.",
                }
                .into(),
                None,
            ),
            _ => return None,
        })
    }

    fn hand_ticks(&self, sheet: &Sheet, cx: &mut Context<Self>) -> AnyElement {
        let lacks = self.hand_lacks(sheet);
        let content = match lacks {
            Some((why, way)) => {
                let way = way.map(|label| {
                    let again = label == "Try again";
                    row().child(button("hand-way", label).primary().on_click(once(cx, move |this, window, cx| if again { this.hand_again(window, cx) } else { this.hand_install(window, cx) })))
                });
                let into = if sheet.taking() { self.hand_file(sheet, cx) } else { (self.parts.hand.here.len() > 1 && !sheet.wants.is_empty()).then(|| self.hand_to(sheet, cx)) };
                inside().gap_3().child(div().text_color(rgb(SOFT)).child(why)).children(into.map(|into| row().child(into))).children(way)
            }
            None if matches!(sheet.step, Step::Look) => inside().child(row().gap_2().py_4().justify_center().child(Spinner::new().small()).child(small().child("Looking at the database"))),
            None => self.hand_picks(sheet, cx),
        };
        if let Source::Back(filter) = &sheet.source {
            return self.hand_backs(sheet, &filter.about, content, cx);
        }
        let ((names, comments), n, pick) = (lines::count(&sheet.found.lines), sheet.ticked(), matches!(sheet.step, Step::Pick));
        let left = pick.then(|| small().flex_1().min_w(px(120.)).child(format!("{}, {}", many(names, "name"), many(comments, "comment"))));
        let way = (pick && !sheet.in_way.is_empty()).then(|| small().w_full().text_color(rgb(WAIT)).child(sheet.in_way.clone()));
        let put = button("hand-put", if n == 0 { "Put into IDA".into() } else { format!("Put {n} into IDA") }).primary().disabled(n == 0 || !pick || !sheet.in_way.is_empty()).on_click(once(cx, |this, window, cx| this.hand_put(false, window, cx)));
        let foot = foot().flex_wrap().justify_end().children(way).children(left).child(self.cancel("Cancel", cx)).child(put);
        self.modal(760., "Put into IDA", "Luma writes what you tick into the open database. No model takes part.", content, foot, cx)
    }

    /// The dialog around what can be taken back.
    fn hand_backs(&self, sheet: &Sheet, about: &str, content: Div, cx: &mut Context<Self>) -> AnyElement {
        let (n, pick) = (sheet.ticked(), matches!(sheet.step, Step::Pick));
        let left = pick.then(|| small().flex_1().min_w(px(120.)).child(sorts(&sheet.found.lines)));
        let way = (pick && !sheet.in_way.is_empty()).then(|| small().w_full().text_color(rgb(WAIT)).child(sheet.in_way.clone()));
        let put = button("hand-put", if n == 0 { "Take back".into() } else { format!("Take back {n}") }).primary().disabled(n == 0 || !pick || !sheet.in_way.is_empty()).on_click(once(cx, |this, window, cx| this.hand_put(false, window, cx)));
        let foot = foot().flex_wrap().justify_end().children(way).children(left).child(self.cancel("Cancel", cx)).child(put);
        self.modal(760., sheet.title(), about.to_string(), content, foot, cx)
    }

    /// The choice of the database that something is taken back in, if these changes are in several.
    fn hand_file(&self, sheet: &Sheet, cx: &mut Context<Self>) -> Option<Div> {
        let (view, back) = (cx.entity(), sheet.back.clone());
        let now = back.files.iter().find(|f| f.id == back.id).filter(|_| back.files.len() > 1)?;
        let name = |file: &str| plain(&look::folder(file));
        let list = button("hand-file", cut(&name(&now.file), 40)).outline().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _, _| {
            back.files.iter().fold(menu, |menu, f| {
                // Two builds of one program are called the same.
                let twice = back.files.iter().filter(|o| name(&o.file).eq_ignore_ascii_case(&name(&f.file))).count() > 1;
                let words = [name(&f.file), if twice { f.sum.clone() } else { String::new() }, many(f.n, "change")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
                let (view, id) = (view.clone(), f.id.clone());
                menu.item(PopupMenuItem::new(words).checked(f.id == back.id).on_click(move |_, window, cx| view.update(cx, |this, cx| this.hand_past(id.clone(), window, cx))))
            })
        });
        Some(labelled("In", list))
    }

    pub fn hand_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match HAND.put(true) {
            Ok(()) => {
                if let Some(sheet) = &mut self.parts.hand.sheet {
                    sheet.installed = true;
                }
            }
            Err(why) => self.fail(why, window, cx),
        }
        self.parts.doors.look();
        cx.notify();
    }

    /// The choice of the database.
    fn hand_to(&self, sheet: &Sheet, cx: &mut Context<Self>) -> Div {
        let (view, open, now) = (cx.entity(), self.parts.hand.here.clone(), sheet.to.as_ref().map(|t| t.pid));
        let label = sheet.to.as_ref().map_or_else(|| "Pick one".into(), |to| cut(&called(to, &open), 40));
        let list = button("hand-to", label).outline().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _, _| {
            open.iter().fold(menu, |menu, h| {
                let (view, to) = (view.clone(), h.clone());
                let name = [called(h, &open), h.sum.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
                menu.item(PopupMenuItem::new(name).checked(Some(h.pid) == now).on_click(move |_, window, cx| view.update(cx, |this, cx| this.hand_look(Some(to.clone()), window, cx))))
            })
        });
        labelled("Into", list)
    }

    /// The choice of the field that is the name, the comment or the address.
    fn hand_field(&self, sheet: &Sheet, id: &'static str, name: &'static str, now: Option<usize>, none: bool, set: fn(&mut Sheet, Option<usize>), cx: &mut Context<Self>) -> Div {
        let (view, fields) = (cx.entity(), sheet.fields.clone());
        let label = now.and_then(|at| fields.get(at)).map_or("Leave as it is".into(), |field| cut(&plain(field), 24));
        let list = button(id, label).outline().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _, _| {
            let all = none.then(|| (None, "Leave as it is".to_string())).into_iter().chain(fields.iter().enumerate().map(|(at, field)| (Some(at), plain(field))));
            all.fold(menu, |menu, (at, field)| {
                let view = view.clone();
                menu.item(PopupMenuItem::new(field).checked(at == now).on_click(move |_, window, cx| {
                    view.update(cx, |this, cx| {
                        let Some(sheet) = &mut this.parts.hand.sheet else { return };
                        set(sheet, at);
                        sheet.wants = sheet.rows_as_wants().into();
                        let to = sheet.to.clone();
                        this.hand_look(to, window, cx);
                    })
                }))
            })
        });
        labelled(name, list)
    }

    /// The lines with their ticks, and what they are made from.
    fn hand_picks(&self, sheet: &Sheet, cx: &mut Context<Self>) -> Div {
        let into = if sheet.taking() { self.hand_file(sheet, cx) } else { Some(self.hand_to(sheet, cx)) };
        let top = into.map(|into| chips().gap_x_4().gap_y_2().child(into)).map(|top| top.when(matches!(sheet.source, Source::List(_)), |d| {
            d.child(self.hand_field(sheet, "hand-name", "Name", sheet.name, true, |s, at| s.name = at, cx))
                .child(self.hand_field(sheet, "hand-note", "Comment", sheet.note, true, |s, at| s.note = at, cx))
                .child(self.hand_field(sheet, "hand-address", "Address", Some(sheet.address), false, |s, at| {
                    // Whether these are places in the right database is another question then.
                    (s.address, s.trust) = (at.unwrap_or(0), None);
                }, cx))
        }));
        let (all, on) = (sheet.found.lines.len(), sheet.ticked());
        let which = [(Which::All, "hand-all", format!("All {all}")), (Which::Ticked, "hand-ticked", format!("Ticked {on}")), (Which::Not, "hand-not", format!("Not ticked {}", all - on))];
        let which: Vec<_> = which.into_iter().map(|(which, id, name)| {
            chip(id, name, sheet.which == which).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(sheet) = &mut this.parts.hand.sheet {
                    sheet.show(which);
                }
                cx.notify();
            }))
        }).collect();
        let none = on > 0;
        let turn = (none || sheet.ticks.values().any(|chose| !chose.on)).then(|| {
            button("hand-turn", if none { "Tick none" } else { "Tick as suggested" }).ghost().on_click(cx.listener(move |this, _, _, cx| {
                if let Some(sheet) = &mut this.parts.hand.sheet {
                    if none { sheet.tick_none() } else { sheet.ticks.clear() }
                    sheet.sort();
                }
                cx.notify();
            }))
        });
        let (there, unknown, taking) = (sheet.found.there, sheet.back.unknown, sheet.taking());
        let there = match there {
            0 => None,
            1 if taking => Some("One is as it was already.".to_string()),
            n if taking => Some(format!("{n} are as they were already.")),
            1 => Some("One is in IDA already.".to_string()),
            n => Some(format!("{n} are in IDA already.")),
        };
        let unknown = (unknown > 0).then(|| format!("{} cannot be taken back: what stood there before is not known.", if unknown == 1 { "One".into() } else { unknown.to_string() }));
        let list = match (sheet.shown.len(), &there) {
            (0, _) if all == 0 && taking => empty("Nothing to take back: all of it is as it was, or was not known.").into_any_element(),
            (0, Some(_)) if all == 0 => empty("All of it is in IDA already.").into_any_element(),
            (0, _) => empty("None.").into_any_element(),
            (n, _) => self.hand_lines(n, sheet, cx),
        };
        inside()
            .gap(px(10.))
            .children(top)
            .child(chips().items_center().children(which).child(div().flex_1()).children(turn))
            .children(self.hand_held(sheet, cx))
            .children(Some(&sheet.cut).filter(|cut| !cut.is_empty()).map(|cut| small().flex_none().child(cut.clone())))
            .children(Some([there.filter(|_| all > 0 || taking), unknown].into_iter().flatten().collect::<Vec<_>>().join(" ")).filter(|text| !text.is_empty()).map(|text| small().flex_none().child(text)))
            .child(list)
    }

    /// The list. It is one stop for Tab, and the arrows go through it, for only the lines in sight are drawn.
    fn hand_lines(&self, n: usize, sheet: &Sheet, cx: &mut Context<Self>) -> AnyElement {
        let list = uniform_list("hand-lines", n, cx.processor(|this, range: Range<usize>, window, cx| {
            let Some(sheet) = &this.parts.hand.sheet else { return vec![] };
            let keys = sheet.keys.as_ref().is_some_and(|keys| keys.is_focused(window) && window.last_input_was_keyboard());
            range.filter_map(|i| Some((i, *sheet.shown.get(i)?))).filter_map(|(i, at)| Some(this.hand_line(at, sheet.found.lines.get(at)?, keys && i == sheet.at, sheet, cx))).collect::<Vec<_>>()
        }));
        let now = sheet.shown.get(sheet.at).and_then(|at| sheet.found.lines.get(*at)).map(|line| format!("{} of {n}, {}. {}", sheet.at + 1, if line.on { "ticked" } else { "not ticked" }, spoken(line, &sheet.wants[line.want]))).unwrap_or_default();
        // The ring is around the line that the keys are at, and has some room beside it.
        col()
            .id("hand-list")
            .mx(px(-BESIDE))
            .when_some(sheet.keys.as_ref(), |d, keys| d.track_focus(keys))
            .test_support()
            .aria_label(format!("Places. The arrows go through them, Space ticks one. {now}"))
            .h(px(HIGH * n as f32))
            .min_h(px(HIGH * n.min(2) as f32))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if !event.keystroke.modifiers.modified() && this.parts.hand.sheet.as_mut().is_some_and(|sheet| sheet.key(&event.keystroke.key)) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(list.track_scroll(&sheet.scroll).size_full())
            .into_any_element()
    }

    /// Why many are not ticked though nothing is wrong with them, and the button that ticks them.
    fn hand_held(&self, sheet: &Sheet, cx: &mut Context<Self>) -> Option<Div> {
        let (found, n) = (&sheet.found, sheet.found.held);
        let to = sheet.to.as_ref().map(|to| called(to, &[]))?;
        let why = match (&sheet.source, &sheet.from) {
            _ if n == 0 => return None,
            (Source::Findings(_) | Source::Shown(_), _) if n == 1 => "One finding does not say for certain which build it is from. Compare the name on the left first.".into(),
            (Source::Findings(_) | Source::Shown(_), _) => format!("{n} findings do not say for certain which build they are from. Compare the names on the left first."),
            (_, Some(from)) => format!("The agents of this list worked in {}. Is {to} the right database?", plain(from)),
            _ => doubtful(found.starts, found.places, &to),
        };
        let tick = button("hand-trust", if n == 1 { "Tick it" } else { "Tick them" }).outline().on_click(cx.listener(|this, _, _, cx| {
            if let Some(sheet) = &mut this.parts.hand.sheet {
                sheet.trusted();
            }
            cx.notify();
        }));
        Some(row().flex_none().gap_3().px_3().py_2().rounded(px(6.)).border_1().border_color(rgb(LINE)).bg(rgb(INSET)).child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(rgb(WAIT)).child(why)).child(tick))
    }

    fn hand_line(&self, at: usize, line: &Line, marked: bool, sheet: &Sheet, cx: &mut Context<Self>) -> AnyElement {
        let want = &sheet.wants[line.want];
        let tight = Room::now().tight();
        let name = |text: String, color: u32| mono().flex_shrink(1.).min_w_0().truncate().text_size(px(12.5)).text_color(rgb(color)).child(text);
        let proposed = proposed(want);
        let new = becomes(line);
        let first = match (line.shown.is_empty(), &new) {
            (false, _) => name(line.shown.clone(), if new.is_some() { SOFT } else { TEXT }),
            (true, Some(_)) => name("no name".into(), DIM),
            // It has no place here, so what it would be called says which one it is.
            (true, None) => name(if proposed.is_empty() { "no name".into() } else { proposed }, DIM),
        };
        let arrow = new.map(|new| [div().flex_none().text_color(rgb(DIM)).child("→").into_any_element(), name(new, if line.can { TEXT } else { DIM }).into_any_element()]);
        let place = if line.ea == 0 { String::new() } else { format!("{} 0x{:X}", line.kind, line.ea).trim().to_string() };
        let (below, color) = if line.why.is_empty() { (flat(&want.note), DIM) } else { (line.why.clone(), WAIT) };
        // In a small window there is hardly room for the words.
        let short = if line.why.is_empty() { &*place } else { place.rsplit(' ').next().unwrap_or_default() };
        let below = if tight && !place.is_empty() { format!("{short}  {below}") } else { below };
        let tick = cx.listener(move |this, on: &bool, _, cx| {
            if let Some(sheet) = &mut this.parts.hand.sheet {
                sheet.tick(at, *on);
                sheet.at = sheet.shown.iter().position(|shown| *shown == at).unwrap_or(sheet.at);
            }
            cx.notify();
        });
        let check = Checkbox::new(("hand-tick", line.want)).checked(line.on && line.can).disabled(!line.can).tab_stop(false).accessibility_label(spoken(line, want)).on_click(tick);
        let all: SharedString = whole(line, want).into();
        let words = col()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .child(row().gap_2().min_w_0().child(first).children(arrow.into_iter().flatten()).child(div().flex_1()).children((!tight && !place.is_empty()).then(|| mono().flex_none().child(place))))
            .child(small().truncate().text_size(px(12.)).text_color(rgb(color)).child(below));
        div()
            .id(("hand-line", line.want))
            .w_full()
            .h(px(HIGH))
            .px(px(BESIDE))
            .when(marked, |d| d.rounded(px(6.)).shadow(vec![BoxShadow::new(px(0.), px(0.), rgb(RING).into()).spread_radius(px(2.)).inset()]))
            .child(row().size_full().gap(px(10.)).border_b_1().border_color(rgb(if marked { RAISED } else { LINE })).child(div().flex_none().child(check)).child(words))
            .when(!all.is_empty(), |d| d.tooltip(move |window, cx| Tooltip::new(all.clone()).build(window, cx)))
            .into_any_element()
    }

    /// Asks to save in IDA first, for Luma does not.
    fn hand_save(&self, sheet: &Sheet, before: u64, cx: &mut Context<Self>) -> AnyElement {
        let saved = sheet.to.as_ref().map_or(0, |to| to.saved);
        // The clock of the drive it lies on may be another one, so only that the time is new says something.
        let done = saved > 0 && saved != before;
        let last = match saved {
            0 => "This database was never saved.".into(),
            _ if done => "Saved just now.".into(),
            at if at > now() => "Luma cannot tell when it was saved last.".into(),
            at => format!("Last saved {}.", ago(at)),
        };
        let n = sheet.ticked();
        let content = inside()
            .gap_3()
            .child(div().text_color(rgb(SOFT)).child(format!("{} change. Go to IDA and press Ctrl+W, so that you have the state from before. Luma does not save.", places(n))))
            .child(small().text_size(px(12.5)).text_color(rgb(if done { GOOD } else { DIM })).child(last))
            .children((!sheet.in_way.is_empty()).then(|| small().text_color(rgb(WAIT)).child(sheet.in_way.clone())));
        let back = button("hand-back", "Back").ghost().on_click(once(cx, |this, _, cx| {
            if let Some(sheet) = &mut this.parts.hand.sheet {
                sheet.step = Step::Pick;
            }
            cx.notify();
        }));
        let held = !sheet.in_way.is_empty();
        let go = |id, label, off: bool| button(id, label).disabled(off || held).on_click(once(cx, |this, window, cx| this.hand_put(true, window, cx)));
        let foot = foot().flex_wrap().child(back).child(div().flex_1()).child(go("hand-unsaved", "Go on without saving", false).ghost()).child(go("hand-saved", "Go on", !done).primary());
        self.modal(520., "Save the database in IDA first", "", content, foot, cx)
    }

    fn hand_end(&self, sheet: &Sheet, said: &Said, cx: &mut Context<Self>) -> AnyElement {
        let (some, taken) = (said.some(), said.taken && said.back.is_none());
        let open = sheet.to.as_ref().is_some_and(|to| self.parts.hand.here.iter().any(|h| super::door::same(h, to)));
        let save = sheet.to.as_ref().filter(|_| some).map(|to| div().font_weight(FontWeight::MEDIUM).child(save(to, open)));
        let unknown = (said.open > 0).then(|| {
            let (n, name) = (places(said.open), sheet.to.as_ref().map(|to| called(to, &[])).unwrap_or_default());
            let words = if open { format!("Luma does not know yet about {n}. It looks as soon as IDA answers.") } else { format!("IDA was closed. Luma looks at {n} when {name} is open again.") };
            row().gap_2().child(Spinner::new().small()).child(div().flex_1().min_w_0().text_color(rgb(WAIT)).child(words))
        });
        let early = Some(ended(said)).filter(|text| !text.is_empty()).map(|text| div().text_color(rgb(WAIT)).child(text));
        let again = said.back.is_some() && said.rest > 0;
        let closed = ((some && said.back.is_none() || again) && !open && said.open == 0).then(|| small().child("You can undo this as soon as the database is open in IDA again."));
        let out = said.left.iter().filter(|l| !l.done).count();
        let head = match (out, said.left.len()) {
            (_, 0) => None,
            (0, _) => Some("IDA changed some:".to_string()),
            (1, _) => Some("One was left out:".into()),
            (n, _) => Some(format!("{n} were left out:")),
        };
        let n = said.left.len();
        let list = (n > 0).then(|| {
            uniform_list("hand-left", n, cx.processor(|this, range: Range<usize>, _, _| {
                let Some(Step::Said(said)) = this.parts.hand.sheet.as_ref().map(|s| &s.step) else { return vec![] };
                range.filter_map(|i| said.left.get(i)).map(|l| {
                    let top = row().gap_2().child(mono().flex_1().min_w_0().truncate().text_color(rgb(SOFT)).child(meant(l))).child(mono().flex_none().child(l.ea.clone()));
                    col().w_full().h(px(LOW)).justify_center().border_b_1().border_color(rgb(LINE)).child(top).child(small().truncate().text_color(rgb(if l.done { DIM } else { WAIT })).child(l.why.clone())).into_any_element()
                }).collect::<Vec<_>>()
            }))
            .h(px(LOW * n as f32))
            .min_h(px(LOW * n.min(3) as f32))
        });
        let way = (!sheet.in_way.is_empty() && open).then(|| small().text_color(rgb(WAIT)).child(sheet.in_way.clone()));
        let hints = [
            (taken && some && within(&sheet.found.lines, &sheet.seen)).then_some("Comments in decompiled code were not put back. What the agent wrote may still stand there."),
            (taken && some).then_some("The model in the chat does not hear of this. Tell it, or it goes on with its names."),
        ];
        let content = inside().gap_3().children(save).children(hints.into_iter().flatten().map(|hint| small().child(hint))).children(unknown).children(early).children(closed).children(way).children(head.map(|head| small().flex_none().child(head))).children(list);
        let content = if said.back.is_some() && !some && n + said.open + said.rest == 0 { content.child(small().child("There was nothing to put back.")) } else { content };
        let undo = match () {
            // Without the history nothing can be put back. The line that says so on the page lies under this.
            _ if said.lost => Some(button("hand-history", "Start the history again").outline().on_click(once(cx, |this, window, cx| {
                this.start_history(window, cx);
                this.hand_unknown(window, cx);
            }))),
            _ if again || some && said.back.is_none() => {
                let off = said.open > 0 || !open || !sheet.in_way.is_empty();
                Some(button("hand-undo", if again { "Undo the rest" } else { "Undo that" }).outline().disabled(off).on_click(once(cx, |this, window, cx| this.hand_undo(window, cx))))
            }
            _ => None,
        };
        let done = button("hand-done", "Done").primary().on_click(once(cx, |this, _, cx| this.close_dialogs(cx)));
        self.modal(560., told(said, open), "", content, foot().flex_wrap().justify_end().children(undo).child(done), cx)
    }
}

/// A line for somebody who does not see it.
fn spoken(line: &Line, want: &Want) -> String {
    let place = if line.ea == 0 { String::new() } else { format!("0x{:X}", line.ea) };
    let names = match becomes(line) {
        Some(new) => format!("{} becomes {new}", if line.shown.is_empty() { "no name" } else { &line.shown }),
        None if line.shown.is_empty() => proposed(want),
        None => line.shown.clone(),
    };
    [place, names, if line.why.is_empty() { flat(&want.note) } else { line.why.clone() }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The part between title and buttons. Lists in it scroll by themselves.
fn inside() -> Div {
    col().flex_1().min_h_0().px(px(18.)).py_4()
}

fn labelled(name: &'static str, list: impl IntoElement) -> Div {
    row().flex_none().max_w_full().gap(px(6.)).child(small().flex_none().text_size(px(12.)).child(name)).child(list)
}

#[cfg(test)]
mod tests {
    use super::super::lines::{At, From, Line, Set, Want};
    use super::{Left, Said, called, doubtful, ended, meant, save, sorts, spoken, told, whole};
    use crate::goto::Here;

    #[test]
    fn the_end_is_told_in_one_line() {
        let said = |names, comments, open, back: bool| told(&Said { names, comments, open, back: back.then(String::new), ..Default::default() }, true);
        assert_eq!(said(371, 368, 0, false), "371 names and 368 comments are in IDA now");
        assert_eq!([said(1, 0, 0, false), said(0, 2, 0, false)], ["1 name is in IDA now", "2 comments are in IDA now"]);
        assert_eq!([said(0, 0, 0, false), said(0, 0, 9, false), said(0, 0, 0, true), said(3, 1, 0, true)], ["Nothing was put into IDA", "It is not known yet what is in IDA", "Nothing was put back", "3 names and 1 comment are as before"]);
        // Luma asks nobody to save a database that is not the one it wrote into.
        let (some, to) = (Said { names: 3, ..Default::default() }, Here { database: "D:\\work\\demo.exe.i64".into(), ..Default::default() });
        assert_eq!([told(&some, false), save(&to, false)], ["3 names went into IDA", "demo.exe.i64 is not open in IDA now. What was not saved there is gone."]);
        assert!(save(&to, true).starts_with("Save the database in IDA, with Ctrl+W."));
    }

    #[test]
    fn what_was_taken_back_is_told_by_its_places() {
        let said = |places, open, back: bool| told(&Said { places, open, taken: true, names: places, back: back.then(String::new), ..Default::default() }, true);
        assert_eq!([said(198, 0, false), said(1, 0, false), said(0, 0, false), said(0, 3, false)], ["198 places are as before", "1 place is as before", "Nothing was taken back", "It is not known yet what is in IDA"]);
        assert_eq!([said(12, 0, true), said(0, 0, true)], ["12 places are as before you took them back", "Nothing was put back"]);
        assert_eq!(ended(&Said { early: "You stopped it.".into(), rest: 3, taken: true, ..Default::default() }), "You stopped it. 3 were not taken back.");
        let line = |kind, on| Line { kind, on, can: true, ..Default::default() };
        assert_eq!(sorts(&[line("name", true), line("name", true), line("name", false), line("comment", true), line("bytes", true), line("bytes", true)]), "2 names, 1 comment, 2 patches");
        let left = |kind: &str, new: &str| meant(&Left { kind: kind.into(), new: new.into(), ..Default::default() });
        assert_eq!([left("names", ""), left("comments", ""), left("types", "int f(Reader *)"), left("bytes", "9090")], ["IDA's own name", "No comment", "int f(Reader *)", "90 90"]);
    }

    #[test]
    fn what_was_not_written_is_counted() {
        let said = |early: &str, rest| ended(&Said { early: early.into(), rest, ..Default::default() });
        assert_eq!([said("You stopped it.", 596), said("", 1), said("", 0)], ["You stopped it. 596 were not written.", "One was not written.", ""]);
        assert_eq!(ended(&Said { rest: 596, back: Some("one".into()), ..Default::default() }), "596 were not put back.");
    }

    #[test]
    fn the_question_about_a_list_counts_right() {
        let of = |starts, places| doubtful(starts, places, "it").replace(" a function in it. Is this the right database?", "");
        assert_eq!([of(0, 1), of(0, 12), of(1, 12), of(3, 12)], ["The address does not begin", "None of 12 addresses begin", "Only 1 of 12 addresses begins", "Only 3 of 12 addresses begin"]);
    }

    #[test]
    fn a_line_says_all_of_itself_to_the_eye_and_the_ear() {
        let set = |kind: &str, was: &str, new: &str| Some(Set { kind: kind.into(), was: was.into(), new: new.into() });
        let want = Want { at: At::None, name: Some("`Reader_Update`".into()), note: "Runs once\na frame.".into(), doubt: "", from: None };
        let line = Line { ea: 0x140001000, shown: "Old".into(), name: set("name", "Old", "Reader_Update"), note: set("rfcmt", "Said\nbefore.", "Runs once a frame."), why: "An agent named it.".into(), ..Default::default() };
        assert_eq!(whole(&line, &want), "Old → Reader_Update\nAn agent named it.\nRuns once a frame.\nThe comment there now: Said before.");
        assert_eq!(spoken(&line, &want), "0x140001000, Old becomes Reader_Update, An agent named it.");
        // One that is taken back says what comes back, and not twice what stands there now.
        let (back, by) = (Line { ea: 0x140001000, shown: "Lowers credit".into(), will: "No comment".into(), kind: "comment", note: set("cmt", "Lowers credit", ""), ..Default::default() }, Want { note: "Set by “Name the parser”, 20m ago.".into(), name: None, ..want.clone() });
        assert_eq!([whole(&back, &by), spoken(&back, &by)], ["Lowers credit → No comment\nSet by “Name the parser”, 20m ago.", "0x140001000, Lowers credit becomes No comment, Set by “Name the parser”, 20m ago."]);
        // One without a place says what it is about.
        let (none, wrong) = (Line { why: "From another build.".into(), ..Default::default() }, Want { name: None, from: Some(From { title: "Reader".into(), ..Default::default() }), ..want });
        assert_eq!([whole(&none, &wrong), spoken(&none, &wrong)], ["Reader\nFrom another build.\nRuns once a frame.", "Reader, From another build."]);
    }

    #[test]
    fn two_of_the_same_name_say_their_folder() {
        let here = |database: &str| Here { database: database.into(), ..Default::default() };
        let open = [here("D:\\work\\demo.exe.i64"), here("D:\\old\\demo.exe.i64"), here("D:\\work\\tool.i64")];
        assert_eq!(open.each_ref().map(|h| called(h, &open)), ["demo.exe.i64 in work", "demo.exe.i64 in old", "tool.i64"]);
    }
}
