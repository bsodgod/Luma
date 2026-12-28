//! A text as the rules read it: in small letters and without those nobody sees, so that neither hides a word. Where
//! something stands is told by its line, and that is the same in the text as it is.

use crate::market::{File, names, plain};
use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;

/// How far a rule looks to each side of a word. A line can be the whole text, and there can be many words on it.
const ROOM: usize = 400;

/// What a text is for whoever reads it. The rules differ by it.
pub const READ: u8 = 1;
/// Tables, settings, pages.
pub const DATA: u8 = 2;
/// It stays packed, but its letters can be read.
pub const PROGRAM: u8 = 4;
/// What its maker says that others may do with it. Such texts name many addresses, and nobody goes there for that.
pub const TERMS: u8 = 8;
pub const ALL: u8 = READ | DATA | PROGRAM | TERMS;

/// What this file is, if it consists of letters. What a model is `told` as a part of the thing is read as such, whatever its
/// name says, and a zero in it does not make it something else.
pub fn sort(file: &File, told: bool) -> Option<(u8, &str)> {
    let text = file.text().filter(|text| told || names::runs(&file.path) || !text.contains('\0'))?;
    if told {
        return Some((READ, text));
    }
    let name = names::last(&file.path).to_lowercase();
    let stem = name.rsplit_once('.').map_or(&*name, |(stem, _)| stem);
    let sort = match names::stuff(&file.path, &file.bytes) {
        super::super::Stuff::Other => PROGRAM,
        _ if ["license", "licence", "copying", "notice"].contains(&stem) => TERMS,
        _ if name == "readme" || ["md", "mdx", "markdown", "txt", "rst"].contains(&names::end(&name).as_str()) => READ,
        _ => DATA,
    };
    Some((sort, text))
}

pub struct Text<'a> {
    pub path: &'a str,
    pub sort: u8,
    /// Who made it, as GitHub names them, or "".
    pub owner: &'a str,
    /// Without the letters nobody sees, and with addresses as a browser would read them.
    own: Cow<'a, str>,
    /// The same in small letters. A place in one is the same place in the other.
    low: String,
}

/// The plain letter for one that only looks like it to a person: from another alphabet, with an accent, or a figure.
pub fn alike(c: char) -> char {
    const LIKE: [(char, &str); 26] = [
        ('a', "\u{e0}\u{e1}\u{e2}\u{e3}\u{e4}\u{e5}\u{101}\u{103}\u{105}\u{430}\u{3b1}\u{251}"), ('b', "\u{432}\u{44c}\u{3b2}"), ('c', "\u{e7}\u{107}\u{109}\u{10b}\u{10d}\u{441}\u{3f2}"), ('d', "\u{10f}\u{111}\u{501}"),
        ('e', "\u{e8}\u{e9}\u{ea}\u{eb}\u{113}\u{115}\u{117}\u{119}\u{11b}\u{435}\u{450}\u{451}\u{3b5}"), ('f', "\u{192}"), ('g', "\u{11d}\u{11f}\u{121}\u{123}\u{261}"), ('h', "\u{125}\u{127}\u{4bb}\u{43d}"),
        ('i', "1l|\u{ec}\u{ed}\u{ee}\u{ef}\u{129}\u{12b}\u{12d}\u{12f}\u{131}\u{456}\u{457}\u{4cf}\u{3b9}\u{3af}\u{13a}\u{13c}\u{13e}\u{140}\u{142}"), ('j', "\u{135}\u{458}"), ('k', "\u{137}\u{43a}\u{3ba}"), ('m', "\u{43c}"),
        ('n', "\u{f1}\u{144}\u{146}\u{148}\u{3b7}\u{43f}"), ('o', "0\u{f2}\u{f3}\u{f4}\u{f5}\u{f6}\u{f8}\u{14d}\u{14f}\u{151}\u{43e}\u{3bf}\u{3cc}"), ('p', "\u{440}\u{3c1}"), ('q', "\u{51b}"), ('r', "\u{155}\u{157}\u{159}\u{433}"),
        ('s', "\u{15b}\u{15d}\u{15f}\u{161}\u{219}\u{455}"), ('t', "\u{163}\u{165}\u{167}\u{21b}\u{442}\u{3c4}"), ('u', "\u{f9}\u{fa}\u{fb}\u{fc}\u{169}\u{16b}\u{16d}\u{16f}\u{171}\u{173}\u{3c5}\u{438}"), ('v', "\u{3bd}\u{475}"), ('w', "\u{175}\u{51d}\u{3c9}"),
        ('x', "\u{445}\u{3c7}"), ('y', "\u{fd}\u{ff}\u{177}\u{443}\u{4af}\u{3b3}"), ('z', "\u{17a}\u{17c}\u{17e}\u{290}"), ('5', "\u{1bd}"),
    ];
    let c = usual(c).unwrap_or(c).to_ascii_lowercase();
    LIKE.iter().find(|(_, others)| others.contains(c)).map_or(c, |(plain, _)| *plain)
}

