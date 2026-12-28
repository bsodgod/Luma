//! What goes into IDA, line by line: where it is, what stands there now, what is proposed, and whether that is ticked. All
//! of it is worked out from what IDA said a moment ago. Nothing here writes.

use crate::goto::{Here, hex, unnamed};
use crate::omp::plain;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// IDA shows a comment as it is, however long.
const WIDE: usize = 100;
const LONGEST: usize = 1000;
/// Stands before a name that IDA made itself from what it found there, as the plugin tells it.
pub const AUTO: &str = "auto ";
/// What models write where they have no name.
const NONE: [&str; 9] = ["unknown", "none", "n/a", "null", "unclear", "unnamed", "?", "-", "—"];

/// Whose name or comment would be replaced.
const YOURS: &str = "You gave it this name with Luma. Tick to replace it.";
const YOUR_NOTE: &str = "You put another comment here. Tick to replace it.";
const YOUR_BOTH: &str = "You put its name and its comment here. Tick to replace them.";
const OTHERS: &str = "You or another program named it. Tick to replace it.";

pub const GUESS: &str = "Nobody checked this one yet.";
pub const DOUBTED: &str = "Somebody says that this is wrong.";
pub const WRONG: &str = "This is marked as wrong.";

/// Where a row or a finding says that it is.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    /// As its database shows it.
    Ea(u64),
    /// From the start of its program, and which one that is, or "".
    Rva(u64, String),
    None,
}

/// What a row or a finding would put into IDA.
#[derive(Clone, Debug)]
pub struct Want {
    pub at: At,
    /// What it would be called, as it was written, or nothing if no name was asked for.
    pub name: Option<String>,
    pub note: String,
    /// What speaks against it, or "".
    pub doubt: &'static str,
    /// Which program it is about. The rows of a list do not say that.
    pub from: Option<From>,
}

#[derive(Clone, Debug, Default)]
pub struct From {
    /// What the finding is called, also where that is no name for an address.
    pub title: String,
    pub program: String,
    pub version: String,
    /// The first 12 letters of the program's SHA-256, or "".
    pub sum: String,
    /// Its image base is known, so the place is the right one in this build.
    pub base: bool,
}

/// What stood somewhere, and what shall stand there. Both go to the plugin letter by letter.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Set {
    pub kind: String,
    pub was: String,
    pub new: String,
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    /// Its number among the wants.
    pub want: usize,
    pub ea: u64,
    /// What it is called now, for the eye.
    pub shown: String,
    pub name: Option<Set>,
    /// Its comment, or its declaration or bytes where something is taken back.
    pub note: Option<Set>,
    /// The other comment of the same place, where something is taken back.
    pub also: Vec<Set>,
    /// What comes back, for the eye, and what kind of thing that is.
    pub will: String,
    pub kind: &'static str,
    pub on: bool,
    pub can: bool,
    /// It would be ticked if it were certain that this is the right build.
    pub held: bool,
    /// What there is to say about it, or "".
    pub why: String,
}

impl Line {
    /// Whether it is ticked after the person `chose`. What they took away stays away. What they ticked is ticked again only
    /// if nothing goes in, and nothing is replaced, that they did not see then.
    pub fn stays_on(&self, chose: Option<&Line>) -> bool {
        let seen = |saw: &Line| self.ea == saw.ea && (self.name.is_none() || self.name == saw.name) && (self.note.is_none() || self.note == saw.note) && self.also == saw.also;
        self.can && chose.map_or(self.on, |saw| saw.on && (self.on || seen(saw)))
    }
}

#[derive(Default)]
pub struct Found {
    pub lines: Vec<Line>,
    /// So many are in IDA already.
    pub there: usize,
    /// So many would be ticked if it were certain that this is the right build.
    pub held: usize,
    /// So many addresses there are, and so many of them begin a function.
    pub places: usize,
    pub starts: usize,
}

/// One thing to write.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub line: usize,
    pub ea: u64,
    pub set: Set,
}

