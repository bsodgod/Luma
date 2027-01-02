//! The line over the message box that offers a skill which fits what is being written. A rule on this PC decides it: no model
//! is asked, and nothing of what was written is kept.

use super::{OfferKept, Pick, Ready, What, make, picks};
use crate::Luma;
use crate::features::Event;
use crate::look::*;
use crate::settings::entry_more;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Duration;

/// For so long nobody types before the words are looked at.
const PAUSE: Duration = Duration::from_millis(400);
/// Fewer words than this say too little, and more are not looked at.
const FEWEST: usize = 4;
const MOST: usize = 300;
/// So much of a skill's own line counts.
const LINE: usize = 200;
/// A word that so many of the known ones have tells none of them apart.
const SHARED: usize = 3;
/// What was closed so often is not offered again.
const ENOUGH: u8 = 3;

/// So much of a title goes into a line. Its maker can have written a whole book there.
const TITLE: usize = 80;

/// Words that people use for all kinds of things. One of them alone says nothing, and two of them do not either.
const COMMON: &str = "about add after again all also and another any anything app apply are around ask back bad based before begin best better big both \
    build but call can change check class clear code column come command common complete concept content could create current data day \
    describe design different document does draw each easy every everything example file fill find first fix folder follow for form from full \
    game general get give good great guide has have help here how idea important include information instruction into just keep kind know large \
    last layout learn less let letter like line list long look made make manage many mean model more most move must name need new next not note \
    number off old one only open order other our out over own page part pattern people picture place plan plugin point post press problem process \
    program project provide question quick read real request result right run same save say see set short show simple site skill small some \
    source start step still stop such support sure system table take task tell test text than that the their them then there these \
    they thing think this time tool topic true try turn two type under until use user using various very want was way what when \
    where which while who why will with word work would write year you your";
/// The same for words that belong together.
const COMMON_TOO: [&str; 2] = ["fill in", "what if"];
/// Words before "minutes" that make a time of it.
const HOW_MANY: [&str; 16] = ["a", "one", "two", "three", "four", "five", "ten", "fifteen", "twenty", "thirty", "few", "couple", "some", "many", "more", "last"];

static WIDE: LazyLock<HashSet<String>> = LazyLock::new(|| COMMON.split_whitespace().map(stem).chain(COMMON_TOO.map(String::from)).collect());

/// What is known of a skill, with all words as `stem` leaves them. Several that belong together stand in one, with spaces.
#[derive(Debug, PartialEq)]
pub struct Words {
    pub name: String,
    /// Two different ones of these are enough, unless both are used for all kinds of things.
    pub strong: Vec<String>,
    /// What else speaks for it.
    pub all: Vec<String>,
}

/// The state of the line.
pub struct Offer {
    /// The skill that is offered, by its key in `OfferKept::no`, and the chat it is offered in.
    found: Option<(String, String)>,
    /// The chats in which the message that is being written had its offer.
    had: HashSet<String>,
    /// Whether the line is on screen. Another line can take its place, and then its key must not work.
    drew: Cell<bool>,
    look: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl Offer {
    pub fn new(_: &mut Window, _: &mut Context<Luma>) -> Self {
        Self { found: None, had: HashSet::new(), drew: Cell::new(false), look: None, _heard: vec![] }
    }

    /// The next message of this chat can have one again.
    fn anew(&mut self, chat: &str) {
        self.had.remove(chat);
        (self.found, self.look) = (None, None);
    }
}

/// A word without the endings that say nothing about what it means.
fn stem(word: &str) -> String {
    let mut word = word.to_lowercase();
    // One minute is a time, and so is every number of them.
    if word == "minutes" {
        return word;
    }
    let cut = |word: &mut String, n: usize| word.truncate(word.len() - n);
    if word.ends_with("ies") && word.len() > 4 {
        cut(&mut word, 3);
        word.push('y');
    } else if ["sses", "xes", "ches", "shes", "zes"].iter().any(|end| word.ends_with(end)) {
        cut(&mut word, 2);
    } else if word.ends_with('s') && word.len() > 3 && !["ss", "us", "is"].iter().any(|end| word.ends_with(end)) {
        cut(&mut word, 1);
    }
    let rest = word.strip_suffix("ing").or_else(|| word.strip_suffix("ed")).filter(|rest| rest.chars().count() > 2 && rest.contains(['a', 'e', 'i', 'o', 'u', 'y'])).map(str::to_string);
    if let Some(mut rest) = rest {
        let twice = rest.chars().rev().take(2).collect::<Vec<_>>();
        if twice.len() == 2 && twice[0] == twice[1] && !"lsz".contains(twice[0]) {
            rest.pop();
        }
        word = rest;
    }
    if word.ends_with('e') && word.len() > 5 {
        word.pop();
    }
    word
}

/// These words without those that are used for all kinds of things: what somebody looks for who types a whole sentence.
pub fn telling(words: &str) -> Vec<String> {
    let mut all: Vec<_> = words.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 2).map(stem).filter(|word| !WIDE.contains(word)).collect();
    all.sort();
    all.dedup();
    all
}

