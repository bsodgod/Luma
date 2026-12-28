//! Under an answer that wanted a program which is packed. A model is told beforehand which files are not there, so it says so
//! in its answer, or a step of it fails.

use super::super::find::plain_line;
use super::super::{Pack, Ready, names};
use super::called;
use crate::Luma;
use crate::chat::quote::unpack;
use crate::chat::{End, Message, ToolState};
use crate::features::Event;
use crate::look::*;
use crate::skills::When;
use gpui_kit::component::Icon;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::HashMap;

/// Names that files of any project have. Such a one counts only with its folder in front.
const COMMON: [&str; 34] = [
    "__init__", "__main__", "app", "build", "check", "cli", "common", "config", "convert", "create", "demo", "example", "generate", "helper", "helpers", "index", "init", "install", "lib", "main", "package", "run", "script", "server", "setup",
    "start", "test", "tests", "tool", "update", "util", "utils", "validate", "verify",
];

/// Words that say by themselves that something is not to be had, and those that do so after a "not".
const LACKS: [&str; 20] = [
    "missing", "unavailable", "inaccessible", "packed", "without", "unable", "allowed", "allow it", "allow them", "no access", "no permission", "there is no", "i need", "would need", "fehlt", "fehlen", "ohne", "ich brauche", "es gibt kein",
    "kein zugriff",
];
const NOT: [&str; 34] = [
    "here", "there", "available", "accessible", "allow", "permitted", "exist", "present", "included", "installed", "find", "found", "run", "ran", "start", "execute", "executed", "use", "access", "open", "load", "have", "da", "hier",
    "verf\u{fc}gbar", "vorhanden", "erlaubt", "gefunden", "finden", "ausf\u{fc}hren", "ausgef\u{fc}hrt", "starten", "nutzen", "verwenden",
];

/// The packed files of each thing, by its id and version. None: they are being asked for.
#[derive(Default)]
pub struct Packed(HashMap<(String, String), Option<Vec<String>>>);

/// Whether a file is named in a text, and not only a part of a longer name.
fn says(text: &str, name: &str) -> bool {
    let inside = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    text.match_indices(name).any(|(at, _)| !text[..at].ends_with(|c| inside(c) || c == '.') && !text[at + name.len()..].starts_with(inside))
}

/// What a text has to hold so that this file is meant: its name, or with its folder if many files are called so. `folder` is
/// that of the whole thing. `sure`: the person started the thing, so it is no file of the project that happens to be called so.
fn known_by(path: &str, folder: &str, sure: bool) -> Option<String> {
    let name = names::last(path);
    let stem = name.split('.').next().unwrap_or_default().to_lowercase();
    if sure && name.contains('.') && !COMMON.contains(&stem.as_str()) {
        return Some(name.into());
    }
    let over = path.strip_suffix(name).map(|dir| names::last(dir.trim_end_matches('/'))).filter(|dir| !dir.is_empty()).unwrap_or(folder);
    (!over.is_empty()).then(|| format!("{over}/{name}"))
}

/// The packed file that one of these texts names.
fn named<'a>(texts: &[String], packed: &'a [String], folder: &str, sure: bool) -> Option<&'a str> {
    let is = |path: &&str| known_by(path, folder, sure).is_some_and(|name| texts.iter().any(|text| says(text, &name))) || sure && texts.iter().any(|text| names::folder_said(text, path));
    packed.iter().map(String::as_str).find(is)
}

/// With the strokes of Windows turned, also where they stand twice.
fn turned(text: &str) -> String {
    text.replace('\\', "/").replace("//", "/")
}

/// Whether a sentence says that something is not to be had.
fn lacking(sentence: &str) -> bool {
    let low = sentence.to_lowercase().replace('\u{2019}', "'").replace("n't", " not").replace("cannot", "can not");
    let after = |not: &str| low.split_once(not).is_some_and(|(_, rest)| NOT.iter().any(|word| says(rest, word)));
    LACKS.iter().any(|word| says(&low, word)) || after(" not ") || after(" nicht ")
}

/// The sentences of an answer. What stands in a list goes with the words before it.
fn sentences(reply: &str) -> Vec<String> {
    let (mut all, mut over) = (vec![], "");
    for line in reply.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let listed = ["- ", "* ", "+ "].iter().any(|sign| line.starts_with(sign)) || line.starts_with(|c: char| c.is_ascii_digit());
        if !listed {
            over = if line.ends_with(':') { line } else { "" };
        }
        let over = if listed { over } else { "" };
        all.extend(line.split_inclusive([' ', '\t']).fold(vec![String::new()], |mut all, word| {
            all.last_mut().into_iter().for_each(|last| last.push_str(word));
            if word.trim_end().ends_with(['.', '!', '?']) {
                all.push(String::new());
            }
            all
        }).into_iter().filter(|s| !s.is_empty()).map(|s| format!("{over} {s}")));
    }
    all
}

