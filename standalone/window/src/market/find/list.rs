//! What stands in the list under Find, worked out from what is known. Nothing here loads or draws.

use super::super::wire::address;
use super::super::{Load, Maker, Pack, Row, Rows, Source, Trouble, Want, What, offer, picks, plain};
use crate::net::short;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// So many rows stand there at first, and so many come with "Show 40 more".
pub const FIRST: usize = 60;
pub const MORE: usize = 40;
/// The group whose things need other programs. It is folded.
const OFFICE: &str = "Word, Excel, slides, PDF";
/// What the rows of makers that Luma does not know are folded under.
const STRANGERS: &str = "strangers";

/// What is waited for.
pub enum Loaded<T> {
    Loads,
    There(T),
    Failed(Trouble),
}

impl<T> Loaded<T> {
    pub fn there(&self) -> Option<&T> {
        if let Self::There(it) = self { Some(it) } else { None }
    }

    pub fn loads(&self) -> bool {
        matches!(self, Self::Loads)
    }
}

/// What the list holds while the field is empty.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    First,
    /// What the community's list has for a group.
    Group(String),
    /// All of the lists of this side.
    All,
    /// The things that lie in one repository.
    Repo(String, Vec<Row>),
}

/// What was asked of skills.sh, in small letters, and what came.
pub struct Found {
    pub words: String,
    pub number: u64,
    pub rows: Loaded<Rows>,
}

pub struct Shown<'a> {
    pub words: &'a str,
    pub what: What,
    pub place: &'a Place,
    pub lists: &'a BTreeMap<&'static str, Loaded<Rows>>,
    pub found: Option<&'a Found>,
    pub unfolded: &'a BTreeSet<String>,
    pub most: usize,
    /// What a model reads now.
    pub busy: Option<&'a Load>,
}

/// What stands at the end of a thing's row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sign {
    None,
    Added,
    Off,
    Busy,
}

impl Sign {
    pub fn words(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Added => "Added",
            Self::Off => "Switched off",
            Self::Busy => "Being read",
        }
    }
}

/// What a press on a row does that is no thing.
#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    Back,
    Group(String),
    All,
    /// Loads this list once more.
    List(&'static str),
    Look(Want),
    Search,
    Wish,
    Browse,
    More,
    Fold(String),
}

