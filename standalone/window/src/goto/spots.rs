//! What in a text is a place in a program: an address, a name as IDA gives them, or a name that is known here. One that is
//! missed costs little, and a wrong one makes the person distrust them all. So a number alone is seldom enough.

use crate::shelf::{code, link, prose, tag};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

/// Links in one text.
const MOST: usize = 50;
/// What a link leads to that stands for a place: its number among those of the text.
const LINK: &str = "luma-place:";
/// What IDA calls something that nobody named, by its address.
const NAMES: [&str; 16] = ["sub", "loc", "locret", "off", "byte", "word", "dword", "qword", "xmmword", "unk", "stru", "asc", "jpt", "def", "flt", "dbl"];
/// Right before a short number, one of these says that it is an address.
const PLACES: [&str; 9] = ["address", "addr", "ea", "function", "func", "sub", "routine", "vtable", "subroutine"];
/// Right before a number, one of these says that it is none.
const AMOUNTS: [&str; 11] = ["offset", "size", "mask", "flag", "flags", "error", "code", "hash", "value", "+", "="];
/// The same right after it.
const UNITS: [&str; 10] = ["bytes", "byte", "kb", "mb", "gb", "bits", "bit", "times", "ms", "%"];
/// How long a program is taken to be if nobody said it.
const LENGTH: u64 = 0x1000_0000;
/// A text that is longer is not looked through, for that would hold up the window.
const LONGEST: usize = 100_000;

/// A program, as far as IDA or a chat told of it. What is not known is empty, and without an `end` its addresses are not
/// known either.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prog {
    pub program: String,
    /// The first 12 letters of its SHA-256.
    pub sum: String,
    pub database: String,
    pub base: u64,
    pub end: u64,
}

impl Prog {
    /// One that only an IDA server named, by the file it gave.
    pub fn named(file: &str, base: Option<u64>) -> Self {
        let base = base.filter(|b| *b > 0);
        Self { program: program(file), sum: String::new(), database: file.into(), base: base.unwrap_or(0), end: base.map_or(0, |b| b.saturating_add(LENGTH)) }
    }

    pub fn holds(&self, ea: u64) -> bool {
        (self.base..self.end).contains(&ea)
    }

    /// Whether its end is only what it is taken to be.
    fn guessed(&self) -> bool {
        self.end == self.base.saturating_add(LENGTH)
    }

    /// The checksum decides, if both have one.
    pub fn same(&self, other: &Self) -> bool {
        if self.sum.is_empty() || other.sum.is_empty() { self.database.eq_ignore_ascii_case(&other.database) && !self.database.is_empty() || same_file(&self.database, &other.database) } else { self.sum == other.sum }
    }

    /// Takes over from the same one what was not known yet, and says whether that was anything.
    pub fn learn(&mut self, other: &Self) -> bool {
        let before = self.clone();
        for (own, new) in [(&mut self.program, &other.program), (&mut self.sum, &other.sum), (&mut self.database, &other.database)] {
            if own.is_empty() {
                own.clone_from(new);
            }
        }
        // A bare name says less than the whole path.
        if !self.database.contains(['/', '\\']) && other.database.contains(['/', '\\']) {
            self.database.clone_from(&other.database);
        }
        if self.end == 0 {
            (self.base, self.end) = (other.base, other.end);
        } else if self.guessed() && other.end > other.base {
            self.end = self.base.saturating_add(other.end - other.base);
        }
        *self != before
    }
}

/// Where something is.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    /// From the program's start.
    Rva(u64),
    /// As a database shows it that begins at `base`, or 0 if the place itself does not say that.
    Ea { ea: u64, base: u64 },
}

/// A place in a program, as far as the text and what it stands in tell.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// The word itself, or what is called so.
    pub said: String,
    pub program: String,
    /// As in a finding: the version, the first 12 letters of the checksum, or both.
    pub build: String,
    pub database: String,
    pub at: At,
    /// What the person's answer counts for, if they have to say which program it is: "chat:…", "list:…", "build:…", "db:…".
    pub about: String,
}

impl Place {
    /// What a text says about the places in it that do not say more themselves.
    pub fn from(about: String) -> Self {
        Self { said: String::new(), program: String::new(), build: String::new(), database: String::new(), at: At::Rva(0), about }
    }