/// What an answer says about files that it did not get: the steps that failed, and its own words where they say so. Those
/// that a step got to are the others: such a file is there under this name. Nothing while it runs.
fn complaints(m: &Message) -> (Vec<String>, Vec<String>) {
    if m.end == End::Running {
        return Default::default();
    }
    let steps = |state| m.tools.iter().filter(move |t| t.state == state).flat_map(|t| [turned(&t.title), turned(&t.args.to_string())]);
    let words = sentences(&m.reply).into_iter().filter(|s| lacking(s)).map(|s| turned(&s));
    (steps(ToolState::Failed).chain(words).collect(), steps(ToolState::Done).collect())
}

/// The packed file that an answer wanted.
fn missed<'a>((lacks, got): &(Vec<String>, Vec<String>), packed: &'a [String], folder: &str, sure: bool) -> Option<&'a str> {
    let left: Vec<_> = packed.iter().filter(|path| named(got, std::slice::from_ref(path), folder, sure).is_none()).collect();
    left.into_iter().find_map(|path| named(lacks, std::slice::from_ref(path), folder, sure))
}

/// The folder a thing is called by.
fn folder_of(pack: &Pack) -> &str {
    let folder = pack.from.path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default();
    if folder.is_empty() { &pack.name } else { folder }
}

/// Whether a message starts with this name.
fn starts(prompt: &str, name: &str) -> bool {
    prompt.strip_prefix('/').is_some_and(|rest| {
        let rest = rest.strip_prefix("skill:").unwrap_or(rest);
        !name.is_empty() && rest.get(..name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name)) && !rest[name.len()..].starts_with(|c: char| !c.is_whitespace())
    })
}

/// Whether chats have the thing without its programs.
fn locked(pack: &Pack) -> bool {
    pack.yes.is_empty() && pack.off.is_empty()
}

/// The name by which one of these messages started the thing, the last one first.
fn started(pack: &Pack, ready: &[Ready], prompts: &[String]) -> Option<String> {
    let names = |prompt: &String| ready.iter().filter(|r| r.pack == pack.id).flat_map(|r| [&r.name, &r.second]).find(|name| starts(prompt, name)).cloned();
    prompts.iter().rev().find_map(names)
}

/// The things without their programs that messages can use: what the person started first, with the name they used, then what
/// models pick by themselves.
fn wanted_of<'a>(packs: &'a [Pack], ready: &[Ready], prompts: &[String]) -> Vec<(&'a Pack, Option<String>)> {
    let fits = |pack: &Pack| pack.when.values().any(|when| *when == When::Fits);
    let mut all: Vec<_> = packs.iter().filter(|p| locked(p)).map(|p| (p, started(p, ready, prompts))).filter(|(p, name)| name.is_some() || fits(p)).collect();
    all.sort_by_key(|(_, name)| name.is_none());
    all
}

/// The messages that begin with a name.
fn prompts(messages: &[Message]) -> Vec<String> {
    messages.iter().map(|m| unpack(&m.prompt).1).filter(|p| p.starts_with('/')).collect()
}

impl Luma {