impl Go {
    /// Whether the row that was pressed is gone afterwards, and with it the place where the keyboard was.
    pub fn leaves(&self) -> bool {
        matches!(self, Self::Back | Self::Group(_) | Self::All | Self::Search)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line<'a> {
    Head(String),
    Note(String),
    /// Why something is not there, and what to press if that can help.
    Failed(String, Option<Go>),
    Thing(Cow<'a, Row>, Sign),
    /// A title under which others are folded, a line about it, and whether it is open.
    Fold(String, String, Go, bool),
    Go(String, String, Go),
}

/// The words of a stranger on one line, with all that cannot be seen written out. No more of a text is looked at than there
/// is room for, because it can be very long.
pub fn plain_line(text: &str, most: usize) -> String {
    let (mut line, mut room) = (String::new(), most + 1);
    for word in text.split_whitespace() {
        let blank = if line.is_empty() { "" } else { " " };
        for c in blank.chars().chain(word.chars()).take(room) {
            line.push(c);
            room -= 1;
        }
        if room == 0 {
            break;
        }
    }
    short(&plain::seen(&line), most)
}

/// A line of a list as it is read aloud.
pub fn spoken(parts: &[&str]) -> String {
    parts.iter().map(|p| p.trim_end_matches('.')).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The name a thing goes by where its folder is not known.
fn called<'a>(want: &'a Want, name: &'a str) -> &'a str {
    want.skill.as_deref().unwrap_or(name)
}

/// Whether a row leads to the thing that lies there. skills.sh names no folder, so then the name has to do.
pub fn leads_to(want: &Want, from: &Source, name: &str) -> bool {
    want.repo.eq_ignore_ascii_case(&from.repo)
        && match (&want.path, &want.skill) {
            (Some(path), _) => *path == from.path,
            (None, Some(skill)) => skill.eq_ignore_ascii_case(name),
            (None, None) => false,
        }
}

/// The added thing that a row leads to.
pub fn mine<'a>(want: &Want, packs: &'a [Pack]) -> Option<&'a Pack> {
    packs.iter().find(|p| leads_to(want, &p.from, &p.name))
}

fn sign(want: &Want, packs: &[Pack], busy: Option<&Load>) -> Sign {
    match mine(want, packs) {
        _ if busy.is_some_and(|load| leads_to(want, &load.from, &load.name)) => Sign::Busy,
        Some(pack) if !pack.off.is_empty() => Sign::Off,
        Some(_) => Sign::Added,
        None => Sign::None,
    }
}

/// Whether two rows lead to the same thing.
fn twins(one: &Row, other: &Row) -> bool {
    one.want.repo.eq_ignore_ascii_case(&other.want.repo)
        && match (&one.want.path, &other.want.path) {
            (Some(a), Some(b)) => a == b,
            _ => called(&one.want, &one.name).eq_ignore_ascii_case(called(&other.want, &other.name)),
        }
}

/// Whether each word stands somewhere in the row, or among those that somebody would type who could use it.
fn fits(row: &Row, words: &[String]) -> bool {
    let all = said_of(row);
    words.iter().all(|w| all.contains(w))
}

fn said_of(row: &Row) -> String {
    let from = Source { repo: row.want.repo.clone(), path: row.want.path.clone().unwrap_or_default() };
    let more = picks::pick(&from).map(|p| p.words.join("\n")).unwrap_or_default();
    [&row.title, &row.line, &row.name, &more].map(|t| t.to_lowercase()).join("\n")
}

/// The rows that have the most of what a sentence is about, for no row has each word of one. Somebody who only wrote words
/// that say something wants all of them.
fn nearest<'a>(rows: &[Cow<'a, Row>], words: &str) -> Vec<Cow<'a, Row>> {
    let telling = offer::telling(words);
    if telling.len() == words.split_whitespace().count() {
        return vec![];
    }
    let begins = |text: &str, word: &str| text.split(|c: char| !c.is_alphanumeric()).any(|one| one.starts_with(word));
    let count = |row: &Row| {
        let all = said_of(row);
        telling.iter().filter(|word| begins(&all, word)).count()
    };
    let counts: Vec<_> = rows.iter().map(|row| count(row)).collect();
    let most = counts.iter().copied().max().filter(|most| *most > 0);
    rows.iter().zip(counts).filter(|(_, n)| Some(*n) == most).map(|(row, _)| row.clone()).collect()
}

/// An added thing that no list has. Its row names no version, for there is nothing to load.
fn added(pack: &Pack) -> Row {
    let line = if pack.from.repo.is_empty() { "From this PC" } else { &pack.from.repo };
    let want = Want { repo: pack.from.repo.clone(), path: Some(pack.from.path.clone()), what: Some(pack.what), via: pack.via, title: pack.title.clone(), ..Default::default() };
    Row { title: pack.title.clone(), line: line.into(), name: pack.name.clone(), group: String::new(), what: pack.what, want, maker: Maker::default() }
}

/// Whether it is the row of such a thing, and not one that a list or skills.sh gave.
pub fn only_yours(want: &Want) -> bool {
    want.path.is_some() && want.commit.is_none()
}

/// The lists that a side has.
pub fn lists_of(what: What) -> &'static [&'static str] {
    if what == What::Skill { &["community"] } else { &["work", "official"] }
}

/// "Writing" in the middle of a sentence.
fn inside(group: &str) -> String {
    let mut letters = group.chars();
    letters.next().map(|c| c.to_lowercase().chain(letters).collect()).unwrap_or_default()
}

fn left_out(left: usize) -> Option<Line<'static>> {
    (left > 0).then(|| Line::Note(format!("{} more cannot be loaded by Luma.", plain::commas(left))))
}

/// What stands under these lists once they are there.
fn fixed(shown: &Shown, ids: &[&str]) -> Option<Line<'static>> {
    ids.iter().all(|id| shown.lists.get(id).is_some_and(|l| l.there().is_some())).then(|| Line::Note("A newer Luma brings a newer list.".into()))
}

/// A row, without what stands at its end.
fn thing(row: &Row) -> Line<'_> {
    Line::Thing(Cow::Borrowed(row), Sign::None)
}