    /// Where a finding is: `rva` from the program's start, or `seen` if nobody knows the base.
    pub fn finding(name: &str, program: &str, build: &str, rva: &str, seen: &str) -> Option<Self> {
        let at = hex(rva).map(At::Rva).or_else(|| hex(seen).map(|ea| At::Ea { ea, base: 0 }))?;
        Some(Self { said: name.into(), at, ..Self::of(program, build) })
    }

    /// What a text about one build of a program says about the places in it.
    pub fn of(program: &str, build: &str) -> Self {
        Self { program: program.into(), build: build.into(), ..Self::from(format!("build:{program} {build}").trim_end().into()) }
    }

    /// Where something was set in IDA. `ea` is what the model gave, and only an address or a name with one in it counts.
    pub fn change(title: &str, ea: &str, base: Option<u64>, file: &str) -> Option<Self> {
        let ea = hex(ea).or_else(|| unnamed(ea))?;
        Some(Self { said: title.into(), program: program(file), database: file.into(), at: At::Ea { ea, base: base.unwrap_or(0) }, ..Self::from(format!("db:{file}")) })
    }

    /// The program that it says it is from.
    pub fn prog(&self) -> Prog {
        Prog { program: self.program.clone(), sum: sum(&self.build).into(), database: self.database.clone(), ..Default::default() }
    }

    /// The number it was said with.
    pub fn number(&self) -> u64 {
        match self.at {
            At::Rva(n) | At::Ea { ea: n, .. } => n,
        }
    }

    /// Whether only the text it stands in tells which program it is from.
    pub fn loose(&self) -> bool {
        self.about.starts_with("chat:") || self.about.starts_with("list:")
    }
}

/// What is known of programs, for one text.
#[derive(Clone, Default)]
pub struct Known {
    /// Those that the text may be about.
    pub progs: Vec<Prog>,
    /// The names of all programs.
    pub programs: Rc<Vec<String>>,
    /// The names of functions and data. One can stand at several places, in two builds or two programs.
    pub names: Rc<HashMap<String, Vec<Place>>>,
    /// Where something was found or set: the program in small letters and how far from its start, or "" and the address.
    pub points: Rc<HashSet<(String, u64)>>,
}

impl Known {
    fn stands(&self, prog: &Prog, ea: u64) -> bool {
        self.points.contains(&(String::new(), ea)) || self.points.contains(&(prog.program.to_lowercase(), ea - prog.base))
    }
}

/// A number as it is written in a finding or by IDA: "0x1A2B30".
pub fn hex(text: &str) -> Option<u64> {
    let digits = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))?;
    (digits.len() <= 16 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u64::from_str_radix(digits, 16).ok())?
}

/// The address in a name that IDA made. In small letters it has to be longer, for people name things `byte_added` too.
pub fn unnamed(word: &str) -> Option<u64> {
    let (kind, digits) = word.split_once('_')?;
    let small = digits.bytes().any(|b| b.is_ascii_lowercase());
    let sound = (4..=16).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_hexdigit()) && (!small || digits.len() >= 6 && digits.bytes().any(|b| b.is_ascii_digit()));
    (sound && NAMES.contains(&kind)).then(|| u64::from_str_radix(digits, 16).ok())?
}

/// A path without what IDA adds to it.
fn bare(path: &str) -> &str {
    let end = path.len().checked_sub(4).and_then(|at| path.get(at..));
    if end.is_some_and(|end| end.eq_ignore_ascii_case(".i64") || end.eq_ignore_ascii_case(".idb")) { &path[..path.len() - 4] } else { path }
}

/// The name of the program that a database is made from.
pub fn program(file: &str) -> String {
    bare(file).rsplit(['/', '\\']).next().unwrap_or_default().into()
}

/// Whether both name the same database, or one of them the program that it lies beside. A name without its folder never does.
pub fn same_file(a: &str, b: &str) -> bool {
    let one = |path: &str| bare(path).replace('\\', "/").to_lowercase();
    let (a, b) = (one(a), one(b));
    a.contains('/') && a == b
}

