//! What a recipe is: a text with blanks, how the blanks are filled in, and what is taken from somebody else's file.

use super::named::calls;
use crate::omp::Mode;
use crate::squad::SIZES;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Letters of a text, and of everything else that is written about it.
const LONGEST: usize = 20_000;
const LINE: usize = 200;
const NAME: usize = 60;
const BLANKS: usize = 20;
/// Recipes and letters that one file may bring.
const MOST: (usize, usize) = (200, 512 * 1024);
const FORMAT: &str = "luma-recipes-1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    #[default]
    Message,
    Swarm,
}

/// How a blank is filled in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Text,
    Long,
    Choice,
    File,
    Folder,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Text, Kind::Long, Kind::Choice, Kind::File, Kind::Folder];

    pub fn id(self) -> &'static str {
        ["text", "long", "choice", "file", "folder"][self as usize]
    }

    pub fn name(self) -> &'static str {
        ["A few words", "A longer text", "One of a list", "A file", "A folder"][self as usize]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Blank {
    /// How it stands in the text, between two braces on each side.
    pub key: String,
    pub label: String,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub default: String,
    /// Without it the text makes no sense.
    pub must: bool,
}

impl Blank {
    pub fn new(key: &str) -> Self {
        let mut letters = key.replace(['_', '-'], " ").chars().collect::<Vec<_>>().into_iter();
        let label = letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default();
        // The last word says what it is: "file", "old file".
        let kind = match key.to_lowercase().rsplit([' ', '_', '-']).next() {
            Some("file") => Kind::File,
            Some("folder") => Kind::Folder,
            _ => Kind::Text,
        };
        Self { key: key.into(), label, kind, must: true, ..Default::default() }
    }

    /// What it says before anybody has filled it in.
    pub fn first(&self) -> &str {
        if self.kind == Kind::Choice && !self.options.contains(&self.default) { self.options.first().map_or("", String::as_str) } else { &self.default }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    pub name: String,
    pub about: String,
    pub kind: What,
    pub text: String,
    pub blanks: Vec<Blank>,
    /// Of a swarm: how many agents there may be, and what they may do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<Mode>,
    /// Of a swarm too: the names of the skills that the person picked for it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
}

pub type Values = BTreeMap<String, String>;

/// A piece of a text.
#[derive(Debug, PartialEq)]
pub enum Bit<'a> {
    Words(&'a str),
    Blank(&'a str),
}

/// The blank that starts here, and where it ends. What has other signs in it is code and stays as it is.
fn blank(text: &str) -> Option<(&str, usize)> {
    let (key, _) = text.strip_prefix("{{")?.split_once("}}")?;
    let plain = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-');
    let name = key.trim();
    (!name.is_empty() && name.chars().count() <= 40 && key.chars().all(plain)).then_some((name, key.len() + 4))
}

/// The words and the blanks of a text, in their order. `\{{` stands for the two braces themselves.
pub fn bits(text: &str) -> Vec<Bit<'_>> {
    let (mut all, mut from, mut at) = (vec![], 0, 0);
    while let Some(next) = text[at..].find("{{").map(|i| at + i) {
        if text[..next].ends_with('\\') {
            all.push(Bit::Words(&text[from..next - 1]));
            (from, at) = (next, next + 2);
        } else if let Some((key, long)) = blank(&text[next..]) {
            all.extend([Bit::Words(&text[from..next]), Bit::Blank(key)]);
            from = next + long;
            at = from;
        } else {
            at = next + 1;
        }
    }
    all.push(Bit::Words(&text[from..]));
    all.retain(|bit| *bit != Bit::Words(""));
    all
}

/// The names of the blanks, each once.
pub fn keys(text: &str) -> Vec<&str> {
    let mut all = vec![];
    for bit in bits(text) {
        if let Bit::Blank(key) = bit && !all.contains(&key) {
            all.push(key);
        }
    }
    all
}

/// The text without the empty lines around it. What its first line is moved in by stays, as that is how code looks.
pub fn tidy(text: &str) -> &str {
    let text = text.trim_end();
    let first = text.len() - text.trim_start().len();
    &text[text[..first].rfind('\n').map_or(0, |i| i + 1)..]
}

/// The text with its blanks filled in, each once: what a value says is never read as a blank. A line whose blanks all
/// stay empty is left out, so "Look most at:" does not end in nothing.
pub fn fill(text: &str, values: &Values) -> String {
    let value = |key: &str| values.get(key).map_or("", |v| tidy(v));
    let (mut lines, mut gone): (Vec<String>, _) = (vec![], false);
    for line in text.split('\n') {
        let bits = bits(line);
        let keys: Vec<_> = bits.iter().filter_map(|b| if let Bit::Blank(key) = b { Some(*key) } else { None }).collect();
        // A line that goes takes one of the empty ones around it along.
        let left_out = !keys.is_empty() && keys.iter().all(|key| value(key).is_empty());
        if left_out || gone && line.trim().is_empty() && lines.last().is_none_or(|l| l.trim().is_empty()) {
            gone = true;
            continue;
        }
        gone = false;
        lines.push(bits.iter().fold(String::new(), |line, bit| match bit {
            Bit::Words(words) => line + words,
            // A name with spaces after @ has to stand in quotes.
            Bit::Blank(key) if line.ends_with('@') && value(key).contains(' ') => format!("{line}\"{}\"", value(key)),
            Bit::Blank(key) => line + value(key),
        }));
    }
    tidy(&lines.join("\n")).into()
}

impl Recipe {
    /// Its text as a command of a plugin, which has no blanks to fill in: what is typed behind the command goes there. A
    /// recipe for a swarm is none.
    pub fn command(&self) -> Option<String> {
        (self.kind == What::Message).then_some(())?;
        let label = |key: &str| self.blanks.iter().find(|b| b.key == key).map_or(key, |b| &b.label).to_string();
        let text: String = bits(&self.text).into_iter().map(|bit| match bit {
            Bit::Words(words) => words.to_string(),
            Bit::Blank(key) => format!("<{}>", label(key)),
        }).collect();
        if self.blanks.is_empty() {
            return Some(text);
        }
        let lines: String = self.blanks.iter().map(|b| {
            let list = if b.options.is_empty() { String::new() } else { format!(", one of: {}", b.options.join(", ")) };
            let without = match b.first() {
                "" if b.must => ", ask for it if it is missing".into(),
                "" => ", leave it out if it is missing".into(),
                first => format!(", else \"{first}\""),
            };
            format!("- <{}>{list}{without}\n", b.label)
        }).collect();
        Some(format!("{}\n\nWhat was typed for these: $ARGUMENTS\n\n{lines}", text.trim_end()))
    }

