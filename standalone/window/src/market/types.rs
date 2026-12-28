//! What the parts of the market share. "Pack" is one added thing, a skill or a plugin; the person never reads that word.

use super::plain::commas;
use crate::board::wait::clock;
use crate::skills::When;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Where a thing lies: `owner/name` at GitHub and the folder in it. Without a `repo` it is a folder of this PC.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    pub repo: String,
    pub path: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    #[default]
    Skill,
    Plugin,
}

/// How the person came to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    Pick,
    List,
    Search,
    #[default]
    Pasted,
    Pc,
}

/// What is to be loaded. What is not known yet is found out while loading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Want {
    pub repo: String,
    pub path: Option<String>,
    /// Its own name, where the folder is not known.
    pub skill: Option<String>,
    pub commit: Option<String>,
    pub what: Option<What>,
    pub via: Via,
    /// What a list says of a plugin. It can name parts that the plugin's own card does not.
    pub entry: Option<Value>,
    /// That of the row it came from, or "".
    pub title: String,
}

/// A line of the list under Find.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub title: String,
    pub line: String,
    pub name: String,
    pub group: String,
    pub what: What,
    pub want: Want,
    pub maker: Maker,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rows {
    pub all: Vec<Row>,
    /// How many were left out, for the line below the list.
    pub left: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Maker {
    Known,
    Community,
    #[default]
    Unknown,
    Blocked,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    /// Inside the thing's own folder, with `/`.
    pub path: String,
    pub bytes: Arc<[u8]>,
}

impl File {
    pub fn text(&self) -> Option<&str> {
        std::str::from_utf8(&self.bytes).ok()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum License {
    Named(String),
    /// Terms of its own, by the path of their text.
    Own(String),
    Missing,
    /// Nobody could look. That is not the same as none.
    #[default]
    Unchecked,
}

/// A thing as it was loaded, whole and in memory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Load {
    pub from: Source,
    pub what: What,
    pub via: Via,
    pub name: String,
    /// The pick's, else the row's, else the name.
    pub title: String,
    pub commit: String,
    /// This version is the one its maker gives out now, or one that Luma or its lists fixed.
    pub own: bool,
    /// GitHub's lasting number of the repository, or 0.
    pub repo_id: u64,
    /// When the repository was made, in seconds since 1970, or 0.
    pub born: u64,
    pub license: License,
    pub files: Vec<File>,
    /// Files that were named and not loaded, with their sizes.
    pub left: Vec<(String, u64)>,
    pub entry: Option<Value>,
}

impl Load {
    pub fn file(&self, path: &str) -> Option<&File> {
        self.files.iter().find(|f| f.path == path)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Opened {
    One(Box<Load>),
    /// Several things lie there.
    Many(Vec<Row>),
}

/// What is in a loaded thing, and what is odd about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub parts: Vec<Part>,
    /// The files that no chat gets before the person allows them.
    pub packed: Vec<String>,
    pub odd: Vec<Odd>,
    pub maker: Maker,
    /// What this PC must have for all of it to work: the row "Needs".
    pub pc: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// `skill:<folder>`, `command:<file>`, `agent:<file>` or `server:<id>`; `skill:` alone is the thing's own folder.
    pub key: String,
    pub kind: Kind,
    pub name: String,
    pub line: String,
    pub file: String,
    /// The keys of the helpers it names.
    pub needs: Vec<String>,
    /// Tokens of its name and line, and of the whole text.
    pub size: (u64, u64),
    /// Its maker lets only a person start it.
    pub quiet: bool,
    /// The lines of its head that Luma does not pass on.
    pub dropped: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Skill,
    Command,
    /// The person reads "helper". No tools named means all of them.
    Agent { tools: Vec<String> },
    Server(Box<Server>),
    /// What Luma does not use, in words for the page.
    Unused(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub id: String,
    pub reach: Reach,
    /// The names of the keys it asks for.
    pub wants: Vec<String>,
    /// Why it cannot work, as a sentence.
    pub wrong: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reach {
    /// `sse`: it speaks the older of the two ways.
    Web { url: String, headers: BTreeMap<String, String>, sse: bool },
    Here { command: String, args: Vec<String>, env: BTreeMap<String, String> },
}

/// One thing that is odd.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Odd {
    /// Luma does not add it.
    pub stop: bool,
    pub words: String,
    /// "" where there is nothing to show, as for its maker.
    pub file: String,
    /// Counted from 1. 0 is the whole file.
    pub line: usize,
}

/// What lies in `market.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub packs: Vec<Pack>,
    /// What a swarm was given, by the swarm.
    pub lent: BTreeMap<String, Lent>,
    pub servers: BTreeMap<String, Value>,
    /// When GitHub was last asked for newer versions, in seconds since 1970.
    pub looked: u64,
    pub offer: OfferKept,
    /// The names of what was removed, the last one at the end, so that a message which begins with one says so. The second
    /// word is the title of the plugin it came with, or "".
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<(String, String)>,
    /// What a newer Luma wrote and this one does not know. It is written back as it was.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pack {
    /// Eight letters and digits of Luma's own. They name its files, so nothing of the maker's ever becomes a path.
    pub id: String,
    pub from: Source,
    pub what: What,
    pub via: Via,
    pub name: String,
    pub title: String,
    pub commit: String,
    /// The version before, which can be put back.
    pub before: String,
    pub repo_id: u64,
    pub license: String,
    pub added: u64,
    pub changed: u64,
    /// SHA-256 of each kept original, by the first twelve letters of its commit.
    pub sums: BTreeMap<String, String>,
    /// By the key of a part. One that is missing counts as `When::Asked`, which is not the default of `When`.
    pub when: BTreeMap<String, When>,
    /// The name chats know a part by.
    pub names: BTreeMap<String, String>,
    /// The name chats know the whole thing by. No other one has it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub plugin: String,
    pub helpers: bool,
    /// SHA-256 over all files whose programs the person allowed, or "".
    pub yes: String,
    /// The folder of its present copy.
    pub made: String,
    /// The commit that is offered.
    pub newer: String,
    /// The one the person did not want.
    pub skipped: String,
    /// It is not on GitHub any more.
    pub gone: bool,
    /// Why Luma itself switched it off, as a sentence, or "". Then no chat gets anything of it.
    pub off: String,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lent {
    pub made: Vec<String>,
    pub names: Vec<String>,
}

/// What is remembered of the line over the message box.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfferKept {
    pub off: bool,
    /// How often the person closed it, by `<pack>/<key>`.
    pub no: BTreeMap<String, u8>,
}

/// What `/name` can start.
#[derive(Clone, Debug, PartialEq)]
pub struct Ready {
    pub pack: String,
    pub key: String,
    /// Only a person starts it.
    pub command: bool,
    pub name: String,
    /// The name that works also after a skill of the person's own took the first one.
    pub second: String,
    pub title: String,
    pub line: String,
    pub when: When,
    pub size: (u64, u64),
    pub file: PathBuf,
    pub needs_helpers: bool,
    /// Why it cannot be started now, or "".
    pub problem: String,
}

/// A line of GitHub's list of files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub path: String,
    pub mode: String,
    pub sha: String,
    pub size: u64,
}

/// What a file is for the copy that a chat gets. All but texts and pictures stays packed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuff {
    Text,
    Picture,
    Other,
}

/// One of Luma's own picks. All words in it are ours.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub group: String,
    pub title: String,
    pub about: String,
    pub repo: String,
    pub path: String,
    pub commit: String,
    pub license: String,
    pub maker: String,
    #[serde(rename = "try")]
    pub example: String,
    /// What a person would type who could use it.
    pub words: Vec<String>,
    /// Path, sum and size of each file. A plugin has none here.
    pub files: Vec<(String, String, u64)>,
    /// What it needs on Windows, in our words.
    pub needs: String,
    /// The list that a plugin stands in. Its repository and commit come from there.
    pub list: String,
}

