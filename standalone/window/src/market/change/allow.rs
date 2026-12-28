//! The programs of a thing before a chat gets them: each can be read here first, and what this PC lacks for them is said.

use super::super::find::plain_line;
use super::super::kept::CHANGED;
use super::super::plugin::{marked, programs};
use super::super::plain::commas;
use super::super::{Load, Look, Pack, Verdict, Via, lines, names};
use super::take::doubts;
use super::{Again, Inside, Open, Stage};
use crate::Luma;
use crate::bringin::size;
use crate::dialog::{body, foot, once};
use crate::look::*;
use crate::skills::When;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::{Component, Path};
use std::sync::Arc;

/// What a program can need, and the files by which this PC has it.
const TOOLS: [(&str, &[&str]); 5] = [("Python", &["python", "py"]), ("Ruby", &["ruby"]), ("Java", &["java"]), ("PHP", &["php"]), ("Git for Windows", &["git", "bash"])];

pub struct Allow {
    pub load: Arc<Load>,
    pub look: Arc<Look>,
    lacks: Vec<&'static str>,
    /// An answer in a chat wanted them, and by this name the next message starts it again.
    wanted: Option<String>,
    pub busy: bool,
    failed: String,
}

/// Whether a need is this tool, or a sentence that begins with it.
fn asks(need: &str, tool: &str) -> bool {
    need.strip_prefix(tool).is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
}

/// Whether what lies there only bears the name: Windows leads from there to its shop, or into Linux.
fn hollow(folder: &Path, file: &str) -> bool {
    folder.components().any(|part| matches!(part, Component::Normal(name) if name.eq_ignore_ascii_case("WindowsApps") || (file == "bash" && name.eq_ignore_ascii_case("System32"))))
}

/// The tools among these needs that are in no folder of `path`, which is the text of PATH.
pub fn lacking(needs: &[String], path: &str, there: impl Fn(&Path) -> bool) -> Vec<&'static str> {
    let folders: Vec<_> = path.split(';').map(|folder| Path::new(folder.trim().trim_matches('"'))).filter(|folder| !folder.as_os_str().is_empty()).collect();
    let has = |file: &&str| folders.iter().filter(|folder| !hollow(folder, file)).any(|folder| ["exe", "cmd", "bat"].iter().any(|end| there(&folder.join(format!("{file}.{end}")))));
    TOOLS.iter().filter(|(tool, files)| needs.iter().any(|need| asks(need, tool)) && !files.iter().any(&has)).map(|(tool, _)| *tool).collect()
}

/// The same for this PC. It looks at the disk, so never while drawing.
pub fn lacks(look: &Look) -> Vec<&'static str> {
    if look.packed.is_empty() { vec![] } else { lacking(&look.pc, &std::env::var("PATH").unwrap_or_default(), Path::is_file) }
}

/// "They need Python, which is not on this PC."
pub fn lack_line(lacks: &[&str], programs: usize) -> Option<String> {
    let (who, are) = (if programs == 1 { "It needs" } else { "They need" }, if lacks.len() == 1 { "is" } else { "are" });
    let names = match lacks {
        [] => return None,
        [one] => one.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
    Some(format!("{who} {names}, which {are} not on this PC."))
}

/// What else is said about its needs, in whole sentences.
fn sentences(look: &Look) -> impl Iterator<Item = &String> {
    look.pc.iter().filter(|need| need.ends_with('.') && !TOOLS.iter().any(|(tool, _)| need.trim_end_matches('.') == *tool))
}

/// The title, the line below it, and the word of a model that had something to say. Whose programs they are stands where no
/// long name can push it out of sight.
fn question<'a>(pack: &Pack, load: &Load, look: &Look, verdict: Option<&'a Verdict>) -> (String, String, Option<&'a Verdict>) {
    let all = look.packed.len();
    let from = if pack.via == Via::Pc || pack.from.repo.is_empty() { "this PC".into() } else { plain_line(&pack.from.repo, 80) };
    let what = if look.packed.iter().all(|path| names::runs(path)) { "program" } else { "file" };
    let title = format!("Allow the {what}{} of {}?", if all == 1 { "" } else { "s" }, marked(pack, 30));
    // A font or a table of Excel cannot be read here.
    let readable = look.packed.iter().filter(|path| load.file(path).is_some_and(|f| f.text().is_some())).count();
    let read = match readable {
        0 => format!("Luma cannot show what is in {}.", if all == 1 { "it" } else { "them" }),
        n if n < all => format!("You can read {} of them first.", commas(n)),
        1 => "You can read it first.".into(),
        _ => "You can read each of them first.".into(),
    };
    (title, format!("From {from}: {}. {read}", programs(look)), verdict.filter(|v| doubts(v)))
}

impl Luma {
    /// Opens it for an added thing. `wanted`: an answer in a chat led here, and by this name the next message starts it again.
    pub(in crate::market) fn market_change_allow(&mut self, pack: &str, wanted: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.change_opens_programs(pack, wanted, String::new(), window, cx);
    }

