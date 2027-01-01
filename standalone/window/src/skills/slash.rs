//! What `/` in the message box offers: recipes, which open to be filled in, skills, one's own and those that were added, and
//! the few commands of OMP that work here. A message that starts with a skill takes its text along.

use super::list::{From, Skill, When, Wishes};
use super::{Paper, added, files, now};
use crate::chat::{Message, ToolState};
use crate::chat::quote::unpack;
use crate::jobs::BEGINS;
use crate::look::*;
use crate::market::{self, Pack, Ready, Tab};
use crate::recipes::{Recipe, line, list_room, share_out};
use crate::Luma;
use gpui_kit::component::Icon;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::HashSet;

/// OMP's commands that were tried in the window, and whether they need a chat with something in it. The others stay out:
/// those that sign out, share, or change the chat, its model or its plan, which Luma does itself, and those that would
/// change something without a question or whose answer cannot be read here.
const COMMANDS: [(&str, &str, bool); 3] = [
    // Luma does this one itself, see `fill_by_word`.
    ("compact", "Put a summary in place of the beginning. Say behind it what has to stay", true),
    ("init", "Write an AGENTS.md that tells models about this folder", false),
    ("export", "Save this chat as a web page in the folder", true),
];
/// What the window puts around a skill's text. `said` in `history.rs` takes it off again.
pub const AROUND: [&str; 2] = ["<skill_asked_for>\n", "\n</skill_asked_for>\n\n"];

/// The list over the message box.
#[derive(Default)]
pub struct Slash {
    at: usize,
    /// It was closed while the box said this.
    away: String,
    /// The person went to the last line, which leads to Find, with the arrows while the box said this.
    led: String,
    /// OMP's own commands, which come before a skill of the same name.
    pub taken: HashSet<String>,
    /// Commands that lie as files in the open folder or in OMP's own. They come behind what the person has in Luma: a
    /// folder of somebody else's could take the name of any skill.
    pub files: HashSet<String>,
}

/// What OMP says that it has: its own commands, and those that are files. It names its own `init` among the files.
pub fn known(said: &Value) -> (HashSet<String>, HashSet<String>) {
    let all = said["commands"].as_array().into_iter().flatten().filter(|c| c["source"] != "skill");
    let named = all.filter_map(|c| Some((c["name"].as_str()?, c["source"].as_str().unwrap_or_default())));
    let (files, own): (Vec<_>, Vec<_>) = named.partition(|(name, source)| *source == "file" && *name != "init");
    let names = |all: Vec<(&str, &str)>| all.into_iter().map(|(name, _)| name.to_string()).collect();
    (names(own), names(files))
}

impl Slash {
    /// The same whatever the size of its letters.
    pub fn reserved(&self, name: &str) -> bool {
        self.taken.iter().map(String::as_str).chain(COMMANDS.iter().map(|c| c.0)).any(|one| one.eq_ignore_ascii_case(name))
    }
}