/// The checksum in the build of a finding.
pub fn sum(build: &str) -> &str {
    build.split_whitespace().rev().find(|t| t.len() == 12 && t.bytes().all(|b| b.is_ascii_hexdigit())).unwrap_or_default()
}

/// What may not stand right beside a word, for then it is a part of something longer, such as a hash or a name of C++.
fn joins(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | '@' | '#' | '?')
}

/// Whether a word is more than one of a language, which anybody could write without meaning what is called so.
fn made(word: &str) -> bool {
    let inner = word.chars().skip(1).any(char::is_uppercase) && word.chars().any(char::is_lowercase);
    word.contains(['_', ':']) || word.chars().any(|c| c.is_ascii_digit()) || inner
}

/// The word that stands right before a number, or the sign.
fn before(text: &str) -> String {
    let gap = [' ', '\t', '\n', '`', '*', '"', '('];
    let text = text.trim_end_matches(gap);
    let text = text.strip_suffix(':').unwrap_or(text).trim_end_matches(gap);
    if text.ends_with(['+', '=']) {
        return text[text.len() - 1..].into();
    }
    let start = text.char_indices().rev().take_while(|(_, c)| c.is_alphanumeric() || *c == '_').last().map_or(text.len(), |(i, _)| i);
    text[start..].to_lowercase()
}

/// Whether it is so many of something.
fn counted(after: &str) -> bool {
    let after = after.trim_start_matches(['`', '*', ')']);
    let after = after.strip_prefix([' ', '-', '\u{a0}', '\n']).unwrap_or(after);
    let word: String = after.chars().take_while(|c| c.is_alphabetic()).collect();
    after.starts_with('%') || UNITS.contains(&&*word.to_lowercase())
}

/// Looks through one part of a text.
struct Scan<'a> {
    text: &'a str,
    known: &'a Known,
    from: &'a Place,
}

type Spot = (Range<usize>, Vec<Place>);