/// The rows, as long as there is room for them, and a last one that brings the others. Two lists can have the same thing, and
/// it stands there once. A stranger decides how many lie in a repository, so the look at them ends where the last row does.
fn upto<'a>(lines: impl IntoIterator<Item = Line<'a>>, most: usize) -> Vec<Line<'a>> {
    let (mut things, mut out) = (HashSet::new(), vec![]);
    for line in lines {
        if let Line::Thing(row, _) = &line && !things.insert((row.want.repo.to_lowercase(), row.want.path.clone(), row.want.skill.clone())) {
            continue;
        }
        if things.len() <= most {
            out.push(line);
        }
        if things.len() == most + MORE {
            break;
        }
    }
    if things.len() > most {
        // The list after this one has not begun yet.
        while matches!(out.last(), Some(Line::Head(_))) {
            out.pop();
        }
        out.push(Line::Go(format!("Show {} more", things.len() - most), String::new(), Go::More));
    }
    out
}

pub fn lines_for<'a>(shown: &Shown<'a>, picks: &'a [Row], packs: &[Pack]) -> Vec<Line<'a>> {
    let mut out = match shown.place {
        _ if !shown.words.is_empty() => with_words(shown, picks, packs),
        Place::First => first(shown, picks),
        Place::Group(group) => {
            let head = [back(), Line::Head(format!("{group}, from the community's list"))];
            let mut out = upto(head.into_iter().chain(listed(shown, "community", Some(group))).chain(fixed(shown, &["community"])), shown.most);
            let all = shown.lists.get("community").and_then(Loaded::there).map(|rows| rows.all.len());
            out.extend(all.map(|n| Line::Go(format!("All {} of the community's list", plain::commas(n)), String::new(), Go::All)));
            out
        }
        Place::All => {
            let ids = lists_of(shown.what);
            let one = |id: &&'static str| {
                let about = picks::lists().iter().find(|l| l.id == *id).map(|l| l.about.trim_end_matches('.').to_string()).unwrap_or_default();
                [Line::Head(about)].into_iter().chain(listed(shown, id, None))
            };
            upto([back()].into_iter().chain(ids.iter().flat_map(one)).chain(fixed(shown, ids)), shown.most)
        }
        Place::Repo(repo, rows) => upto([back(), Line::Head(format!("In {}", plain_line(repo, 100)))].into_iter().chain(rows.iter().map(thing)), shown.most),
    };
    for line in &mut out {
        if let Line::Thing(row, end) = line {
            *end = sign(&row.want, packs, shown.busy);
        }
    }
    out
}

fn back() -> Line<'static> {
    Line::Go("← Back".into(), String::new(), Go::Back)
}

fn browse() -> Line<'static> {
    Line::Go("Browse skills.sh in your browser".into(), "Copy an address there and paste it here.".into(), Go::Browse)
}

/// Luma's own picks in their groups, in the order in which they come.
fn first<'a>(shown: &Shown, picks: &'a [Row]) -> Vec<Line<'a>> {
    let mut out = vec![];
    let has = |id: &str| picks::lists().iter().any(|l| l.id == id);
    let mut groups: Vec<&str> = vec![];
    picks.iter().for_each(|row| if !groups.contains(&row.group.as_str()) { groups.push(&row.group) });
    for group in groups {
        let rows = picks.iter().filter(|row| row.group == group).map(thing);
        if group == OFFICE {
            let open = shown.unfolded.contains(group);
            out.push(Line::Fold(group.into(), "These need extra programs on your PC. Reading such files works without them.".into(), Go::Fold(group.into()), open));
            out.extend(rows.filter(|_| open));
            continue;
        }
        out.push(Line::Head(group.into()));
        out.extend(rows);
        if shown.what == What::Skill && has("community") {
            out.push(Line::Go(format!("More for {}…", inside(group)), String::new(), Go::Group(group.into())));
        }
    }
    if out.is_empty() {
        out.push(Line::Note("Nothing here yet.".into()));
    }
    if shown.what == What::Plugin && lists_of(What::Plugin).iter().any(|id| has(id)) {
        out.push(Line::Go("All plugins on Anthropic's lists…".into(), String::new(), Go::All));
    }
    out.push(browse());
    out
}

/// What a list has, all of it or one group.
fn listed<'a>(shown: &Shown<'a>, id: &'static str, group: Option<&String>) -> Vec<Line<'a>> {
    match shown.lists.get(id) {
        None | Some(Loaded::Loads) => vec![Line::Note("Loading…".into())],
        Some(Loaded::Failed(why)) => vec![Line::Failed(why.words(), why.again().then_some(Go::List(id)))],
        Some(Loaded::There(rows)) => {
            let mut out: Vec<_> = rows.all.iter().filter(|row| group.is_none_or(|g| row.group == *g)).map(thing).collect();
            if out.is_empty() {
                out.push(Line::Note("The list has nothing for this.".into()));
            }
            out.extend(left_out(rows.left).filter(|_| group.is_none()));
            out
        }
    }
}