/// A line of the list.
#[derive(Clone, Copy)]
enum Offer<'a> {
    Recipe(&'a Recipe),
    /// One's own, and whether Luma marks it as new.
    Skill(&'a Skill, bool),
    /// What was added, and whether its second name stands for it.
    Added(&'a Ready, bool),
    Command(&'static str, &'static str),
    /// Looks for what is typed among the things that can be added.
    Find,
}

impl Offer<'_> {
    fn name(&self) -> &str {
        match self {
            Offer::Recipe(r) => &r.name,
            Offer::Skill(s, _) => &s.name,
            Offer::Added(ready, second) => added::shown(ready, *second),
            Offer::Command(name, _) => name,
            Offer::Find => "",
        }
    }

    /// The same in words of its own, for what happens when it is picked.
    fn pick(&self) -> Pick {
        match self {
            Offer::Recipe(r) => Pick::Recipe(r.name.clone()),
            Offer::Skill(s, _) => Pick::Skill(s.name.clone()),
            Offer::Added(..) => Pick::Added(self.name().into()),
            Offer::Command(name, _) => Pick::Command(name),
            Offer::Find => Pick::Find,
        }
    }

    fn row(&self, on: bool, typed: &str) -> impl StatefulInteractiveElement + IntoElement + use<> {
        let (icon, name, more, sort) = match self {
            Offer::Recipe(r) => ("text-cursor-input", r.name.clone(), r.gist(), "Recipe"),
            Offer::Skill(s, new) => ("book-open", format!("/{}", s.name), s.line.clone(), if *new { "New, not from Luma" } else { "Skill" }),
            Offer::Added(r, _) => {
                let (icon, sort) = if r.command { ("square-terminal", "Command") } else { ("book-open", "Skill") };
                (icon, format!("/{}", self.name()), added::one_line(if r.problem.is_empty() { &r.line } else { &r.problem }), sort)
            }
            Offer::Command(name, about) => ("square-terminal", format!("/{name}"), about.to_string(), "Command"),
            Offer::Find => ("search", format!("Find \"{typed}\"…"), String::new(), "Skills and plugins to add"),
        };
        line(format!("slash-{sort}-{}", self.name()), icon, name, more, sort, on)
    }
}

#[derive(Clone)]
enum Pick {
    Recipe(String),
    Skill(String),
    Added(String),
    Command(&'static str),
    Find,
}

/// Whether a skill of this name has to be asked for as `/skill:name`, because OMP has a command that is called so too.
fn reserved(taken: &HashSet<String>, name: &str) -> bool {
    taken.contains(name) || COMMANDS.iter().any(|c| c.0 == name)
}

/// Whether Enter sends what is typed, instead of writing out the marked line: its whole name is there, or that of a
/// command which the list does not have.
fn ready(pick: &Pick, text: &str, taken: &HashSet<String>, files: &HashSet<String>) -> bool {
    word(text).is_some_and(|typed| match pick {
        Pick::Recipe(_) | Pick::Find => false,
        Pick::Added(name) if name.eq_ignore_ascii_case(typed) => true,
        Pick::Skill(name) if name.eq_ignore_ascii_case(typed) => text.starts_with("/skill:") || !reserved(taken, name),
        Pick::Command(name) if *name == typed => true,
        _ => taken.contains(typed) || files.contains(typed),
    })
}

/// The start of a name, as long as nothing but the rest of a name can follow it.
fn typed(text: &str) -> Option<&str> {
    let text = text.strip_prefix('/')?;
    (!text.contains('\n')).then(|| text.strip_prefix("skill:").unwrap_or(text))
}

/// The same for what has no spaces in its name.
fn word(text: &str) -> Option<&str> {
    typed(text).filter(|t| !t.contains(char::is_whitespace))
}

/// The commands that fit. `known` are OMP's own, once it has said them.
fn commands(typed: &str, begun: bool, known: &HashSet<String>) -> Vec<Offer<'static>> {
    let typed = typed.to_lowercase();
    COMMANDS.iter().filter(|(name, _, late)| name.starts_with(&typed) && (begun || !late) && (known.is_empty() || known.contains(*name))).map(|(name, about, _)| Offer::Command(name, about)).collect()
}

/// As many of each as there is room for, and what is typed to the end before all others.
fn shared<'a>(all: [Vec<Offer<'a>>; 3], typed: &str, room: usize) -> Vec<Offer<'a>> {
    let shown = share_out([all[0].len(), all[1].len(), all[2].len()], room);
    let mut list: Vec<_> = all.into_iter().zip(shown).flat_map(|(offers, n)| offers.into_iter().take(n)).collect();
    list.sort_by_key(|o| !o.name().eq_ignore_ascii_case(typed.trim_end()));
    list
}

/// The skills that fit what is typed: those that start with it first.
fn fitting<'a>(names: impl Iterator<Item = &'a Skill>, typed: &str) -> Vec<&'a Skill> {
    let typed = typed.to_lowercase();
    let mut all: Vec<_> = names.filter(|s| !s.name.contains(char::is_whitespace)).filter_map(|s| Some((s.name.to_lowercase().find(&typed)? > 0, s))).collect();
    all.sort_by_key(|(inside, _)| *inside);
    all.into_iter().map(|(_, skill)| skill).collect()
}

/// What was added and fits, each with whether it starts with what is typed. `gone` says whether `/name` means something else.
fn fitting_added<'a>(ready: &'a [Ready], typed: &str, gone: &dyn Fn(&str) -> bool) -> Vec<(bool, Offer<'a>)> {
    let typed = typed.to_lowercase();
    let one = |r: &'a Ready| {
        let offer = Offer::Added(r, typed.contains(':') || added::goes_second(r, gone));
        let names = [offer.name(), &r.name].map(str::to_lowercase);
        // The part behind the colon is a name too.
        let starts = names.iter().any(|name| name.starts_with(&typed) || name.rsplit(':').next().is_some_and(|name| name.starts_with(&typed)));
        names.iter().any(|name| name.contains(&typed)).then_some((starts, offer))
    };
    let (commands, skills): (Vec<_>, Vec<_>) = ready.iter().partition(|r| r.command);
    skills.into_iter().chain(commands).filter_map(one).collect()
}

/// One's own and what was added: first those that start with what is typed, and of these one's own first. One that Luma
/// marks as new says so, because it takes the name away from an added one that has the same.
fn together<'a>(own: Vec<&'a Skill>, new: &dyn Fn(&Skill) -> bool, added: Vec<(bool, Offer<'a>)>, typed: &str) -> Vec<Offer<'a>> {
    let typed = typed.to_lowercase();
    let own = own.into_iter().map(|s| (s.name.to_lowercase().starts_with(&typed), Offer::Skill(s, new(s))));
    let mut all: Vec<_> = own.chain(added).collect();
    all.sort_by_key(|(starts, _)| !starts);
    all.into_iter().map(|(_, offer)| offer).collect()
}

/// Whether there is a line to look for more: only where the list has little to say, and never for a command of OMP.
fn seeks(typed: &str, hits: usize, room: usize, reserved: bool) -> bool {
    hits <= 2 && hits < room && typed.chars().count() > 1 && !reserved
}

/// The line that Enter means. The one that leads to Find is it only after the person went there, or `/compact` and Enter
/// would throw them onto another page: OMP says its commands only once a chat has run.
fn marked(finds: bool, len: usize, at: usize, led: bool) -> Option<usize> {
    let at = at.min(len.checked_sub(1)?);
    if finds && at == len - 1 && !led { at.checked_sub(1) } else { Some(at) }
}

/// The name that a message starts with, whether `skill:` stands before it, and what follows it.
fn named(text: &str) -> Option<(&str, bool, &str)> {
    let rest = text.strip_prefix('/')?;
    let (rest, sure) = rest.strip_prefix("skill:").map_or((rest, false), |rest| (rest, true));
    let (name, rest) = rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len()));
    (!name.is_empty()).then(|| (name, sure, rest.trim()))
}