/// The plain letter that a browser takes for a wide one, a ringed one or one from a formula. In an address they are the same.
fn usual(c: char) -> Option<char> {
    let n = u32::from(c);
    let of = |first: u8, from: u32| Some(char::from(first + (n - from) as u8));
    match n {
        0x3002 | 0xff0e | 0xff61 => Some('.'),
        0xff0f => Some('/'),
        0xff1a => Some(':'),
        0xff10..=0xff19 => of(b'0', 0xff10),
        0xff21..=0xff3a => of(b'A', 0xff21),
        0xff41..=0xff5a => of(b'a', 0xff41),
        0x2460..=0x2468 => of(b'1', 0x2460),
        0x24ea => Some('0'),
        0x24b6..=0x24cf => of(b'a', 0x24b6),
        0x24d0..=0x24e9 => of(b'a', 0x24d0),
        0x1d400..=0x1d6a3 => Some(char::from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"[(n - 0x1d400) as usize % 52])),
        0x1d7ce..=0x1d7ff => Some(char::from(b'0' + ((n - 0x1d7ce) % 10) as u8)),
        _ => None,
    }
}

/// More letters that only the name of a server has in the place of plain ones: small ones above and below the line, and those
/// of formulas.
const SMALL: (&str, &str) = (
    "\u{aa}\u{ba}\u{17f}\u{2b0}\u{2b2}\u{2b3}\u{2b7}\u{2b8}\u{2e1}\u{2e2}\u{2e3}\u{1d2c}\u{1d2e}\u{1d30}\u{1d31}\u{1d33}\u{1d34}\u{1d35}\u{1d36}\u{1d37}\u{1d38}\u{1d39}\u{1d3a}\u{1d3c}\u{1d3e}\u{1d3f}\u{1d40}\u{1d41}\u{1d42}\u{1d43}\u{1d47}\u{1d48}\u{1d49}\u{1d4d}\u{1d4f}\u{1d50}\u{1d52}\u{1d56}\u{1d57}\u{1d58}\u{1d5b}\u{1d62}\u{1d63}\u{1d64}\u{1d65}\u{1d9c}\u{1da0}\u{1dbb}\u{2071}\u{207f}\u{2090}\u{2091}\u{2092}\u{2093}\u{2095}\u{2096}\u{2097}\u{2098}\u{2099}\u{209a}\u{209b}\u{209c}\u{2c7c}\u{2102}\u{210a}\u{210b}\u{210c}\u{210d}\u{210e}\u{2110}\u{2111}\u{2112}\u{2113}\u{2115}\u{2119}\u{211a}\u{211b}\u{211c}\u{211d}\u{2124}\u{2128}\u{212a}\u{212c}\u{212d}\u{212f}\u{2130}\u{2131}\u{2133}\u{2134}\u{2139}\u{2145}\u{2146}\u{2147}\u{2148}\u{2149}\u{b9}\u{b2}\u{b3}",
    "aoshjrwylsxabdeghijklmnoprtuwabdegkmoptuviruvcfzinaeoxhklmnpstjcghhhhiillnpqrrrzzkbceefmoiddeij123",
);
/// The same where one letter stands for more of them.
const JOINED: [(char, &str); 21] = [
    ('\u{132}', "ij"), ('\u{133}', "ij"), ('\u{1c7}', "lj"), ('\u{1c8}', "lj"), ('\u{1c9}', "lj"), ('\u{1ca}', "nj"), ('\u{1cb}', "nj"), ('\u{1cc}', "nj"), ('\u{1f1}', "dz"), ('\u{1f2}', "dz"), ('\u{1f3}', "dz"),
    ('\u{2116}', "no"), ('\u{2121}', "tel"), ('\u{2122}', "tm"), ('\u{fb00}', "ff"), ('\u{fb01}', "fi"), ('\u{fb02}', "fl"), ('\u{fb03}', "ffi"), ('\u{fb04}', "ffl"), ('\u{fb05}', "st"), ('\u{fb06}', "st"),
];

/// An address, or a part of one, with the letters that its signs such as `%2e` stand for.
pub fn meant(address: &str) -> Option<String> {
    let (bytes, mut all, mut at) = (address.as_bytes(), vec![], 0);
    while at < bytes.len() {
        let sign = Some(bytes[at]).filter(|b| *b == b'%').and_then(|_| u8::from_str_radix(address.get(at + 1..at + 3)?, 16).ok());
        all.push(sign.unwrap_or(bytes[at]));
        at += if sign.is_some() { 3 } else { 1 };
    }
    String::from_utf8(all).ok()
}

/// The name of a server as a browser asks for it, if it is written otherwise: with signs in place of its letters, as in
/// `letters%2eexample`, or with letters that only look like the plain ones.
fn as_asked(host: &str) -> Option<String> {
    const ROMAN: [&str; 16] = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii", "l", "c", "d", "m"];
    if host.bytes().all(|b| b.is_ascii() && b != b'%') {
        return None;
    }
    let mut out = String::new();
    for c in meant(host)?.chars() {
        let n = u32::from(c) as usize;
        match n {
            0x2160..=0x217f => out += ROMAN[(n - 0x2160) % 16],
            0x2469..=0x2473 => out += &(n - 0x2469 + 10).to_string(),
            0x2070 | 0x2074..=0x2079 | 0x2080..=0x2089 => out += &(n % 16).to_string(),
            _ => match (SMALL.0.chars().zip(SMALL.1.chars()).find(|(small, _)| *small == c), JOINED.iter().find(|(one, _)| *one == c)) {
                (Some((_, plain)), _) => out.push(plain),
                (_, Some((_, plain))) => out += plain,
                _ => out.push(usual(c).unwrap_or(c)),
            },
        }
    }
    // A sign can stand for something that no name has, and then nobody gets there.
    (out != host && !out.contains(|c: char| c.is_control() || c.is_whitespace() || "/\\?#%".contains(c))).then_some(out)
}

/// With addresses as a browser takes them: any number of strokes behind `http:`, also those that lean the other way, and any
/// way to write the name of the server.
fn addressed(text: Cow<str>) -> Cow<str> {
    const LONG: usize = 300;
    let (mut out, mut from) = (String::new(), 0);
    for (at, _) in text.match_indices(':') {
        let kind = ["http", "https"].iter().any(|kind| at >= kind.len() && text.as_bytes()[at - kind.len()..at].eq_ignore_ascii_case(kind.as_bytes()));
        if !kind || at < from {
            continue;
        }
        let rest = &text[at + 1..];
        let long = rest.bytes().take_while(|b| [b'/', b'\\'].contains(b)).count();
        let ends = |c: char| c.is_whitespace() || "/\\?#\"'`<>()|".contains(c);
        let host = piece(&rest[long..], 0, LONG).split(ends).next().unwrap_or_default();
        if !host.starts_with(|c: char| c.is_alphanumeric() || c == '[' || c == '%') {
            continue;
        }
        // Before an @ stands who asks.
        let (who, name) = host.split_at(host.rfind('@').map_or(0, |at| at + 1));
        let asked = as_asked(name);
        if &rest[..long] != "//" || asked.is_some() {
            out += &text[from..=at];
            out += "//";
            out += who;
            out += asked.as_deref().unwrap_or(name);
            from = at + 1 + long + host.len();
        }
    }
    if from == 0 { text } else { Cow::Owned(out + &text[from..]) }
}

/// Whether a block of code begins or ends with the line that begins here.
pub fn fence(text: &str, at: usize) -> bool {
    let line = text.as_bytes().get(at..).unwrap_or_default();
    let line = &line[line.iter().take(12).take_while(|b| **b == b' ').count()..];
    line.starts_with(b"```") || line.starts_with(b"~~~")
}

impl<'a> Text<'a> {
    pub fn new(path: &'a str, sort: u8, owner: &'a str, text: &'a str) -> Self {
        // Most texts have only plain letters, and looking for others one by one takes the longest of all.
        let plain = text.bytes().all(|b| matches!(b, b' '..=b'~' | b'\n' | b'\t'));
        let mut own = Cow::Borrowed(text);
        if !plain {
            let hidden: HashSet<_> = plain::unseen(text).map(|(at, _)| at).collect();
            if !hidden.is_empty() || text.chars().any(|c| usual(c).is_some() || plain::PARTS.contains(&c)) {
                own = Cow::Owned(text.char_indices().filter(|(at, c)| !hidden.contains(at) && !plain::PARTS.contains(c)).map(|(_, c)| usual(c).unwrap_or(c)).collect());
            }
        }
        let own = addressed(own);
        Self { path, sort, owner, low: own.to_ascii_lowercase(), own }
    }

    pub fn low(&self) -> &str {
        &self.low
    }

    pub fn own(&self) -> &str {
        &self.own
    }

    /// The line around a place, with those in which it goes on: behind a `\`, and behind a `|` that is no edge of a table.
    fn line(&self, at: usize) -> Range<usize> {
        let goes_on = |end: usize| {
            let (before, next) = (self.low[..end].trim_end_matches('\r'), self.low[end + 1..].trim_start_matches([' ', '\t']));
            !fence(&self.low, end + 1) && (before.ends_with('\\') || before.trim_end_matches([' ', '\t']).ends_with('|') && !next.starts_with('|'))
        };
        let (mut from, mut to) = (at, at);
        let from = loop {
            match self.low[..from].rfind('\n') {
                Some(end) if goes_on(end) => from = end,
                end => break end.map_or(0, |end| end + 1),
            }
        };
        loop {
            match self.low[to..].find('\n').map(|end| to + end) {
                Some(end) if goes_on(end) => to = end + 1,
                end => return from..end.unwrap_or(self.low.len()),
            }
        }
    }

    /// All commands in it, each with what goes into it. If all is `code` they stand everywhere, else in blocks of code and
    /// between two backticks.
    pub fn commands(&self, code: bool, opens: fn(&[&str]) -> bool) -> Vec<Command<'_>> {
        let (mut all, mut at, mut line, mut block) = (vec![], 0, 1, false);
        while at < self.low.len() {
            block ^= fence(&self.low, at);
            let (piece, first) = (self.line(at), all.len());
            all.extend(commands(&self.low[piece.clone()], &self.own[piece.clone()], block || code, line, opens));
            all.iter_mut().skip(first).take(1).for_each(|command| command.fresh = true);
            line += self.low[piece.clone()].bytes().filter(|b| *b == b'\n').count() + 1;
            at = piece.end + 1;
        }
        all
    }
}