/// Which names and comments agents and Luma set in this database, as `hand.mjs` tells it.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Known {
    pub names: HashMap<String, Named>,
    pub comments: HashMap<String, Noted>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Named {
    by: String,
    ea: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Noted {
    by: String,
    text: String,
}

impl Known {
    /// Who gave this name, "agent" or "you", or "" if that is not known.
    fn named(&self, ea: &str, name: &str) -> &str {
        self.names.get(name).filter(|n| n.ea.is_empty() || n.ea == ea).map_or("", |n| &n.by)
    }

    fn noted(&self, ea: &str, text: &str) -> &str {
        self.comments.get(ea).filter(|c| c.text == text).map_or("", |c| &c.by)
    }
}

/// Reads the address of a row, which has to be all that stands in its field.
pub fn place(text: &str) -> At {
    let text = text.trim().trim_matches('`').trim();
    let digits = |text: &str, least| ((least..=16).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u64::from_str_radix(text, 16).ok())?;
    let far = |text: &str| hex(text).or_else(|| digits(text, 1));
    let bare = || digits(text, 8).filter(|_| text.bytes().any(|b| b.is_ascii_digit()));
    if let Some(ea) = hex(text).or_else(|| unnamed(text)).or_else(bare) {
        return At::Ea(ea);
    }
    if let Some(rva) = text.get(..3).filter(|w| w.eq_ignore_ascii_case("rva")).and_then(|_| hex(text[3..].trim_start_matches([':', '=', ' ']))) {
        return At::Rva(rva, String::new());
    }
    let program = |name: &str| name.contains('.') && !name.contains(char::is_whitespace);
    match text.split_once('+').map(|(name, rest)| (name.trim(), far(rest.trim()))) {
        Some((name, Some(rva))) if program(name) => At::Rva(rva, name.into()),
        _ => At::None,
    }
}

/// The name in a text, or "" if there is none. Which signs a name may have stands in IDA's settings, so IDA says that itself.
pub fn named(text: &str) -> String {
    let line = plain(text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default());
    let bare = |text: &str| text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | '*')).trim_end_matches([';', ',']).to_string();
    let mut name = bare(&line);
    if let Some((before, _)) = name.split_once('(') {
        name = bare(before);
    }
    let own = unnamed(&name).is_some() || name.strip_prefix("nullsub_").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
    if own || name.contains(char::is_whitespace) || NONE.contains(&&*name.to_lowercase()) { String::new() } else { name }
}