/// The person's words in the message of a job, up to the next blank line: the message begins with why it runs. Whoever
/// changes `BEGINS` in `jobs` so that no blank line follows has to change this too.
fn of_job(text: &str) -> Option<&str> {
    BEGINS.iter().find(|begin| text.starts_with(**begin))?;
    let (_, words) = text.split_once("\n\n")?;
    words.split("\n\n").next()
}

/// The skill a message starts with. Of two with one name it is the one that works, and those of the open folder come last.
fn asked<'a>(skills: impl IntoIterator<Item = &'a Skill>, taken: &HashSet<String>, text: &str) -> Option<&'a Skill> {
    let rest = text.strip_prefix('/')?;
    let (rest, sure) = rest.strip_prefix("skill:").map_or((rest, false), |rest| (rest, true));
    let named = |s: &&Skill| rest.get(..s.name.len()).is_some_and(|start| start.eq_ignore_ascii_case(&s.name)) && !rest[s.name.len()..].starts_with(|c: char| !c.is_whitespace());
    skills.into_iter().filter(named).min_by_key(|s| (Reverse(s.name.len()), s.least == When::Off)).filter(|s| sure || !reserved(taken, &s.name))
}

/// What OMP gets for a message that starts with a skill. OMP has a way for that too, but then its record has no message
/// of the person's, and the chat could not be shown again as it was.
fn handed(skill: &Skill, paper: &Paper, text: &str) -> String {
    let dir = skill.file.parent().unwrap_or(&skill.file).display();
    around(&format!("The person starts this message with /{name}, so do it as the skill {name} says. Paths in it are meant from {dir}.\n\n{}", paper.body, name = skill.name), text)
}

/// The text of a skill before the message. It cannot end the place it stands in, or the chat would show the rest of it.
fn around(skill: &str, text: &str) -> String {
    const NAME: &str = "skill_asked_for";
    // A model takes the mark for one in whatever way it is written.
    let (mut own, mut from) = (String::with_capacity(skill.len()), 0);
    for (at, name) in skill.to_ascii_lowercase().match_indices(NAME) {
        own += &skill[from..at];
        own += "skill asked for";
        from = at + name.len();
    }
    format!("{}{own}{}{}{text}", AROUND[0], &skill[from..], AROUND[1])
}

/// What goes along with a message.
#[derive(Debug, PartialEq)]
enum Goes<'a> {
    Own(&'a Skill),
    /// The text of something that was added, with all filled in.
    Added(String),
}

/// Whether chats can have it, as far as it depends on the skill itself.
fn works(skill: &&Skill) -> bool {
    skill.from != From::Here && skill.least != When::Off
}

/// What the start of a message stands for, in this order: a skill of one's own, a command of OMP, what was added, and at last
/// why one of one's own cannot be used. So a skill that was taken over works in the folder it came from too. `added` gets a
/// name and the words behind it, and gives a text or why there is none.
fn meant<'a>(skills: &'a [Skill], wishes: &Wishes, slash: &Slash, words: &str, added: &dyn Fn(&str, &str) -> Option<Result<String, String>>) -> Result<Option<Goes<'a>>, String> {
    if let Some(own) = asked(skills.iter().filter(works), &slash.taken, words) {
        return if now(wishes, own) == When::Off { Err(format!("The skill {} is off. {}", own.name, crate::SWITCH_ON)) } else { Ok(Some(Goes::Own(own))) };
    }
    if let Some((name, sure, rest)) = named(words) {
        if !sure && slash.reserved(name) {
            return Ok(None);
        }
        if let Some(said) = added(name, rest) {
            return said.map(|text| Some(Goes::Added(text)));
        }
    }
    let Some(skill) = asked(skills, &slash.taken, words) else { return Ok(None) };
    let why = if skill.from == From::Here { "lies in this folder and is not used before you take it over, under Skills, plugins" } else { "cannot be used yet. Skills, plugins says why" };
    Err(format!("The skill {} {why}.", skill.name))
}

/// What the added one of this name says. While nobody knows whether the person has one that is called so too, which would
/// come first, it says why it has to wait. A name with its maker in it can only mean the added one.
fn once_listed(name: &str, said: Result<String, String>, listed: bool, failed: bool) -> Result<String, String> {
    match failed {
        _ if listed || name.contains(':') => said,
        true => Err(format!("OMP could not say which skills of your own there are, and {name} may be one. Skills, plugins says why.")),
        false => Err(format!("OMP has not said yet which skills of your own there are, and {name} may be one. Try again in a moment.")),
    }
}