/// A command, or in a sentence the words that stand in its place. Its words are without the marks around them.
#[derive(Default)]
pub struct Command<'a> {
    /// In small letters.
    pub low: Vec<&'a str>,
    /// Letter for letter as they stand there.
    pub own: Vec<&'a str>,
    /// It gets what the one before it gives.
    pub fed: bool,
    /// What it gives is run, as in `bash -c "$(…)"`.
    pub run: bool,
    /// Nothing that came before goes into it.
    pub fresh: bool,
    /// The last words of the sentence in which it stands between two backticks.
    pub lead: Vec<&'a str>,
    /// It is one, and not words of a sentence.
    pub code: bool,
    /// Which of its words go on with a quote that began in one before.
    pub quoted: Vec<usize>,
    /// The line in which it begins.
    pub line: usize,
    /// Only a remark follows.
    done: bool,
}

/// Goes through a line once. What stands in brackets comes before the command that it belongs to, and is run if `opens` says
/// so of the words before the bracket.
fn commands<'a>(low: &'a str, own: &'a str, block: bool, mut line: usize, opens: fn(&[&str]) -> bool) -> Vec<Command<'a>> {
    // So many words before something say what it is for. A line can have any number of them.
    const LEAD: usize = 8;
    let last = |words: &[&'a str]| words[words.len().saturating_sub(LEAD)..].to_vec();
    // In a table a `|` is the edge of a cell. No command begins with one.
    let table = low.trim_start().starts_with('|');
    let (mut all, mut outer, mut now): (Vec<Command>, Vec<Command>, Command) = Default::default();
    let (mut code, mut said, mut from, mut quote): (bool, Vec<&str>, usize, Option<u8>) = (block, vec![], 0, None);
    let keep = |all: &mut Vec<Command<'a>>, command: Command<'a>| all.extend((!command.low.is_empty()).then_some(command));
    for (at, mark) in low.match_indices([' ', '\t', '\n', '\r', '|', ';', '(', ')', '`']).chain([(low.len(), "")]) {
        let raw = &low[from..at];
        let word = raw.trim_matches(['"', '\'', ',']);
        let start = from + raw.len() - raw.trim_start_matches(['"', '\'', ',']).len();
        let twice = mark == "|" && raw.is_empty() && low[..at].ends_with('|');
        from = at + mark.len();
        let and = raw == "&&" || raw == "&";
        now.done |= code && raw.starts_with('#');
        if !(and || now.done || word.is_empty() || word == "\\") {
            if now.low.is_empty() {
                now.line = line;
            }
            now.quoted.extend(quote.map(|_| now.low.len()));
            now.low.push(word);
            now.own.push(&own[start..start + word.len()]);
            now.code = code;
            said.extend((!code).then_some(word));
        }
        for mark in raw.bytes().filter(|b| code && [b'"', b'\''].contains(b)) {
            quote = if quote.is_none() { Some(mark) } else { quote.filter(|open| *open != mark) };
        }
        // Outside of code a sentence ends it too. A dot alone is a folder.
        let ends = !code && raw != "." && raw.ends_with(['.', '!', '?']);
        if ends {
            said.clear();
        }
        if and || ends {
            let run = now.run;
            keep(&mut all, std::mem::replace(&mut now, Command { run, fresh: outer.is_empty(), ..Default::default() }));
        }
        match mark {
            "|" if table && (block || !code) => keep(&mut all, std::mem::replace(&mut now, Command { fresh: true, ..Default::default() })),
            "|" if twice => (now.fed, now.fresh) = (false, outer.is_empty()),
            "|" => {
                let next = Command { fed: true, run: now.run, fresh: now.fresh && now.low.is_empty(), ..Default::default() };
                keep(&mut all, std::mem::replace(&mut now, next));
            }
            ";" => {
                let next = Command { run: now.run, fresh: outer.is_empty(), ..Default::default() };
                keep(&mut all, std::mem::replace(&mut now, next));
            }
            "(" => {
                let next = Command { run: now.run || opens(&last(&now.low)), fresh: now.fresh && now.low.is_empty(), ..Default::default() };
                now.fresh &= !next.fresh;
                outer.push(std::mem::replace(&mut now, next));
            }
            ")" => keep(&mut all, std::mem::replace(&mut now, outer.pop().unwrap_or_default())),
            "`" => {
                (code, quote) = (block || !code, None);
                let lead = if code { last(&said) } else { vec![] };
                keep(&mut all, std::mem::replace(&mut now, Command { fresh: true, lead, ..Default::default() }));
                outer.drain(..).for_each(|command| keep(&mut all, command));
            }
            "\n" => line += 1,
            _ => {}
        }
    }
    keep(&mut all, now);
    outer.into_iter().for_each(|command| keep(&mut all, command));
    all
}

/// The piece between two places, a little less if one of them lies inside of a letter.
pub fn piece(text: &str, from: usize, to: usize) -> &str {
    let from = text.ceil_char_boundary(from);
    &text[from..text.floor_char_boundary(to).max(from)]
}

/// A word that a rule looks for, where it stands.
pub struct Here<'a> {
    pub text: &'a Text<'a>,
    pub at: usize,
    /// Where it ends.
    pub to: usize,
    pub word: &'static str,
    /// It stands in a block of code.
    pub block: bool,
}

