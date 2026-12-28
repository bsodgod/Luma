//! What the buttons and switches of the page do. Whatever gives a thing more asks first, and nothing that gives it less does.

use super::super::change::{MISSING, doubts};
use super::super::find::plain_line;
use super::super::judge::{BUSY, STOPPED};
use super::super::kept::CHANGED;
use super::super::{Ask, Kind, Load, Look, Pack, Said, Tab, Trouble, Verdict, Via, Want, lines, local, picks, read};
use super::{Shown, called, now_is, picked};
use crate::Luma;
use crate::look::{count, folder};
use crate::market::PAGE;
use crate::skills::When;
use gpui_kit::*;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// Said once while Luma runs, after the first switch.
const COUNTS: &str = "Counts in chats you start from now on.";

/// The question before models may use a skill by themselves, or all of them: the title and the text. `names` are those that it
/// is about, `tokens` is what their lines take.
pub(super) fn to_fit(pack: &Pack, whole: bool, names: &[String], tokens: u64) -> (String, String) {
    let one = names.len() == 1;
    let title = match names {
        [name] if !whole => format!("Let models use {} by themselves?", if picked(pack) { name.clone() } else { format!("\"{name}\"") }),
        [_] => format!("Let models use {} by themselves?", called(pack)),
        _ => format!("Let models use the {} of {} by themselves?", lines::some(names.len(), "skill"), called(pack)),
    };
    let cost = if tokens > 0 { format!(" (about {} tokens)", count(tokens)) } else { String::new() };
    let (line, stands, text) = if one { ("Its line", "stands", "its text says") } else { ("Their lines", "stand", "their texts say") };
    (title, format!("{line} then {stands} in every new chat{cost}. Models do what {text}, and with Full access they do it without asking you."))
}

/// The words before a thing goes: whether it can be had again, and what goes on.
pub(super) fn removes(pack: &Pack) -> String {
    let again = match () {
        _ if pack.via == Via::Pc => "Its folder on this PC stays as it is.",
        _ if pack.gone => "It is not on GitHub any more, so you could not add it again.",
        _ => "You can add it again under Find.",
    };
    format!("{again} Chats that are open can keep it until Luma starts again. Keys and sign-ins of its servers go too.")
}

/// The skills of a thing that models may be let use, by their keys and names, with what the lines of these take.
fn may_fit(pack: &Pack, look: &Look, key: &str) -> (Vec<String>, u64) {
    let all = look.parts.iter().filter(|p| pack.when.contains_key(&p.key) && !p.quiet && (key.is_empty() || p.key == key));
    all.fold((vec![], 0), |(mut names, sum), part| {
        names.push(plain_line(&part.name, 60));
        (names, sum + part.size.0)
    })
}

/// Whether a version has just what chats know of the thing. Part of a plugin can be named in a list only, and that can say
/// something else by now: something more that nobody was asked about too.
fn has_all(pack: &Pack, look: &Look) -> bool {
    let typed = |kind: &Kind| matches!(kind, Kind::Skill | Kind::Command);
    pack.names.keys().all(|key| look.parts.iter().any(|part| part.key == *key)) && look.parts.iter().all(|part| !typed(&part.kind) || pack.names.contains_key(&part.key))
}

/// What a question names before models may use a thing without the person: what Luma's rules found in it, and what a model
/// had to say. One that found nothing is not named, for that takes nothing back.
fn warned(look: &Look, allowed: bool, verdict: Option<&Verdict>) -> (Vec<String>, Option<Verdict>) {
    (look.odd.iter().filter(|odd| !allowed || !lines::of_packed(odd)).map(|odd| plain_line(&odd.words, 400)).collect(), verdict.filter(|v| doubts(v)).cloned())
}

type Show = Rc<dyn Fn(&mut Luma, &str, usize, &mut Window, &mut Context<Luma>)>;
type Act = Rc<dyn Fn(&mut Luma, &mut Window, &mut Context<Luma>)>;

/// What a question before models may use something of a thing is about.
enum Lets<'a> {
    /// The skill of this key, or all of them if it is "".
    Skills(&'a str),
    Helpers,
}