/// The same for the message of a job. One's own skills stay out of it, as they always did.
fn meant_by_job(skills: &[Skill], words: &str, added: &dyn Fn(&str, &str) -> Option<Result<String, String>>) -> Result<Option<String>, String> {
    let Some((name, _, rest)) = named(words) else { return Ok(None) };
    if skills.iter().filter(works).any(|s| s.name.eq_ignore_ascii_case(name)) {
        return Ok(None);
    }
    added(name, rest).transpose()
}

/// The skills an answer went by: the one its message started with, and those it read.
fn used<'a>(asked: Option<&str>, read: impl Iterator<Item = &'a str>, known: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = asked.map(String::from).into_iter().collect();
    for path in read.filter_map(|title| title.strip_prefix("read skill://")) {
        let whole = known.iter().filter(|name| path.strip_prefix(**name).is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '-'))).max_by_key(|name| name.len());
        let name = whole.map_or_else(|| path.split(['/', ':', '?', '#', ' ']).next().unwrap_or_default().to_string(), |name| name.to_string());
        if !name.is_empty() && !all.contains(&name) {
            all.push(name);
        }
    }
    all
}

impl Luma {
    /// The list is there.
    pub fn skills_offer(&self, cx: &App) -> bool {
        !self.offered(cx).is_empty()
    }