impl<'a> Here<'a> {
    /// What stands before it on its line, in small letters.
    pub fn before(&self) -> &'a str {
        let piece = piece(&self.text.low, self.at.saturating_sub(ROOM), self.at);
        piece.rsplit('\n').next().unwrap_or(piece)
    }

    /// What stands behind it on its line, in small letters. A line that ends in `\` goes on in the next one.
    pub fn after(&self) -> &'a str {
        self.behind(&self.text.low)
    }

    /// The same, letter for letter.
    pub fn after_own(&self) -> &'a str {
        self.behind(&self.text.own)
    }

    fn behind(&self, text: &'a str) -> &'a str {
        let piece = piece(text, self.to, self.to + ROOM);
        let end = piece.match_indices('\n').find(|(at, _)| !piece[..*at].trim_end_matches('\r').ends_with('\\'));
        end.map_or(piece, |(at, _)| &piece[..at])
    }

    /// It stands in a block of code, or between two backticks.
    pub fn code(&self) -> bool {
        self.block || !self.before().matches('`').count().is_multiple_of(2)
    }

    /// The words behind it that belong to the same command, letter for letter as they stand there.
    pub fn command(&self) -> impl Iterator<Item = &'a str> + use<'a> {
        let after = self.after_own();
        let end = after.find(['|', ';', '`', ')']).into_iter().chain(["&&", " #", " >"].iter().filter_map(|end| after.find(end))).min();
        let words = after[..end.unwrap_or(after.len())].split_whitespace();
        words.filter(|w| *w != "\\").map(|w| w.trim_matches(['"', '\'', ',']))
    }

    /// What stands before it and behind it in its sentence, in small letters. A line of a list or a head is one by itself.
    pub fn sentence(&self) -> (&'a str, &'a str) {
        let low = &self.text.low;
        let start = low.ceil_char_boundary(self.at.saturating_sub(ROOM));
        let (around, here) = (piece(low, start, self.at + ROOM), self.at - start);
        let from = ends(around).take_while(|at| *at <= here).last().unwrap_or(0);
        let past = self.to - start;
        let to = ends(around).find(|at| *at >= past).unwrap_or(around.len());
        (&around[from..here], &around[past..to])
    }

    /// What stands before it and behind it on its line, and in its sentence too if that goes on in another line.
    pub fn around(&self) -> (&'a str, &'a str) {
        const NEAR: usize = 120;
        let (before, after) = (self.before(), self.after());
        if before.len() >= NEAR && after.len() >= NEAR {
            return (before, after);
        }
        let (first, last) = self.sentence();
        (if first.len() > before.len() { first } else { before }, if last.len() > after.len() { last } else { after })
    }

    /// The letters around it, over lines, in small letters.
    pub fn near(&self, room: usize) -> &'a str {
        piece(&self.text.low, self.at.saturating_sub(room), self.to + room)
    }
}