impl Scan<'_> {
    fn place(&self, said: &str, at: At) -> Vec<Place> {
        vec![Place { said: said.into(), at, ..self.from.clone() }]
    }

    /// "demo.exe+0x1A2B30" at the start of a text, and how long it is.
    fn counted_from(&self, rest: &str) -> Option<(usize, Vec<Place>)> {
        self.known.programs.iter().find_map(|name| {
            let after = rest.get(..name.len()).filter(|own| own.eq_ignore_ascii_case(name)).and_then(|_| rest[name.len()..].strip_prefix('+'))?;
            let digits = after.strip_prefix("0x").or_else(|| after.strip_prefix("0X")).unwrap_or(after);
            let long = digits.bytes().take_while(u8::is_ascii_hexdigit).count();
            let rva = u64::from_str_radix(digits.get(..long).filter(|_| (1..=16).contains(&long))?, 16).ok()?;
            let all = rest.len() - digits.len() + long;
            // Another program than the one that the text is about, so an answer about that one says nothing of it.
            let from = match self.from.loose() {
                true => Place { about: format!("{} {}", self.from.about, name.to_lowercase()), ..self.from.clone() },
                false if self.from.program.eq_ignore_ascii_case(name) => self.from.clone(),
                false => Place::of(name, ""),
            };
            let place = Place { said: rest[..all].into(), program: name.clone(), at: At::Rva(rva), ..from };
            ends(&rest[all..]).then(|| (all, vec![place]))
        })
    }

    /// The place that a number means.
    fn number(&self, at: Range<usize>) -> Option<Vec<Place>> {
        let word = &self.text[at.clone()];
        let ea = hex(word)?;
        let before = before(&self.text[..at.start]);
        if AMOUNTS.contains(&&*before) || counted(&self.text[at.end..]) {
            return None;
        }
        if before == "rva" {
            let [one] = &self.known.progs[..] else { return None };
            return (ea < one.end - one.base).then(|| self.place(word, At::Rva(ea)));
        }
        let mut all = self.known.progs.iter().filter(|p| p.holds(ea)).peekable();
        all.peek()?;
        // How many digits it has without the zeros that some tools put before it.
        let sure = match ea {
            0x1_0000_0000.. => ea % 0x10000 != 0 && all.all(|p| p.base != ea),
            0x1000.. => PLACES.contains(&&*before) || all.any(|p| self.known.stands(p, ea)),
            _ => false,
        };
        sure.then(|| self.place(word, At::Ea { ea, base: 0 }))
    }

    /// The word that begins here: how long it is, and what it means.
    fn word(&self, at: Range<usize>, code: bool) -> (usize, Option<Vec<Place>>) {
        let (rest, before) = (&self.text[at.clone()], &self.text[..at.start]);
        let free = !before.ends_with(|c| joins(c) || matches!(c, '.' | '/' | '\\')) && !before.ends_with("::");
        // The name of a file can have a hyphen in it, so what stands behind one may be only the end of a name.
        let whole = free && !before.strip_suffix('-').is_some_and(|before| before.ends_with(joins));
        if let Some((long, found)) = self.counted_from(rest).filter(|_| whole) {
            return (long, Some(found));
        }
        let mut long = 0;
        while let Some(c) = rest[long..].chars().next() {
            let on = rest[long..].strip_prefix("::").is_some_and(|after| after.starts_with(|c| joins(c) || c == '~'));
            long += if on { if rest[long + 2..].starts_with('~') { 3 } else { 2 } } else if joins(c) { c.len_utf8() } else { break };
        }
        // An address of the web goes on to the next gap.
        if rest[long..].starts_with("://") {
            return (rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ')' | '"')).unwrap_or(rest.len()), None);
        }
        // The one that ends a question is not a part of it.
        let own = rest[..long].trim_end_matches('?');
        if !free || own.is_empty() || !ends(&rest[long..]) {
            return (long, None);
        }
        let name = || self.known.names.get(own).filter(|_| own.len() >= 4 && (code || made(own))).cloned();
        let found = unnamed(own).map(|ea| self.place(own, At::Ea { ea, base: 0 })).or_else(|| self.number(at.start..at.start + own.len())).or_else(name);
        (if found.is_some() { own.len() } else { long }, found)
    }

    /// A piece of code becomes a link as a whole, if one place is in it.
    fn code(&self, at: Range<usize>) -> Option<Vec<Place>> {
        let own = self.text[at.clone()].trim();
        let own = own.strip_suffix("()").unwrap_or(own);
        if let Some(found) = self.known.names.get(own).filter(|_| own.len() >= 4) {
            return Some(found.clone());
        }
        let mut all = vec![];
        self.scan(at, true, &mut all);
        (all.len() == 1).then(|| all.pop())?.map(|(_, found)| found)
    }

    fn scan(&self, part: Range<usize>, code_: bool, out: &mut Vec<Spot>) {
        let mut at = part.start;
        while at < part.end && out.len() < MOST {
            let rest = &self.text[at..part.end];
            let next = rest.chars().next().map_or(1, char::len_utf8);
            if !code_ {
                let bytes = rest.as_bytes();
                if bytes[0] == b'\\' && bytes.get(1).is_some_and(u8::is_ascii_punctuation) {
                    at += 2;
                    continue;
                }
                if bytes[0] == b'`' {
                    let n = bytes.iter().take_while(|b| **b == b'`').count();
                    let end = code(rest, n);
                    let found = end.filter(|end| *end < 500).and_then(|end| Some((at..at + end + n, self.code(at + n..at + end)?)));
                    out.extend(found);
                    at += end.unwrap_or(0) + n;
                    continue;
                }
                // What is a link already stays one.
                let picture = usize::from(rest.starts_with("!["));
                if let Some((long, ..)) = Some(&rest[picture..]).filter(|r| r.starts_with('[')).and_then(link) {
                    at += picture + long;
                    continue;
                }
                if let Some(long) = tag(rest) {
                    at += long;
                    continue;
                }
            }
            if !rest.starts_with(joins) {
                at += next;
                continue;
            }
            let (long, found) = self.word(at..part.end, code_);
            out.extend(found.map(|found| (at..at + long, found)));
            at += long.max(next);
        }
    }
}

/// Whether a word is over here, and not the start of a path or of the name of a file.
fn ends(after: &str) -> bool {
    !after.starts_with(joins) && !after.strip_prefix(['.', '/', '\\']).is_some_and(|rest| rest.starts_with(joins))
}