/// One flat result: what the person has, the first page, and the lists that were loaded. Below it stands what else can be
/// done with the words, and what skills.sh found for them.
fn with_words<'a>(shown: &Shown<'a>, picks: &'a [Row], packs: &[Pack]) -> Vec<Line<'a>> {
    let place = address(shown.words);
    let words: Vec<_> = shown.words.to_lowercase().split_whitespace().map(String::from).collect();
    let lists = lists_of(shown.what).iter().filter_map(|id| shown.lists.get(id)?.there()).flat_map(|rows| &rows.all);
    let known: Vec<&Row> = picks.iter().chain(lists).collect();
    let own = packs.iter().filter(|p| p.what == shown.what).map(|p| known.iter().find(|row| leads_to(&row.want, &p.from, &p.name)).map_or_else(|| Cow::Owned(added(p)), |row| Cow::Borrowed(*row)));
    let all: Vec<Cow<Row>> = own.chain(known.iter().map(|row| Cow::Borrowed(*row))).collect();
    let mut here: Vec<_> = all.iter().filter(|row| fits(row, &words)).cloned().collect();
    if here.is_empty() && place.is_none() {
        here = nearest(&all, shown.words);
    }

    let mut out = vec![];
    match &place {
        Some(Ok(want)) => {
            let inside = plain_line(want.skill.as_ref().or(want.path.as_ref()).map_or("", |s| s), 100);
            let about = if inside.is_empty() { "Asks GitHub for it.".into() } else { format!("{inside} · asks GitHub for it") };
            out.push(Line::Go(format!("Look at {}", plain_line(&want.repo, 100)), about, Go::Look(want.clone())));
        }
        Some(Err(why)) => out.push(Line::Note(why.words())),
        None if here.is_empty() => out.push(Line::Note("Nothing here fits.".into())),
        None => {}
    }
    let mut out = upto(out.into_iter().chain(here.iter().map(|row| Line::Thing(row.clone(), Sign::None))), shown.most);
    if place.is_some() {
        return out;
    }
    match shown.found.filter(|found| found.words == shown.words.to_lowercase()) {
        Some(found) => out.extend(of_skills_sh(shown, found, &here)),
        None => out.extend(match searched(shown.words) {
            Some(true) => Some(Line::Go(format!("Search skills.sh for \"{}\"", plain_line(shown.words, 100)), "The words go to skills.sh, a public list run by Vercel.".into(), Go::Search)),
            Some(false) => Some(Line::Note("Too long to search for.".into())),
            None => None,
        }),
    }
    out.push(Line::Go(if shown.what == What::Skill { "None fits? Write one…" } else { "None fits? Write a skill…" }.into(), String::new(), Go::Wish));
    out
}

/// Whether these words may go to skills.sh. What somebody pasted by mistake must not. Nothing: there is too little to ask for.
pub fn searched(words: &str) -> Option<bool> {
    match words.chars().count() {
        0 | 1 => None,
        n => Some(n <= 100 && !words.chars().any(char::is_control)),
    }
}

/// What skills.sh found and what does not stand above already. Known makers come first. The others are folded, unless there
/// is too little without them.
fn of_skills_sh<'a>(shown: &Shown, found: &'a Found, here: &[Cow<Row>]) -> Vec<Line<'a>> {
    let mut out = vec![Line::Head("Found by skills.sh".into())];
    match &found.rows {
        Loaded::Loads => return vec![Line::Note("Searching skills.sh…".into())],
        Loaded::Failed(why) => out.push(Line::Failed(why.words(), why.again().then_some(Go::Search))),
        Loaded::There(rows) => {
            let mut fresh: Vec<&Row> = vec![];
            rows.all.iter().for_each(|row| if !here.iter().any(|h| twins(h, row)) && !fresh.iter().any(|f| twins(f, row)) { fresh.push(row) });
            let (known, strange): (Vec<&Row>, Vec<&Row>) = fresh.iter().partition(|row| matches!(row.maker, Maker::Known | Maker::Community));
            let open = known.len() < 3 || shown.unfolded.contains(STRANGERS);
            out.extend(known.iter().copied().map(thing));
            if known.len() >= 3 && !strange.is_empty() {
                out.push(Line::Fold(format!("Makers Luma does not know ({})", strange.len()), String::new(), Go::Fold(STRANGERS.into()), open));
            }
            out.extend(strange.iter().copied().filter(|_| open).map(thing));
            out.extend(match () {
                _ if !fresh.is_empty() => None,
                _ if !rows.all.is_empty() => Some(Line::Note("Nothing but what stands above.".into())),
                _ if rows.left > 0 => None,
                _ => Some(Line::Note(format!("Nothing found for \"{}\". Try one plain word, or write one yourself.", plain_line(shown.words, 100)))),
            });
            out.extend((rows.left > 0).then(|| Line::Note(if rows.left == 1 { "1 left out, its maker is named in reports about malware.".into() } else { format!("{} left out, their makers are named in reports about malware.", rows.left) })));
        }
    }
    out.push(browse());
    out
}