/// The words of a text. What is quoted, code, the name of a file that goes along and an address are not the person's words.
fn words(text: &str) -> Vec<String> {
    let (mut all, mut code): (Vec<String>, bool) = (vec![], false);
    for line in text.lines().filter(|line| !line.trim_start().starts_with('>')) {
        for (i, piece) in line.split('`').enumerate() {
            code ^= i > 0;
            let away = |word: &&str| code || word.starts_with('@') || word.starts_with("www.") || word.contains("://") || word.contains('\\') || word.contains('/') && word.contains('.');
            for word in piece.split_whitespace().filter(|word| !away(word)).flat_map(|word| word.split(|c: char| !c.is_alphanumeric())).filter(|word| !word.is_empty()) {
                let word = stem(word);
                let time = word == "minutes" && all.last().is_some_and(|before| HOW_MANY.contains(&before.as_str()) || before.starts_with(|c: char| c.is_ascii_digit()));
                all.push(if time { "minute".into() } else { word });
                if all.len() == MOST {
                    return all;
                }
            }
        }
    }
    all
}

/// The one of the known skills that fits a text, if one of them fits better than all others.
pub fn fits(text: &str, known: &[Words]) -> Option<usize> {
    let said = words(text);
    if said.len() < FEWEST {
        return None;
    }
    let long = |word: &&String| word.chars().count() > 2;
    let mut has: HashSet<String> = said.iter().filter(long).cloned().collect();
    has.extend([2, 3].iter().flat_map(|n| said.windows(*n)).map(|some| some.join(" ")));
    let has = |word: &String| has.contains(word);
    let points = |one: &Words| {
        let strong: Vec<_> = one.strong.iter().filter(|word| has(word)).collect();
        let more = one.all.iter().filter(|word| has(word) && !one.strong.contains(word)).count();
        let (telling, whole) = (strong.iter().any(|word| !WIDE.contains(*word)), !WIDE.contains(&one.name) && has(&one.name));
        let enough = telling && (strong.len() > 1 || !strong.is_empty() && more > 1) || whole && more > 0;
        enough.then_some(2 * strong.len() + more + usize::from(whole))
    };
    let (mut best, mut at) = (0, None);
    for (i, points) in known.iter().enumerate().filter_map(|(i, one)| Some((i, points(one)?))) {
        if points > best {
            (best, at) = (points, Some(i));
        } else if points == best {
            // Two that fit equally well: nobody knows which one is meant.
            at = None;
        }
    }
    at
}

/// A skill the person has that could be offered, with words of its own, because they are compared beside the window.
struct Could<'a> {
    /// Its key in `OfferKept::no`.
    key: String,
    title: String,
    name: String,
    /// The start of it that counts.
    line: String,
    pick: Option<&'a Pick>,
    /// One of the person's own.
    own: bool,
}

/// The key of a part of something that was added.
fn key(ready: &Ready) -> String {
    format!("{}/{}", ready.pack, ready.key)
}

