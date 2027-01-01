//! What stood in IDA before a change, beside what was set, and the ways from there to "Take back…".

use super::{Change, Luma, TIMES, agent};
use crate::doors::ida::There;
use crate::hand::shown;
use crate::look::*;
use crate::omp::plain;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

const OWN: &str = "IDA's own name";
/// From this width of the page on, what stood there and what was set stand side by side. Bytes need more.
const TWO: f32 = 980.;
const WIDE: f32 = 1400.;
/// So many bytes go into a line, and into one on a narrow page.
const ROW: usize = 16;
pub const NARROW: usize = 8;

/// One thing that a call changed.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Was {
    kind: String,
    at: String,
    /// Nothing if a key stood there, which Luma does not keep.
    was: Option<String>,
    now: String,
    /// Something else ran at the same time.
    maybe: bool,
}

/// Whether such a call names no places, so that all that changed in its time is listed.
fn whole(sort: &str) -> bool {
    ["scripts", "other", "failed", ""].contains(&sort)
}

fn kind(sort: &str) -> &'static str {
    match sort {
        "names" => "name",
        "types" => "type",
        "bytes" => "bytes",
        _ => "cmt",
    }
}

/// What stands somewhere. The lines of a comment stay as they are.
fn words(kind: &str, text: &str) -> String {
    if kind.ends_with("cmt") && !text.trim().is_empty() { plain(text.trim_end()) } else { shown(kind, text, OWN) }
}

/// Patched bytes, `row` in a line, each line with its address.
fn dump<'a>(runs: impl Iterator<Item = (&'a str, &'a str)>, row: usize) -> String {
    let of = |(at, hex): (&str, &str)| {
        let from = crate::goto::hex(at).unwrap_or(0);
        hex.as_bytes().chunks(2 * row).enumerate().map(|(i, line)| format!("0x{:X}  {}", from + (row * i) as u64, shown("bytes", &String::from_utf8_lossy(line), ""))).collect::<Vec<_>>()
    };
    runs.flat_map(of).collect::<Vec<_>>().join("\n")
}

/// So many bytes have room in a line now.
pub fn fits() -> usize {
    if Room::now().page > 780. { ROW } else { NARROW }
}

/// What stood there before, if somebody knows. Bytes come with `row` in a line.
pub fn stood(c: &Change, row: usize) -> Option<String> {
    let before = c.before.as_deref().filter(|_| !whole(&c.sort))?;
    Some(if c.sort == "bytes" { dump(c.was.iter().filter_map(|w| Some((&*w.at, w.was.as_deref()?))), row) } else { words(kind(&c.sort), before) })
}

/// What was set. Where something was taken away that is what stands there since.
pub fn set_to(c: &Change, row: usize) -> String {
    match () {
        _ if c.sort == "bytes" && !c.was.is_empty() => dump(c.was.iter().map(|w| (&*w.at, &*w.now)), row),
        _ if c.new.trim().is_empty() && c.before.is_some() && !whole(&c.sort) => shown(kind(&c.sort), "", OWN),
        _ => plain(&c.new),
    }
}

/// Whether there was nothing, or nothing is there since: then the words say that, and there is nothing to copy.
pub fn nothing(c: &Change) -> (bool, bool) {
    (c.before.as_deref().is_none_or(|before| before.trim().is_empty()), c.new.trim().is_empty())
}

/// The same for a line of the list, if a person had given it.
pub fn was(c: &Change) -> Option<String> {
    let before = c.before.as_deref().filter(|b| !whole(&c.sort) && !b.trim().is_empty() && !b.starts_with("auto "))?;
    let text = shown(kind(&c.sort), before, "");
    Some(if text.chars().count() > 28 { format!("was {}…", text.chars().take(27).collect::<String>().trim_end()) } else { format!("was {text}") })
}

/// What changed while a script ran: where, what kind of thing, and what became of it. The same comment in two places is one.
pub fn lines(c: &Change) -> Vec<(String, &'static str, String)> {
    let mut seen = HashSet::new();
    c.was.iter().filter(|_| whole(&c.sort)).map(|w| {
        let name = match w.kind.as_str() {
            "name" => "name",
            "type" | "data" => "type",
            "bytes" => "bytes",
            _ => "comment",
        };
        let was = w.was.as_deref().map_or("a key".into(), |was| shown(&w.kind, was, OWN));
        (crate::goto::hex(&w.at).map_or(plain(&w.at), |at| format!("0x{at:X}")), name, format!("{was} → {}", shown(&w.kind, &w.now, OWN)))
    }).filter(|line| seen.insert(line.clone())).collect()
}