#[cfg(test)]
mod tests {
    use super::{FIRST, Found, Go, Line, Loaded, MORE, Place, Shown, Sign, added, leads_to, lines_for, mine, only_yours, plain_line, searched, spoken, thing, upto};
    use crate::market::{Maker, Pack, Row, Rows, Site, Source, Trouble, Via, Want, What, picks, sample};
    use std::collections::{BTreeMap, BTreeSet};

    struct Set {
        words: &'static str,
        what: What,
        place: Place,
        lists: BTreeMap<&'static str, Loaded<Rows>>,
        found: Option<Found>,
        unfolded: BTreeSet<String>,
        most: usize,
        packs: Vec<Pack>,
    }

    impl Set {
        fn new(words: &'static str) -> Self {
            Self { words, what: What::Skill, place: Place::First, lists: BTreeMap::new(), found: None, unfolded: BTreeSet::new(), most: FIRST, packs: vec![] }
        }

        fn lines<'a>(&'a self, picks: &'a [Row]) -> Vec<Line<'a>> {
            lines_for(&Shown { words: self.words, what: self.what, place: &self.place, lists: &self.lists, found: self.found.as_ref(), unfolded: &self.unfolded, most: self.most, busy: None }, picks, &self.packs)
        }

        /// The lines in short: `# head`, `- thing`, `> what can be pressed`, `. note`, `! failed`.
        fn said(&self) -> Vec<String> {
            let one = |line| match line {
                Line::Head(t) => format!("# {t}"),
                Line::Note(t) => format!(". {t}"),
                Line::Failed(t, again) => format!("! {t}{}", if again.is_some() { " Try again" } else { "" }),
                Line::Thing(row, Sign::None) => format!("- {}", row.title),
                Line::Thing(row, sign) => format!("- {} [{sign:?}]", row.title),
                Line::Fold(t, _, _, open) => format!("{} {t}", if open { "v" } else { ">" }),
                Line::Go(t, ..) => format!("> {t}"),
            };
            self.lines(&picks::rows(self.what)).into_iter().map(one).collect()
        }
    }

    /// A row as a list or skills.sh gives it.
    fn row(repo: &str, name: &str, path: Option<&str>, maker: Maker) -> Row {
        let want = Want { repo: repo.into(), path: path.map(String::from), skill: path.is_none().then(|| name.into()), via: Via::Search, ..Default::default() };
        Row { title: name.into(), line: repo.into(), name: name.into(), group: "Writing".into(), what: What::Skill, want, maker }
    }

    fn found(words: &str, rows: Loaded<Rows>) -> Option<Found> {
        Some(Found { words: words.into(), number: 1, rows })
    }

    fn pack(repo: &str, path: &str, name: &str) -> Pack {
        Pack { id: name.into(), from: Source { repo: repo.into(), path: path.into() }, name: name.into(), title: name.into(), ..Default::default() }
    }

    #[test]
    fn a_sentence_finds_what_it_is_about() {
        for words in ["minutes of a meeting", "Write up the minutes of our meeting, please"] {
            assert_eq!(Set::new(words).said()[0], "- Minutes from notes", "{words}");
        }
        // Nothing in it says what it is about.
        assert_eq!(Set::new("write a good one for me").said()[0], ". Nothing here fits.");
        assert_eq!(Set::new("repair my car").said()[0], ". Nothing here fits.");
    }