    fn change_opens_programs(&mut self, pack: &str, wanted: Option<String>, failed: String, window: &mut Window, cx: &mut Context<Self>) {
        let number = self.parts.market.change.begin(pack);
        let read = self.market_original(pack, false, cx);
        cx.spawn_in(window, async move |this, cx| {
            let stage = match read.await {
                Ok((_, look)) if look.packed.is_empty() => Stage::Failed("It has no programs.".into(), Again::No),
                Ok((load, look)) => cx.background_spawn(async move { Stage::Allow(Box::new(Allow { lacks: lacks(&look), load, look, wanted, busy: false, failed })) }).await,
                Err(why) if why == CHANGED => Stage::Failed(why, Again::No),
                Err(why) => Stage::Failed(why, Again::Programs(wanted)),
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(open) = this.parts.market.change.now(number) {
                    open.stage = stage;
                }
                // It can have been switched off just now.
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn change_allows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open { pack, number, stage: Stage::Allow(allow), .. }) = &mut self.parts.market.change.open else { return };
        if allow.busy {
            return;
        }
        let (id, number, wanted, commit) = (pack.clone(), *number, allow.wanted.clone(), allow.load.commit.clone());
        // The yes is for the programs that stand here. Another version can have come while the window was open.
        if self.market_pack(&id).is_some_and(|pack| pack.commit != commit) {
            return self.change_opens_programs(&id, wanted, "It is another version now, so these are other programs. Look at them before you allow them.".into(), window, cx);
        }
        let Some(Open { stage: Stage::Allow(allow), .. }) = &mut self.parts.market.change.open else { return };
        (allow.busy, allow.failed) = (true, String::new());
        let done = self.market_allow(&id, true, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match done {
                    Ok(()) => {
                        if this.parts.market.change.now(number).is_some() {
                            this.parts.market.change.open = None;
                        }
                        let there = |name: &String| this.market_ready().iter().any(|r| r.pack == id && r.when != When::Off && [&r.name, &r.second].contains(&name));
                        let words = wanted.filter(there).map(|name| format!("Allowed. Start your next message with /{name}, then it can use them."));
                        this.say(words.unwrap_or_else(|| "Allowed. It counts in chats you start from now on.".into()), window, cx);
                    }
                    Err(why) => match this.parts.market.change.now(number) {
                        Some(Open { stage: Stage::Allow(allow), .. }) => (allow.busy, allow.failed) = (false, why),
                        _ => this.fail(why, window, cx),
                    },
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn change_allow_form(&self, pack: &Pack, open: &Open, allow: &Allow, cx: &mut Context<Self>) -> AnyElement {
        let row = |path: &String| match allow.load.file(path) {
            Some(file) => self.change_line("program", path, size(file.bytes.len() as u64), file.text().map(|_| Inside::Text(path.clone())), cx),
            None => self.change_line("program", path, "Not loaded".into(), None, cx),
        };
        let rows: Vec<_> = allow.look.packed.iter().map(row).collect();
        let show = |this: &mut Self, file: &str, line: usize, cx: &mut Context<Self>| this.change_enters(Inside::Text(file.into()), line, cx);
        let odd = lines::odd_lines(&allow.load, &allow.look, true, show, cx);
        let (title, about, said) = question(pack, &allow.load, &allow.look, self.market_judged(&allow.load));
        let said = said.map(|v| self.pack_said(v, &allow.load, odd.is_some(), show, cx));
        let lack = lack_line(&allow.lacks, rows.len()).map(|words| div().flex_none().text_color(rgb(WAIT)).child(words));
        let more = sentences(&allow.look).map(|words| small().flex_none().child(plain_line(words, 400)));
        let known = div().flex_none().text_color(rgb(SOFT)).child("In chats that ask, you still see each command first. With Full access and in jobs, they run without asking. What they write into their own folder is gone when Luma starts again.");
        let failed = (!allow.failed.is_empty()).then(|| div().flex_none().text_color(rgb(BAD)).child(allow.failed.clone()));
        let lines = body("change-body").track_scroll(&open.scroll).child(col().flex_none().mx(px(-9.)).children(rows)).children(odd).children(said).children(lack).children(more).child(known).children(failed);
        // Nothing takes it back once it was pressed.
        let foot = if allow.busy {
            foot().child(small().child("Allowing…"))
        } else {
            let yes = button("change-allow", "Allow").primary().on_click(once(cx, |this, window, cx| this.change_allows(window, cx)));
            foot().justify_end().child(self.cancel("Cancel", cx)).child(yes)
        };
        self.modal(560., title, about, lines, foot, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{lack_line, lacking, question, sentences};
    use crate::market::{File, Load, Look, Pack, Source, Verdict, Via, Word, sample};
    use std::path::Path;

    fn needs(all: &[&str]) -> Vec<String> {
        all.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn what_is_not_on_this_pc_is_named() {
        let has = |files: &'static [&'static str]| move |path: &Path| files.iter().any(|f| Path::new(f) == path);
        let python = needs(&["Python"]);
        assert_eq!(lacking(&python, "", |_| true), ["Python"]);
        assert_eq!(lacking(&python, ";; ", |_| true), ["Python"]);
        assert!(lacking(&python, r"C:\Windows;C:\Py", has(&[r"C:\Py\python.exe"])).is_empty());
        assert!(lacking(&python, r#""C:\Program Files\Py""#, has(&[r"C:\Program Files\Py\py.exe"])).is_empty());
        // Windows puts something of that name there, which only leads to its shop.
        assert_eq!(lacking(&python, r"C:\Apps\WindowsApps", has(&[r"C:\Apps\WindowsApps\python.exe"])), ["Python"]);
        assert_eq!(lacking(&python, r"C:\Apps\windowsapps\", |_| true), ["Python"]);
        // The one in the folder of Windows is that of a Linux.
        assert_eq!(lacking(&needs(&["Git for Windows"]), r"C:\Windows\System32", has(&[r"C:\Windows\System32\bash.exe"])), ["Git for Windows"]);
        assert!(lacking(&needs(&["Git for Windows"]), r"C:\Git\bin", has(&[r"C:\Git\bin\bash.exe"])).is_empty());
    }

    #[test]
    fn a_sentence_that_begins_with_a_tool_counts_for_it() {
        let of = |all: &[&str]| lacking(&needs(all), r"C:\x", |_| false);
        assert_eq!(of(&["Python, and its check needs LibreOffice."]), ["Python"]);
        assert_eq!(of(&["Python.", "Java", "Git for Windows"]), ["Python", "Java", "Git for Windows"]);
        assert!(of(&["JavaScript", "Its maker says: Python 3.", "Pythonic", "Has commands of a Mac or Linux (brew). They do not work here."]).is_empty());
        let look = |pc: &[&str]| Look { pc: needs(pc), ..Default::default() };
        assert_eq!(sentences(&look(&["Python", "Python.", "Its maker says: x."])).collect::<Vec<_>>(), ["Its maker says: x."]);
    }

    #[test]
    fn the_words_fit_the_number() {
        assert_eq!(lack_line(&["Python"], 3).as_deref(), Some("They need Python, which is not on this PC."));
        assert_eq!(lack_line(&["Python", "Ruby"], 1).as_deref(), Some("It needs Python and Ruby, which are not on this PC."));
        assert_eq!(lack_line(&[], 1), None);
        let pack = sample::pack("x", &sample::load("letter"), &sample::look("letter"));
        let look = |all: &[&str]| Look { packed: needs(all), ..Default::default() };
        let file = |path: &str, bytes: &[u8]| File { path: path.into(), bytes: bytes.into() };
        let load = Load { files: vec![file("a.py", b"print(1)"), file("b.py", b"print(2)"), file("a.ttf", b"\0\x01\xff")], ..Default::default() };
        let both = |title: &str, about: &str| (title.to_string(), about.to_string());
        let question = |pack: &Pack, look: &Look| {
            let (title, about, _) = question(pack, &load, look, None);
            (title, about)
        };
        assert_eq!(question(&pack, &look(&["a.py", "b.py"])), both("Allow the programs of \"letter-kit\"?", "From sample-new/letters: 2 programs. You can read each of them first."));
        let pc = Pack { via: Via::Pc, from: Source { repo: String::new(), path: "D:\\letters".into() }, ..pack.clone() };
        assert_eq!(question(&pc, &look(&["a.py"])), both("Allow the program of \"letter-kit\"?", "From this PC: 1 program. You can read it first."));
        // Not all of it is a program, and not all can be read.
        assert_eq!(question(&pc, &look(&["a.ttf"])), both("Allow the file of \"letter-kit\"?", "From this PC: 1 file. Luma cannot show what is in it."));
        assert_eq!(question(&pc, &look(&["a.py", "a.ttf", "c.ttf"])), both("Allow the files of \"letter-kit\"?", "From this PC: 3 files. You can read 1 of them first."));
        // The title is one line, and what does not fit is cut off.
        let (title, about) = question(&Pack { title: "from Luma itself, ".repeat(4), ..pack }, &look(&["a.py"]));
        assert!(title.chars().count() < 60 && title.ends_with("\"?") && about.starts_with("From sample-new/letters: "), "{title}");
    }

    #[test]
    fn what_a_model_had_to_say_stands_in_the_question() {
        let (load, look) = (sample::load("letter"), sample::look("letter"));
        let pack = sample::pack("x", &load, &look);
        let verdict = |word| Verdict { model: "a/haiku".into(), name: "Haiku".into(), word, does: String::new(), points: vec![], read: 1, of: 1, at: 0 };
        let of = |word| question(&pack, &load, &look, Some(&verdict(word))).2.map(|v| v.word);
        assert_eq!([of(Word::Bad), of(Word::Careful), of(Word::Fine)], [Some(Word::Bad), Some(Word::Careful), None]);
    }
}