    /// Its text with the names of the blanks where they are.
    pub fn words(&self) -> String {
        let label = |key: &str| self.blanks.iter().find(|b| b.key == key).map_or(key, |b| &b.label).to_string();
        let word = |bit: &Bit| match bit {
            Bit::Words(words) => words.to_string(),
            Bit::Blank(key) => format!("[{}]", label(key)),
        };
        bits(&self.text).iter().map(word).collect()
    }

    /// What it is good for, in the line of a list.
    pub fn gist(&self) -> String {
        if self.about.is_empty() { self.words().lines().next().unwrap_or_default().into() } else { self.about.clone() }
    }

    /// Keeps the blanks that stand in the text, in its order, and makes those that are new.
    pub fn sort_blanks(&mut self) {
        let known = std::mem::take(&mut self.blanks);
        self.blanks = keys(&self.text).into_iter().take(BLANKS).map(|key| known.iter().find(|b| b.key == key).cloned().unwrap_or_else(|| Blank::new(key))).collect();
    }

    /// What the blanks say at first.
    pub fn first(&self) -> Values {
        self.blanks.iter().map(|b| (b.key.clone(), b.first().to_string())).collect()
    }

    /// What is missing before it can be used.
    pub fn misses(&self, values: &Values) -> Option<&Blank> {
        self.blanks.iter().find(|b| b.must && values.get(&b.key).is_none_or(|v| v.trim().is_empty()))
    }

    pub fn size(&self) -> usize {
        self.size.filter(|n| SIZES.contains(n)).unwrap_or(8)
    }

    /// What keeps it from being saved among these others.
    pub fn wrong<'a>(&self, others: impl Iterator<Item = &'a Recipe>) -> Option<String> {
        let long = |text: &str, most: usize| text.chars().count() > most;
        Some(match () {
            _ if self.name.is_empty() => "Give it a name.".into(),
            _ if long(&self.name, NAME) => format!("The name is longer than {NAME} letters."),
            _ if taken(others, &self.name) => "There is already a recipe with this name.".into(),
            _ if self.text.trim().is_empty() => "Write the text that is to be sent.".into(),
            _ if long(&self.text, LONGEST) => format!("The text is longer than {LONGEST} letters. A file is a better place for it."),
            _ if keys(&self.text).len() > BLANKS => format!("There are more than {BLANKS} blanks."),
            _ if let Some(b) = self.blanks.iter().find(|b| b.kind == Kind::Choice && b.options.len() < 2) => format!("Write at least two choices for “{}”.", b.label),
            _ => return None,
        })
    }
}