    #[test]
    fn the_first_page_stands_in_its_groups() {
        let mut set = Set::new("");
        let first = [
            "# Writing", "- Minutes from notes", "- A long handbook", "> More for writing…", "# Numbers", "- Table as a page", "> More for numbers…", "# Design", "- Flow chart, mind map", "> More for design…",
            "> Word, Excel, slides, PDF", "> Browse skills.sh in your browser",
        ];
        assert_eq!(set.said(), first);
        set.unfolded.insert("Word, Excel, slides, PDF".into());
        assert_eq!(set.said()[10..], ["v Word, Excel, slides, PDF", "- Word files", "> Browse skills.sh in your browser"]);
        set.what = What::Plugin;
        assert_eq!(set.said(), ["# For a field of work", "- Writing kit", "- Numbers kit", "> All plugins on Anthropic's lists…", "> Browse skills.sh in your browser"]);
        let bare = Shown { words: "", what: What::Skill, place: &Place::First, lists: &set.lists, found: None, unfolded: &set.unfolded, most: 60, busy: None };
        assert_eq!(lines_for(&bare, &[], &[])[0], Line::Note("Nothing here yet.".into()));
    }

    #[test]
    fn a_list_says_what_it_has_and_what_it_leaves_out() {
        let mut set = Set::new("");
        set.place = Place::Group("Writing".into());
        assert_eq!(set.said(), ["> ← Back", "# Writing, from the community's list", ". Loading…"]);
        let other = Row { group: "Other".into(), ..row("a/b", "other", Some("other"), Maker::Community) };
        set.lists.insert("community", Loaded::There(Rows { all: vec![row("a/b", "one", Some("one"), Maker::Community), other], left: 12 }));
        assert_eq!(set.said(), ["> ← Back", "# Writing, from the community's list", "- one", ". A newer Luma brings a newer list.", "> All 2 of the community's list"]);
        set.place = Place::All;
        assert_eq!(set.said()[2..], ["- one", "- other", ". 12 more cannot be loaded by Luma.", ". A newer Luma brings a newer list."]);
        // One list fails, and the other one stands there all the same.
        set.what = What::Plugin;
        set.lists.insert("work", Loaded::Failed(Trouble::Offline(Site::GitHub)));
        set.lists.insert("official", Loaded::There(Rows { all: vec![row("a/b", "kit", Some("kit"), Maker::Known)], left: 0 }));
        assert_eq!(set.said(), ["> ← Back", "# Plugins for a field of work", "! No connection to GitHub. What you have works as before. Try again", "# Plugins of many makers", "- kit"]);
        let kit = |name: &str| row("a/b", name, Some(name), Maker::Known);
        set.lists.insert("work", Loaded::There(Rows { all: vec![kit("kit"), kit("one")], left: 0 }));
        set.lists.insert("official", Loaded::There(Rows { all: vec![kit("two"), Row { want: Want { repo: "A/b".into(), ..kit("kit").want }, ..kit("kit") }], left: 0 }));
        assert_eq!(set.said()[2..], ["- kit", "- one", "# Plugins of many makers", "- two", ". A newer Luma brings a newer list."]);
        set.place = Place::Repo("a/b".into(), vec![row("a/b", "one", Some("one"), Maker::Unknown)]);
        assert_eq!(set.said(), ["> ← Back", "# In a/b", "- one"]);
    }

    #[test]
    fn forty_more_come_at_a_time() {
        let rows = |n: usize| (0..n).map(|i| row("a/b", &format!("skill {i}"), Some(&format!("s{i}")), Maker::Community)).collect();
        let mut set = Set::new("");
        set.place = Place::All;
        set.lists.insert("community", Loaded::There(Rows { all: rows(107), left: 3 }));
        let ends = |set: &Set| (set.said().iter().filter(|l| l.starts_with("- ")).count(), set.said().pop().unwrap());
        assert_eq!(ends(&set), (60, "> Show 40 more".into()));
        set.most = 100;
        assert_eq!(ends(&set), (100, "> Show 7 more".into()));
        set.most = 140;
        assert_eq!(set.said()[108..], ["- skill 106", ". 3 more cannot be loaded by Luma.", ". A newer Luma brings a newer list."]);
        // No title of a list stands there without a row of it.
        set.what = What::Plugin;
        let others = rows(9).into_iter().map(|r: Row| Row { want: Want { repo: "c/d".into(), ..r.want }, ..r }).collect();
        set.lists.insert("work", Loaded::There(Rows { all: rows(60), left: 0 }));
        set.lists.insert("official", Loaded::There(Rows { all: others, left: 0 }));
        set.most = 60;
        assert_eq!(set.said()[60..], ["- skill 58", "- skill 59", "> Show 9 more"]);
        set.words = "skill";
        set.place = Place::First;
        assert_eq!(set.said()[59..], ["- skill 59", "> Show 9 more", "> Search skills.sh for \"skill\"", "> None fits? Write a skill…"]);
    }