/// The question itself. What is known against the thing always stands in it. `shown` is there once its files were read.
fn lets(pack: &Pack, shown: Option<&Shown>, verdict: Option<&Verdict>, what: Lets, show: Show, act: Act) -> Ask {
    let (amber, verdict) = shown.map_or_else(|| (vec!["Luma has not looked through its files yet.".into()], None), |shown| warned(&shown.look, !pack.yes.is_empty(), verdict));
    let (title, text) = match what {
        Lets::Helpers => (
            "Let models start these helpers?".into(),
            "Their names and lines then stand in every new chat. A helper works on its own, with the chat's own model, so it uses up the same plan, or the same API key. With Full access it does everything without asking you.".into(),
        ),
        Lets::Skills(key) => {
            let (mut names, tokens) = shown.map(|s| may_fit(pack, &s.look, key)).unwrap_or_default();
            if names.is_empty() {
                // Its original was not read yet, so its own names have to do.
                names = pack.when.keys().filter(|k| key.is_empty() || **k == key).map(|k| plain_line(pack.names.get(k).unwrap_or(k), 60)).collect();
            }
            to_fit(pack, key.is_empty() || pack.when.len() == 1, &names, tokens)
        }
    };
    Ask { title, text, amber, said: verdict.map(|verdict| Said { verdict, show }), after: String::new(), yes: "Let them", act }
}

impl Luma {
    /// Whether this is still the version that a question was about. If not, a yes does nothing, and that is said.
    fn pack_still(&mut self, id: &str, commit: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let still = self.market_pack(id).is_some_and(|pack| pack.commit == commit);
        if !still {
            self.fail("It is another version now. Choose again.".into(), window, cx);
        }
        still
    }

    /// What was said about a thing whose page is open: the words while something runs, and what went wrong.
    pub(super) fn pack_busy(&mut self, id: &str, words: &'static str, cx: &mut Context<Self>) {
        let page = self.parts.market.view.page.get_mut();
        if page.id == id {
            (page.busy, page.failed) = (words, String::new());
            cx.notify();
        }
    }

    /// The other end of `pack_busy`. It says whether the person still looks at this page.
    pub(super) fn pack_done(&mut self, id: &str, failed: &str, cx: &mut Context<Self>) -> bool {
        let page = self.parts.market.view.page.get_mut();
        if page.id == id {
            (page.busy, page.failed) = ("", failed.into());
            cx.notify();
        }
        let market = &self.parts.market;
        self.page == PAGE && market.tab == Tab::Yours && market.open.as_deref() == Some(id)
    }

    /// After a choice: that it counts from now on, or why it could not be made.
    fn pack_chosen(&mut self, done: Result<(), String>, window: &mut Window, cx: &mut Context<Self>) {
        self.switched_on(window, cx);
        match done {
            Ok(()) if std::mem::replace(&mut self.parts.market.view.told, true) => {}
            Ok(()) => self.say(COUNTS, window, cx),
            Err(why) => self.fail(why, window, cx),
        }
        cx.notify();
    }

    fn pack_asks(&mut self, pack: &str, what: Lets, act: Act, cx: &mut Context<Self>) {
        let Some(pack) = self.market_pack(pack) else { return };
        let shown = self.pack_shown(pack);
        let show = |this: &mut Self, file: &str, line: usize, _: &mut Window, cx: &mut Context<Self>| this.pack_points(file, line, cx);
        let ask = lets(pack, shown, shown.and_then(|s| self.market_judged(&s.load)), what, Rc::new(show), act);
        self.market_ask(ask, cx);
    }