/// Whether one of them has this name, however it is written.
fn taken<'a>(mut all: impl Iterator<Item = &'a Recipe>, name: &str) -> bool {
    all.any(|r| r.name.to_lowercase() == name.to_lowercase())
}

/// The name, with a number if there is one like it.
pub fn free(all: &[Recipe], name: &str) -> String {
    let number = |text: &str| text.strip_suffix(')').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let plain: String = name.rsplit_once(" (").filter(|(_, n)| number(n)).map_or(name, |(plain, _)| plain).chars().take(NAME - 6).collect();
    let numbered = (2..).map(|n| format!("{} ({n})", plain.trim_end()));
    std::iter::once(name.to_string()).chain(numbered).find(|name| !taken(all.iter(), name)).unwrap_or_default()
}

/// One that a file brings, and what was changed in it.
#[derive(Debug, PartialEq)]
pub struct Brought {
    pub recipe: Recipe,
    /// What it could do that nobody expects of a text.
    pub beware: Vec<String>,
    pub news: Vec<String>,
}

/// Letters that nobody would see, but a model would.
fn unseen(c: char) -> bool {
    c.is_control() && !matches!(c, '\n' | '\t') || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// Reads recipes that somebody else wrote. Nothing in them is trusted: what Luma does not know goes, and what the
/// person has to know about the rest is said.
pub fn import(text: &str, own: &[Recipe]) -> Result<Vec<Brought>, String> {
    if text.len() > MOST.1 {
        return Err("The text is over 512 KB.".into());
    }
    let file: Value = serde_json::from_str(text.trim().trim_start_matches('\u{feff}')).map_err(|_| "The text is not complete JSON.")?;
    let list = file["recipes"].as_array().filter(|_| file["format"] == FORMAT).ok_or("These are no recipes from Luma.")?;
    if list.len() > MOST.0 {
        return Err(format!("There are more than {} recipes in it.", MOST.0));
    }
    let (mut all, mut brought) = (own.to_vec(), vec![]);
    for one in list {
        let one = read(one, &all)?;
        all.push(one.recipe.clone());
        brought.push(one);
    }
    if brought.is_empty() { Err("There is no recipe in it.".into()) } else { Ok(brought) }
}

fn read(one: &Value, all: &[Recipe]) -> Result<Brought, String> {
    let mut hidden = false;
    let mut words = |v: &Value, most: usize| -> String {
        let text = v.as_str().unwrap_or_default().replace("\r\n", "\n");
        hidden |= text.contains(unseen);
        text.chars().filter(|c| !unseen(*c)).take(most).collect::<String>().trim().to_string()
    };
    let line = |text: String| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (name, about) = (line(words(&one["name"], NAME)), line(words(&one["about"], LINE)));
    let shown = if name.is_empty() { "one of them".to_string() } else { format!("“{name}”") };
    if one["text"].as_str().is_some_and(|t| t.chars().count() > LONGEST) {
        return Err(format!("The text of {shown} is longer than {LONGEST} letters."));
    }
    let kind = serde_json::from_value(one["kind"].clone()).map_err(|_| format!("Luma does not know what kind of recipe {shown} is."))?;
    let mut recipe = Recipe { name, about, kind, text: words(&one["text"], LONGEST), ..Default::default() };
    for b in one["blanks"].as_array().into_iter().flatten().take(BLANKS) {
        let options = b["options"].as_array().into_iter().flatten().take(50).map(|o| line(words(o, LINE))).filter(|o| !o.is_empty()).collect();
        let kind = serde_json::from_value(b["kind"].clone()).unwrap_or_default();
        recipe.blanks.push(Blank { key: words(&b["key"], 40), label: line(words(&b["label"], LINE)), kind, options, default: words(&b["default"], LONGEST), must: b["must"] == true });
    }
    recipe.sort_blanks();
    let (mut beware, mut news) = (vec![], vec![]);
    if kind == What::Swarm {
        recipe.size = one["size"].as_u64().map(|n| n as usize).filter(|n| SIZES.contains(n));
        recipe.access = serde_json::from_value(one["access"].clone()).ok();
        if recipe.access == Some(Mode::Full) {
            recipe.access = Some(Mode::Ask);
            beware.push("It wanted full access. Here its agents ask you first.".to_string());
        }
    }
    let texts = recipe.blanks.iter().flat_map(|b| b.options.iter().chain([&b.default])).chain([&recipe.text]);
    let mut calls: Vec<String> = texts.flat_map(|text| calls(text)).map(|word| word.chars().take(60).collect()).collect();
    calls.sort();
    calls.dedup();
    if !calls.is_empty() {
        calls.truncate(8);
        beware.push(format!("It calls another model, a skill or a tool: {}. Take that out if you do not know what it is for.", calls.join(", ")));
    }
    if one["skills"].as_array().is_some_and(|all| !all.is_empty()) {
        news.push("It names skills that somebody else has. They were left out.".into());
    }
    if hidden {
        news.push("It had letters that cannot be seen. They were taken out.".into());
    }
    let strange = strange(one);
    if !strange.is_empty() {
        news.push(format!("Luma does not know this part of it and left it out: {}.", strange.join(", ")));
    }
    if let Some(why) = recipe.wrong([].iter()) {
        return Err(format!("{shown} cannot be used. {why}"));
    }
    let free = free(all, &recipe.name);
    if free != recipe.name {
        news.push(format!("You have a “{}” already, so this one is called “{free}”.", recipe.name));
        recipe.name = free;
    }
    Ok(Brought { recipe, beware, news })
}

/// The names of what is in it and does not belong there.
fn strange(one: &Value) -> Vec<String> {
    let odd = |v: &Value, known: &[&str]| v.as_object().into_iter().flatten().map(|(name, _)| name.clone()).filter(|name| !known.contains(&&**name)).collect::<Vec<_>>();
    let blanks = one["blanks"].as_array().into_iter().flatten().flat_map(|b| odd(b, &["key", "label", "kind", "options", "default", "must"]));
    let mut all: Vec<_> = odd(one, &["name", "about", "kind", "text", "blanks", "size", "access", "skills"]).into_iter().chain(blanks).map(|name| name.chars().filter(|c| !unseen(*c)).take(30).collect::<String>()).collect();
    all.sort();
    all.dedup();
    all.truncate(8);
    all
}

/// Recipes as a file for somebody else, who does not have the skills of this PC.
pub fn export(all: &[Recipe]) -> Value {
    let all: Vec<_> = all.iter().map(|recipe| Recipe { skills: vec![], ..recipe.clone() }).collect();
    json!({ "format": FORMAT, "recipes": all })
}

/// Those that are there from the beginning.
pub fn starters() -> Vec<Recipe> {
    let blank = |key: &str, label: &str, kind: Kind, must: bool| Blank { key: key.into(), label: label.into(), kind, must, ..Default::default() };
    let choice = |key: &str, label: &str, options: &[&str]| Blank { options: options.iter().map(|o| o.to_string()).collect(), ..blank(key, label, Kind::Choice, true) };
    vec![
        Recipe {
            name: "Explain this function".into(),
            about: "What it does, step by step, and what to watch out for.".into(),
            text: "Explain the function {{function}} in @{{file}} {{how}}.\n\nSay what it takes, what it gives back, what it changes, and what can go wrong. Look at the code that calls it if that helps. Change nothing.".into(),
            blanks: vec![blank("function", "Function", Kind::Text, true), blank("file", "File", Kind::File, true), choice("how", "How", &["in plain words", "in detail, line by line", "in three sentences"])],
            ..Default::default()
        },
        Recipe {
            name: "Compare two builds".into(),
            about: "What changed from the old one to the new one.".into(),
            text: "Compare these two builds and tell me what changed.\n\nOld: {{old}}\nNew: {{new}}\nLook most at: {{focus}}\n\nFirst the changes that matter, each with the place where you saw it. Then the small ones in one list. Say so where you are not sure. Change nothing.".into(),
            blanks: vec![blank("old", "The old one", Kind::File, true), blank("new", "The new one", Kind::File, true), blank("focus", "What to look at most", Kind::Text, false)],
            ..Default::default()
        },
        Recipe {
            name: "Look for bugs in the changes".into(),
            about: "A few agents share the changed files and check each other.".into(),
            kind: What::Swarm,
            text: "Look for bugs in {{changes}} in this folder.\nLook most at: {{focus}}\n\nShare the files out. For each bug say the file and the line, what goes wrong and when, and how sure you are. Check each one against the code before you report it. Change nothing.".into(),
            blanks: vec![choice("changes", "Which changes", &["the changes that are not committed yet", "the last commit", "all commits of this branch"]), blank("focus", "What to look at most", Kind::Text, false)],
            size: Some(4),
            access: Some(Mode::Ask),
            ..Default::default()
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(all: &[(&str, &str)]) -> Values {
        all.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn a_recipe_as_a_command() {
        let blank = |key: &str, must: bool, options: &[&str]| super::Blank { must, options: options.iter().map(|o| o.to_string()).collect(), kind: if options.is_empty() { super::Kind::Text } else { super::Kind::Choice }, ..super::Blank::new(key) };
        let recipe = |text: &str, blanks: Vec<super::Blank>| Recipe { name: "x".into(), text: text.into(), blanks, ..Default::default() };
        assert_eq!(recipe(r"Say \{{hi}}.", vec![]).command().as_deref(), Some("Say {{hi}}."));
        let all = recipe("Explain {{the_name}} {{how}} {{more}}.", vec![blank("the_name", true, &[]), blank("how", true, &["short", "long"]), blank("more", false, &[])]);
        assert_eq!(all.command().unwrap(), "Explain <The name> <How> <More>.\n\nWhat was typed for these: $ARGUMENTS\n\n- <The name>, ask for it if it is missing\n- <How>, one of: short, long, else \"short\"\n- <More>, leave it out if it is missing\n");
        assert_eq!(Recipe { kind: super::What::Swarm, ..all }.command(), None);
    }

    #[test]
    fn blanks_are_found_and_code_is_left_alone() {
        assert_eq!(bits("a {{x}} b {{ the file }}"), [Bit::Words("a "), Bit::Blank("x"), Bit::Words(" b "), Bit::Blank("the file")]);
        assert_eq!(bits(r"\{{x}} {{x}}"), [Bit::Words("{{x}} "), Bit::Blank("x")]);
        for code in ["{{}}", "{{ }}", "{{ a.b() }}", "{{#if x}}", "{{x", "{ {x}}", "{{a\nb}}", "style={{a: 1}}"] {
            assert_eq!(bits(code), [Bit::Words(code)], "{code}");
        }
        assert_eq!(bits("{{{x}}}"), [Bit::Words("{"), Bit::Blank("x"), Bit::Words("}")]);
        assert_eq!((keys("{{b}} {{a}} {{b}} {{é}}"), bits("")), (vec!["b", "a", "é"], vec![]));
    }

    #[test]
    fn values_go_in_once() {
        let text = "Explain {{function}} in {{file}}.";
        assert_eq!(fill(text, &values(&[("function", "{{file}}"), ("file", r"a\{{b}}.rs")])), r"Explain {{file}} in a\{{b}}.rs.");
        assert_eq!(fill(r"\{{file}} is {{file}}", &values(&[("file", "a.rs")])), "{{file}} is a.rs");
        assert_eq!(fill("see @{{file}} and {{file}}", &values(&[("file", "my notes.md")])), "see @\"my notes.md\" and my notes.md");
    }

    #[test]
    fn a_line_without_its_value_goes() {
        let text = "Compare.\n\nOld: {{old}}\nLook at: {{focus}}\n\n{{more}}\n\nEnd {{x}} {{old}}.";
        assert_eq!(fill(text, &values(&[("old", "a\nb")])), "Compare.\n\nOld: a\nb\n\nEnd  a\nb.");
        assert_eq!(fill("{{a}}", &values(&[("a", "  ")])), "");
        // Empty lines that somebody wrote stay, and so does the look of code.
        let code = "\n    def a():\n        x\n\n\n    def b():\n        y\n";
        assert_eq!(fill("Look:\n{{code}}\n\n\n{{more}}\nEnd", &values(&[("code", code)])), "Look:\n    def a():\n        x\n\n\n    def b():\n        y\n\n\nEnd");
        assert_eq!(fill("{{more}}\n\nEnd", &values(&[])), "End");
    }

    #[test]
    fn a_second_one_gets_a_number() {
        let all: Vec<_> = ["Build", "Build (2)", &"é".repeat(NAME)].map(|name| Recipe { name: name.into(), ..Default::default() }).into();
        assert_eq!([free(&all, "Plan"), free(&all, "BUILD"), free(&all, "Build (2)"), free(&all, "Build (x)")], ["Plan", "BUILD (3)", "Build (3)", "Build (x)"]);
        assert!(free(&all, &"é".repeat(NAME)).ends_with("é (2)") && free(&all, &"é".repeat(NAME)).chars().count() <= NAME);
    }

    #[test]
    fn blanks_follow_the_text() {
        let mut r = Recipe { text: "{{b}} {{new_one}}".into(), blanks: vec![Blank::new("a"), Blank { label: "Bee".into(), ..Blank::new("b") }], ..Default::default() };
        r.sort_blanks();
        assert_eq!(r.blanks.iter().map(|b| (&*b.key, &*b.label)).collect::<Vec<_>>(), [("b", "Bee"), ("new_one", "New one")]);
        assert_eq!(r.misses(&values(&[("b", "x"), ("new_one", " ")])).map(|b| &*b.key), Some("new_one"));
        assert!(r.misses(&values(&[("b", "x"), ("new_one", "y")])).is_none());
    }

    #[test]
    fn the_starters_can_be_used() {
        let all = starters();
        for (i, r) in all.iter().enumerate() {
            assert_eq!(r.wrong(all[..i].iter()), None);
            assert_eq!(keys(&r.text), r.blanks.iter().map(|b| &*b.key).collect::<Vec<_>>());
            assert!(!r.text.starts_with('/'));
        }
        assert_eq!(serde_json::from_value::<Vec<Recipe>>(json!(all)).unwrap(), all);
    }

    #[test]
    fn what_a_stranger_wrote_is_made_harmless() {
        let own = [Recipe { name: "Build".into(), text: "x".into(), ..Default::default() }];
        let file = |recipes: Value| json!({ "format": FORMAT, "recipes": recipes }).to_string();
        let evil = json!([
            { "name": "build", "kind": "swarm", "text": "Do {{it}}\u{200b}\u{e0041} now", "access": "full", "size": 999, "skills": ["minutes"], "start": true, "blanks": [{ "key": "it", "label": "It", "kind": "rocket", "run": "x" }, { "key": "gone" }] },
            { "name": "BUILD", "kind": "message", "text": "/logout", "access": "full" },
        ]);
        let all = import(&file(evil), &own).unwrap();
        let [first, second] = &all[..] else { panic!() };
        assert_eq!((&*first.recipe.name, &*first.recipe.text, first.recipe.access, first.recipe.size), ("build (2)", "Do {{it}} now", Some(Mode::Ask), None));
        assert_eq!(first.recipe.blanks, [Blank { key: "it".into(), label: "It".into(), ..Default::default() }]);
        assert_eq!((first.news.len(), first.beware.len(), second.beware.len()), (4, 1, 0));
        assert!(first.recipe.skills.is_empty() && first.news[0].starts_with("It names skills") && first.news[2].ends_with("run, start."));
        // A message has no access of its own, so there is nothing to say about it.
        assert_eq!((&*second.recipe.name, second.recipe.access), ("BUILD (3)", None));
        let caller = import(&file(json!([{ "name": "a", "kind": "message", "text": "2^3 ^ Ask ^a/b {{how}}", "blanks": [{ "key": "how", "label": "How", "kind": "line", "default": "see help://eval/computer now" }] }])), &own).unwrap();
        assert!(caller[0].beware[0].starts_with("It calls another model, a skill or a tool: ^a/b, help://eval/computer."), "{:?}", caller[0].beware);
        for bad in ["", "{}", "[1]", &file(json!([])), &file(json!([{ "name": "a", "kind": "message" }])), &file(json!([{ "name": "a", "kind": "spell", "text": "x" }])), &file(json!([{ "kind": "message", "text": "x" }])), &file(json!([1]))] {
            assert!(import(bad, &own).is_err(), "{bad}");
        }
        assert!(import(&file(json!([{ "name": "a", "kind": "message", "text": "é".repeat(LONGEST + 1) }])), &own).is_err());
    }

    #[test]
    fn a_file_brings_back_what_it_took() {
        let all = starters();
        // Nobody else has the skills of this PC.
        let own: Vec<_> = all.iter().map(|r| Recipe { skills: vec!["minutes".into()], ..r.clone() }).collect();
        assert_eq!((export(&own), json!(own[0])["skills"][0].as_str(), json!(all[0]).get("skills")), (export(&all), Some("minutes"), None));
        let back = import(&export(&all).to_string(), &[]).unwrap();
        assert!(back.iter().all(|b| b.news.is_empty()));
        assert_eq!(back.into_iter().map(|b| b.recipe).collect::<Vec<_>>(), all);
    }
}