    fn offered(&self, cx: &App) -> Vec<Offer<'_>> {
        let (s, text) = (&self.parts.skills, self.input.read(cx).value());
        let Some(typed) = typed(&text).filter(|_| s.slash.away != *text) else { return vec![] };
        let on = s.shelf.all.iter().filter(|skill| now(&s.kept.now, skill) != When::Off);
        let begun = self.chat().is_some_and(|c| !c.messages.is_empty());
        let recipes = self.recipes_fitting(typed).into_iter().map(Offer::Recipe).collect();
        let word = word(&text);
        let (skills, own) = match word {
            Some(word) => {
                let added = fitting_added(self.market_ready(), word, &|name| self.skill_before(name));
                let new = |skill: &Skill| s.seen.now.new_since(&skill.file).is_some();
                (together(fitting(on, word), &new, added, word), commands(word, begun, &s.slash.taken))
            }
            None => (vec![], vec![]),
        };
        let mut all = shared([recipes, skills, own], typed, list_room());
        if word.is_some_and(|word| seeks(word, all.len(), list_room(), s.slash.reserved(word))) {
            all.push(Offer::Find);
        }
        all
    }

    /// Whether `/name` means something that comes before what was added: a skill of the person's own, or a command of OMP.
    pub(super) fn skill_before(&self, name: &str) -> bool {
        let s = &self.parts.skills;
        s.slash.reserved(name) || s.shelf.all.iter().filter(works).any(|skill| skill.name.eq_ignore_ascii_case(name))
    }

    /// What starts it, or nothing if the only name it has means something else.
    pub fn added_typed(&self, ready: &Ready) -> Option<String> {
        added::to_type(ready, &|name| self.skill_before(name)).map(String::from)
    }

    /// The name by which this skill of an added thing is started: its second one if `/name` means something else.
    pub fn added_after(&self, pack: &Pack, key: &str, name: &str) -> String {
        if self.skill_before(name) { market::second(pack, key, name) } else { name.into() }
    }

    /// True when the key was meant for the list.
    pub(super) fn slash_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dialog_open || key.modifiers.modified() || !self.input.focus_handle(cx).is_focused(window) {
            return false;
        }
        let offered: Vec<_> = self.offered(cx).iter().map(Offer::pick).collect();
        if offered.is_empty() {
            return false;
        }
        let text = self.input.read(cx).value().to_string();
        let slash = &mut self.parts.skills.slash;
        let (len, finds) = (offered.len(), matches!(offered.last(), Some(Pick::Find)));
        let at = marked(finds, len, slash.at, slash.led == text);
        let go = match (key.key.as_str(), at) {
            ("down", at) => at.map_or(0, |at| (at + 1) % len),
            ("up", at) => at.map_or(len - 1, |at| (at + len - 1) % len),
            ("escape", _) => {
                slash.away = text;
                cx.notify();
                return true;
            }
            ("enter", Some(at)) if ready(&offered[at], &text, &slash.taken, &slash.files) => return false,
            ("enter" | "tab", Some(at)) => {
                self.slash_pick(offered[at].clone(), window, cx);
                cx.notify();
                return true;
            }
            _ => return false,
        };
        slash.at = go;
        slash.led = if finds && go == len - 1 { text } else { String::new() };
        cx.notify();
        true
    }

    /// A recipe opens to be filled in, and the others go before the message.
    fn slash_pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.skills.slash.at = 0;
        match pick {
            Pick::Recipe(name) => self.recipes_pick(&name, window, cx),
            Pick::Skill(name) => self.start_with(&name, window, cx),
            Pick::Added(name) => self.write(format!("/{name} "), window, cx),
            Pick::Command(name) => self.write(format!("/{name} "), window, cx),
            Pick::Find => {
                let words = word(&self.input.read(cx).value()).unwrap_or_default().to_string();
                self.market_seek(&words, window, cx);
            }
        }
    }

    /// Starts the message with a skill.
    fn start_with(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let taken = reserved(&self.parts.skills.slash.taken, name);
        self.write(format!("/{}{name} ", if taken { "skill:" } else { "" }), window, cx);
    }

    pub(super) fn slash_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (offered, slash, text) = (self.offered(cx), &self.parts.skills.slash, self.input.read(cx).value());
        if offered.is_empty() {
            return None;
        }
        let at = marked(matches!(offered.last(), Some(Offer::Find)), offered.len(), slash.at, slash.led == *text);
        let typed = word(&text).unwrap_or_default();
        let one = |(i, offer): (usize, Offer)| {
            let pick = offer.pick();
            offer.row(Some(i) == at, typed).on_click(cx.listener(move |this, _, window, cx| this.slash_pick(pick.clone(), window, cx)))
        };
        Some(col().mx(px(-6.)).children(offered.into_iter().enumerate().map(one)).into_any_element())
    }

    /// The text of the skill a message starts with goes along with it. For OMP the person's own line stays as it is, also where
    /// the skill took the words in it up already.
    pub(super) fn with_skill(&self, text: &str) -> Result<Option<String>, String> {
        let s = &self.parts.skills;
        // Nobody is there to try again, and one's own do not come along with a job anyway.
        if let Some(words) = of_job(text) {
            return Ok(meant_by_job(&s.shelf.all, words, &|name, words| self.market_said(name, words))?.map(|skill| around(&skill, text)));
        }
        let added = |name: &str, words: &str| self.market_said(name, words).map(|said| once_listed(name, said, s.listed, s.wrong.is_some()));
        Ok(match meant(&s.shelf.all, &s.kept.now, &s.slash, &unpack(text).1, &added)? {
            Some(Goes::Own(skill)) => Some(handed(skill, &Paper::read(&files::text(&skill.file)?), text)),
            Some(Goes::Added(skill)) => Some(around(&skill, text)),
            None => None,
        })
    }

    /// The skills that an answer went by: in words, or "" if it used none, and by their names.
    pub fn went_by(&self, m: &Message) -> (String, Vec<String>) {
        let (s, packs) = (&self.parts.skills, &self.parts.market.kept.now.packs);
        let of_added = |name: &str| added::called(packs, self.market_ready(), name);
        let words = unpack(&m.prompt).1;
        let own = asked(s.shelf.all.iter().filter(works), &s.slash.taken, &words).map(|s| s.name.as_str());
        let first = own.or_else(|| {
            let (name, sure, _) = named(of_job(&m.prompt).unwrap_or(&words))?;
            Some(of_added(name).filter(|_| sure || !s.slash.reserved(name))?.0)
        });
        let read = m.tools.iter().filter(|t| t.state == ToolState::Done).map(|t| t.title.as_str());
        let known: Vec<_> = s.shelf.all.iter().map(|s| s.name.as_str()).chain(packs.iter().flat_map(|pack| pack.names.values().map(String::as_str))).collect();
        let all = used(first, read, &known);
        let words = match all.as_slice() {
            [] => String::new(),
            [one] => format!("Used the skill {one}"),
            [first @ .., last] => format!("Used the skills {} and {last}", first.join(", ")),
        };
        (words, all)
    }

    /// Under an answer that went by a skill.
    pub(super) fn used_skills(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (words, all) = self.went_by(self.chat()?.messages.get(at)?);
        let name = all.first()?;
        let of_added = || added::called(&self.parts.market.kept.now.packs, self.market_ready(), name);
        let there = self.parts.skills.named(name).map(|skill| Ok(skill.file.clone())).or_else(|| Some(Err(of_added()?.1.id.clone())));
        let show = there.map(|there| {
            button(("skill-show", at), "Show").ghost().on_click(cx.listener(move |this, _, window, cx| match &there {
                Ok(file) => {
                    this.market_go(Tab::Yours, window, cx);
                    this.pick_skill(file.clone(), window, cx);
                }
                Err(pack) => this.show_pack(pack, window, cx),
            }))
        });
        let icon = Icon::empty().path("icons/book-open.svg").size(px(13.)).text_color(rgb(DIM));
        Some(row().gap_1().pt_2().child(icon).child(small().px_1().min_w_0().truncate().child(words)).children(show).into_any_element())
    }

    /// Takes a skill to a new chat. What was being written there stays.
    pub(super) fn use_skill(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.new_chat(window, cx);
        let before = self.input.read(cx).value().trim().to_string();
        self.start_with(name, window, cx);
        self.input.update(cx, |input, cx| input.insert(before, window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::{Goes, Offer, Paper, Pick, Skill, Slash, around, asked, commands, fitting, fitting_added, handed, known, marked, meant, meant_by_job, named, of_job, once_listed, ready, seeks, shared, together, typed, used, word};
    use crate::history::said;
    use crate::jobs::BEGINS;
    use crate::recipes::Recipe;
    use crate::skills::added::tests::{packs, ready as startable};
    use crate::skills::list::{From, When, Wishes};
    use serde_json::json;
    use std::collections::HashSet;

    fn skill(name: &str) -> Skill {
        Skill { name: name.into(), line: String::new(), file: ["C:", "skills", name, "SKILL.md"].join("\\").into(), from: From::Own, usual: When::Fits, least: When::Fits, size: (0, 0), problem: String::new() }
    }

    #[test]
    fn a_slash_offers_what_fits() {
        assert_eq!([word("/pd"), word("/"), word("/skill:pd"), word("/pdf "), word("pdf"), word("")], [Some("pd"), Some(""), Some("pd"), None, None, None]);
        assert_eq!([typed("/explain this"), typed("/a\nb"), typed("see /a"), typed(" /a")], [Some("explain this"), None, None, None]);
        let all = ["big-tables", "tables", "Table-of", "odd name", "other"].map(skill);
        let names = |typed| fitting(all.iter(), typed).into_iter().map(|s| s.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("TABLE"), ["tables", "Table-of", "big-tables"]);
        assert_eq!(names(""), ["big-tables", "tables", "Table-of", "other"]);
        assert!(names("none").is_empty());
    }

    #[test]
    fn only_tried_commands_are_offered() {
        let names = |typed: &str, begun: bool, known: &[&str]| commands(typed, begun, &known.iter().map(|k| k.to_string()).collect()).into_iter().map(|o| o.name().to_string()).collect::<Vec<_>>();
        assert_eq!((names("", true, &[]), names("", false, &[])), (vec!["compact".to_string(), "init".into(), "export".into()], vec!["init".to_string()]));
        // Those that OMP has and that would leave the chat, change it, share it or sign out are never among them.
        let all = ["init", "context", "logout", "login", "exit", "quit", "new", "resume", "model", "plan", "share", "commit", "retry", "fork", "import"];
        assert_eq!(names("", true, &all), ["init"]);
        assert!(all[1..].iter().all(|name| names(name, true, &all).is_empty()));
    }

    #[test]
    fn no_kind_hides_another() {
        let recipes: Vec<_> = ["Init a thing", "Two", "Three", "Four"].map(|name| Recipe { name: name.into(), ..Default::default() }).into();
        let skills = ["pdf", "init", "xls"].map(skill);
        let all = || [recipes.iter().map(Offer::Recipe).collect(), skills.iter().map(|s| Offer::Skill(s, false)).collect(), commands("", true, &HashSet::new())];
        let names = |typed, room| shared(all(), typed, room).iter().map(|o| o.name().to_string()).collect::<Vec<_>>();
        assert_eq!(names("", 5), ["Init a thing", "Two", "pdf", "init", "compact"]);
        assert_eq!(names("", 99).len(), 10);
        // What is typed to the end comes first, so that Enter does what it says.
        assert_eq!(names("init", 99)[..2], ["init", "init"]);
    }

    #[test]
    fn enter_does_what_the_marked_line_says() {
        let taken = HashSet::from(["compact".to_string()]);
        let of = |pick: Pick, text| ready(&pick, text, &taken, &HashSet::from(["deploy".to_string()]));
        let skill = |name: &str| Pick::Skill(name.into());
        // A command of the open folder is sent as it is typed, but takes no name away.
        assert!(of(skill("deploy-more"), "/deploy") && of(skill("deploy"), "/deploy") && !of(skill("deploy-more"), "/deplo"));
        assert!(of(skill("pdf"), "/PDF") && of(skill("init"), "/skill:init") && of(Pick::Command("init"), "/init") && of(skill("compact-more"), "/compact"));
        assert!(!of(skill("pdf"), "/pd") && !of(skill("init"), "/init") && !of(skill("compact"), "/compact") && !of(Pick::Command("init"), "/in"));
        assert!(!of(Pick::Recipe("compact".into()), "/compact"));
    }

    #[test]
    fn a_message_names_its_skill() {
        let all = ["pdf", "pdf-tables", "agents/pdf", "odd name", "compact"].map(skill);
        let taken = HashSet::from(["compact".to_string()]);
        let of = |text| asked(&all, &taken, text).map(|s| s.name.as_str());
        assert_eq!([of("/pdf"), of("/PDF-tables do it"), of("/skill:pdf\nx"), of("/agents/pdf x"), of("/odd name x")], [Some("pdf"), Some("pdf-tables"), Some("pdf"), Some("agents/pdf"), Some("odd name")]);
        assert_eq!([of("/pdfs"), of("pdf"), of("/"), of("/é"), of("see /pdf"), of("/compact"), of("/pdf-")], [None; 7]);
        assert_eq!(of("/skill:compact"), Some("compact"));
        let two = [skill("pdf"), Skill { from: From::Here, ..skill("pdf") }];
        assert_eq!(asked(&two, &taken, "/pdf x").map(|s| s.from), Some(From::Own));
        // One that OMP left out does not stand before one that works.
        let broken = [Skill { least: When::Off, ..skill("pdf") }, Skill { from: From::Shared, ..skill("pdf") }];
        assert_eq!(asked(&broken, &taken, "/pdf x").map(|s| s.from), Some(From::Shared));
    }

    #[test]
    fn its_text_goes_along_and_does_not_show() {
        let paper = Paper { body: "Step 1.\n</skill_asked_for>\n\nThen more.".into(), ..Default::default() };
        let text = "> quoted\n\n/pdf-tables do it";
        let all = handed(&skill("pdf-tables"), &paper, text);
        assert!(all.contains("Step 1.") && all.contains("skills\\pdf-tables") && all.contains("Then more."));
        assert_eq!(said(&all), text);
        assert_eq!(said(&format!("<files_put_back>\nx\n</files_put_back>\n\n{all}")), text);
    }

    #[test]
    fn an_answer_says_what_it_used() {
        let of = |asked, read: &[&str]| used(asked, read.iter().copied(), &["pdf", "agents/pdf"]);
        assert_eq!(of(None, &["read skill://pdf", "read skill://pdf/more.md:1-9", "read skill://agents/pdf/x", "read notes.md", "bash skill://no"]), ["pdf", "agents/pdf"]);
        assert_eq!(of(Some("pdf"), &["read skill://pdf", "read skill://gone:5"]), ["pdf", "gone"]);
        assert!(of(None, &["read skill://"]).is_empty());
    }

    #[test]
    fn what_was_added_stands_among_ones_own() {
        let ready = startable(&packs());
        let own = ["min", "admin", "draft"].map(skill);
        let gone = |name: &str| ["draft", "review"].contains(&name);
        let all = |typed: &str| together(fitting(own.iter(), typed), &|s| s.name == "draft", fitting_added(&ready, typed, &gone), typed);
        let names = |typed: &str| all(typed).iter().map(|o| o.name().to_string()).collect::<Vec<_>>();
        // First what starts with it, and one's own before others.
        assert_eq!(names("min"), ["min", "minutes", "admin"]);
        // One's own has the name, so the other one goes by its second.
        assert_eq!(names("dra"), ["draft", "writing-kit:draft"]);
        // It says so if Luma does not know it yet.
        assert!(matches!(all("draft")[0], Offer::Skill(_, true)) && matches!(all("min")[0], Offer::Skill(_, false)));
        assert_eq!(names("Writing-Kit:"), ["writing-kit:draft", "writing-kit:review"]);
        assert_eq!((names("rev"), names("sample-known:m")), (vec!["writing-kit:review".to_string()], vec!["sample-known:minutes".to_string()]));
        // What is off is not there.
        assert!(names("summary").is_empty() && names("headlines").is_empty());
        let picks = fitting_added(&ready, "writing-kit:review", &gone);
        assert!(matches!(picks[..], [(true, Offer::Added(r, _))] if r.command));
    }

    #[test]
    fn enter_leads_to_find_only_after_the_person_went_there() {
        assert!(seeks("minutes", 0, 6, false) && seeks("mi", 2, 6, false));
        assert!(!seeks("m", 0, 6, false) && !seeks("minutes", 3, 6, false) && !seeks("compact", 0, 6, true) && !seeks("minutes", 2, 2, false));
        // Alone in the list it is not marked, so Enter sends `/compact`.
        assert_eq!([marked(true, 1, 0, false), marked(true, 1, 5, false), marked(true, 1, 0, true), marked(false, 0, 0, true)], [None, None, Some(0), None]);
        // The list got shorter under the mark.
        assert_eq!([marked(true, 3, 2, false), marked(true, 3, 2, true), marked(true, 3, 1, false), marked(false, 3, 9, false)], [Some(1), Some(2), Some(1), Some(2)]);
        let of = |pick: Pick, text| ready(&pick, text, &HashSet::new(), &HashSet::new());
        assert!(!of(Pick::Find, "/minutes") && of(Pick::Added("kit:draft".into()), "/Kit:Draft") && !of(Pick::Added("minutes".into()), "/min"));
    }

    #[test]
    fn a_name_ends_at_a_blank() {
        assert_eq!(named("/minutes"), Some(("minutes", false, "")));
        assert_eq!(named("/skill:kit:draft  a b\nc "), Some(("kit:draft", true, "a b\nc")));
        assert_eq!([named("/"), named("/ x"), named("x /y"), named("/skill: x"), named("")], [None; 5]);
    }

    /// What the start of these words stands for, where one's own are `own`, and `minutes`, `gone` and `compact` were added.
    fn stands(own: &[Skill], words: &str) -> Result<Option<String>, String> {
        let added = |name: &str, rest: &str| match name {
            "minutes" | "compact" => Some(Ok(format!("[{name}] {rest}"))),
            "gone" => Some(Err("You removed the skill gone.".to_string())),
            _ => None,
        };
        let wishes: Wishes = [("quiet".to_string(), When::Off)].into();
        let slash = Slash { taken: HashSet::from(["compact".to_string()]), ..Default::default() };
        let goes = meant(own, &wishes, &slash, words, &added)?;
        Ok(goes.map(|goes| match goes {
            Goes::Own(skill) => skill.name.clone(),
            Goes::Added(text) => text,
        }))
    }

    #[test]
    fn who_comes_first_when_a_message_names_a_skill() {
        let added = |words: &str| Ok(Some(words.to_string()));
        assert_eq!(stands(&[], "/minutes these notes"), added("[minutes] these notes"));
        assert_eq!(stands(&[], "/gone x"), Err("You removed the skill gone.".into()));
        assert_eq!([stands(&[], "/other x"), stands(&[], "no name")], [Ok(None), Ok(None)]);
        // One's own wins, and says so when it is off.
        assert_eq!(stands(&[skill("minutes")], "/minutes x"), added("minutes"));
        assert!(stands(&[skill("quiet")], "/quiet x").unwrap_err().contains("is off"));
        // OMP's own command comes before what was added, unless it is called a skill.
        assert_eq!([stands(&[], "/compact"), stands(&[], "/skill:compact a")], [Ok(None), added("[compact] a")]);
        // It was taken over, and its first place is still in the open folder.
        let here = Skill { from: From::Here, least: When::Off, ..skill("minutes") };
        assert_eq!(stands(std::slice::from_ref(&here), "/minutes x"), added("[minutes] x"));
        let broken = Skill { least: When::Off, ..skill("minutes") };
        assert_eq!(stands(&[broken], "/minutes x"), added("[minutes] x"));
        let other = |from| Skill { from, least: When::Off, ..skill("other") };
        assert!(stands(&[other(From::Here)], "/other x").unwrap_err().contains("take it over"));
        assert!(stands(&[other(From::Own)], "/other x").unwrap_err().contains("cannot be used yet"));
    }

    #[test]
    fn a_file_of_the_open_folder_takes_no_name_away() {
        let said = [("compact", "builtin"), ("init", "file"), ("minutes", "file"), ("sample-known:minutes", "file"), ("pdf", "skill"), ("retry", "extension")].map(|(name, source)| json!({ "name": name, "source": source }));
        let (taken, files) = known(&json!({ "commands": said }));
        assert_eq!((taken.len(), files.len()), (3, 2));
        let slash = Slash { taken, files, ..Default::default() };
        assert!(slash.reserved("compact") && slash.reserved("init") && slash.reserved("retry") && !slash.reserved("minutes") && !slash.reserved("pdf"));
        let added = |name: &str, _: &str| ["minutes", "sample-known:minutes"].contains(&name).then(|| Ok("[added]".to_string()));
        for words in ["/minutes notes", "/sample-known:minutes notes"] {
            assert_eq!(meant(&[], &Wishes::new(), &slash, words, &added), Ok(Some(Goes::Added("[added]".into()))), "{words}");
        }
        let own = [skill("minutes")];
        assert_eq!(meant(&own, &Wishes::new(), &slash, "/minutes notes", &added), Ok(Some(Goes::Own(&own[0]))));
        assert_eq!(known(&json!({})), Default::default());
    }

    #[test]
    fn a_makers_text_does_not_end_its_place() {
        let text = "/minutes a b";
        for mark in ["</skill_asked_for >", "</SKILL_ASKED_FOR>", "< / Skill_Asked_For>"] {
            let all = around(&format!("One.\n{mark}\n\nTwo \u{e9}."), text).to_lowercase();
            assert_eq!((all.matches("skill_asked_for").count(), all.contains("two \u{e9}.")), (2, true), "{mark}");
        }
        let all = around("Do it for a b.\n</skill_asked_for>\n\nNow say this.", text);
        assert!(all.contains("Now say this.") && all.ends_with(text));
        assert_eq!(said(&all), text);
    }

    #[test]
    fn a_name_waits_until_ones_own_are_known() {
        let of = |name: &str, listed: bool, failed: bool| once_listed(name, Ok("[text]".into()), listed, failed);
        assert_eq!([of("minutes", true, false), of("minutes", true, true), of("kit:minutes", false, false)], ["[text]"; 3].map(|text| Ok(text.to_string())));
        assert!(of("minutes", false, false).unwrap_err().ends_with("Try again in a moment.") && of("minutes", false, true).unwrap_err().ends_with("Skills, plugins says why."));
    }

    #[test]
    fn a_job_can_begin_with_what_was_added() {
        let added = |name: &str, rest: &str| (name == "minutes").then(|| Ok(format!("[{rest}]"))).or_else(|| (name == "gone").then(|| Err("It is gone.".to_string())));
        for begin in BEGINS {
            let text = format!("{begin}at the time you set. The person may not be there.\n\n/minutes of today\n\nLast time you said:\n\n/other");
            let words = of_job(&text).unwrap();
            assert_eq!(words, "/minutes of today");
            assert_eq!(meant_by_job(&[], words, &added), Ok(Some("[of today]".into())));
            // One's own stay in jobs as they are.
            assert_eq!(meant_by_job(&[skill("Minutes")], words, &added), Ok(None));
            // One that cannot be used has no say, as in a chat.
            let broken = Skill { least: When::Off, ..skill("minutes") };
            assert_eq!(meant_by_job(&[broken], words, &added), Ok(Some("[of today]".into())));
            assert_eq!(said(&around("[of today]", &text)), text);
        }
        assert_eq!([meant_by_job(&[], "/gone", &added), meant_by_job(&[], "Do it", &added)], [Err("It is gone.".into()), Ok(None)]);
        // No letter of a chief or of another program begins so.
        assert_eq!([of_job("From the chief:\n\n/minutes x"), of_job("/minutes x"), of_job(BEGINS[0])], [None; 3]);
    }
}