    #[test]
    fn a_repository_with_very_many_things_is_not_looked_through() {
        let rows: Vec<_> = (0..5_000).map(|i| row("a/b", "x", Some(&format!("s{i}")), Maker::Unknown)).collect();
        let mut looked = 0;
        let out = upto(rows.iter().map(|row| { looked += 1; thing(row) }), FIRST);
        assert_eq!((out.len(), out.last(), looked), (FIRST + 1, Some(&Line::Go("Show 40 more".into(), String::new(), Go::More)), FIRST + MORE));
    }

    #[test]
    fn words_look_through_all_that_is_here() {
        let mut set = Set::new("Minutes");
        assert_eq!(set.said(), ["- Minutes from notes", "> Search skills.sh for \"Minutes\"", "> None fits? Write one…"]);
        // By a word that only Luma's pick has, and by all words, not by any.
        set.words = "agenda who";
        assert_eq!(set.said()[0], "- Minutes from notes");
        set.words = "agenda flowers";
        assert_eq!(set.said()[0], ". Nothing here fits.");
        // What a list has too stands there once, and what the person has stands first.
        set.words = "minutes";
        set.lists.insert("community", Loaded::There(Rows { all: vec![row("Sample-Known/skills", "minutes", Some("skills/minutes"), Maker::Community), row("c/d", "minutes too", Some("m"), Maker::Community)], left: 0 }));
        set.packs = vec![pack("e/f", "my-minutes", "my-minutes"), pack("c/d", "m", "minutes too"), Pack { what: What::Plugin, ..pack("g/h", "minutes-kit", "minutes-kit") }];
        assert_eq!(set.said()[..3], ["- my-minutes [Added]", "- minutes too [Added]", "- Minutes from notes"]);
        assert_eq!(set.said().len(), 5);
        set.packs[0].off = "This maker is named in reports about malware.".into();
        assert_eq!(set.said()[0], "- my-minutes [Off]");
    }

    #[test]
    fn what_skills_sh_found_stands_once_and_strangers_are_folded() {
        let mut set = Set::new("notes");
        let known = |name: &str| row("k/skills", name, None, Maker::Known);
        let strange = |name: &str| row("s/skills", name, None, Maker::Unknown);
        set.found = found("notes", Loaded::Loads);
        assert_eq!(set.said(), ["- Minutes from notes", ". Searching skills.sh…", "> None fits? Write one…"]);
        // The first page has the minutes already, by a folder. skills.sh gives the name only.
        let minutes = row("sample-known/skills", "Minutes", None, Maker::Known);
        let two = vec![strange("x"), known("a"), minutes.clone(), known("b"), strange("y"), known("a")];
        set.found = found("notes", Loaded::There(Rows { all: two.clone(), left: 1 }));
        assert_eq!(set.said()[1..], ["# Found by skills.sh", "- a", "- b", "- x", "- y", ". 1 left out, its maker is named in reports about malware.", "> Browse skills.sh in your browser", "> None fits? Write one…"]);
        set.found = found("notes", Loaded::There(Rows { all: two.into_iter().chain([row("c/skills", "c", None, Maker::Community)]).collect(), left: 0 }));
        assert_eq!(set.said()[1..6], ["# Found by skills.sh", "- a", "- b", "- c", "> Makers Luma does not know (2)"]);
        set.unfolded.insert(super::STRANGERS.into());
        assert_eq!(set.said()[5..8], ["v Makers Luma does not know (2)", "- x", "- y"]);
        set.found = found("notes", Loaded::There(Rows { all: vec![minutes], left: 2 }));
        assert_eq!(set.said()[1..4], ["# Found by skills.sh", ". Nothing but what stands above.", ". 2 left out, their makers are named in reports about malware."]);
        set.found = found("notes", Loaded::There(Rows::default()));
        assert_eq!(set.said()[2], ". Nothing found for \"notes\". Try one plain word, or write one yourself.");
        set.found = found("notes", Loaded::Failed(Trouble::Busy(Site::Skills, 0)));
        assert_eq!(set.said()[2], "! skills.sh wants a pause. Try again in a minute. Try again");
        assert!(set.lines(&[]).contains(&Line::Failed("skills.sh wants a pause. Try again in a minute.".into(), Some(Go::Search))));
        // Other words than those that were asked for.
        set.words = "note";
        assert_eq!(set.said()[1], "> Search skills.sh for \"note\"");
    }