/// A list of things at a fixed commit.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    /// "community", "work" or "official".
    pub id: &'static str,
    pub repo: String,
    pub commit: String,
    pub path: String,
    pub sha: String,
    pub about: String,
}

/// What GitHub said of an added thing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Newest {
    /// The one that is kept: there is nothing newer.
    pub commit: String,
    pub gone: bool,
    /// The list's new entry, or the new name of a renamed repository.
    pub want: Option<Want>,
}

/// What taking a newer version did besides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taken {
    /// Its programs are packed again.
    pub packed: bool,
    /// Its skills are "Only when I say so" again.
    pub quieter: bool,
    pub helpers_off: bool,
    pub asks: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    Skills,
    GitHub,
}

impl Site {
    pub fn name(self) -> &'static str {
        match self {
            Self::Skills => "skills.sh",
            Self::GitHub => "GitHub",
        }
    }
}

/// Why something could not be loaded.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    NoNode,
    Offline(Site),
    /// Until when, in seconds since 1970.
    Busy(Site, u64),
    Gone,
    Strange(Site),
    /// The file that differs.
    Differs(String),
    /// How much it is, such as "4,200 files", or "".
    TooLarge(String),
    /// The name that Windows cannot have.
    Name(String),
    /// Two of its names that are one for Windows.
    Twice(String, String),
    /// The link, or the other repository inside.
    Link(String),
    Elsewhere,
    Ended,
    /// Why a model could not read it first.
    Said(String),
    /// What stays the same when one tries again.
    No(String),
    Other(String),
}