/// What can be offered: the skills that can be used now, but not those that were closed too often. `own` are the names and
/// lines of the person's skills, and `pick` gives the one of Luma's picks that a thing is.
fn could<'a>(ready: &[Ready], own: &[(&str, &str)], kept: &OfferKept, pick: &dyn Fn(&str) -> Option<&'a Pick>) -> Vec<Could<'a>> {
    let one = |key, title, name: &str, line: &str, pick, own| Could { key, title: short(title), name: name.into(), line: line.chars().take(LINE).collect(), pick, own };
    let added = ready.iter().filter(|r| !r.command && r.problem.is_empty()).map(|r| one(key(r), &r.title, &r.name, &r.line, pick(&r.pack), false));
    let own = own.iter().map(|(name, line)| one(format!("own/{name}"), name, name, line, None, true));
    added.chain(own).filter(|one| kept.no.get(&one.key).is_none_or(|n| *n < ENOUGH)).collect()
}

/// The person closed the line of this one.
fn closed(kept: &mut OfferKept, key: String) {
    let n = kept.no.entry(key).or_default();
    *n = n.saturating_add(1);
}

/// Those that were closed too often are offered again.
fn anew(kept: &mut OfferKept) {
    kept.no.retain(|_, n| *n < ENOUGH);
}

/// A title for a line.
fn short(title: &str) -> String {
    make::line(&title.chars().take(4 * TITLE).collect::<String>(), TITLE)
}

/// What `fits` has to know of each. One of Luma's own picks comes with words that say when it is meant, and one of the
/// person's own is known by its name and its line. Of what others wrote the line only adds to the name, because they can
/// write into it whatever they like.
fn known(all: &[Could]) -> Vec<Words> {
    let apart = |text: &str| {
        let mut seen = HashSet::new();
        text.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 2).map(stem).filter(|word| !WIDE.contains(word) && seen.insert(word.clone())).collect::<Vec<_>>()
    };
    let read: Vec<_> = all.iter().map(|one| (apart(&one.name), apart(&one.line))).collect();
    let mut often = HashMap::<&String, usize>::new();
    for (name, line) in &read {
        for word in name.iter().chain(line.iter().filter(|word| !name.contains(word))) {
            *often.entry(word).or_default() += 1;
        }
    }
    let own = |words: &[String]| words.iter().filter(|word| often[word] < SHARED).cloned().collect::<Vec<_>>();
    let phrase = |text: &str| text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(stem).collect::<Vec<_>>().join(" ");
    let one = |(one, (name, line)): (&Could, &(Vec<String>, Vec<String>))| match one.pick {
        Some(pick) => {
            let mut strong: Vec<String> = vec![];
            for word in pick.words.iter().map(|word| phrase(word)) {
                if !strong.contains(&word) {
                    strong.push(word);
                }
            }
            Words { name: phrase(&one.name), strong, all: apart(&format!("{} {}", pick.title, pick.about)) }
        }
        None if one.own => {
            let more = own(line).into_iter().filter(|word| !name.contains(word));
            Words { name: phrase(&one.name), strong: own(name).into_iter().chain(more).collect(), all: vec![] }
        }
        None => Words { name: phrase(&one.name), strong: own(name), all: own(line) },
    };
    all.iter().zip(&read).map(one).collect()
}

/// Runs once, when the window is there. From here on the box is listened to.
pub fn start(luma: &mut Luma, window: &mut Window, cx: &mut Context<Luma>) {
    let (view, own) = (cx.weak_entity(), window.window_handle());
    let keys = cx.intercept_keystrokes(move |event, window, cx| {
        if window.window_handle() == own && view.update(cx, |this, cx| this.market_offer_key(&event.keystroke, window, cx)).unwrap_or(false) {
            cx.stop_propagation();
        }
    });
    let typing = cx.subscribe_in(&luma.input.clone(), window, |this, _, event: &InputEvent, _, cx| if matches!(event, InputEvent::Change) { this.market_offer_typed(cx) });
    // It runs before each drawing, which says again whether the line is there.
    let drawn = cx.observe_self(|this, cx| {
        this.parts.market.offer.drew.set(false);
        // A message that waits for the end of an answer leaves the box without a word.
        let chat = this.current.clone();
        if this.parts.market.offer.had.contains(&chat) && this.input.read(cx).value().is_empty() {
            this.parts.market.offer.anew(&chat);
        }
    });
    luma.parts.market.offer._heard = vec![keys, typing, drawn];
    luma.end_loans(window, cx);
}