/// A note as a comment: in lines that IDA can show.
pub fn wrapped(text: &str) -> String {
    let text = plain(text.trim());
    let text = if text.chars().count() > LONGEST { format!("{}…", text.chars().take(LONGEST - 1).collect::<String>().trim_end()) } else { text };
    let mut lines: Vec<String> = vec![];
    for part in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        lines.push(String::new());
        for word in part.split_whitespace() {
            let long = lines.last().map_or(0, |l| l.chars().count());
            if long > 0 && long + 1 + word.chars().count() > WIDE {
                lines.push(String::new());
            }
            let line = lines.last_mut().expect("one was put there");
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines.join("\n")
}

/// Where a want would be in this database.
pub fn ea(want: &Want, to: &Here) -> Option<u64> {
    match &want.at {
        At::Ea(ea) => Some(*ea),
        At::Rva(rva, _) => to.base.checked_add(*rva),
        At::None => None,
    }
}

/// Whether a program is the one that is open, by its name or by that of its database.
fn is(program: &str, to: &Here) -> bool {
    program.eq_ignore_ascii_case(&to.program) || program.eq_ignore_ascii_case(&crate::goto::program(&to.database))
}

/// Why this is about something else, so that its address says nothing here.
fn elsewhere(want: &Want, to: &Here) -> Option<String> {
    let program = match (&want.from, &want.at) {
        (Some(from), _) if !from.sum.is_empty() && from.sum == to.sum => "",
        (Some(from), _) => &from.program,
        (None, At::Rva(_, program)) => program,
        _ => "",
    };
    if !program.is_empty() && !is(program, to) {
        return Some(format!("This is about {}.", plain(program)));
    }
    let from = want.from.as_ref().filter(|f| !f.sum.is_empty() && !to.sum.is_empty() && f.sum != to.sum)?;
    Some(format!("From another build, {}.", from.sum))
}

/// Why this cannot go into the open database.
fn never(want: &Want, ea: Option<u64>, seen: &Value, to: &Here) -> Option<String> {
    let Some(ea) = ea else { return Some(if want.from.is_some() { "This finding has no address." } else { "There is no address in this row." }.into()) };
    if !(to.min..to.end).contains(&ea) || seen["ea"].as_str().is_none_or(str::is_empty) {
        return Some(format!("0x{ea:X} is not in {}.", to.program));
    }
    let title = want.from.as_ref().map(|f| plain(&f.title)).filter(|t| !t.is_empty());
    (want.doubt == WRONG).then(|| title.map_or(WRONG.into(), |title| format!("{title} is marked as wrong.")))
}

/// Why it is not certain that this is the build a finding is from.
fn unsure(from: &From, to: &Here) -> Option<String> {
    if !from.sum.is_empty() && from.sum == to.sum {
        return None;
    }
    Some(match () {
        _ if !from.sum.is_empty() && !from.program.is_empty() => "This database has no checksum to compare.".into(),
        _ if from.version.is_empty() || from.program.is_empty() => "It does not say which build it is from.".into(),
        _ => format!("It says build {}. Luma cannot compare that.", plain(&from.version)),
    })
}

/// What a want would set at its place, whether that is ticked, and what is to be said about it.
fn offered(want: &Want, at: &str, seen: &Value, known: &Known, places: usize) -> (Option<Set>, Option<Set>, bool, String) {
    let text = |key: &str| seen[key].as_str().unwrap_or_default();
    let (now, name) = (text("name"), want.name.as_deref().map(named));
    let (how, cmt, new) = (text("how"), text("cmt"), wrapped(&want.note));
    // A comment of somebody else's stays. Which one would be replaced is always said.
    let (by, differs) = (known.noted(at, cmt), !new.is_empty() && new != cmt);
    let note = (differs && (cmt.is_empty() || !by.is_empty())).then(|| Set { kind: how.into(), was: cmt.into(), new });
    let (stays, over) = (differs && note.is_none(), note.is_some() && !cmt.is_empty());
    let mine = over && by == "you";
    let agents = if over { "The comment that an agent left is replaced." } else { "" };
    let said = |first: String, then: &str| [first.as_str(), then].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
    let Some(new) = name.as_ref().filter(|n| !n.is_empty() && **n != now) else {
        let first = if name.as_ref().is_some_and(String::is_empty) { "No name was proposed." } else { "" };
        let on = note.is_some() && !mine;
        return (None, note, on, said(first.into(), if stays { "Another comment is there, and it stays." } else if mine { YOUR_NOTE } else { agents }));
    };
    let taken = text("taken");
    if !taken.is_empty() {
        return (None, note, false, said(format!("{} is already at 0x{:X}.", plain(new), hex(taken).unwrap_or(0)), if mine { YOUR_NOTE } else { agents }));
    }
    let set = Set { kind: "name".into(), was: now.into(), new: new.clone() };
    let own = now.is_empty() || now.starts_with(AUTO);
    let then = if stays { "Its comment stays." } else if mine { YOUR_NOTE } else if over && !own { "Its comment is replaced too." } else { agents };
    let (on, why) = match known.named(at, now) {
        _ if places > 1 => (false, said(format!("Proposed for {places} places."), then)),
        _ if own => (!mine, then.into()),
        "agent" => (!mine, said("An agent named it.".into(), then)),
        "you" if mine => (false, YOUR_BOTH.into()),
        "you" => (false, said(YOURS.into(), then)),
        _ => (false, said(OTHERS.into(), then)),
    };
    (Some(set), note, on, why)
}

/// Works out all lines. `seen`: what IDA said about each want, or null. `trust`: the person looked, and it is the right build.
/// `other`: the agents of the list are known to have worked in another database.
pub fn lines(wants: &[Want], seen: &[Value], known: &Known, trust: bool, other: bool, to: &Here) -> Found {
    let mut found = Found::default();
    let mut names: HashMap<String, HashSet<u64>> = HashMap::new();
    for (want, seen) in wants.iter().zip(seen) {
        let ea = ea(want, to);
        found.places += usize::from(ea.is_some());
        found.starts += usize::from(seen["func"] == "start");
        // One that can never go in here has a name for another program or another build.
        if let (Some(ea), Some(name), None, None) = (ea, &want.name, elsewhere(want, to), never(want, ea, seen, to)) {
            names.entry(named(name)).or_default().insert(ea);
        }
    }
    // A list does not say which program it is about. Where its addresses fit nothing, it is another one.
    let doubtful = !trust && wants.iter().all(|w| w.from.is_none()) && (other || found.starts * 10 < found.places * 9);
    let mut taken = HashSet::new();
    for (i, (want, seen)) in wants.iter().zip(seen).enumerate() {
        let ea = ea(want, to);
        if let Some(why) = elsewhere(want, to).filter(|_| ea.is_some()) {
            found.lines.push(Line { want: i, why, ..Default::default() });
            continue;
        }
        let mut line = Line { want: i, ea: ea.unwrap_or(0), shown: plain(seen["shown"].as_str().unwrap_or_default()), ..Default::default() };
        if let Some(why) = never(want, ea, seen, to) {
            line.why = why;
            found.lines.push(line);
            continue;
        }
        let same = want.name.as_ref().and_then(|name| names.get(&named(name))).map_or(1, HashSet::len);
        let (name, note, on, said) = offered(want, &format!("0x{:x}", line.ea), seen, known, same);
        let proposed = want.name.as_deref().is_some_and(|n| !named(n).is_empty()) || !wrapped(&want.note).is_empty();
        if name.is_none() && note.is_none() && said.is_empty() && proposed {
            found.there += 1;
            continue;
        }
        (line.name, line.note, line.can) = (name, note, false);
        line.can = line.name.is_some() || line.note.is_some();
        let inside = seen["func"].as_str().filter(|f| !f.is_empty() && *f != "start");
        let against = match () {
            _ if want.from.as_ref().is_some_and(|f| !f.base) => "Its image base is not known, so this may be the wrong place.".into(),
            _ if inside.is_some() => format!("This is inside {}, not at its start.", plain(inside.unwrap_or_default())),
            _ if !want.doubt.is_empty() => want.doubt.into(),
            _ if taken.contains(&line.ea) => "Another line is about this place too.".into(),
            _ => String::new(),
        };
        let fine = against.is_empty() && on && line.can;
        let base = want.from.as_ref().is_none_or(|f| f.base);
        let held = want.from.as_ref().and_then(|from| unsure(from, to)).filter(|_| !trust);
        line.held = fine && (held.is_some() || doubtful);
        line.on = fine && !line.held;
        found.held += usize::from(line.held);
        line.why = if let Some(held) = held.filter(|_| base) { held } else if against.is_empty() { said } else { against };
        if fine {
            taken.insert(line.ea);
        }
        found.lines.push(line);
    }
    found
}

/// How many names and how many comments are ticked.
pub fn count(lines: &[Line]) -> (usize, usize) {
    lines.iter().filter(|l| l.on && l.can).fold((0, 0), |(names, notes), l| (names + usize::from(l.name.is_some()), notes + usize::from(l.note.is_some())))
}

/// What goes to IDA. Only what is ticked.
pub fn sets(lines: &[Line]) -> Vec<Place> {
    let ticked = lines.iter().enumerate().filter(|(_, l)| l.on && l.can);
    ticked.flat_map(|(line, l)| l.name.iter().chain(&l.note).chain(&l.also).map(move |set| Place { line, ea: l.ea, set: set.clone() })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SUM: &str = "3f2a9c01b7de";

    fn to() -> Here {
        Here { program: "game.exe".into(), database: "D:\\work\\game.exe.i64".into(), sum: SUM.into(), base: 0x140000000, min: 0x140001000, end: 0x140100000, ..Default::default() }
    }

    fn row(at: &str, name: &str, note: &str) -> Want {
        Want { at: place(at), name: Some(name.into()), note: note.into(), doubt: "", from: None }
    }

    fn finding(change: impl Fn(&mut Want, &mut From)) -> Want {
        let (mut want, mut from) = (Want { at: At::Rva(0x1000, String::new()), name: Some("Update".into()), note: "Runs once a frame.".into(), doubt: "", from: None }, From { title: "Update".into(), program: "game.exe".into(), version: "1.0.4".into(), sum: SUM.into(), base: true });
        change(&mut want, &mut from);
        Want { from: Some(from), ..want }
    }

    /// What IDA says about a function that nobody named, with something else.
    fn at(ea: &str, more: Value) -> Value {
        let mut seen = json!({ "ea": ea, "name": "", "shown": format!("sub_{}", &ea[2..]), "func": "start", "how": "rfcmt", "cmt": "", "taken": "" });
        seen.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        seen
    }

    fn known() -> Known {
        serde_json::from_value(json!({ "names": { "ByAgent": { "by": "agent", "ea": "0x140001000" }, "ByYou": { "by": "you", "ea": "0x140001000" }, "Moved": { "by": "agent", "ea": "0x140009000" } }, "comments": { "0x140001000": { "by": "agent", "text": "Said before." }, "0x140002000": { "by": "you", "text": "My own." } } })).unwrap()
    }

    /// Whether the one line is ticked, whether it can be, and what it says.
    fn said(want: Want, seen: Value) -> (bool, bool, String) {
        let found = lines(&[want], &[seen], &known(), false, false, &to());
        let [line] = &found.lines[..] else { panic!("{} lines", found.lines.len()) };
        (line.on, line.can, line.why.clone())
    }

    const A: &str = "0x140001000";

    #[test]
    fn what_has_no_place_here_cannot_be_ticked() {
        let never = |want, seen, why: &str| assert_eq!(said(want, seen), (false, false, why.into()));
        never(row("somewhere", "Update", ""), Value::Null, "There is no address in this row.");
        never(finding(|w, _| w.at = At::None), Value::Null, "This finding has no address.");
        never(finding(|_, f| (f.program, f.sum) = ("other.dll".into(), String::new())), at(A, json!({})), "This is about other.dll.");
        never(row("other.dll+0x1000", "Update", ""), at(A, json!({})), "This is about other.dll.");
        never(finding(|_, f| f.sum = "9be1c07a52d3".into()), at(A, json!({})), "From another build, 9be1c07a52d3.");
        never(row("0x5000", "Update", ""), Value::Null, "0x5000 is not in game.exe.");
        // It lies between the first address and the last one, and nothing is there.
        never(row(A, "Update", ""), json!({ "ea": "" }), "0x140001000 is not in game.exe.");
        never(finding(|w, _| w.doubt = WRONG), at(A, json!({})), "Update is marked as wrong.");
    }

    #[test]
    fn what_is_not_certain_is_not_ticked_by_itself() {
        let no = |want, seen, why: &str| assert_eq!(said(want, seen), (false, true, why.into()));
        no(finding(|w, f| (w.at, f.base) = (At::Ea(0x140001000), false)), at(A, json!({})), "Its image base is not known, so this may be the wrong place.");
        no(finding(|_, f| f.sum.clear()), at(A, json!({})), "It says build 1.0.4. Luma cannot compare that.");
        no(finding(|_, f| (f.sum, f.version) = Default::default()), at(A, json!({})), "It does not say which build it is from.");
        no(finding(|_, f| (f.sum, f.program) = Default::default()), at(A, json!({})), "It does not say which build it is from.");
        no(row("0x140001010", "Update", ""), at("0x140001010", json!({ "func": "sub_140001000" })), "This is inside sub_140001000, not at its start.");
        no(finding(|w, _| w.doubt = GUESS), at(A, json!({})), GUESS);
        no(finding(|w, _| w.doubt = DOUBTED), at(A, json!({})), DOUBTED);
        let bare = Here { sum: String::new(), ..to() };
        let found = lines(&[finding(|_, _| {})], &[at(A, json!({}))], &known(), false, false, &bare);
        assert_eq!((found.lines[0].on, &*found.lines[0].why, found.held), (false, "This database has no checksum to compare.", 1));
    }

    #[test]
    fn whose_name_it_is_decides() {
        let named = |name: &str| said(row(A, "Update", ""), at(A, json!({ "name": name, "shown": name })));
        assert_eq!([named(""), named("auto aHello")], [(true, true, String::new()), (true, true, String::new())]);
        assert_eq!(named("ByAgent"), (true, true, "An agent named it.".into()));
        assert_eq!(named("ByYou"), (false, true, YOURS.into()));
        // An agent gave that name to another place, so this one is somebody else's.
        for other in ["Mine", "Moved"] {
            assert_eq!(named(other), (false, true, OTHERS.into()));
        }
    }

    #[test]
    fn a_comment_that_would_be_replaced_is_always_said() {
        const B: &str = "0x140002000";
        let put = |place: &str, name: &str, now: &str, cmt: &str| said(row(place, name, "New."), at(place, json!({ "name": now, "cmt": cmt })));
        let is = |on, why: &str| (on, true, why.to_string());
        // An agent's: with a new name, with an agent's name, and alone.
        assert_eq!(put(A, "Update", "", "Said before."), is(true, "The comment that an agent left is replaced."));
        assert_eq!(put(A, "Update", "ByAgent", "Said before."), is(true, "An agent named it. Its comment is replaced too."));
        assert_eq!(put(A, "Update", "Update", "Said before."), is(true, "The comment that an agent left is replaced."));
        assert_eq!(put(A, "Update", "Mine", "Said before."), is(false, "You or another program named it. Tick to replace it. Its comment is replaced too."));
        // One that the person put there is not ticked by itself, whatever the name is.
        assert_eq!([put(B, "Update", "", "My own."), put(B, "Update", "Update", "My own.")], [is(false, YOUR_NOTE), is(false, YOUR_NOTE)]);
        assert_eq!(put(A, "Update", "ByYou", "Mine."), is(false, "You gave it this name with Luma. Tick to replace it. Its comment stays."));
        let both = serde_json::from_value(json!({ "names": { "ByYou": { "by": "you", "ea": B } }, "comments": { B: { "by": "you", "text": "My own." } } })).unwrap();
        assert_eq!(lines(&[row(B, "Update", "New.")], &[at(B, json!({ "name": "ByYou", "cmt": "My own." }))], &both, false, false, &to()).lines[0].why, YOUR_BOTH);
        // A structure has no name for an address.
        assert_eq!(said(finding(|w, _| (w.name, w.at) = (None, At::Rva(0x2000, String::new()))), at(B, json!({ "cmt": "My own." }))), is(false, YOUR_NOTE));
    }

    #[test]
    fn what_the_person_chose_stays_as_long_as_it_is_the_same() {
        let line = |now: &str| lines(&[row(A, "Update", "Runs.")], &[at(A, json!({ "name": now, "shown": now }))], &known(), false, false, &to()).lines.remove(0);
        let (free, mine) = (line(""), line("Mine"));
        assert!(free.stays_on(None) && !mine.stays_on(None));
        // Taken away stays away, whatever stands there by then.
        assert!(!free.stays_on(Some(&Line { on: false, ..free.clone() })) && !free.stays_on(Some(&Line { on: false, ..mine.clone() })));
        // Ticked although somebody named it: only for that name, and only for what would be set then.
        let ticked = Line { on: true, ..mine.clone() };
        assert!(mine.stays_on(Some(&ticked)) && !line("Others").stays_on(Some(&ticked)));
        // Less than they saw is fine. Another place or another comment is not.
        let comment = Some(Set { kind: "rfcmt".into(), was: "Mine.".into(), new: "Runs.".into() });
        assert!(Line { note: None, ..mine.clone() }.stays_on(Some(&ticked)) && !Line { ea: 1, ..mine.clone() }.stays_on(Some(&ticked)) && !Line { note: comment, ..mine.clone() }.stays_on(Some(&ticked)));
        // Never one that cannot be ticked.
        assert!(!Line { can: false, ..mine }.stays_on(Some(&ticked)));
    }

    #[test]
    fn a_name_and_a_comment_go_each_by_itself() {
        let found = |want: Want, seen: Value| lines(&[want], &[seen], &known(), false, false, &to());
        // Both are there.
        let both = found(row(A, "Update", "Runs."), at(A, json!({ "name": "Update", "cmt": "Runs." })));
        assert_eq!((both.lines.len(), both.there), (0, 1));
        // Only the comment is new.
        let one = found(row(A, "Update", "Runs."), at(A, json!({ "name": "Update" })));
        assert_eq!((one.lines[0].on, &one.lines[0].name, &one.lines[0].note), (true, &None, &Some(Set { kind: "rfcmt".into(), was: String::new(), new: "Runs.".into() })));
        // Somebody's comment stays, an agent's does not.
        let stays = found(row(A, "Update", "Runs."), at(A, json!({ "cmt": "Mine." })));
        assert_eq!((stays.lines[0].on, stays.lines[0].note.is_none(), &*stays.lines[0].why), (true, true, "Its comment stays."));
        let agents = found(row(A, "Update", "Runs."), at(A, json!({ "cmt": "Said before.", "how": "fcmt" })));
        assert_eq!(agents.lines[0].note, Some(Set { kind: "fcmt".into(), was: "Said before.".into(), new: "Runs.".into() }));
        assert_eq!(said(row(A, "Update", "Runs."), at(A, json!({ "name": "Update", "cmt": "Mine." }))), (false, false, "Another comment is there, and it stays.".into()));
        // Another place has the name, so only the comment is left.
        let taken = found(row(A, "Update", "Runs."), at(A, json!({ "taken": "0x140002000" })));
        assert_eq!((taken.lines[0].on, taken.lines[0].name.is_none(), taken.lines[0].note.is_some(), &*taken.lines[0].why), (false, true, true, "Update is already at 0x140002000."));
        assert_eq!(said(row(A, "adds two numbers", "Runs."), at(A, json!({}))), (true, true, "No name was proposed.".into()));
        assert_eq!(said(row(A, "unknown", ""), at(A, json!({}))), (false, false, "No name was proposed.".into()));
        // A structure's name does not belong on an address, and nothing is missing then.
        assert_eq!(said(finding(|w, _| w.name = None), at(A, json!({}))), (true, true, String::new()));
    }

    #[test]
    fn two_lines_never_mean_the_same_by_themselves() {
        let wants: Vec<_> = (1..=3).map(|i| row(&format!("0x14000{i}000"), "Update", "")).collect();
        let seen: Vec<_> = (1..=3).map(|i| at(&format!("0x14000{i}000"), json!({}))).collect();
        let found = lines(&wants, &seen, &known(), false, false, &to());
        assert!(found.lines.iter().all(|l| !l.on && l.can && l.why == "Proposed for 3 places."));
        // The same function in another build, one that is marked wrong and one that is not in here do not count.
        let twins = [finding(|_, _| {}), finding(|w, f| (w.at, f.sum) = (At::Rva(0x2000, String::new()), "cdcdcdcdcdcd".into())), finding(|w, _| (w.at, w.doubt) = (At::Rva(0x3000, String::new()), WRONG)), finding(|w, _| w.at = At::Rva(0x900000, String::new()))];
        let found = lines(&twins, &[at(A, json!({})), at("0x140002000", json!({})), at("0x140003000", json!({})), Value::Null], &known(), false, false, &to());
        assert_eq!(found.lines.iter().map(|l| l.on).collect::<Vec<_>>(), [true, false, false, false]);
        let twice = lines(&[row(A, "One", ""), row(A, "Two", "")], &[at(A, json!({})), at(A, json!({}))], &known(), false, false, &to());
        assert_eq!(twice.lines.iter().map(|l| (l.on, &*l.why)).collect::<Vec<_>>(), [(true, ""), (false, "Another line is about this place too.")]);
    }

    #[test]
    fn the_checksum_decides_and_not_the_name() {
        assert_eq!(said(finding(|_, f| f.program = "renamed.exe".into()), at(A, json!({}))), (true, true, String::new()));
        // The database can be called otherwise than the program.
        let other = Here { program: "launcher.exe".into(), ..to() };
        assert!(is("GAME.exe", &other) && is("launcher.EXE", &other) && !is("game", &other));
        let moved = Here { base: 0x10000, min: 0x11000, end: 0x90000, ..to() };
        assert_eq!(ea(&finding(|_, _| {}), &moved), Some(0x11000));
        // IDA's own name of a database that starts elsewhere is outside of this one.
        assert_eq!(lines(&[row("sub_140001000", "Update", "")], &[Value::Null], &known(), false, false, &moved).lines[0].why, "0x140001000 is not in game.exe.");
    }

    #[test]
    fn trust_ticks_the_held_ones_and_no_guess() {
        let wants = [finding(|_, f| f.sum.clear()), finding(|w, f| (w.at, w.name, w.doubt) = (At::Rva(0x2000, String::new()), Some("Other".into()), { f.sum.clear(); GUESS }))];
        let seen = [at(A, json!({})), at("0x140002000", json!({}))];
        let found = |trust| lines(&wants, &seen, &known(), trust, false, &to());
        assert_eq!((found(false).held, found(false).lines.iter().filter(|l| l.on).count()), (1, 0));
        assert_eq!((found(true).held, found(true).lines.iter().map(|l| (l.on, &*l.why)).collect::<Vec<_>>()), (0, vec![(true, ""), (false, GUESS)]));
    }

    #[test]
    fn a_list_whose_addresses_begin_no_functions_is_held_back() {
        let wants: Vec<_> = (1..=10).map(|i| row(&format!("0x1400{i:02}000"), &format!("F{i}"), "")).collect();
        let seen = |starts: usize| (1..=10).map(|i| at(&format!("0x1400{i:02}000"), if i <= starts { json!({}) } else { json!({ "func": "" }) })).collect::<Vec<_>>();
        let found = |starts, trust| lines(&wants, &seen(starts), &known(), trust, false, &to());
        let count = |f: Found| (f.starts, f.places, f.held, count(&f.lines).0);
        assert_eq!(count(lines(&wants, &seen(10), &known(), false, true, &to())), (10, 10, 10, 0));
        assert_eq!([count(found(9, false)), count(found(8, false)), count(found(8, true))], [(9, 10, 0, 10), (8, 10, 10, 0), (8, 10, 0, 10)]);
    }

    #[test]
    fn only_what_is_ticked_goes_to_ida() {
        let mut all = lines(&[row(A, "One", "Runs."), row("0x140002000", "Two", "Stops.")], &[at(A, json!({ "name": "auto aHello" })), at("0x140002000", json!({}))], &known(), false, false, &to()).lines;
        all[1].on = false;
        let name = Place { line: 0, ea: 0x140001000, set: Set { kind: "name".into(), was: "auto aHello".into(), new: "One".into() } };
        let note = Place { set: Set { kind: "rfcmt".into(), was: String::new(), new: "Runs.".into() }, ..name.clone() };
        assert_eq!((sets(&all), count(&all)), (vec![name, note], (1, 1)));
        // Not by any way.
        (all[0].can, all[1].on, all[1].can) = (false, true, false);
        assert_eq!((sets(&all), count(&all)), (vec![], (0, 0)));
    }

    #[test]
    fn an_address_is_all_that_stands_there() {
        let ea = |text: &str| At::Ea(u64::from_str_radix(text, 16).unwrap());
        for (text, wanted) in [
            ("0x140001230", ea("140001230")),
            ("`0x140001230`", ea("140001230")),
            (" 0X140001A3F ", ea("140001A3F")),
            ("140001230", ea("140001230")),
            ("0000000140001230", ea("140001230")),
            ("sub_140001230", ea("140001230")),
            ("off_140ABC120", ea("140ABC120")),
            ("0x10", ea("10")),
            ("game.exe+0x1230", At::Rva(0x1230, "game.exe".into())),
            ("game.exe + 1230", At::Rva(0x1230, "game.exe".into())),
            ("rva 0x1230", At::Rva(0x1230, String::new())),
            ("RVA: 0x1230", At::Rva(0x1230, String::new())),
        ] {
            assert_eq!(place(text), wanted, "{text}");
        }
        for text in ["", "1230", "deadbeef", "0x", "0x140001230 and more", "the main menu", "sub_140001230+0x10", "CPlayer::Update", "0x11112222333344445", "rva 1230"] {
            assert_eq!(place(text), At::None, "{text}");
        }
    }

    #[test]
    fn a_name_is_one_word() {
        for (text, name) in [
            ("CPlayer_Update", "CPlayer_Update"),
            ("`CPlayer::Update`", "CPlayer::Update"),
            ("\"Update\"", "Update"),
            ("**Update**", "Update"),
            ("Update()", "Update"),
            ("Update(int a, float b)", "Update"),
            ("Update (likely)", "Update"),
            ("\n  Update  \nIt runs once a frame.", "Update"),
            ("?Update@@YAXXZ", "?Update@@YAXXZ"),
            ("sub_count", "sub_count"),
        ] {
            assert_eq!(named(text), name, "{text}");
        }
        for text in ["", "unknown", "Unknown", "none", "N/A", "?", "-", "sub_140001230", "nullsub_12", "adds two numbers", "void Update(int a)"] {
            assert_eq!(named(text), "", "{text}");
        }
    }

    #[test]
    fn a_comment_keeps_every_word_in_short_lines() {
        let text = (0..90).map(|i| format!("word{i}")).collect::<Vec<_>>().join(" ");
        let lines = wrapped(&text);
        assert!(lines.lines().count() > 5 && lines.lines().all(|l| l.chars().count() <= WIDE));
        assert_eq!(lines.split_whitespace().collect::<Vec<_>>(), text.split_whitespace().collect::<Vec<_>>());
        assert_eq!(wrapped(" one\r\n\n two  three "), "one\ntwo three");
        let long = "x".repeat(300);
        assert_eq!(wrapped(&format!("a {long} b")), format!("a\n{long}\nb"));
        let cut = wrapped(&"word ".repeat(400));
        assert!(cut.ends_with('…') && cut.chars().count() <= LONGEST);
    }
}