    /// Finds out which files are packed in what a chat can use. That takes the kept original, so it is done before anybody
    /// draws an answer.
    fn wanted_reads(&mut self, chat: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.iter().find(|c| c.known.id == chat) else { return };
        let packs = &self.parts.market.kept.now.packs;
        if !packs.iter().any(locked) {
            return;
        }
        let new: Vec<_> = wanted_of(packs, &self.market_ready(), &prompts(&chat.messages)).into_iter().map(|(p, _)| (p.id.clone(), p.commit.clone())).filter(|key| !self.parts.market.view.packed.0.contains_key(key)).collect();
        for key in new {
            let read = self.market_original(&key.0, false, cx);
            self.parts.market.view.packed.0.insert(key.clone(), None);
            cx.spawn(async move |this, cx| {
                let read = read.await;
                let _ = this.update(cx, |this, cx| {
                    let packed = &mut this.parts.market.view.packed.0;
                    match read {
                        Ok((_, look)) => drop(packed.insert(key, Some(look.packed.clone()))),
                        // The next answer asks again.
                        Err(_) => drop(packed.remove(&key)),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Under an answer that wanted a program which is packed.
    pub fn market_wanted(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        // This is asked for each answer whenever the window is drawn, so whatever says no at once comes first.
        let (packs, view) = (&self.parts.market.kept.now.packs, &self.parts.market.view);
        let packed = |pack: &Pack| view.packed.0.get(&(pack.id.clone(), pack.commit.clone())).and_then(|p| p.as_deref()).filter(|p| !p.is_empty());
        if view.packed.0.is_empty() || !packs.iter().any(|pack| locked(pack) && packed(pack).is_some()) {
            return None;
        }
        let messages = &self.chat()?.messages;
        let texts = complaints(messages.get(at)?);
        if !packs.iter().filter(|p| locked(p)).any(|p| packed(p).is_some_and(|files| missed(&texts, files, folder_of(p), true).is_some())) {
            return None;
        }
        let all = wanted_of(packs, &self.market_ready(), &prompts(&messages[..=at]));
        let (pack, name, file) = all.into_iter().find_map(|(pack, name)| {
            let file = missed(&texts, packed(pack)?, folder_of(pack), name.is_some())?;
            Some((pack, name, file))
        })?;
        let words = format!("{} wanted {}, which is packed.", called(pack), plain_line(names::last(file), 80));
        let id = pack.id.clone();
        let look = button(("market-wanted", at), "Look at it").ghost().on_click(cx.listener(move |this, _, window, cx| {
            this.market_in_yours(id.clone(), window, cx);
            this.market_change_allow(&id, name.clone(), window, cx);
        }));
        let icon = Icon::empty().path("icons/book-open.svg").flex_none().size(px(13.)).text_color(rgb(DIM));
        Some(row().gap_1().pt_2().child(icon).child(small().px_1().min_w_0().child(words)).child(look).into_any_element())
    }
}

pub fn news(luma: &mut Luma, event: &Event, _: &mut Window, cx: &mut Context<Luma>) {
    if let Event::Shown { chat } | Event::Sent { chat } | Event::Ended { chat, .. } = event {
        luma.wanted_reads(chat, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{complaints, known_by, lacking, missed, named, prompts, says, sentences, starts, turned, wanted_of};
    use crate::chat::{End, Message, Tool, ToolState};
    use crate::market::{Pack, Ready};
    use crate::skills::When;
    use serde_json::json;

    /// An answer with these steps, each with whether it got what it wanted.
    fn answer(steps: &[(&str, bool)], reply: &str) -> Message {
        let tool = |(command, done): &(&str, bool)| Tool { id: "1".into(), title: format!("bash {command}").into(), says: String::new(), args: json!({ "command": command }), state: if *done { ToolState::Done } else { ToolState::Failed }, said: String::new(), step: Default::default() };
        let mut m = Message::default();
        (m.tools, m.reply, m.end) = (steps.iter().map(tool).collect(), reply.into(), End::Done);
        m
    }

    #[test]
    fn an_answer_wants_a_program_when_it_says_so() {
        let files = packed(&["scripts/add.py", "scripts/draw.py"]);
        let of = |steps: &[(&str, bool)], reply: &str| missed(&complaints(&answer(steps, reply)), &files, "flow-chart", true);
        let one = Some("scripts/add.py");
        assert_eq!(of(&[("python scripts/add.py out.json", false)], "Done by hand."), one);
        for reply in [
            "I couldn't run `scripts/add.py`, because it isn't here.",
            "I can\u{2019}t use scripts/add.py. So I wrote it by hand.",
            "The script scripts/add.py is packed.",
            "There is no scripts/add.py in the folder.",
            "scripts\\add.py is missing.",
            "These files are not available:\n\n- scripts/add.py\n- a.txt",
            "Ich konnte scripts/add.py nicht ausf\u{fc}hren.",
            "To check it I need scripts/add.py.",
        ] {
            assert_eq!(of(&[], reply), one, "{reply}");
        }
        for reply in ["I wrote scripts/add.py for you.", "I did not change scripts/add.py.", "Run scripts/add.py to see it.", "The chart is ready. It is not packed with details.\nSee add.py.", "I unpacked scripts/add.py.", ""] {
            assert_eq!(of(&[], reply), None, "{reply}");
        }
        assert_eq!((of(&[], "There is no scripts folder here."), of(&[("ls scripts/", false)], "I wrote it by hand.")), (one, one));
        // It got to one of that name, so there is one beside the packed one. The other file is still wanted.
        assert_eq!(of(&[("python scripts/add.py", false), ("python scripts/add.py", true)], "At first scripts/add.py was not found."), None);
        assert_eq!(of(&[("python scripts/add.py", true)], "But scripts/draw.py is missing."), Some("scripts/draw.py"));
        let mut runs = answer(&[("python add.py", false)], "add.py is missing.");
        runs.end = End::Running;
        assert_eq!(complaints(&runs), (vec![], vec![]));
    }

    #[test]
    fn sentences_are_taken_one_by_one() {
        assert_eq!(sentences("One a.py. Two!\n\nThree:\n- x\n2) y\nFour").iter().map(|s| s.trim()).collect::<Vec<_>>(), ["One a.py.", "Two!", "Three:", "Three: - x", "Three: 2) y", "Four"]);
        assert!(lacking("It isn't there") && lacking("we cannot open it") && !lacking("It is not odd") && !lacking("I noted it here"));
    }

    #[test]
    fn what_the_person_started_comes_first_with_the_name_they_used() {
        let pack = |id: &str, when: When| Pack { id: id.into(), when: [("skill:a".to_string(), when)].into(), ..Default::default() };
        let ready = |of: &str, name: &str| Ready { pack: of.into(), key: String::new(), command: false, name: name.into(), second: format!("{of}-{name}"), title: String::new(), line: String::new(), when: When::Asked, size: (0, 0), file: Default::default(), needs_helpers: false, problem: String::new() };
        let packs = [pack("fits", When::Fits), pack("asked", When::Asked), pack("kit", When::Asked), Pack { yes: "x".into(), ..pack("allowed", When::Fits) }, Pack { off: "Why.".into(), ..pack("off", When::Fits) }];
        let all = [ready("kit", "draft"), ready("kit", "headlines"), ready("allowed", "x")];
        let of = |said: &[&str]| {
            let message = |words: &&str| {
                let mut m = Message::default();
                m.prompt = words.to_string().into();
                m
            };
            let said: Vec<_> = said.iter().map(message).collect();
            wanted_of(&packs, &all, &prompts(&said)).into_iter().map(|(p, name)| (p.id.clone(), name)).collect::<Vec<_>>()
        };
        let kit = |name: &str| vec![("kit".to_string(), Some(name.to_string())), ("fits".into(), None)];
        assert_eq!(of(&["hello", "see /draft"]), [("fits".to_string(), None)]);
        assert_eq!(of(&["/draft a text", "/headlines for it", "thanks"]), kit("headlines"));
        assert_eq!(of(&["/kit-draft a text"]), kit("kit-draft"));
    }

    fn packed(all: &[&str]) -> Vec<String> {
        all.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn a_packed_file_is_known_by_its_name() {
        let files = packed(&["scripts/add.py", "scripts/check.mjs", "main.py"]);
        let of = |text: &str| named(&[turned(text)], &files, "flow-chart", true);
        assert_eq!(of("I could not run scripts/add.py, because it is not here."), Some("scripts/add.py"));
        assert_eq!(of(r#"{"command":"python \"C:\\made\\files\\flow-chart\\scripts\\add.py\" out.json"}"#), Some("scripts/add.py"));
        assert_eq!(of("python add.py"), Some("scripts/add.py"));
        // Others are called so too.
        assert_eq!((of("node check.mjs"), of("node scripts/check.mjs")), (None, Some("scripts/check.mjs")));
        assert_eq!((of("python main.py"), of("python src/main.py"), of("python flow-chart/main.py")), (None, None, Some("main.py")));
    }

    #[test]
    fn what_a_model_only_may_have_picked_needs_the_folder_too() {
        let files = packed(&["scripts/add.py"]);
        let of = |text: &str| named(&[turned(text)], &files, "flow-chart", false);
        assert_eq!((of("I changed add.py for you."), of("I changed src/add.py.")), (None, None));
        assert_eq!(of("There is no scripts/add.py here."), Some("scripts/add.py"));
    }

    #[test]
    fn what_only_looks_like_it_does_not_count() {
        let files = packed(&["scripts/add.py"]);
        let of = |text: &str| named(&[turned(text)], &files, "x", true);
        assert!([of("All done."), of("I wrote my-add.py for you."), of("add.pyc"), of("add_py"), of("readd.py"), of("")].iter().all(Option::is_none));
        assert!(says("(add.py)", "add.py") && says("add.py.", "add.py") && says("`add.py`:", "add.py") && !says("x.add.py", "add.py"));
        assert_eq!(named(&[], &files, "x", true), None);
        assert_eq!(named(&["add.py".into()], &[], "x", true), None);
    }

    #[test]
    fn a_name_without_an_ending_needs_its_folder() {
        assert_eq!(known_by("bin/tidy", "kit", true).as_deref(), Some("bin/tidy"));
        assert_eq!(known_by("Makefile", "kit", true).as_deref(), Some("kit/Makefile"));
        assert_eq!(known_by("a/b/index.test.js", "kit", true).as_deref(), Some("b/index.test.js"));
        assert_eq!((known_by("Makefile", "", true), known_by("tidy-up.sh", "", true).as_deref()), (None, Some("tidy-up.sh")));
    }

    #[test]
    fn a_message_starts_with_one_name_only() {
        assert!(starts("/minutes these notes", "minutes") && starts("/Minutes", "minutes") && starts("/skill:minutes\nx", "minutes") && starts("/writing-kit:review a.md", "writing-kit:review"));
        assert!(!starts("/minutes-two x", "minutes") && !starts("minutes", "minutes") && !starts("/minutes", "") && !starts("/é", "mi") && !starts("see /minutes", "minutes"));
    }
}