fn spots(text: &str, known: &Known, from: &Place) -> Vec<Spot> {
    let (scan, mut all) = (Scan { text, known, from }, vec![]);
    if text.len() > LONGEST {
        return all;
    }
    prose(text).into_iter().for_each(|part| scan.scan(part, false, &mut all));
    all
}

/// The text with links to the places in it, and those places: each link has the number of its own, and with it what a name
/// means wherever it stands. So a link that a model writes itself leads to no other place than these.
pub fn linked(text: &str, known: &Known, from: &Place) -> (String, Vec<Vec<Place>>) {
    let (mut out, mut done, mut all) = (String::with_capacity(text.len() + 500), 0, Vec::<Vec<Place>>::new());
    for (at, found) in spots(text, known, from) {
        let number = all.iter().position(|p| *p == found).unwrap_or_else(|| {
            all.push(found);
            all.len() - 1
        });
        out += &text[done..at.start];
        out += &format!("[{}](<{LINK}{number}>)", &text[at.clone()]);
        done = at.end;
    }
    out += &text[done..];
    (out, all)
}

/// The places alone, for a text that shows without links.
pub fn places(text: &str, known: &Known, from: &Place) -> Vec<Vec<Place>> {
    spots(text, known, from).into_iter().map(|(_, found)| found).collect()
}

/// What a link stands for.
pub fn meant<'a>(places: &'a [Vec<Place>], link: &str) -> Option<&'a [Place]> {
    places.get(link.strip_prefix(LINK)?.parse::<usize>().ok()?).map(Vec::as_slice)
}

