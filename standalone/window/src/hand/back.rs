//! "Take back in IDA": what agents set goes back to what stood there before. The history says what that was (`hand.mjs`), and
//! IDA what stands there now. This puts both together, line by line, and nothing here writes.

use super::door::alike;
use super::lines::{At, AUTO, Found, Line, Set, Want};
use crate::goto::{Here, hex, same_file};
use crate::history::ago;
use crate::look::folder;
use crate::omp::plain;
use serde::Deserialize;
use serde_json::{Value, json};

/// The plugin of an older Luma does not know what stood there before.
pub const KNOWS: u64 = 2;

/// Which changes are meant: what the history is asked, and the same in words.
#[derive(Clone)]
pub struct Filter {
    pub ask: Value,
    pub about: String,
}

/// What can be taken back of that in one database, as the history tells it.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Past {
    /// All databases that these changes are in, and which of them this is about.
    pub files: Vec<File>,
    pub id: String,
    file: String,
    sum: String,
    base: String,
    /// The newest first.
    pub places: Vec<Spot>,
    /// Of so many nobody knows what stood there before.
    pub unknown: usize,
    /// So many more there are than the dialog takes.
    pub cut: usize,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct File {
    pub id: String,
    pub file: String,
    pub sum: String,
    pub n: usize,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Spot {
    ea: String,
    /// What the last of these changes set there, and what is to come back. A comment can stand in two places at once.
    sets: Vec<Set>,
    pub chat: String,
    when: u64,
    pub later: Option<Later>,
    /// Somebody else was there in between.
    over: bool,
    /// Something else ran while the script did.
    maybe: bool,
    /// Who set it, for the eye.
    #[serde(skip)]
    pub by: String,
}

/// Who changed it after that, as far as Luma knows.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Later {
    pub chat: String,
    now: String,
    #[serde(skip)]
    pub by: String,
}

impl Past {
    pub fn wants(&self) -> Vec<Want> {
        self.places.iter().map(|s| Want { at: hex(&s.ea).map_or(At::None, At::Ea), name: None, note: format!("Set by {}, {}.", if s.by == "You" { "you" } else { &s.by }, ago(s.when)), doubt: "", from: None }).collect()
    }

    /// The window that has this database, or why none has. Another one is never offered: names from one do not belong into another.
    pub fn window<'a>(&self, open: &'a [Here]) -> Result<&'a Here, String> {
        let (name, base) = (plain(&folder(&self.file)), hex(&self.base).unwrap_or(0));
        let own = Here { database: self.file.clone(), sum: self.sum.clone(), base, ..Default::default() };
        if let Some(here) = open.iter().find(|h| alike(h, &own)) {
            return if here.v < KNOWS { Err("Luma's plugin in this IDA is from an older Luma. Start IDA again, then Luma can take this back.".into()) } else { Ok(here) };
        }
        Err(match open.iter().find(|h| same_file(&h.database, &self.file)) {
            Some(here) if here.sum != self.sum => format!("{name} is from another build now. Luma does not take back into that."),
            Some(here) => format!("{name} begins at 0x{:X} now and began at 0x{base:X} then. Luma does not take back across that.", here.base),
            None if open.is_empty() => format!("Open {name} in IDA first. That is where these changes were made. If it is open already, start IDA again once: only then is Luma's plugin in it."),
            None => format!("Open {name} in IDA first. That is where these changes were made."),
        })
    }
}

impl Spot {
    /// What IDA is asked about this place: what stands there now, and whether a function is there.
    pub fn asks(&self) -> Vec<Value> {
        let one = |kind: &str, was: &str| json!({ "ea": self.ea, "kind": if kind == "data" { "type" } else { kind }, "was": was });
        self.sets.iter().map(|s| one(&s.kind, &s.was)).chain([one("func", "")]).collect()
    }
}

/// IDA's own mark on a name is not a part of it.
fn bare(text: &str) -> &str {
    text.strip_prefix(AUTO).unwrap_or(text)
}