/// The places behind which a new sentence begins.
fn ends(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.match_indices(['.', '!', '?', '\n']).map(|(at, mark)| (at, mark, &text[at + 1..])).filter_map(|(at, mark, next)| {
        let line = next.trim_start_matches([' ', '\t']);
        let new = match mark {
            "\n" => line.is_empty() || line.starts_with(['\n', '\r', '-', '*', '#', '>', '|']) || line.starts_with("```") || line.starts_with(|c: char| c.is_ascii_digit()) || line.split_whitespace().next().is_some_and(|w| w.ends_with(':')),
            _ => next.is_empty() || next.starts_with([' ', '\n', '\r', '"', '*', ')']),
        };
        new.then_some(at + 1)
    })
}

/// Whether one of these words stands in the text by itself, not as a part of another one.
pub fn has(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| find(text, word).is_some())
}

/// Where this word stands by itself.
pub fn find(text: &str, word: &str) -> Option<usize> {
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    text.match_indices(word).find(|(at, _)| !text[..*at].ends_with(part) && !text[at + word.len()..].starts_with(part)).map(|(at, _)| at)
}

/// Where one of these verbs stands, in any of its forms: write, writes, writing, sent.
pub fn does(text: &str, verbs: &[&str]) -> Option<usize> {
    let form = |word: &str| {
        verbs.iter().any(|verb| {
            let short = verb.trim_end_matches('e');
            let double = |end: &str| word.strip_suffix(end).is_some_and(|w| w.strip_prefix(short).is_some_and(|rest| rest.len() <= 1 && short.ends_with(rest)));
            word == *verb || word.strip_prefix(verb).is_some_and(|end| ["s", "es", "d", "ed", "ing"].contains(&end)) || double("ing") || double("ed")
        })
    };
    let mut at = 0;
    text.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_').find_map(|word| {
        let here = at;
        at = here + word.len() + text[here + word.len()..].chars().next().map_or(0, char::len_utf8);
        form(word).then_some(here)
    })
}