/// What the plugin for IDA wrote into a message: the programs of the functions that were asked about.
pub fn told(text: &str) -> Vec<Prog> {
    let (mut all, mut now) = (vec![], Prog::default());
    for line in text.lines() {
        if let Some((_, name)) = line.strip_suffix(", which is open in IDA.").and_then(|l| l.strip_prefix("About ")).and_then(|l| l.split_once(" in ")) {
            now = Prog { program: name.into(), ..Default::default() };
        } else if let Some(base) = line.strip_prefix("- Image base: ").and_then(|l| hex(l.split(',').next()?)) {
            (now.base, now.end) = (base, base.saturating_add(LENGTH));
        } else if let Some(file) = line.strip_prefix("- Database: ") {
            now.database = file.into();
        } else if let Some(sum) = line.strip_prefix("- SHA-256 of the program: ").filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) && !now.program.is_empty()) {
            all.push(Prog { sum: sum[..12].to_lowercase(), ..std::mem::take(&mut now) });
        }
    }
    all
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn demo() -> Prog {
        Prog { program: "demo.exe".into(), sum: "3f2a9c01b7de".into(), database: "D:\\work\\demo.exe.i64".into(), base: 0x1_4000_0000, end: 0x1_4800_0000 }
    }

    fn known() -> Known {
        let small = Prog { program: "small.bin".into(), database: "D:\\work\\small.bin.i64".into(), end: 0x20000, ..Default::default() };
        let hit = Place::finding("CReader::TakeAmount", "demo.exe", "1.0.3 3f2a9c01b7de", "0x1A2B30", "").unwrap();
        let update = Place::finding("Update", "demo.exe", "1.0.3 3f2a9c01b7de", "0x2000", "").unwrap();
        Known {
            progs: vec![demo(), small],
            programs: Rc::new(vec!["demo.exe".into(), "small.bin".into()]),
            names: Rc::new([hit, update].into_iter().map(|p| (p.said.clone(), vec![p])).collect()),
            points: Rc::new([("demo.exe".to_string(), 0x1A2B30), (String::new(), 0x4567)].into()),
        }
    }

    fn from() -> Place {
        Place::from("chat:one".into())
    }

    /// What became a link, by its words.
    fn words(text: &str, known: &Known) -> Vec<String> {
        spots(text, known, &from()).into_iter().map(|(at, _)| text[at].to_string()).collect()
    }

    #[test]
    fn these_are_places() {
        let known = known();
        let table: [(&str, &[&str]); 25] = [
            ("It is at 0x1401A2B30.", &["0x1401A2B30"]),
            ("(0x1401A2B30), and", &["0x1401A2B30"]),
            ("Is it 0x1401A2B30?", &["0x1401A2B30"]),
            ("0x00000001401A2B30", &["0x00000001401A2B30"]),
            ("sub_1401A2B30", &["sub_1401A2B30"]),
            ("call sub_1401a2b30(a1)", &["sub_1401a2b30"]),
            ("see `sub_1401A2B30()` there", &["`sub_1401A2B30()`"]),
            ("`mov rax, 0x1401A2B30`", &["`mov rax, 0x1401A2B30`"]),
            ("demo.exe+0x1A2B30", &["demo.exe+0x1A2B30"]),
            ("Demo.exe+1A2B30 is", &["Demo.exe+1A2B30"]),
            ("the function 0x1234 does", &["0x1234"]),
            ("**Address:** `0x1234`", &["`0x1234`"]),
            ("something at 0x4567", &["0x4567"]),
            ("| a | 0x1401A2B30 |\n|---|---|\n| off_1401A2B38 | b |", &["0x1401A2B30", "off_1401A2B38"]),
            ("# About 0x1401A2B30", &["0x1401A2B30"]),
            ("- 0x1401A2B30-0x1401A2B40", &["0x1401A2B30", "0x1401A2B40"]),
            ("from 0x1401A2B30\u{2013}0x1401A2B40", &["0x1401A2B30", "0x1401A2B40"]),
            ("CReader::TakeAmount is called", &["CReader::TakeAmount"]),
            ("CReader::TakeAmount+0x20", &["CReader::TakeAmount"]),
            ("**CReader::TakeAmount()**", &["CReader::TakeAmount"]),
            ("`Update` runs each frame", &["`Update`"]),
            ("qword_1401A2B30, jpt_1401A2B30", &["qword_1401A2B30", "jpt_1401A2B30"]),
            ("> 0x1401A2B30", &["0x1401A2B30"]),
            ("ends here: 0x1401A2B30", &["0x1401A2B30"]),
            ("sub_1401A2B30: 0x1401A2B30", &["sub_1401A2B30", "0x1401A2B30"]),
        ];
        for (text, found) in table {
            assert_eq!(words(text, &known), found, "{text}");
        }
        let one = Known { progs: vec![demo()], ..known };
        assert_eq!(words("RVA 0x1A2B30", &one), ["0x1A2B30"]);
        assert_eq!(places("RVA: `0x1A2B30`", &one, &from())[0][0].at, At::Rva(0x1A2B30));
    }

    #[test]
    fn these_stay_as_they_are() {
        let known = known();
        let sum = "3f2a9c01b7de".repeat(5) + "abcd";
        let table = [
            "0x1000 bytes", "0x1401A2B30 bytes", "`0x1401A2B30` bytes", "0x1401A2B30%", "0x80070005", "0xFFFFFFFF", "0x140000000", "0x140010000", "0x150000001", "0x7FF6A1B20010", "at 0x1A0", "function 0x1A0", "address 0x7FFFFFF1",
            "something at 0x1234", "offset 0x1A2B30", "size: 0x1401A2B30", "**Size:** 0x1401A2B30", "x = 0x1401A2B30", "TakeAmount + 0x1401A2B30", "1401A2B30", "byte_added", "word_face", "sub_abcdef", "nullsub_12",
            "TakeAmount", "Update the page", "UPDATE", "Upda", "other.dll+0x1234", "other.dll+0x1401A2B30", &sum, "550e8400-e29b-41d4-a716-446655440000", "#0x1401A2B30", "?sub_1401A2B30@@YAXXZ", "my_sub_1401A2B30",
            "```\n0x1401A2B30\n```", "    0x1401A2B30", "[0x1401A2B30](a)", "[see](https://a.example/0x1401A2B30)", "https://a.example/?at=0x1401A2B30", "<https://a.example/0x1401A2B30>", "<b title=\"0x1401A2B30\">",
            "C:\\work\\sub_1401A2B30.txt", "sub_1401A2B30.txt", "work/sub_1401A2B30", "sub_1401A2B30/notes.md", "RVA 0x1A2B30", "Other::CReader::TakeAmount", "CReader::TakeAmount::Inner", "Other<int>::CReader::TakeAmount",
            "`0x1401A2B30, 0x1401A2B40`", "0x1401A2B30zz", "0x11111111111111111", "sub_", "demo.exe+", "demo.exe+0x1zz", "my-demo.exe+0x1A2B30",
        ];
        for text in table {
            assert_eq!(words(text, &known), [""; 0], "{text}");
        }
    }

    #[test]
    fn a_word_keeps_what_stands_beside_it() {
        let (text, all) = linked("See (0x1401A2B30), `sub_1401A2B30()` and 0x1401A2B30.", &known(), &from());
        assert_eq!(text, "See ([0x1401A2B30](<luma-place:0>)), [`sub_1401A2B30()`](<luma-place:1>) and [0x1401A2B30](<luma-place:0>).");
        assert_eq!(all[0], [Place { said: "0x1401A2B30".into(), at: At::Ea { ea: 0x1401A2B30, base: 0 }, ..from() }]);
        assert_eq!(meant(&all, "luma-place:1").unwrap()[0].said, "sub_1401A2B30");
    }

    #[test]
    fn each_named_program_has_an_answer_of_its_own() {
        let about = |from: &Place| places("0x1401A2B30, Demo.exe+0x10 and small.bin+0x10", &known(), from).into_iter().map(|p| (p[0].about.clone(), p[0].build.clone())).collect::<Vec<_>>();
        let pair = |about: &str, build: &str| (about.to_string(), build.to_string());
        assert_eq!(about(&from()), [pair("chat:one", ""), pair("chat:one demo.exe", ""), pair("chat:one small.bin", "")]);
        // In a finding, what it says of its own program is no word about another one.
        let own = "build:demo.exe 1.0.3 3f2a9c01b7de";
        assert_eq!(about(&Place::of("demo.exe", "1.0.3 3f2a9c01b7de")), [pair(own, "1.0.3 3f2a9c01b7de"), pair(own, "1.0.3 3f2a9c01b7de"), pair("build:small.bin", "")]);
    }

    #[test]
    fn a_link_of_a_models_own_leads_nowhere_new() {
        let (text, all) = linked("[a](luma-place:3) and 0x1401A2B30", &known(), &from());
        assert!(text.starts_with("[a](luma-place:3) and [0x1401A2B30]"));
        for own in ["luma-place:3", "luma-place:-1", "luma-place:", "luma-file:0", "https://a.example"] {
            assert_eq!(meant(&all, own), None, "{own}");
        }
    }

    #[test]
    fn what_the_shelf_linked_stays() {
        let text = "[`sub_1401A2B30.c`](<luma-file:0>) and [notes 0x1401A2B30](<luma-file:1>)";
        assert_eq!(linked(text, &known(), &from()), (text.to_string(), vec![]));
    }

    #[test]
    fn fifty_and_no_more() {
        let text = (0..80).map(|i| format!("0x1401A2B{i:02X} ")).collect::<String>();
        assert_eq!(linked(&text, &known(), &from()).0.matches(LINK).count(), 50);
        assert_eq!(linked(&"0x1401A2B30 ".repeat(80), &known(), &from()).1.len(), 1);
    }

    #[test]
    fn what_a_finding_and_a_change_say_themselves() {
        let at = |p: Option<Place>| p.map(|p| (p.at, p.program, p.about));
        let demo = |at| Some((at, "demo.exe".to_string(), "build:demo.exe 1.0.3".to_string()));
        assert_eq!(at(Place::finding("A", "demo.exe", "1.0.3", "0x1A2B30", "")), demo(At::Rva(0x1A2B30)));
        assert_eq!(at(Place::finding("A", "demo.exe", "1.0.3", "", "0x1401A2B30")), demo(At::Ea { ea: 0x1401A2B30, base: 0 }));
        assert_eq!(at(Place::finding("A", "demo.exe", "1.0.3", "", "")), None);
        let db = |ea, base| Some((At::Ea { ea, base }, "demo.exe".to_string(), "db:D:\\work\\demo.exe.i64".to_string()));
        assert_eq!(at(Place::change("A", "0x1401A2B30", Some(0x140000000), "D:\\work\\demo.exe.i64")), db(0x1401A2B30, 0x140000000));
        assert_eq!(at(Place::change("A", "sub_1401A2B30", None, "D:\\work\\demo.exe.i64")), db(0x1401A2B30, 0));
        for none in ["", "1401A2B30", "TakeAmount"] {
            assert_eq!(Place::change("A", none, None, "demo.exe.i64"), None, "{none}");
        }
        assert_eq!([sum("1.0.3 3f2a9c01b7de"), sum("1.0.3"), sum("")], ["3f2a9c01b7de", "", ""]);
    }

    #[test]
    fn what_the_plugin_wrote_is_read_again() {
        let text = format!("Hello\n\nAbout check_it in demo.exe, which is open in IDA.\n\n- Address: 0x140001230\n- Image base: 0x140000000, so it is 0x1230 from there\n- Database: demo.exe.i64\n- SHA-256 of the program: {}\n\n```c\n```", "AB".repeat(32));
        assert_eq!(told(&text), [Prog { program: "demo.exe".into(), sum: "abababababab".into(), database: "demo.exe.i64".into(), base: 0x140000000, end: 0x150000000 }]);
        assert_eq!(told("- SHA-256 of the program: x"), []);
        // How long the program is comes later, from the window that has it open.
        for end in [0x140020000, 0x158000000] {
            let mut one = told(&text).remove(0);
            assert!(one.learn(&Prog { end, ..one.clone() }) && one.end == end);
            assert!(!one.learn(&Prog { end: 0x14A000000, ..one.clone() }));
        }
        // It begins somewhere else there.
        let mut one = told(&text).remove(0);
        assert!(one.learn(&Prog { base: 0x10000, end: 0x30000, ..one.clone() }) && (one.base, one.end) == (0x140000000, 0x140020000));
    }

    #[test]
    fn a_program_is_known_better_with_time() {
        let mut one = Prog::named("d:/work/DEMO.exe", None);
        assert!(one.same(&demo()) && one.learn(&demo()) && !one.learn(&demo()));
        assert_eq!((one.sum.as_str(), one.base, one.end), ("3f2a9c01b7de", 0x140000000, 0x148000000));
        assert!(!Prog::named("demo.exe.i64", None).same(&demo()));
        assert!(!demo().same(&Prog { sum: "9be1c07a52d3".into(), ..demo() }));
        assert_eq!(Prog::named("D:\\a\\b.i64", Some(0x1000)).end, 0x10001000);
    }

    /// What a sly text could make the search do again and again, in an answer and in a finding, which is drawn all the time.
    #[test]
    fn a_sly_text_is_no_wait() {
        let runs = (1..=66).map(|n| "`".repeat(n) + " ").collect::<String>();
        let (runs, known) = (format!("{}{runs}", "[".repeat(70)), known());
        for piece in [&*runs, "[", "[ ", "[`", "`[a](", "<a ", "![", "\\[", "0x1401A2B30 [", "demo.exe+"] {
            let text = piece.repeat(LONGEST / piece.len());
            for (long, most) in [(LONGEST, 700), (3990, 40)] {
                let began = std::time::Instant::now();
                linked(&text[..text.floor_char_boundary(long)], &known, &from());
                assert!(began.elapsed().as_millis() < most, "{:?} for {long} of {:.20}", began.elapsed(), piece);
            }
        }
        assert_eq!(places(&"0x1401A2B30 ".repeat(LONGEST / 12 + 1), &known, &from()), Vec::<Vec<Place>>::new());
    }

    /// Random signs, among them many that mean something here, never make it stop, and what it gives keeps the text.
    #[test]
    fn no_text_breaks_it() {
        let known = known();
        let pieces = ["0x", "1401A2B30", "sub_", "`", "``", "[", "](", ")", "<", ">", "\\", "::", "~", "+", "demo.exe", " ", "\n", "|", "ä", "€", "\u{1F600}", "?", ".", "/", "%", "*", "CReader::TakeAmount", "Update", "rva ", "http://", "!", "#"];
        let mut seed = 7u64;
        for _ in 0..4000 {
            let mut text = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text += pieces[(seed >> 33) as usize % pieces.len()];
            }
            let (out, all) = linked(&text, &known, &from());
            assert!(out.len() >= text.len() && (0..all.len()).all(|i| out.contains(&format!("{LINK}{i}>"))), "{text}");
        }
    }
}