/// What else there is to say about what stood there.
pub fn hints(c: &Change) -> Vec<&'static str> {
    let (single, agents) = (!whole(&c.sort), !["you", "back"].contains(&c.chat.as_str()));
    let known = !c.was.is_empty();
    [
        (single && c.ok == Some(1) && agents && known && !c.why.is_empty()).then(|| if c.why.starts_with("IDA gave no answer") { "IDA answered too late, but it was set." } else { "The tool said that it failed, but it was set." }),
        (single && known && c.before.is_none()).then_some("A key stood there before. Luma does not keep keys."),
        (single && !known && c.ok != Some(0) && !c.sort.is_empty()).then_some("What stood there before is not known."),
        (c.sort == "comments" && agents && known && c.was.iter().all(|w| w.kind == "cmt")).then_some("Only the comment in the listing is known. In a function the tool also replaces the one in decompiled code."),
        (!single && c.none).then_some("No name, comment, declaration or byte changed while it ran. Luma does not see changes of structures."),
        c.was.iter().any(|w| w.maybe).then_some("Something else ran at the same time. Some of this may be yours."),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Whether the plugin would have known more.
fn lacks(c: &Change) -> bool {
    c.ok != Some(0) && c.was.is_empty() && !c.none && (!whole(&c.sort) || c.sort == "scripts")
}

/// The filters of the page in words, for the dialog that takes back what they show.
fn about(sort: &str, who: &str, file: &str, since: &str, query: &str) -> String {
    let what = match (sort, who) {
        ("scripts", "") => "What scripts changed".into(),
        ("scripts", _) => format!("What the scripts of {who} changed"),
        ("other", "") => "What other tools changed".into(),
        ("other", _) => format!("What other tools changed for {who}"),
        ("failed", "") => "What failed".into(),
        ("failed", _) => format!("What failed for {who}"),
        ("", "") => "All that was set".into(),
        ("", _) => format!("What {who} set"),
        (_, "") => format!("The {sort} that were set"),
        _ => format!("The {sort} that {who} set"),
    };
    let file = if file.is_empty() { String::new() } else { format!(" in {file}") };
    let time = TIMES.iter().find(|(id, _)| !id.is_empty() && *id == since).map_or(String::new(), |(_, name)| format!(" in the {}", name.to_lowercase()));
    let query = if query.trim().is_empty() { String::new() } else { format!(", with “{}”", plain(query.trim())) };
    format!("{what}{file}{time}{query}.")
}

impl Luma {
    /// Who set something, in the middle of a sentence.
    fn idalog_who(&self, chat: &str) -> String {
        if ["you", "back"].contains(&chat) { "you with Luma".into() } else { format!("“{}”", self.idalog_chat(chat)) }
    }

    /// Takes back what the page shows.
    pub(super) fn idalog_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ask, l) = (self.idalog_filters(cx), &self.parts.idalog);
        let by = l.agent.split_once('|').map_or(String::new(), |(who, model)| agent(who, model));
        let who = match (l.chat.as_str(), by.as_str()) {
            ("", by) => by.to_string(),
            (chat, "") => self.idalog_who(chat),
            (chat, by) => format!("{by} in {}", self.idalog_who(chat)),
        };
        let only = if let [only] = &*l.found.dbs { only.id.as_str() } else { &l.db };
        let file = if only.is_empty() { String::new() } else { l.file(only, "") };
        let about = about(l.sort, &who, &file, &l.since, &l.find.read(cx).value());
        self.hand_take_back(ask, about, window, cx);
    }

    /// Takes back all that a chat set.
    pub(super) fn idalog_back_chat(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.hand_take_back(json!({ "chat": chat }), about("", &self.idalog_who(chat), "", "", ""), window, cx);
    }

    /// The button that takes back one change, or all that its chat set from there on.
    pub(super) fn idalog_back_one(&self, c: &Change, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if c.was.is_empty() || c.ok == Some(0) {
            return None;
        }
        let (who, at) = (self.idalog_who(&c.chat), if c.ea.is_empty() { String::new() } else { format!(" at {}", plain(&c.ea)) });
        let one = if whole(&c.sort) { format!("What a script of {who} changed.") } else { format!("What {who} set{at}.") };
        let after = format!("This change of {who} in {}, and all that came after it there.", self.parts.idalog.file(&c.db, &c.file));
        let all: [(&'static str, Value, String); 2] = [("This one…", json!({ "only": c.id }), one), ("This and all after it…", json!({ "chat": c.chat, "db": c.db, "after": c.id }), after)];
        let view = cx.entity();
        Some(button("change-back", "Take back…").outline().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            all.iter().cloned().fold(menu, |menu, (name, ask, about)| {
                let view = view.clone();
                menu.item(PopupMenuItem::new(name).on_click(move |_, window, cx| view.update(cx, |this, cx| this.hand_take_back(ask.clone(), about.clone(), window, cx))))
            })
        }))
    }

    /// What stood there before and what was set, where that has more than a line, or what changed while a script ran.
    pub(super) fn idalog_sides(&self, c: &Change, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let part = |name: &str| small().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).child(name.to_string());
        let block = |text: &str| div().w_full().flex_none().p_2().rounded(px(6.)).bg(rgb(INSET)).font_family(MONO).text_size(px(12.)).text_color(rgb(SOFT)).child(text.trim_end().to_string());
        let side = |name: &str, what: &'static str, text: String, nothing: bool| {
            if nothing {
                return col().min_w_0().gap_1().child(row().pt_2().child(part(name))).child(div().py_2().text_color(rgb(SOFT)).child(text));
            }
            let copy = Clipboard::new(SharedString::from(format!("copy-{what}-{}", c.id))).value(text.clone()).tooltip(format!("Copy the {what}"));
            col().min_w_0().gap_1().child(row().gap_2().pt_2().child(part(name)).child(copy)).child(block(&text))
        };
        let (before, after, none) = (stood(c, fits()), set_to(c, fits()), nothing(c));
        let two = if c.sort == "bytes" { WIDE } else { TWO };
        let mut all: Vec<AnyElement> = vec![];
        if long(before.as_deref().unwrap_or_default(), &after) && c.sort != "scripts" {
            let (before, after) = (before.map(|text| side("Before", "old value", text, none.0)), side("Set to", "new value", after, none.1));
            all.push(if Room::now().page >= two { row().flex_none().items_start().gap_3().children(before.map(|d| d.flex_1())).child(after.flex_1()) } else { col().flex_none().gap_2().children(before).child(after) }.into_any_element());
        }
        all.extend(hints(c).into_iter().map(|hint| small().flex_none().child(hint).into_any_element()));
        if lacks(c) && matches!(self.parts.doors.hand, There::No | There::Old) {
            let install = button("change-plugin", if self.parts.doors.hand == There::No { "Install" } else { "Update" }).outline().on_click(cx.listener(|this, _, window, cx| this.hand_install(window, cx)));
            all.push(row().flex_none().flex_wrap().gap_2().child(small().child("With Luma's plugin in IDA it is, from then on.")).child(install).into_any_element());
        }
        let lines: Vec<_> = lines(c).into_iter().map(|(at, kind, what)| {
            let what = mono().flex_1().min_w(px(200.)).text_color(rgb(SOFT)).child(what);
            row().w_full().flex_wrap().items_start().gap_x_3().child(mono().flex_none().child(at)).child(small().flex_none().w(px(58.)).child(kind)).child(what)
        }).collect();
        if !lines.is_empty() {
            let more = (c.more > 0).then(|| small().child(format!("{} more", count(c.more as u64))));
            all.push(col().flex_none().gap_1().child(part("What changed in IDA while it ran").pt_2()).child(col().w_full().p_2().gap_1().rounded(px(6.)).bg(rgb(INSET)).children(lines).children(more)).into_any_element());
        }
        all
    }
}