    #[test]
    fn only_words_go_to_skills_sh() {
        assert_eq!([searched(""), searched("a"), searched("ab"), searched(&"ä".repeat(100)), searched(&"a".repeat(101)), searched("a\nb")], [None, None, Some(true), Some(true), Some(false), Some(false)]);
        let long: &'static str = Box::leak("zebra ".repeat(20).into_boxed_str());
        assert_eq!(Set::new(long.trim()).said(), [". Nothing here fits.", ". Too long to search for.", "> None fits? Write one…"]);
        assert_eq!(Set::new("sample-known/skills").said(), ["> Look at sample-known/skills"]);
        let look = |words| match Set::new(words).lines(&[]).remove(0) {
            Line::Go(name, about, Go::Look(want)) => [name, about, want.repo],
            other => panic!("{other:?}"),
        };
        assert_eq!(look("https://skills.sh/a/b/pdf"), ["Look at a/b", "pdf · asks GitHub for it", "a/b"]);
        assert_eq!(look("a/b"), ["Look at a/b", "Asks GitHub for it.", "a/b"]);
        assert_eq!(Set::new("https://elsewhere.example/a/b").said(), [". Luma can only look at GitHub and skills.sh."]);
    }

    #[test]
    fn an_added_thing_is_known_by_its_repository_and_its_folder_or_name() {
        let packs = [pack("Owner/Skills", "skills/pdf", "pdf")];
        let want = |repo: &str, path: Option<&str>, skill: Option<&str>| Want { repo: repo.into(), path: path.map(String::from), skill: skill.map(String::from), ..Default::default() };
        let there = |want: Want| mine(&want, &packs).is_some();
        assert!(there(want("owner/skills", Some("skills/pdf"), None)) && there(want("OWNER/skills", None, Some("PDF"))));
        assert!(!there(want("owner/skills", Some("other/pdf"), Some("pdf"))) && !there(want("owner/skills", None, Some("docx"))) && !there(want("other/skills", None, Some("pdf"))));
        // Without both it is the whole repository, and that is not this one thing.
        assert!(!there(want("owner/skills", None, None)));
        let load = sample::load("minutes");
        assert!(leads_to(&sample::row("minutes", Via::Pick).want, &load.from, &load.name));
    }

    #[test]
    fn only_a_row_that_no_list_has_leads_to_yours() {
        let here = pack("", "D:\\work\\letters", "letters");
        assert!(only_yours(&added(&here).want) && only_yours(&added(&pack("Owner/Skills", "skills/pdf", "pdf")).want));
        for other in picks::rows(What::Skill).iter().chain(&picks::rows(What::Plugin)).chain([&row("a/b", "x", None, Maker::Known)]) {
            assert!(!only_yours(&other.want), "{}", other.title);
        }
    }

    #[test]
    fn the_keyboard_goes_back_to_the_field_when_its_row_is_gone() {
        assert!([Go::Back, Go::Group("Writing".into()), Go::All, Go::Search].iter().all(Go::leaves));
        assert!(![Go::List("known"), Go::Wish, Go::Browse, Go::More, Go::Fold("Files".into())].iter().any(Go::leaves));
    }

    #[test]
    fn a_row_is_read_aloud_with_what_stands_at_its_end() {
        assert_eq!(spoken(&["Word files", "Reads them.", Sign::Off.words()]), "Word files, Reads them, Switched off");
        assert_eq!(spoken(&["Word files", "", Sign::None.words()]), "Word files");
    }

    #[test]
    fn the_words_of_a_stranger_stay_on_one_line() {
        assert_eq!(plain_line(" a\n\n b\tc\u{202e} ", 40), "a b c<U+202E>");
        assert_eq!(plain_line(&"x ".repeat(5_000), 9), "x x x x …");
        // All of it stands there if it just fits, and what comes behind it can be of any length.
        assert_eq!([plain_line("ab cd", 5), plain_line("ab cd ", 5), plain_line("ab cde", 5), plain_line("abcdef", 5), plain_line("", 5)], ["ab cd", "ab cd", "ab c…", "abcd…", ""]);
        assert_eq!(plain_line(&("ab \u{202e}".to_string() + &"y".repeat(900_000)), 12), "ab <U+202E>…");
    }
}