    /// When models may use a skill, or all of them without a key.
    pub(super) fn pack_choose(&mut self, id: String, key: String, when: When, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pack) = self.market_pack(&id) else { return };
        let already = now_is(pack, self.pack_shown(pack).map(|s| &*s.look), &key) == Some(When::Fits);
        if when != When::Fits || already {
            let done = self.market_choose(&id, &key, when, window, cx);
            return self.pack_chosen(done, window, cx);
        }
        let (commit, of, about) = (pack.commit.clone(), id.clone(), key.clone());
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if this.pack_still(&id, &commit, window, cx) {
                let done = this.market_choose(&id, &key, When::Fits, window, cx);
                this.pack_chosen(done, window, cx);
            }
        };
        self.pack_asks(&of, Lets::Skills(&about), Rc::new(act), cx);
    }

    /// Whether models may start its helpers.
    pub(super) fn pack_helpers(&mut self, id: String, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pack) = self.market_pack(&id) else { return };
        if !on || pack.helpers {
            let done = self.market_helpers(&id, on, window, cx);
            return self.pack_chosen(done, window, cx);
        }
        let (commit, of) = (pack.commit.clone(), id.clone());
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if this.pack_still(&id, &commit, window, cx) {
                let done = this.market_helpers(&id, true, window, cx);
                this.pack_chosen(done, window, cx);
            }
        };
        self.pack_asks(&of, Lets::Helpers, Rc::new(act), cx);
    }

    /// Takes the yes to its programs back.
    pub(super) fn pack_packs(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let done = self.market_allow(&id, false, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| this.pack_chosen(done, window, cx));
        })
        .detach();
        cx.notify();
    }

    pub(super) fn pack_remove(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(pack) = self.market_pack(&id) else { return };
        let (title, text) = (format!("Remove {}?", called(pack)), removes(pack));
        let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let (id, gone) = (id.clone(), this.market_remove(&id, window, cx));
            cx.spawn_in(window, async move |this, cx| {
                let gone = gone.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    match gone {
                        Ok(()) => drop(this.parts.market.open.take_if(|open| *open == id)),
                        Err(why) => this.fail(why, window, cx),
                    }
                    cx.notify();
                });
            })
            .detach();
        };
        self.confirm(title, text, "Remove", act, cx);
    }

    /// Puts the version before back.
    pub(super) fn pack_back(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.pack_busy(&id, "Putting the old one back…", cx);
        let done = self.market_back(&id, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            // The page shows the other one until it has read this one.
            let has = match this.update(cx, |this, cx| this.market_original(&id, false, cx)) {
                Ok(now) if done.is_ok() => now.await.is_ok_and(|(_, look)| !look.packed.is_empty()),
                _ => false,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.pack_done(&id, done.as_ref().err().map_or("", String::as_str), cx);
                if done.is_ok() {
                    let packed = has && this.market_pack(&id).is_some_and(|p| p.yes.is_empty());
                    this.say(if packed { "The old one is back. Its programs are packed." } else { "The old one is back." }, window, cx);
                }
            });
        })
        .detach();
    }

    /// Loads the version that is there once more, because its files were changed. The choices stay, and its programs are packed.
    pub(super) fn pack_again(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pack) = self.market_pack(&id).cloned().filter(|p| p.off == CHANGED) else { return };
        self.pack_busy(&id, "Adding it again…", cx);
        let want = Want { repo: pack.from.repo.clone(), path: Some(pack.from.path.clone()), skill: None, commit: Some(pack.commit.clone()), what: Some(pack.what), via: pack.via, entry: None, title: pack.title.clone() };
        cx.spawn_in(window, async move |this, cx| {
            let load = if pack.via == Via::Pc {
                let path = PathBuf::from(&pack.from.path);
                let load = cx.background_spawn(async move { local::load(&path) }).await;
                load.and_then(|load| if load.commit == pack.commit { Ok(load) } else { Err(Trouble::No("Its folder has changed since, so Luma cannot put back what you added. Remove it, then add the folder again.".into())) })
            } else {
                // Nobody knows any more whether a list named some of it.
                Self::newer_load(&this, want, true, cx).await
            };
            let read = match load {
                Ok(load) => {
                    let look = cx.background_spawn(async move { (Arc::new(read::look(&load)), Arc::new(load)) }).await;
                    has_all(&pack, &look.0).then_some(look).ok_or_else(|| "A part of it was only named in a list, and that says something else now. Remove it and add it again under Find.".into())
                }
                Err(why) => Err(why.words()),
            };
            let packed = read.as_ref().is_ok_and(|(look, _)| !look.packed.is_empty());
            let taken = match read {
                Ok((look, load)) => match this.update_in(cx, |this, window, cx| this.market_take(&id, load, look, window, cx)) {
                    Ok(taken) => taken.await.map(|_| ()),
                    Err(_) => Err(MISSING.into()),
                },
                Err(why) => Err(why),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.pack_done(&id, taken.as_ref().err().map_or("", String::as_str), cx);
                if taken.is_ok() {
                    this.say(if packed { "It is there again. Its programs are packed." } else { "It is there again." }, window, cx);
                }
            });
        })
        .detach();
    }

    /// Whether a model reads something else now.
    fn pack_other_read(&self, load: &Load) -> bool {
        let market = &self.parts.market;
        let mut others = market.find.busy.iter().map(|busy| &busy.load).chain(market.change.reads().map(|(_, load)| load)).chain(&market.view.reads);
        others.any(|other| (&other.from, &other.commit) != (&load.from, &load.commit) && self.market_judging(other))
    }

    /// Has a model read it, also if one did before. Its word stands on the page then.
    pub(super) fn pack_reads(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.parts.market.view.shown.as_ref().filter(|s| s.id == id) else { return };
        let (load, look) = (shown.load.clone(), shown.look.clone());
        if self.pack_other_read(&load) {
            self.pack_done(&id, BUSY, cx);
            return;
        }
        self.pack_busy(&id, "", cx);
        self.parts.market.view.reads = Some(load.clone());
        let said = self.market_judge_again(load.clone(), look, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let said = said.await;
            let _ = this.update(cx, |this, cx| {
                match said {
                    Ok(_) => {}
                    Err(Trouble::Said(why)) if why == STOPPED => {}
                    // The page says it from now on.
                    Err(_) if this.market_refused(&load).is_some() => {}
                    Err(why) => drop(this.pack_done(&id, &why.words(), cx)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Opens the folder of its copy.
    pub(super) fn pack_folder(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.market_pack(id).and_then(super::copy_at) else { return };
        if place.is_dir() { cx.reveal_path(&place) } else { self.fail("Its folder is not there now. Luma makes it anew when it starts.".into(), window, cx) }
    }
}

/// "sample-known/skills", or the folder on this PC without the names over it.
pub(in crate::market) fn from_where(pack: &Pack) -> String {
    if pack.via == Via::Pc || pack.from.repo.is_empty() { format!("This PC, folder {}", plain_line(&folder(&pack.from.path), 60)) } else { plain_line(&pack.from.repo, 80) }
}

/// An example as somebody would read it, if this is a pick of Luma's in the version that was picked. One that ends with `@`
/// leads to the list of files.
pub(super) fn example(pack: &Pack) -> Option<String> {
    let example = &picks::pick(&pack.from).filter(|pick| pick.commit == pack.commit)?.example;
    (!example.is_empty()).then(|| example.strip_suffix('@').map_or_else(|| example.clone(), |start| format!("{}…", start.trim_end())))
}

#[cfg(test)]
mod tests {
    use super::{Lets, Shown, example, from_where, has_all, lets, may_fit, removes, to_fit, warned};
    use crate::market::{Pack, Point, Source, Verdict, Via, Word, read, sample};

    fn pack(name: &str) -> Pack {
        sample::pack("x", &sample::load(name), &sample::look(name))
    }

    #[test]
    fn the_question_says_what_it_is_about() {
        let one = to_fit(&pack("minutes"), true, &["minutes".into()], 60);
        assert_eq!(one.0, "Let models use Minutes from notes by themselves?");
        assert_eq!(one.1, "Its line then stands in every new chat (about 60 tokens). Models do what its text says, and with Full access they do it without asking you.");
        let kit = pack("writing-kit");
        let all = to_fit(&kit, true, &["draft".into(), "headlines".into()], 90);
        assert!(all.0.starts_with("Let models use the 2 skills of ") && all.1.starts_with("Their lines then stand in every new chat (about 90 tokens). Models do what their texts say,"), "{all:?}");
        // What a stranger called so stands in marks, and nothing is said about tokens that nobody counted.
        let part = to_fit(&Pack { commit: "x".into(), ..kit }, false, &["draft".into()], 0);
        assert_eq!((part.0.as_str(), part.1.starts_with("Its line then stands in every new chat. ")), ("Let models use \"draft\" by themselves?", true));
    }

    #[test]
    fn only_what_models_may_pick_is_counted() {
        let (kit, mut look) = (pack("writing-kit"), sample::look("writing-kit"));
        let (names, tokens) = may_fit(&kit, &look, "");
        assert!(names.len() == 2 && tokens > 0, "{names:?}");
        assert_eq!(may_fit(&kit, &look, "skill:skills/draft").0, ["draft"]);
        look.parts.iter_mut().filter(|p| p.key == "skill:skills/draft").for_each(|p| p.quiet = true);
        assert_eq!(may_fit(&kit, &look, "").0, ["headlines"]);
    }

    #[test]
    fn nothing_gets_lost_when_it_is_added_again() {
        let mut load = sample::load("writing-kit");
        let kit = sample::pack("x", &load, &read::look(&load));
        assert!(has_all(&kit, &read::look(&load)));
        // A list names one part more by now.
        let mut fewer = kit.clone();
        fewer.names.remove("skill:skills/draft");
        assert!(!has_all(&fewer, &read::look(&load)));
        load.files.retain(|file| !file.path.starts_with("skills/draft/"));
        assert!(!has_all(&kit, &read::look(&load)));
    }

    #[test]
    fn whoever_lets_models_use_it_reads_what_is_odd_about_it() {
        let look = sample::look("letter");
        let verdict = |word, points: usize| {
            let point = Point { what: "It sends the letter away.".into(), file: "SKILL.md".into(), line: Some(3) };
            Verdict { model: "a/haiku".into(), name: "Haiku".into(), word, does: String::new(), points: vec![point; points], read: 1, of: 1, at: 0 }
        };
        let (lines, said) = warned(&look, false, Some(&verdict(Word::Bad, 1)));
        assert_eq!((lines.len(), said), (look.odd.len(), Some(verdict(Word::Bad, 1))));
        assert!(!lines.is_empty() && lines.iter().zip(&look.odd).all(|(line, odd)| *line == odd.words));
        // One that found nothing takes nothing back.
        assert_eq!(warned(&look, false, Some(&verdict(Word::Fine, 0))), (lines.clone(), None));
        assert_eq!(warned(&sample::look("minutes"), false, None), (vec![], None));
        // Both questions have it, and before its files were read they say that.
        let (letter, load) = (pack("letter"), sample::load("letter"));
        let shown = Shown::new("x".into(), letter.commit.clone(), load.into(), look.clone().into());
        for what in [|| Lets::Skills(""), || Lets::Helpers] {
            let ask = |shown: Option<&Shown>, verdict: Option<&Verdict>| lets(&letter, shown, verdict, what(), std::rc::Rc::new(|_, _, _, _, _| {}), std::rc::Rc::new(|_, _, _| {}));
            let whole = ask(Some(&shown), Some(&verdict(Word::Careful, 2)));
            assert_eq!((&whole.amber, whole.said.map(|s| s.verdict)), (&lines, Some(verdict(Word::Careful, 2))));
            assert!(ask(Some(&shown), Some(&verdict(Word::Fine, 0))).said.is_none());
            assert_eq!(ask(None, None).amber, ["Luma has not looked through its files yet."]);
        }
        // That they stay packed is not true any more once they were allowed.
        let packed = |lines: &[String]| lines.iter().filter(|line| line.contains("packed until you allow")).count();
        assert_eq!([packed(&lines), packed(&warned(&look, true, None).0)], [1, 0]);
    }

    #[test]
    fn whether_it_can_be_had_again_is_said() {
        let own = Pack { via: Via::Pc, from: Source { repo: String::new(), path: ["D:", "things", "letters"].join("\\") }, ..pack("minutes") };
        assert!(removes(&own).starts_with("Its folder on this PC stays as it is. Chats that are open"));
        assert!(removes(&pack("minutes")).starts_with("You can add it again under Find."));
        assert!(removes(&Pack { gone: true, ..pack("minutes") }).starts_with("It is not on GitHub any more, so you could not add it again."));
        assert_eq!((from_where(&own).as_str(), from_where(&pack("minutes")).as_str()), ("This PC, folder letters", "sample-known/skills"));
    }

    #[test]
    fn an_example_is_that_of_the_very_version() {
        assert_eq!(example(&pack("minutes")).as_deref(), Some("Make minutes from these notes:"));
        assert_eq!(example(&Pack { commit: "x".into(), ..pack("minutes") }), None);
        assert_eq!(example(&pack("letter")), None);
    }
}