/// Whether one of the two has no room in a line.
pub fn long(before: &str, after: &str) -> bool {
    [before, after].iter().any(|text| text.chars().count() > 60 || text.contains('\n'))
}

#[cfg(test)]
mod tests {
    use super::super::Change;
    use super::{about, hints, lines, set_to, stood, was};
    use serde_json::{Value, json};

    fn change(more: Value) -> Change {
        serde_json::from_value(more).unwrap()
    }

    #[test]
    fn what_stood_there_is_said_in_words() {
        let of = |sort: &str, before: Value, new: &str| {
            let c = change(json!({ "sort": sort, "before": before, "new": new, "ok": 1 }));
            (stood(&c, 16), set_to(&c, 16), was(&c))
        };
        let is = |before: &str, after: &str, was: Option<&str>| (Some(before.to_string()), after.to_string(), was.map(String::from));
        assert_eq!(of("names", json!("OldName"), "New"), is("OldName", "New", Some("was OldName")));
        assert_eq!(of("names", json!(""), "New"), is("IDA's own name", "New", None));
        assert_eq!(of("names", json!("auto aHello"), "New"), is("aHello", "New", None));
        // Something was taken back.
        assert_eq!(of("names", json!("New"), ""), is("New", "IDA's own name", Some("was New")));
        assert_eq!([of("comments", json!("x"), "").1, of("types", json!("int()"), "").1], ["No comment", "No type"]);
        assert_eq!(of("comments", json!("One\ntwo\n"), "x"), is("One\ntwo", "x", Some("was One two")));
        assert_eq!(of("names", Value::Null, "New"), (None, "New".into(), None));
        // A script has a list of its own.
        assert_eq!(of("scripts", json!("Old"), ""), (None, "".into(), None));
        assert_eq!(of("comments", json!("a".repeat(90)), "x").2.unwrap().chars().count(), 32);
    }