pub fn news(luma: &mut Luma, event: &Event, _: &mut Window, _: &mut Context<Luma>) {
    let offer = &mut luma.parts.market.offer;
    match event {
        Event::Sent { chat } if luma.current == *chat => offer.anew(chat),
        Event::Shown { chat } if offer.found.as_ref().is_none_or(|(_, of)| of != chat) => (offer.found, offer.look) = (None, None),
        _ => {}
    }
}

impl Luma {
    fn market_could(&self) -> Vec<Could<'static>> {
        // A pick is one for the whole thing, so for a plugin its words lead to none of its skills.
        let pick = |pack: &str| self.market_pack(pack).filter(|p| p.what == What::Skill).and_then(|p| picks::pick(&p.from));
        // The other one of two with the same name stands by itself in the list as `agents/name`, and is not the one that is meant.
        let own: Vec<_> = self.skills_on().into_iter().filter(|s| !s.name.contains('/')).map(|s| (s.name.as_str(), s.line.as_str())).collect();
        could(self.market_ready(), &own, &self.parts.market.kept.now.offer, &pick)
    }

    /// The skills that can be used now, by name and title. Of two with one name it is the person's own.
    pub fn market_usable(&self) -> Vec<(String, String)> {
        let own: Vec<_> = self.skills_on().into_iter().map(|s| (s.name.clone(), short(&s.name))).collect();
        let new = |r: &&Ready| !r.command && r.problem.is_empty() && !own.iter().any(|(name, _)| name.eq_ignore_ascii_case(&r.name));
        let added: Vec<_> = self.market_ready().iter().filter(new).map(|r| (r.name.clone(), self.market_pack(&r.pack).filter(|p| p.what == What::Plugin).map_or(short(&r.title), |p| format!("{}, of {}", short(&r.title), short(&p.title))))).collect();
        added.into_iter().chain(own).collect()
    }

    /// What a page calls the skill of this name, also while its copy is still being made.
    pub fn market_title(&self, name: &str) -> String {
        let is = |one: &str| one.eq_ignore_ascii_case(name);
        let added = self.market_ready().iter().find(|r| !r.command && is(&r.name) && !self.skills_on().into_iter().any(|s| is(&s.name)));
        short(added.map_or(name, |r| &r.title))
    }

    /// Something was written. When the person stops for a moment, the words are looked at.
    fn market_offer_typed(&mut self, cx: &mut Context<Self>) {
        let (text, chat) = (self.input.read(cx).value(), self.current.clone());
        let offer = &mut self.parts.market.offer;
        if text.trim().is_empty() {
            return offer.anew(&chat);
        }
        if text.starts_with('/') {
            return (offer.found, offer.look) = (None, None);
        }
        if offer.had.contains(&chat) {
            return;
        }
        offer.look = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let could = this.read_with(cx, |this, _| if this.parts.market.kept.now.offer.off { vec![] } else { this.market_could() }).unwrap_or_default();
            // Whatever is written, sent or opened meanwhile takes this back.
            let Some(key) = cx.background_spawn(async move { fits(&text, &known(&could)).map(|at| could[at].key.clone()) }).await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.current != chat {
                    return;
                }
                let offer = &mut this.parts.market.offer;
                offer.had.insert(chat.clone());
                offer.found = Some((key, chat));
                cx.notify();
            });
        }));
    }

    /// The key of what is offered here, if the person still has it.
    fn market_offered(&self) -> Option<Could<'static>> {
        let (key, _) = self.parts.market.offer.found.as_ref().filter(|(_, chat)| *chat == self.current)?;
        self.market_could().into_iter().find(|one| one.key == *key)
    }

    /// True when the key was meant for the line.
    fn market_offer_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let alone = key.modifiers == Modifiers { alt: true, ..Default::default() };
        if !alone || key.key != "u" || self.dialog_open || !self.parts.market.offer.drew.get() || !self.input.focus_handle(cx).is_focused(window) {
            return false;
        }
        self.market_offer_use(window, cx);
        true
    }

    /// Starts the message with the skill, and sends nothing.
    fn market_offer_use(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let begin = self.market_offered().map(|one| match self.market_ready().iter().find(|r| key(r) == one.key) {
            // Something of the person's own can have taken the first name since.
            Some(added) => format!("/{}", if self.skill_taken(&added.name) { &added.second } else { &added.name }),
            None => format!("/skill:{}", one.name),
        });
        self.parts.market.offer.found = None;
        if let Some(begin) = begin {
            let text = self.input.read(cx).value();
            self.write(format!("{begin} {}", text.trim_start()), window, cx);
        }
        cx.notify();
    }

    /// Hides the line for this message, and remembers that it was not wanted.
    fn market_offer_no(&mut self, cx: &mut Context<Self>) {
        if let Some((key, _)) = self.parts.market.offer.found.take() {
            // If that cannot be written down, it is only offered once more.
            let _ = self.market_keep(|record| closed(&mut record.offer, key));
        }
        cx.notify();
    }

    /// Drawn over the box when nothing else stands there.
    pub fn market_offer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let title = self.market_offered()?.title;
        if self.dialog_open || self.chat().is_none_or(|c| c.running() || c.asking()) || self.input.read(cx).value().starts_with('/') {
            return None;
        }
        self.parts.market.offer.drew.set(true);
        let take = button("offer-use", "Use").tooltip("Alt+U").accessibility_label(format!("Use {title}")).ghost().on_click(cx.listener(|this, _, window, cx| this.market_offer_use(window, cx)));
        let no = Button::new("offer-no").ghost().xsmall().icon(IconName::Close).tooltip("Hide it for this message").accessibility_label("Hide this offer").on_click(cx.listener(|this, _, _, cx| this.market_offer_no(cx)));
        Some(row().w_full().h(px(28.)).gap_2().child(small().min_w_0().truncate().child(format!("{title} fits this."))).child(take).child(div().flex_1()).child(no).into_any_element())
    }

    /// Its switch in Settings.
    pub fn market_offer_setting(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let kept = &self.parts.market.kept.now.offer;
        let switch = Switch::new("offer-skills").checked(!kept.off).on_click(cx.listener(|this, on: &bool, window, cx| {
            this.parts.market.offer.found = None;
            if let Err(why) = this.market_keep(|record| record.offer.off = !*on) {
                this.fail(why, window, cx);
            }
            cx.notify();
        }));
        let line = entry_more("Suggest skills", "A line over the message box when one fits.", "This PC decides it. No model is asked.", switch);
        let gone = kept.no.values().filter(|n| **n >= ENOUGH).count();
        let again = (gone > 0 && !kept.off).then(|| {
            let (words, name) = if gone == 1 { ("1 is not offered any more.".into(), "Offer it again") } else { (format!("{gone} are not offered any more."), "Offer them again") };
            let act = button("offer-again", name).ghost().on_click(cx.listener(|this, _, window, cx| {
                if let Err(why) = this.market_keep(|record| anew(&mut record.offer)) {
                    this.fail(why, window, cx);
                }
                cx.notify();
            }));
            row().pb_3().gap_2().child(small().child(words)).child(act)
        });
        Some(col().child(line).children(again).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{Could, ENOUGH, OfferKept, TITLE, Words, anew, closed, could, fits, known, short, stem, words};
    use crate::market::{Pick, Record, sample};
    use serde::Deserialize;
    use std::time::Instant;

    #[derive(Deserialize)]
    struct Picks {
        skills: Vec<Pick>,
    }

    /// The person added all of Luma's picks, and has some that others or they themselves wrote.
    const OTHERS: [(&str, &str); 6] = [
        ("release-notes", "Writes release notes from the commits since the last version. Use when a new version goes out."),
        ("code-review", "Reviews code changes for bugs, security and style. Use when the user asks for a review of a diff or a pull request."),
        ("seo-audit", "Audits a site for search engines: titles, keywords, links, page speed. Use when the user wants to rank better or asks why a page is not found."),
        ("naming-functions", "Names functions in a database of a disassembler from what they do. Use for unnamed functions."),
        ("campaign-plan", "Plans a marketing campaign: goals, audience, channels, budget, dates. Use when launching something or asking for a marketing plan."),
        ("trip", "Plans a trip: route, hotels, what to pack."),
    ];

    fn title(text: &str) -> Option<String> {
        let picks: Picks = serde_json::from_str(include_str!("picks.json")).unwrap();
        let mut all: Vec<_> = picks.skills.iter().map(|p| Could { key: p.path.clone(), title: p.title.clone(), pick: Some(p), ..one_of(p.path.rsplit('/').next().unwrap(), "Use this skill when the user asks for it.", false) }).collect();
        all.extend(OTHERS.iter().map(|(name, line)| Could { key: name.to_string(), ..one_of(name, line, true) }));
        fits(text, &known(&all)).map(|at| all[at].title.clone().into())
    }

    /// Eighty messages as a person writes them: which skill each is for, or none.
    const FOR: [(&str, &str); 32] = [
        ("here are my notes from the meeting with the bank, make minutes", "Minutes from notes"),
        ("write a short newsletter and a blog post about our new opening hours", "Posts and newsletters"),
        ("write the process down as a checklist so a colleague can take over", "Write down a routine"),
        ("make this prompt better, the instructions are unclear", "Sharpen a request"),
        ("is this claim a fact or made up, i want proof", "Check the facts"),
        ("i have an idea for an app, brainstorm with me", "Think an idea through"),
        ("compare these two phones and tell me the difference", "Compare with others"),
        ("we move in march, what are the risks and what is the worst case", "What could go wrong"),
        ("i have an exam on friday, quiz me on chapter 3", "Study from notes"),
        ("look at this csv and tell me what the columns mean", "What is in a table"),
        ("turn this into a dashboard with a few charts", "Charts from a table"),
        ("build a landing page for my bakery, one html file", "A page with a look"),
        ("pick colors and fonts for a wedding invitation", "Ten ready themes"),
        ("draw a mind map of moving to another city", "Flow chart, mind map"),
        ("what do you think of my new logo, be honest", "Opinion on a design"),
        ("write an ida script that lists all functions without a name", "Scripts for IDA"),
        ("fill in this pdf form for me", "PDF files"),
        ("make a powerpoint about our trip, 8 slides", "Slides"),
        ("the formula in this excel sheet is wrong, fix it", "Excel tables"),
        ("sum up the call with the landlord, who does what until when", "Minutes from notes"),
        ("these are my notes of the call, turn them into an agenda for next time", "Minutes from notes"),
        ("make a chart and a graph out of these numbers", "Charts from a table"),
        ("here is a spreadsheet with data from the club, what stands out", "What is in a table"),
        ("i need a website with a landing page for my band", "A page with a look"),
        ("give me a palette and fonts for a birthday invitation", "Ten ready themes"),
        ("write down how we do the backup as a checklist", "Write down a routine"),
        ("rephrase this prompt so the model gets it", "Sharpen a request"),
        ("give me your opinion on this mockup", "Opinion on a design"),
        ("change the title in this docx, it is a word file", "Word files"),
        ("write the release notes for the new version from the commits", "release-notes"),
        ("look over this diff for bugs and security before i make the pull request", "code-review"),
        ("book hotels and find a route through italy", "trip"),
    ];
    const NONE: [&str; 48] = [
        "why does this function return null when the list is empty",
        "check the source code of this project for files nobody uses",
        "the call to the server takes ten minutes, why is it so slow",
        "add a column to the data table in the settings window",
        "read the change notes and tell me what changed for editors",
        "which ticket takes the most time in the new round",
        "what is a good price for a used bike right now",
        "hi, how are you today, slept well?",
        "thanks, that works now, good job",
        "find the pattern of this function again, the old signature is broken",
        "the post request fails with a 404, look at the form",
        "fix the layout of this window, the button is cut off",
        "write a test that checks if the file exists",
        "the design of this class is bad, make it simpler",
        "explain to me what a hash table is",
        "rename the variables in this script and run it again",
        "what if the pointer is null here, does it crash",
        "my plugin crashes when the editor starts, here is the log",
        "draw the progress bar over the picture in red",
        "why does ida show this function in red",
        "call the dentist and note the date in the calendar",
        "add a note at this call in ida that it takes the reader pointer",
        "when i press the button the post request is sent twice",
        "fill in the form fields automatically when the window opens",
        "what if i use the concept of locks here",
        "draw a line between the steps in the window",
        "the request does not follow the instructions of the api",
        "the letter e is missing in the word document",
        "the button for the newsletter in my app sends an empty form",
        "can you make a list of all rooms with their seats",
        "it says access denied when i start the program as a guest",
        "the request times out after a minute, raise the limit",
        "move the progress bar a bit to the left and make it thinner",
        "what does this register hold after the call returns",
        "note the address and jump to the next function",
        "fill the array with zeros before the first use",
        "press enter to send does not work in the new box",
        "the letters overlap in the title when the window is small",
        "why is the font so blurry on my second screen",
        "give me the instructions for installing this on another pc",
        "the concept of this lock is not clear to me, explain the steps",
        "draw the outline around the button only when it is visible",
        "the data in this column has the wrong type",
        "set the theme of the terminal to dark",
        "the graph in the usage page shows nothing for today",
        "my sister wants to watch a film tonight, any idea",
        "write the numbers from one to ten in spanish",
        "check the claim in the comment, does the code really do that",
    ];

    #[test]
    fn what_is_offered_fits() {
        let wrong: Vec<_> = NONE.iter().filter_map(|text| Some((text, title(text)?))).collect();
        let found: Vec<_> = FOR.iter().map(|(text, right)| (text, right, title(text))).collect();
        let others: Vec<_> = found.iter().filter(|(_, right, got)| got.as_deref().is_some_and(|got| got != **right)).collect();
        let right = found.iter().filter(|(_, right, got)| got.as_deref() == Some(**right)).count();
        // "Check the claim" is how one asks for facts, too, and a rule cannot tell that a comment in code is meant.
        assert!(wrong.len() < 2 && others.is_empty(), "wrong: {wrong:?} {others:?}");
        assert!(right >= 28, "{right} of 32: {:?}", found.iter().filter(|(.., got)| got.is_none()).collect::<Vec<_>>());
    }

    #[test]
    fn words_lose_their_endings() {
        let same = |all: &[&str]| all.iter().all(|word| stem(word) == stem(all[0]));
        assert!(same(&["compare", "compares", "comparing", "Compared"]) && same(&["split", "splitting", "splits"]) && same(&["call", "calling", "called"]) && same(&["risk", "risks"]) && same(&["theme", "themes"]));
        assert!(stem("theme") != stem("them") && stem("notes") != stem("not") && stem("minutes") != stem("minute") && stem("string") == "string" && stem("need") == "need" && stem("is") == "is");
    }

    #[test]
    fn only_the_persons_own_words_count() {
        assert_eq!(words("Make it\n> minutes of the meeting\nlike `the meeting` @notes.md https://a.example/minutes src/minutes.rs"), ["make", "it", "like"]);
        assert_eq!(words("look ```rust\nthe minutes\n``` again"), ["look", "again"]);
        assert_eq!(words("in five minutes, 10 minutes, the minutes"), ["in", "five", "minute", "10", "minute", "the", "minutes"]);
        assert_eq!(words(&"meeting ".repeat(1000)).len(), 300);
        assert_eq!(title("minutes of the"), None);
        assert!(title("Write minutes of the meeting").is_some() && title("> minutes of the meeting\nwhat do you think").is_none());
    }

    fn one_of(name: &str, line: &str, own: bool) -> Could<'static> {
        Could { key: String::new(), title: name.into(), name: name.into(), line: line.into(), pick: None, own }
    }

    fn one(name: &str, strong: &[&str], all: &[&str]) -> Words {
        let own = |words: &[&str]| words.iter().map(|w| w.to_string()).collect();
        Words { name: name.into(), strong: own(strong), all: own(all) }
    }

    #[test]
    fn two_words_that_belong_together_count_as_one() {
        let known = [one("flow chart", &["flow chart", "draw"], &[])];
        assert_eq!([fits("please draw me a flow chart", &known), fits("please draw a chart of the flow", &known), fits("i want a flow chart now", &known)], [Some(0), None, None]);
        // Two that fit equally well: none.
        let two = [one("a", &["tide", "moon"], &[]), one("b", &["tide", "moon"], &[])];
        assert_eq!((fits("the tide and the moon", &two), fits("the tide and the moon", &two[..1])), (None, Some(0)));
        // Its whole name and one word more, or one strong word and two more.
        let name = [one("trip", &["trip"], &["route", "hotel"])];
        assert_eq!([fits("plan a trip and the route", &name), fits("plan a trip for us two", &name), fits("a route with one hotel", &name)], [Some(0), None, None]);
    }

    #[test]
    fn a_stuffed_line_gains_little() {
        let stuffed = "function null list pointer window button log table round ticket amount crash file error rename variable script signature server request hash reader credit bar layout";
        let kit = |own| [one_of("helper-kit", stuffed, own)];
        assert!(NONE.iter().all(|text| fits(text, &known(&kit(false))).is_none()));
        // The person's own line is not written to be offered often, so two words of it are enough.
        assert_eq!([false, true].map(|own| fits("the ticket has no amount on it", &known(&kit(own)))), [None, Some(0)]);
        // What three of them have tells none of them apart.
        let same = ["marketing-ads", "marketing-mail", "marketing-radio"].map(|name| one_of(name, "Marketing for customers", false));
        assert!(known(&same).iter().all(|one| one.strong.len() == 1 && one.all.is_empty()));
    }

    #[test]
    fn only_what_can_be_used_is_offered() {
        let record: Record = serde_json::from_str(include_str!("record.sample.json")).unwrap();
        let picks: Picks = serde_json::from_str(include_str!("picks.json")).unwrap();
        let mut ready = sample::ready(&record);
        // Its copy is still being made.
        ready.iter_mut().find(|r| r.name == "flow-chart").unwrap().problem = "Try again in a moment.".into();
        let own = [("table", "Turns a list into a table.")];
        let pick = |pack: &str| (pack == "k3f9a2c1").then(|| &picks.skills[0]);
        let keys = |kept: &OfferKept| could(&ready, &own, kept, &pick).into_iter().map(|one| one.key).collect::<Vec<_>>();
        let mut kept = OfferKept::default();
        let all = keys(&kept);
        assert!(all.contains(&"k3f9a2c1/skill:".into()) && all.contains(&"h8r4t1z6/skill:skills/draft".into()) && all.contains(&"own/table".into()));
        // No command, nothing that is off, and nothing without its copy.
        assert!(!all.iter().any(|key| key.contains("command:") || key.contains("headlines")));
        assert_eq!(all.len(), 1 + ready.iter().filter(|r| !r.command && r.name != "flow-chart").count());
        assert_eq!(could(&ready, &own, &kept, &pick).iter().filter(|one| one.pick.is_some()).count(), 1);
        // Closed three times, it stays away until the person wants it back.
        for n in 1..=ENOUGH + 1 {
            closed(&mut kept, "k3f9a2c1/skill:".into());
            assert_eq!(keys(&kept).contains(&"k3f9a2c1/skill:".into()), n < ENOUGH);
        }
        closed(&mut kept, "own/table".into());
        anew(&mut kept);
        assert_eq!((keys(&kept), kept.no.len()), (all, 1));
    }

    #[test]
    fn a_title_fits_into_a_line() {
        assert_eq!((short("Minutes from\u{200B} notes"), short(&"a word ".repeat(100_000)).chars().count()), ("Minutes from notes".into(), TITLE));
    }

    #[test]
    fn many_skills_do_not_hold_up_the_window() {
        let names: Vec<_> = (0..200).map(|n| format!("skill-{n} topic{n}")).collect();
        let line = "Drafts reports, letters and summaries for customers, checks numbers against sources and says what is missing. Use it when somebody asks for a report, a letter or a summary of a long thread.";
        let (own, kept): (Vec<_>, _) = (names.iter().map(|name| (name.as_str(), line)).collect(), OfferKept::default());
        let text = "here are my notes from the meeting with the bank, ".repeat(40);
        let took = (0..30).map(|_| {
            let from = Instant::now();
            let all = could(&[], &own, &kept, &|_| None);
            let window = from.elapsed();
            assert_eq!(fits(&text, &known(&all)), None);
            (window, from.elapsed())
        });
        let (window, all) = took.min_by_key(|(_, all)| *all).unwrap();
        println!("200 skills: {window:?} of {all:?} in the window");
        assert!(window.as_micros() < 2000 && all.as_millis() < 100, "{window:?} {all:?}");
    }
}