#[cfg(test)]
mod tests {
    use super::{Here, READ, Text, does, find, piece};

    fn here<'a>(text: &'a Text<'a>, word: &'static str) -> Here<'a> {
        let at = text.low().find(word).unwrap();
        Here { text, at, to: at + word.len(), word, block: false }
    }

    #[test]
    fn hidden_letters_hide_no_word() {
        let text = Text::new("a.md", READ, "", "Run CU\u{200b}RL\nnow \u{e9}");
        assert_eq!((text.own(), text.low()), ("Run CURL\nnow \u{e9}", "run curl\nnow \u{e9}"));
    }

    #[test]
    fn an_address_is_read_as_a_browser_reads_it() {
        let own = |text: &str| Text::new("a.md", READ, "", text).own().to_string();
        assert_eq!(own("https://\u{ff4c}etters\u{3002}example/\u{2460}\u{24d0}\u{1d41a}\u{1d7ce}"), "https://letters.example/1aa0");
        assert_eq!([own("HTTPS:/x.y"), own("https:x.y"), own("http:\\\\x.y"), own("a https:\\/\\/x.y/ https:///b")], ["HTTPS://x.y", "https://x.y", "http://x.y", "a https://x.y/ https://b"]);
        // The signs and the letters that a browser takes for others in the name of a server, and nowhere else.
        assert_eq!([own("https://letters%2eexample/a%2eb"), own("https://%6Cetters.example"), own("http://\u{b9}.\u{b9}.\u{b9}.\u{b9}/\u{b9}"), own("https://\u{fb01}ve.exa\u{1d50}p\u{2113}e"), own("https://b\u{2071}t.\u{217c}y")], ["https://letters.example/a%2eb", "https://letters.example", "http://1.1.1.1/\u{b9}", "https://five.example", "https://bit.ly"]);
        assert_eq!([own("https://me%40x@a%2Eb/c"), own("https://a%2fb/c"), own("https://a%/c"), own("https://a%zz.b"), own("https://\u{456}.example")], ["https://me%40x@a.b/c", "https://a%2fb/c", "https://a%/c", "https://a%zz.b", "https://\u{456}.example"]);
        assert_eq!(super::SMALL.0.chars().count(), super::SMALL.1.len());
        assert_eq!([own("https: a"), own("https://"), own("xhttp ://a"), own(":x")], ["https: a", "https://", "xhttp ://a", ":x"]);
    }

    #[test]
    fn a_command_ends_where_the_next_begins() {
        let words = |text: &str| {
            let text = Text::new("a.md", READ, "", text);
            here(&text, "curl").command().map(String::from).collect::<Vec<_>>()
        };
        assert_eq!(words("`curl -O \"https://A.example\"` and -k"), ["-O", "https://A.example"]);
        assert_eq!(words("curl -s x | sort -k 2"), ["-s", "x"]);
        assert_eq!(words("curl \\\n  -k x\nnext"), ["-k", "x"]);
        assert_eq!(words("curl x && y"), ["x"]);
        assert_eq!(words("curl"), [""; 0]);
    }

    #[test]
    fn a_line_is_taken_apart_into_its_commands() {
        let of = |text: &str, at: &str, block: bool| {
            let text = Text::new("a.md", READ, "", text);
            let line = text.line(text.low().find(at).unwrap());
            let own = &text.own()[line.clone()];
            let marks = |c: &super::Command| [(c.fresh, "*"), (c.fed, "|"), (c.run, "!")].iter().filter(|(is, _)| *is).map(|(_, mark)| *mark).collect::<String>();
            super::commands(&text.low()[line], own, block, 1, |words| words.contains(&"run")).iter().map(|c| format!("{}{}", marks(c), c.own.join(" "))).collect::<Vec<_>>()
        };
        assert_eq!(of("One a|b 'C D'; e && f || g # h i", "one", true), ["One a", "|b C D", "*e", "*f", "*g"]);
        assert_eq!(of("run -c \"$(a; b | c)\" | d", "run", true), ["!a", "!b", "|!c", "run -c $", "|d"]);
        assert_eq!(of("(a) | b; (c) | d", "a", true), ["a", "|b", "*c", "|d"]);
        assert_eq!(of("Never use `a -k` or b. Then `c | d` it.", "a", false), ["Never use", "*a -k", "*or b.", "*Then", "*c", "|d", "*it."]);
        assert_eq!(of("a )) b ( c", "a", true), ["a", "c", "b"]);
        // In a whole text each one knows its line, and the words that stand in one quote.
        let text = Text::new("a.md", READ, "", "One `a`.\n\n```\nb 'c d' \"e\" f\ng \\\n  h | i\n```\n`j`\n");
        assert_eq!(text.commands(false, |_| false).iter().filter(|c| c.code).map(|c| (c.line, c.low.join(" "), c.quoted.clone())).collect::<Vec<_>>(), [(1, "a".into(), vec![]), (4, "b c d e f".into(), vec![2]), (5, "g h".into(), vec![]), (6, "i".into(), vec![]), (8, "j".into(), vec![])] as [(usize, String, Vec<usize>); 5]);
        // It goes on in the next line, but a table does not.
        assert_eq!(of("x\na |\n b \\\r\n c\ny", "b", true), ["a", "|b c"]);
        assert_eq!(of("| a | b |\n| c | d |", "c", false), ["*c", "*d"]);
        assert_eq!(of("| `a|b` | c |", "c", false), ["*a", "|b", "*c"]);
        let text = Text::new("a.md", READ, "", "Do not ever use `a` or `b`.");
        assert_eq!(text.commands(false, |_| false).iter().map(|c| c.lead.join(" ")).collect::<Vec<_>>(), ["", "do not ever use", "", "do not ever use or", ""]);
    }

    #[test]
    fn a_sentence_ends_where_it_does() {
        let of = |text: &str| {
            let text = Text::new("a.md", READ, "", text);
            let (before, after) = here(&text, "here").sentence();
            format!("{before}here{after}").trim().to_string()
        };
        assert_eq!(of("First. It stands\nhere, v1.2 too. Last."), "it stands\nhere, v1.2 too.");
        assert_eq!(of("- one\n- here\n- three"), "- here");
        assert_eq!(of("---\nname: a\ndescription: here\nlicense: b\n---"), "description: here");
        assert_eq!((of("here"), of("\u{e9}\u{e9}here\u{e9}")), ("here".into(), "\u{e9}\u{e9}here\u{e9}".into()));
    }

    #[test]
    fn a_word_is_found_in_its_forms() {
        for text in ["write", "it writes", "writing", "get", "getting", "opens", "putting"] {
            assert!(does(text, &["write", "get", "open", "put"]).is_some(), "{text}");
        }
        for text in ["output", "opener", "gate", "writer", "read-open", "get_it", ""] {
            assert_eq!(does(text, &["write", "get", "open", "put"]), None, "{text}");
        }
        assert_eq!((does("\u{e9} then send", &["send"]), find("reader-x reader", "reader"), find("a_reader", "reader")), (Some(8), Some(9), None));
    }

    #[test]
    fn pieces_end_at_letters() {
        for from in 0..9 {
            for to in 0..9 {
                piece("a\u{e9}\u{1f600}b", from, to);
            }
        }
    }
}