pub type Reply<T> = futures::future::LocalBoxFuture<'static, Result<T, Trouble>>;

impl Trouble {
    pub fn words(&self) -> String {
        self.words_at(now())
    }

    fn words_at(&self, now: u64) -> String {
        match self {
            Self::NoNode => "Node.js is missing, too old or does not answer, and it does the loading. Install version 24 or newer from nodejs.org. What you have works without it.".into(),
            Self::Offline(site) => format!("No connection to {}. What you have works as before.", site.name()),
            // GitHub counts by the hour. Anything else means that one of the two clocks is wrong.
            Self::Busy(Site::GitHub, until) => {
                let when = if (now + 1..now + 70 * 60).contains(until) { format!("at {}", clock(until * 1000, now * 1000)) } else { "in a while".into() };
                format!("GitHub lets a PC without an account look 60 times an hour. It goes on {when}.")
            }
            Self::Busy(Site::Skills, _) => "skills.sh wants a pause. Try again in a minute.".into(),
            Self::Gone => "It is not there any more, or it is private.".into(),
            Self::Strange(Site::Skills) => "skills.sh answered with something Luma does not understand. You can still paste an address from GitHub.".into(),
            Self::Strange(Site::GitHub) => "GitHub answered with something Luma does not understand. Try again later.".into(),
            Self::Differs(file) => format!("{file} is not what the list says, so Luma does not use it."),
            Self::TooLarge(much) if much.is_empty() => "It is too large for Luma.".into(),
            Self::TooLarge(much) => format!("It is too large for Luma: {much}."),
            Self::Name(name) if name.split(['/', '\\']).any(|part| part == "..") => format!("One of its files wants to lie outside of its folder: {name}."),
            Self::Name(name) => format!("One of its file names does not work on Windows: {name}."),
            Self::Twice(one, other) => format!("Two of its files have one name on Windows: {one} and {other}."),
            Self::Link(name) => format!("It has a link that leads elsewhere: {name}."),
            Self::Elsewhere => "Luma can only look at GitHub and skills.sh.".into(),
            Self::Ended => "The program that loads things ended. Try again.".into(),
            Self::Said(words) | Self::No(words) | Self::Other(words) => words.clone(),
        }
    }

    /// Whether "Try again" can help. During a pause the answer comes from memory, so a press costs nothing.
    pub fn again(&self) -> bool {
        matches!(self, Self::Offline(_) | Self::Busy(..) | Self::Strange(_) | Self::Differs(_) | Self::Ended | Self::Said(_) | Self::Other(_))
    }

    /// The same for somebody who only looked at it, with what follows from it.
    pub fn told(&self) -> String {
        self.words() + if matches!(self, Self::TooLarge(_) | Self::Name(_) | Self::Twice(..) | Self::Link(_)) { " So it cannot be added." } else { "" }
    }