    #[test]
    fn bytes_stand_sixteen_in_a_line() {
        let c = change(json!({ "sort": "bytes", "before": "90", "new": "cc", "was": [{ "kind": "bytes", "at": "0x140001230", "was": "90".repeat(18), "now": "cc".repeat(18) }, { "kind": "bytes", "at": "0x140002000", "was": "74", "now": "eb" }] }));
        assert_eq!(stood(&c, 8).unwrap().lines().map(|l| l.split(' ').next().unwrap().to_string()).collect::<Vec<_>>(), ["0x140001230", "0x140001238", "0x140001240", "0x140002000"]);
        assert_eq!(stood(&c, 16).unwrap().lines().collect::<Vec<_>>(), [&*format!("0x140001230  {}", ["90"; 16].join(" ")), "0x140001240  90 90", "0x140002000  74"]);
        assert!(set_to(&c, 16).ends_with("\n0x140002000  eb"));
    }

    #[test]
    fn a_script_lists_what_changed_while_it_ran() {
        let c = change(json!({ "sort": "scripts", "was": [{ "kind": "name", "at": "0x140001230", "was": "auto sub_140001230", "now": "CReader_Update" }, { "kind": "cmt", "at": "0x140001240", "was": null, "now": "x", "maybe": true }, { "kind": "rfcmt", "at": "0x140001240", "was": null, "now": "x" }] }));
        assert_eq!(lines(&c), [("0x140001230".into(), "name", "sub_140001230 → CReader_Update".to_string()), ("0x140001240".into(), "comment", "a key → x".into())]);
        assert_eq!(hints(&c), ["Something else ran at the same time. Some of this may be yours."]);
        assert!(hints(&change(json!({ "sort": "scripts", "none": true })))[0].starts_with("No name, comment,"));
    }

    #[test]
    fn what_is_not_known_is_said_once() {
        let of = |more: Value| hints(&change(more)).into_iter().map(|h| h.split(['.', ',']).next().unwrap()).collect::<Vec<_>>();
        let known = json!([{ "kind": "rfcmt", "at": "0x1", "was": "", "now": "x" }]);
        assert_eq!(of(json!({ "sort": "names", "ok": 1 })), ["What stood there before is not known"]);
        assert!(of(json!({ "sort": "names", "ok": 0 })).is_empty() && of(json!({ "sort": "scripts" })).is_empty() && of(json!({ "sort": "other", "ok": 1 })).is_empty());
        assert!(of(json!({ "sort": "comments", "ok": 1, "before": "", "was": known })).is_empty());
        assert_eq!(of(json!({ "sort": "comments", "ok": 1, "before": "", "was": known, "why": "Decompiler comment failed" })), ["The tool said that it failed"]);
        assert_eq!(of(json!({ "sort": "comments", "ok": 1, "before": "", "was": known, "why": "IDA gave no answer. It took too long." })), ["IDA answered too late"]);
        assert_eq!(of(json!({ "sort": "comments", "ok": 1, "before": "", "was": [{ "kind": "cmt", "was": "", "now": "x" }] })), ["Only the comment in the listing is known"]);
        assert_eq!(of(json!({ "sort": "names", "ok": 1, "was": [{ "kind": "name", "was": null, "now": "x" }] })), ["A key stood there before"]);
        // What Luma did itself is known for certain.
        assert!(of(json!({ "sort": "comments", "chat": "back", "ok": 1, "before": "", "why": "IDA changed it.", "was": [{ "kind": "cmt", "was": "x", "now": "" }] })).is_empty());
    }

    #[test]
    fn the_filters_are_said_in_a_sentence() {
        assert_eq!(about("", "“Name the parser”", "demo.exe.i64", "24", ""), "What “Name the parser” set in demo.exe.i64 in the last 24 hours.");
        assert_eq!([about("names", "", "", "1", "parse "), about("", "", "", "", ""), about("scripts", "one", "", "", "")], ["The names that were set in the last hour, with “parse”.", "All that was set.", "What the scripts of one changed."]);
    }
}