fn one_line(text: &str) -> String {
    plain(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Bytes as IDA shows them.
pub fn spaced(hex: &str) -> String {
    hex.as_bytes().chunks(2).map(|two| String::from_utf8_lossy(two)).collect::<Vec<_>>().join(" ")
}

/// What stands somewhere, for a line. `own` is what IDA calls a place that nobody named.
pub fn shown(kind: &str, text: &str, own: &str) -> String {
    match kind {
        _ if !bare(text).trim().is_empty() => if kind == "bytes" { spaced(text) } else { one_line(bare(text)) },
        "name" => own.into(),
        "type" | "data" => "No type".into(),
        "bytes" => String::new(),
        _ => "No comment".into(),
    }
}

/// Whether this is what stood there before. Where nobody gave a name IDA may have made one since.
fn is_back(set: &Set, now: &str) -> bool {
    bare(now) == bare(&set.new) || set.kind == "name" && set.new.is_empty() && now.starts_with(AUTO)
}

/// What there is to say about a place where something else stands now than what is taken back.
fn since(spot: &Spot, kind: &str, now: &str) -> String {
    // What came after it may have been changed once more, by somebody that Luma knows nothing of.
    let by = spot.later.as_ref().filter(|l| bare(&l.now) == bare(now)).map_or("You or another program", |l| &l.by);
    match kind {
        "name" if bare(now).is_empty() => format!("{by} took the name away since."),
        "name" => format!("{by} set it to {} since.", one_line(bare(now))),
        _ if now.is_empty() && kind != "bytes" => format!("{by} took it away since."),
        _ => format!("{by} changed it since."),
    }
}

/// Works out all lines. `seen`: what IDA said to `asks` of each place, or null.
pub fn lines(spots: &[Spot], seen: &[Value]) -> Found {
    let mut found = Found::default();
    for (i, (spot, seen)) in spots.iter().zip(seen).enumerate() {
        let (ea, func) = (hex(&spot.ea).unwrap_or(0), seen[spot.sets.len()].as_str());
        let own = if func == Some("start") { format!("sub_{ea:X}") } else { "IDA's own name".into() };
        let all: Option<Vec<_>> = spot.sets.iter().enumerate().map(|(at, set)| Some((set, seen[at].as_str()?))).collect();
        let Some((first, all)) = spot.sets.first().zip(all) else {
            let kind = spot.sets.first().map_or("", |s| kind(&s.kind));
            found.lines.push(Line { want: i, ea, kind, shown: spot.sets.first().map(|s| shown(&s.kind, &s.was, &own)).unwrap_or_default(), why: "This is not in the program any more.".into(), ..Default::default() });
            continue;
        };
        let left: Vec<_> = all.iter().filter(|(set, now)| !is_back(set, now)).collect();
        let Some((set, now)) = left.first() else {
            found.there += 1;
            continue;
        };
        let mut line = Line { want: i, ea, kind: kind(&first.kind), shown: shown(&set.kind, now, &own), will: shown(&set.kind, &set.new, &own), can: true, ..Default::default() };
        let mut sets = left.iter().map(|(set, now)| Set { kind: set.kind.clone(), was: now.to_string(), new: set.new.clone() });
        if first.kind == "name" { line.name = sets.next() } else { line.note = sets.next() }
        line.also = sets.collect();
        let changed = left.iter().find(|(set, now)| bare(now) != bare(&set.was));
        let between = match first.kind.as_str() {
            "name" => format!("It goes back to {}, which somebody else set in between.", one_line(bare(&set.new))),
            _ => "It goes back to what somebody else set in between.".into(),
        };
        (line.on, line.why) = match changed {
            _ if first.kind == "data" => (false, "Luma cannot take back the type of data yet.".into()),
            Some((set, now)) => (false, since(spot, &set.kind, now)),
            _ if spot.maybe => (false, "This changed while the script ran. It may have been you.".into()),
            _ if spot.over && !set.new.is_empty() => (true, between),
            _ => (true, String::new()),
        };
        line.can = first.kind != "data";
        found.lines.push(line);
    }
    found
}

/// What a kind of the plugin's is called.
fn kind(kind: &str) -> &'static str {
    match kind {
        "name" => "name",
        "type" | "data" => "type",
        "bytes" => "bytes",
        _ => "comment",
    }
}

/// In which order it is written: a name can only come back where it has gone from the other place.
pub fn rank(set: &Set) -> usize {
    match kind(&set.kind) {
        "type" => 0,
        "name" if set.new.is_empty() => 1,
        "name" => 2,
        "comment" => 3,
        _ => 4,
    }
}

/// Whether a comment inside a function is among these. The one in decompiled code stays then.
pub fn within(lines: &[Line], seen: &[Value]) -> bool {
    lines.iter().filter(|l| l.on && l.can && l.kind == "comment").any(|l| seen.get(l.want).and_then(Value::as_array).and_then(|all| all.last()).is_some_and(|func| func == "inside"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUM: &str = "3f2a9c01b7de";

    /// A place that an agent named, with something else.
    fn spot(more: Value) -> Spot {
        let mut it = json!({ "ea": "0x140001230", "sets": [{ "kind": "name", "was": "CReader_Update", "new": "" }], "chat": "a", "when": 5 });
        it.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        Spot { by: "“Name the parser”".into(), ..serde_json::from_value(it).unwrap() }
    }

    fn sets(kind: &str, was: &str, new: &str) -> Value {
        json!({ "sets": [{ "kind": kind, "was": was, "new": new }] })
    }

    /// What stands there, what comes back, whether that is ticked and can be, and what is said about it.
    fn said(spot: Spot, seen: Value) -> (String, String, bool, bool, String) {
        let found = lines(&[spot], &[seen]);
        let line = &found.lines[0];
        (line.shown.clone(), line.will.clone(), line.on, line.can, line.why.clone())
    }

    fn is(shown: &str, will: &str, on: bool, can: bool, why: &str) -> (String, String, bool, bool, String) {
        (shown.into(), will.into(), on, can, why.into())
    }

    #[test]
    fn what_the_agent_set_still_stands_there() {
        assert_eq!(said(spot(json!({})), json!(["CReader_Update", "start"])), is("CReader_Update", "sub_140001230", true, true, ""));
        assert_eq!(said(spot(sets("name", "Speed", "auto dword_9000")), json!(["Speed", ""])), is("Speed", "dword_9000", true, true, ""));
        assert_eq!(said(spot(sets("name", "Speed", "")), json!(["Speed", ""])).1, "IDA's own name");
        assert_eq!(said(spot(sets("cmt", "Lowers\ncredit", "")), json!(["Lowers\ncredit", "inside"])), is("Lowers credit", "No comment", true, true, ""));
        assert_eq!(said(spot(sets("type", "int(int)", "")), json!(["int(int)", "start"])), is("int(int)", "No type", true, true, ""));
        assert_eq!(said(spot(sets("bytes", "cccc", "9090")), json!(["cccc", "inside"])), is("cc cc", "90 90", true, true, ""));
        assert!(spot(json!({})).asks()[1]["kind"] == "func" && spot(sets("data", "int", "")).asks()[0]["kind"] == "type");
    }

    #[test]
    fn what_was_changed_again_is_not_ticked_and_says_by_whom() {
        let later = |mut spot: Spot, chat: &str, now: &str| {
            spot.later = Some(Later { chat: chat.into(), now: now.into(), by: "“Check the parser”".into() });
            spot
        };
        assert_eq!(said(later(spot(json!({})), "b", "CReader_Tick"), json!(["CReader_Tick", "start"])), is("CReader_Tick", "sub_140001230", false, true, "“Check the parser” set it to CReader_Tick since."));
        // Somebody that Luma knows nothing of, at once or after the other chat.
        assert_eq!(said(spot(json!({})), json!(["CReader_Tick", "start"])).4, "You or another program set it to CReader_Tick since.");
        assert_eq!(said(later(spot(json!({})), "b", "CReader_Tick"), json!(["Mine", "start"])).4, "You or another program set it to Mine since.");
        assert_eq!(said(spot(sets("name", "A", "B")), json!(["", "start"])), is("sub_140001230", "B", false, true, "You or another program took the name away since."));
        assert_eq!(said(spot(sets("cmt", "x", "Old")), json!(["y", ""])).4, "You or another program changed it since.");
        assert_eq!(said(spot(sets("cmt", "x", "Old")), json!(["", ""])).4, "You or another program took it away since.");
    }

    #[test]
    fn where_somebody_else_was_in_between_it_goes_back_to_theirs() {
        let mut it = sets("name", "A3", "CReader_Think");
        it["over"] = true.into();
        assert_eq!(said(spot(it), json!(["A3", "start"])), is("A3", "CReader_Think", true, true, "It goes back to CReader_Think, which somebody else set in between."));
    }

    #[test]
    fn what_changed_while_something_else_ran_is_not_ticked() {
        assert_eq!(said(spot(json!({ "maybe": true })), json!(["CReader_Update", "start"])), is("CReader_Update", "sub_140001230", false, true, "This changed while the script ran. It may have been you."));
    }

    #[test]
    fn what_cannot_go_back_says_why() {
        assert_eq!(said(spot(sets("data", "Reader", "int")), json!(["Reader", ""])), is("Reader", "int", false, false, "Luma cannot take back the type of data yet."));
        assert_eq!(said(spot(json!({})), json!([null, null])), is("CReader_Update", "", false, false, "This is not in the program any more."));
        assert_eq!(said(spot(json!({})), Value::Null).4, "This is not in the program any more.");
    }

    #[test]
    fn what_is_as_before_is_only_counted() {
        let same = |spot: Spot, now: &str| lines(&[spot], &[json!([now, ""])]).there;
        assert_eq!([same(spot(json!({})), ""), same(spot(json!({})), "auto aHello"), same(spot(sets("name", "A", "B")), "B"), same(spot(sets("name", "A", "")), "A")], [1, 1, 1, 0]);
    }

    #[test]
    fn two_comments_at_one_place_are_one_line() {
        let two = || spot(json!({ "sets": [{ "kind": "rfcmt", "was": "x", "new": "Old" }, { "kind": "cmt", "was": "x", "new": "" }] }));
        let found = lines(&[two()], &[json!(["x", "x", "start"])]);
        let line = &found.lines[0];
        assert_eq!((found.lines.len(), line.on, line.note.as_ref().map(|s| &*s.kind), line.also.iter().map(|s| &*s.kind).collect::<Vec<_>>()), (1, true, Some("rfcmt"), vec!["cmt"]));
        // One of them is as before already, and one was changed.
        let line = &lines(&[two()], &[json!(["Old", "x", "start"])]).lines[0];
        assert_eq!((line.on, line.will.as_str(), line.note.as_ref().map(|s| &*s.kind), line.also.len()), (true, "No comment", Some("cmt"), 0));
        let line = &lines(&[two()], &[json!(["x", "Mine", "start"])]).lines[0];
        assert_eq!((line.on, line.why.as_str(), line.also[0].was.as_str()), (false, "You or another program changed it since.", "Mine"));
        assert!(within(&lines(&[two()], &[json!(["x", "x", "inside"])]).lines, &[json!(["x", "x", "inside"])]) && !within(&found.lines, &[json!(["x", "x", "start"])]));
    }

    #[test]
    fn declarations_come_first_and_names_that_go_away_before_those_that_come() {
        let set = |kind: &str, new: &str| rank(&Set { kind: kind.into(), was: "x".into(), new: new.into() });
        assert_eq!([set("type", ""), set("name", ""), set("name", "A"), set("rfcmt", ""), set("cmt", "x"), set("bytes", "90")], [0, 1, 2, 3, 3, 4]);
    }

    #[test]
    fn only_the_database_it_was_made_in() {
        let past = Past { file: "D:\\work\\demo.exe.i64".into(), sum: SUM.into(), base: "0x140000000".into(), ..Default::default() };
        let own = Here { pid: 7, v: 2, database: "d:/work/demo.exe.i64".into(), sum: SUM.into(), base: 0x140000000, ..Default::default() };
        assert_eq!(past.window(std::slice::from_ref(&own)).map(|h| h.pid), Ok(7));
        let why = |here: Here| past.window(&[here]).unwrap_err();
        assert!(why(Here { v: 1, ..own.clone() }).contains("from an older Luma"));
        assert_eq!(why(Here { sum: "9be1c07a52d3".into(), ..own.clone() }), "demo.exe.i64 is from another build now. Luma does not take back into that.");
        assert_eq!(why(Here { base: 0x7FF600000000, ..own.clone() }), "demo.exe.i64 begins at 0x7FF600000000 now and began at 0x140000000 then. Luma does not take back across that.");
        // The same program from another file is another database.
        assert_eq!(why(Here { database: "D:\\copy\\demo.exe.i64".into(), ..own }), "Open demo.exe.i64 in IDA first. That is where these changes were made.");
        assert!(past.window(&[]).unwrap_err().contains("start IDA again once"));
    }
}