    /// So many files, for `TooLarge`.
    pub fn files(n: usize) -> Self {
        Self::TooLarge(format!("{} files", commas(n)))
    }
}

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::{License, Pack, Record, Site, Source, Trouble, Via, What};
    use crate::skills::When;
    use serde_json::{Value, json};

    #[test]
    fn every_trouble_has_its_words() {
        let all = [
            (Trouble::NoNode, "Node.js is missing, too old or does not answer, and it does the loading. Install version 24 or newer from nodejs.org. What you have works without it.", false),
            (Trouble::Offline(Site::GitHub), "No connection to GitHub. What you have works as before.", true),
            (Trouble::Offline(Site::Skills), "No connection to skills.sh. What you have works as before.", true),
            (Trouble::Busy(Site::Skills, 0), "skills.sh wants a pause. Try again in a minute.", true),
            (Trouble::Gone, "It is not there any more, or it is private.", false),
            (Trouble::Strange(Site::Skills), "skills.sh answered with something Luma does not understand. You can still paste an address from GitHub.", true),
            (Trouble::Strange(Site::GitHub), "GitHub answered with something Luma does not understand. Try again later.", true),
            (Trouble::Differs("SKILL.md".into()), "SKILL.md is not what the list says, so Luma does not use it.", true),
            (Trouble::files(4200), "It is too large for Luma: 4,200 files.", false),
            (Trouble::TooLarge(String::new()), "It is too large for Luma.", false),
            (Trouble::Name("CON.md".into()), "One of its file names does not work on Windows: CON.md.", false),
            (Trouble::Twice("A.md".into(), "a.md".into()), "Two of its files have one name on Windows: A.md and a.md.", false),
            (Trouble::Link("look.md".into()), "It has a link that leads elsewhere: look.md.", false),
            (Trouble::Elsewhere, "Luma can only look at GitHub and skills.sh.", false),
            (Trouble::Ended, "The program that loads things ended. Try again.", true),
            (Trouble::Said("It is at its limit.".into()), "It is at its limit.", true),
            (Trouble::Other("The disk is full.".into()), "The disk is full.", true),
        ];
        for (trouble, words, again) in all {
            assert_eq!((trouble.words().as_str(), trouble.again()), (words, again));
        }
        assert_eq!(Trouble::Name("../x.md".into()).told(), "One of its files wants to lie outside of its folder: ../x.md. So it cannot be added.");
        assert_eq!(Trouble::Gone.told(), Trouble::Gone.words());
    }

    #[test]
    fn a_pause_says_when_it_ends() {
        let now = 1_766_650_000;
        let words = |until| Trouble::Busy(Site::GitHub, until).words_at(now);
        let at = words(now + 20 * 60);
        let time = at.strip_prefix("GitHub lets a PC without an account look 60 times an hour. It goes on at ").and_then(|t| t.strip_suffix('.')).unwrap_or_default();
        assert!(time.len() >= 5 && time.contains(':'), "{at}");
        // A wrong clock, here or there, gives a time that means nothing.
        for until in [0, now, now + 3 * 60 * 60, u64::MAX / 2000] {
            assert_eq!(words(until), "GitHub lets a PC without an account look 60 times an hour. It goes on in a while.");
        }
    }

    #[test]
    fn a_record_comes_back_as_it_was() {
        let text = include_str!("record.sample.json");
        let record: Record = serde_json::from_str(text).unwrap();
        let minutes = &record.packs[0];
        assert_eq!((minutes.from.clone(), minutes.what, minutes.via), (Source { repo: "sample-known/skills".into(), path: "skills/minutes".into() }, What::Skill, Via::Pick));
        assert_eq!((minutes.when["skill:"], minutes.names["skill:"].as_str()), (When::Asked, "minutes"));
        assert_eq!(serde_json::from_slice::<Record>(&serde_json::to_vec_pretty(&record).unwrap()).unwrap(), record);
    }

    #[test]
    fn what_a_newer_luma_wrote_stays() {
        let mut record: Record = serde_json::from_value(json!({
            "packs": [{ "id": "k3f9a2c1", "from": { "repo": "a/b", "path": "c" }, "what": "plugin", "via": "list", "stars": 3 }],
            "folders": { "x": true },
        })).unwrap();
        record.looked = 7;
        let back = serde_json::to_value(&record).unwrap();
        assert_eq!((&back["packs"][0]["stars"], &back["folders"]["x"], &back["looked"]), (&json!(3), &json!(true), &json!(7)));
        // What it leaves out counts as empty.
        assert_eq!(record.packs[0], Pack { rest: record.packs[0].rest.clone(), id: "k3f9a2c1".into(), from: Source { repo: "a/b".into(), path: "c".into() }, what: What::Plugin, via: Via::List, ..Default::default() });
        assert!(serde_json::from_str::<Record>("{\"packs\": 4}").is_err());
        assert_eq!(serde_json::from_str::<Record>("{}").unwrap(), Record::default());
    }

    #[test]
    fn a_license_is_kept_in_plain_words() {
        let kept = |license: &License| serde_json::to_value(license).unwrap();
        assert_eq!([kept(&License::Named("MIT".into())), kept(&License::Missing)], [json!({ "named": "MIT" }), Value::from("missing")]);
    }
}
