//! What Add does. A model of the person's choice reads the thing first, then the person is asked if there is a reason to,
//! and never more than once. What the fixed rules stop is neither sent to a model nor added.

use super::super::{Ask, Load, Look, Maker, Odd, Pack, Said, Trouble, Verdict, Via, Want, What, Word, lines, names, now, servers};
use super::super::find::{mine, plain_line};
// What the judge says while it reads something that was given to it elsewhere, such as in Yours.
use super::super::judge::{BUSY, refused};
use super::super::kept::is_there;
use super::{Kind, Seen, Whole, picked};
use crate::Luma;
use crate::board::wait::clock;
use crate::check::name;
use crate::look::*;
use crate::skills::When;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;
use std::sync::Arc;

/// What is read or added now. It goes on when the reader is left.
pub struct Busy {
    pub load: Arc<Load>,
    look: Arc<Look>,
    step: Step,
    number: u64,
}

#[derive(Debug, PartialEq)]
enum Step {
    /// By this model.
    Reads(String),
    Adds,
    /// The model could not read it, and why.
    Unread(String, String),
    /// Not begun, for another one is read.
    Waits,
}

impl Busy {
    pub fn reads(&self) -> bool {
        matches!(self.step, Step::Reads(_))
    }

    pub fn runs(&self) -> bool {
        self.reads() || self.step == Step::Adds
    }
}

/// What a press on Add leads to.
#[derive(Debug, PartialEq)]
enum Next {
    /// And why, in whole sentences.
    Never(String),
    Read,
    Ask,
    Add,
}

/// Whether the model found a reason to think twice.
pub(super) fn doubts(verdict: &Verdict) -> bool {
    verdict.word != Word::Fine || !verdict.points.is_empty()
}

/// `reader`: a model is to read it first. `verdict`: what one said of exactly these bytes. It can only add a question.
fn next(load: &Load, look: &Look, reader: bool, verdict: Option<&Verdict>) -> Next {
    let known = picked(load).is_some() || (look.maker == Maker::Known && load.own);
    match () {
        _ if look.odd.iter().any(|o| o.stop) => Next::Never(["Luma does not add this."].into_iter().chain(look.odd.iter().filter(|o| o.stop).map(|o| &*o.words)).collect::<Vec<_>>().join(" ")),
        _ if let Err(why) = lines::usable(look) => Next::Never(why),
        _ if reader && verdict.is_none() => Next::Read,
        _ if verdict.is_some_and(doubts) || !look.odd.is_empty() || !known => Next::Ask,
        _ => Next::Add,
    }
}

/// What the question says before all else.
fn from_whom(load: &Load, look: &Look) -> &'static str {
    match look.maker {
        _ if load.via == Via::Pc => "It lies on this PC. Luma does not know who wrote it.",
        Maker::Community if picked(load).is_none() => "Written by the community. Nobody at Luma has read it.",
        _ => "",
    }
}

/// The name of a thing inside of a sentence of Luma's. One that a stranger gave it stands in marks, for it can be a sentence
/// too.
fn named(load: &Load) -> String {
    let name = plain_line(&load.title, 60);
    if picked(load).is_some() { name } else { format!("\"{name}\"") }
}

type Show = Rc<dyn Fn(&mut Luma, &str, usize, &mut Window, &mut Context<Luma>)>;
type Act = Rc<dyn Fn(&mut Luma, &mut Window, &mut Context<Luma>)>;

/// The one question before it is added. A model that found nothing is not named in it, for that takes nothing back.
fn question(load: &Load, look: &Look, verdict: Option<Verdict>, show: Show, act: Act) -> Ask {
    let verdict = verdict.filter(doubts);
    let title = match &verdict {
        Some(v) if v.word == Word::Bad => format!("{} advises against {}", plain_line(&v.name, 40), named(load)),
        _ => format!("Add {}?", named(load)),
    };
    Ask {
        title,
        text: from_whom(load, look).into(),
        amber: look.odd.iter().map(|o| plain_line(&o.words, 400)).collect(),
        said: verdict.map(|verdict| Said { verdict, show }),
        after: "It starts as \"Only when I say so\".".into(),
        yes: "Add",
        act,
    }
}

/// What stands over Add once a model read it. What it has to say is only shown when the person wants it added. `odd`: Luma's
/// own rules found something.
fn beforehand(verdict: &Verdict, odd: bool) -> String {
    match verdict.word {
        Word::Bad => format!("{} advises against it. Add shows why.", verdict.name),
        Word::Fine if doubts(verdict) => format!("{} found nothing {}, but not all of it was read. Add shows more.", verdict.name, if odd { "more" } else { "odd" }),
        Word::Careful => format!("{} has something to say. Add shows it.", verdict.name),
        _ => found_nothing(verdict, odd),
    }
}

/// What stands beside Try it if the model that read it found nothing. After what the rules found, "nothing odd" would take
/// that back.
fn found_nothing(verdict: &Verdict, odd: bool) -> String {
    let files = match (verdict.read, verdict.of) {
        (1, 1) => "its only file".into(),
        (read, of) if read < of => format!("{read} of {of} files"),
        (_, of) => format!("all {of} files"),
    };
    format!("{} read {files} and found nothing {}. That is no proof.", verdict.name, if odd { "more" } else { "odd" })
}

/// What of a thing does nothing before the person switches it on.
fn waits(look: &Look) -> Option<String> {
    let has = |which: fn(&Kind) -> bool| look.parts.iter().any(|p| which(&p.kind));
    let all: Vec<_> = [(!look.packed.is_empty(), if look.packed.iter().any(|path| names::runs(path)) { "programs" } else { "packed files" }), (has(|k| matches!(k, Kind::Agent { .. })), "helpers"), (servers::ON && has(|k| matches!(k, Kind::Server(server) if servers::barred(server).is_none())), "servers")].into_iter().filter(|(there, _)| *there).map(|(_, name)| name).collect();
    let names = match all.as_slice() {
        [] => return None,
        [one] => one.to_string(),
        [more @ .., last] => format!("{} and {last}", more.join(", ")),
    };
    Some(format!("Its {names} are off until you switch them on."))
}

/// "added 3 Dec", "added today"
fn since(added: u64, now: u64) -> String {
    clock(added * 1000, now * 1000).split_once(',').map_or("added today".into(), |(day, _)| format!("added {day}"))
}

/// Whether it is the same thing in the same version. A folder of this PC has no version, so only the very same reading of it is.
fn same(one: &Arc<Load>, other: &Arc<Load>) -> bool {
    Arc::ptr_eq(one, other) || (one.via != Via::Pc && (&one.from, &one.commit) == (&other.from, &other.commit))
}

impl Luma {
    /// Whether this is what the person reads now.
    fn reader_open_now(&mut self, load: &Arc<Load>) -> Option<&mut Seen> {
        self.parts.market.find.seen.as_mut().filter(|s| s.load.there().is_some_and(|w| same(&w.load, load)))
    }

    /// Add was pressed, or what goes on after it without a reader.
    fn reader_adds(&mut self, reader: bool, window: &mut Window, cx: &mut Context<Self>) {
        let find = &mut self.parts.market.find;
        if find.busy.as_ref().is_some_and(Busy::runs) {
            return;
        }
        let Some((load, look)) = find.seen.as_ref().and_then(|s| s.load.there()).map(|w| (w.load.clone(), w.look.clone())) else { return };
        find.busy = None;
        find.seen.iter_mut().for_each(|s| s.failed.clear());
        let model = self.market_reader().filter(|_| reader && self.market_refused(&load).is_none());
        let verdict = self.market_judged(&load).cloned();
        match next(&load, &look, model.is_some(), verdict.as_ref()) {
            Next::Never(_) => {}
            Next::Read => self.reader_reads_first(load, look, model.unwrap_or_default(), window, cx),
            Next::Ask => self.reader_asks_to_add(load, look, verdict, cx),
            Next::Add => self.reader_puts_in(load, look, window, cx),
        }
        cx.notify();
    }

    fn reader_reads_first(&mut self, load: Arc<Load>, look: Arc<Look>, model: String, window: &mut Window, cx: &mut Context<Self>) {
        let number = self.parts.market.find.number();
        self.parts.market.find.busy = Some(Busy { load: load.clone(), look: look.clone(), step: Step::Reads(model), number });
        let said = self.market_judge(load, look, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let said = said.await;
            let _ = this.update_in(cx, |this, window, cx| this.reader_was_read(number, said, window, cx));
        })
        .detach();
    }

    /// The model is done. If the person is elsewhere by then, no question opens over what they do there: the word is kept, and
    /// the next press on Add asks at once.
    fn reader_was_read(&mut self, number: u64, said: Result<Verdict, Trouble>, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.market_finds();
        let Some(busy) = self.parts.market.find.busy.take_if(|b| b.number == number) else { return };
        let Busy { load, look, step, .. } = busy;
        match said {
            Ok(verdict) => match next(&load, &look, true, Some(&verdict)) {
                Next::Add => self.reader_puts_in(load, look, window, cx),
                Next::Ask if here && self.reader_open_now(&load).is_some() => self.reader_asks_to_add(load, look, Some(verdict), cx),
                Next::Ask => self.say(format!("{} was read. Press Add under Find to go on with {}.", if load.what == What::Plugin { "The plugin" } else { "The skill" }, named(&load)), window, cx),
                _ => {}
            },
            Err(why) => {
                let model = if let Step::Reads(model) = step { model } else { String::new() };
                let step = if why == Trouble::Said(BUSY.into()) { Step::Waits } else { Step::Unread(model, why.words()) };
                self.parts.market.find.busy = Some(Busy { load, look, step, number });
            }
        }
        cx.notify();
    }

    /// `verdict` is what `next` went by. Asked for once more it could be gone, since it holds for the model that reads now.
    fn reader_asks_to_add(&mut self, load: Arc<Load>, look: Arc<Look>, verdict: Option<Verdict>, cx: &mut Context<Self>) {
        let shown = load.clone();
        let show = move |this: &mut Luma, file: &str, line: usize, _: &mut Window, cx: &mut Context<Luma>| {
            if let Some(seen) = this.reader_open_now(&shown) {
                seen.point(file, line);
            }
            cx.notify();
        };
        let (of, about) = (load.clone(), look.clone());
        let act = move |this: &mut Luma, window: &mut Window, cx: &mut Context<Luma>| this.reader_puts_in(load.clone(), look.clone(), window, cx);
        let mut ask = question(&of, &about, verdict, Rc::new(show), Rc::new(act));
        ask.amber.extend(self.market_refused(&of).map(refused));
        self.market_ask(ask, cx);
    }

    fn reader_puts_in(&mut self, load: Arc<Load>, look: Arc<Look>, window: &mut Window, cx: &mut Context<Self>) {
        let number = self.parts.market.find.number();
        self.parts.market.find.busy = Some(Busy { load: load.clone(), look: look.clone(), step: Step::Adds, number });
        let added = self.market_add(load.clone(), look, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let added = added.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.market.find.busy.take_if(|b| b.number == number);
                let added = added.map(|id| this.market_pack(&id).cloned());
                match (added, this.reader_open_now(&load)) {
                    (Ok(pack), Some(seen)) => seen.added = pack,
                    (Err(why), Some(seen)) => seen.failed = why,
                    (Err(why), None) => this.fail(why, window, cx),
                    (Ok(_), None) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reader_stops_reading(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // First, or the answer "It was stopped." would count as a failure.
        self.parts.market.find.busy = None;
        self.market_judge_stop(window, cx);
        cx.notify();
    }

    fn reader_undo(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let gone = self.market_remove(&id, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let gone = gone.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match (gone, this.parts.market.find.seen.as_mut().filter(|s| s.added.as_ref().is_some_and(|p| p.id == id))) {
                    (Ok(()), Some(seen)) => (seen.added, seen.failed) = (None, String::new()),
                    (Err(why), Some(seen)) => seen.failed = why,
                    (Err(why), None) => this.fail(why, window, cx),
                    (Ok(()), None) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Below the text, always in sight: what holds for all of these, how many things there are to know, and the buttons.
    pub(super) fn reader_foot(&self, seen: &Seen, whole: &Whole, cx: &mut Context<Self>) -> Div {
        let (load, look) = (&whole.load, &whole.look);
        let want = Want { repo: load.from.repo.clone(), path: Some(load.from.path.clone()), ..Default::default() };
        let packs = &self.parts.market.kept.now.packs;
        let pack = is_there(packs, load);
        let before = mine(&want, packs).filter(|_| pack.is_none());
        let busy = self.parts.market.find.busy.as_ref();
        let refusal = self.market_refused(load).filter(|_| !busy.is_some_and(Busy::runs));
        let own = busy.filter(|b| same(&b.load, load));
        let places = self.reader_places(seen, load, cx);
        let bar = |left: Vec<AnyElement>| div().flex().flex_wrap().items_center().gap_x_2().gap_y_1().children(left).child(places.ml_auto());
        let quiet = |words: String| small().min_w_0().max_w_full().child(words);

        let mut above: Vec<AnyElement> = vec![small().child(lines::TRUE_LINE).into_any_element()];
        let n = look.odd.len();
        if pack.is_none() && n > 0 {
            let words = format!("{} to know, see above", lines::some(n, "thing"));
            let up = keyed(div().id("find-odd")).test_support().aria_label(words.clone()).cursor_pointer().rounded(px(4.)).text_size(px(12.)).text_color(rgb(WAIT)).hover(|d| d.underline()).child(words).on_click(cx.listener(|this, _, _, cx| {
                this.reader_turn(|seen| {
                    seen.trail.clear();
                    seen.mark = None;
                    seen.scroll.scroll_to_top_of_item(1);
                }, cx);
            }));
            above.push(div().flex().child(up).into_any_element());
        }
        above.extend(before.map(|_| small().text_color(rgb(WAIT)).child("Somebody else has this address now. The one that you have is from before.").into_any_element()));
        let bar = match (own.map(|b| &b.step), pack, next(load, look, false, None)) {
            (Some(Step::Reads(model)), ..) => bar(vec![made(model, div().text_size(px(12.5)).child(format!("{} is reading it…", name(model)))).into_any_element(), self.reader_stop_button(cx)]),
            (Some(Step::Adds), ..) => bar(vec![quiet("Adding…".into()).into_any_element()]),
            (_, Some(pack), _) => {
                let (left, words) = self.reader_foot_added(seen, whole, pack, cx);
                above.extend(words);
                bar(left)
            }
            (.., Next::Never(why)) => {
                // Nobody gets it, so the rest does not matter.
                above = vec![match look.odd.iter().find(|o| o.stop) {
                    Some(odd) => self.reader_odd(&Odd { words: why, ..odd.clone() }, cx).into_any_element(),
                    // Nothing is wrong with it. Luma only has no use for it.
                    None => quiet(plain_line(&why, 400)).into_any_element(),
                }];
                bar(vec![])
            }
            _ if let Some(by) = refusal => {
                above.push(made(by, div().text_size(px(12.5)).text_color(rgb(WAIT)).child(refused(by))).into_any_element());
                bar(vec![button("find-unread", "Add without a reader").outline().on_click(cx.listener(|this, _, window, cx| this.reader_adds(false, window, cx))).into_any_element()])
            }
            (Some(Step::Unread(model, why)), ..) => {
                above.push(made(model, div().text_size(px(12.5)).text_color(rgb(WAIT)).child(format!("{} could not read it: {}", name(model), plain_line(why, 300)))).into_any_element());
                bar(vec![
                    button("find-read-again", "Read again").primary().on_click(cx.listener(|this, _, window, cx| this.reader_adds(true, window, cx))).into_any_element(),
                    button("find-unread", "Add without a reader").outline().on_click(cx.listener(|this, _, window, cx| this.reader_adds(false, window, cx))).into_any_element(),
                    button("find-leave", "Cancel").ghost().on_click(cx.listener(|this, _, _, cx| {
                        this.parts.market.find.busy = None;
                        cx.notify();
                    })).into_any_element(),
                    // Some reasons say "Pick another model".
                    div().min_w_0().child(self.market_judge_line(cx)).into_any_element(),
                ])
            }
            (Some(Step::Waits), ..) if self.market_reads() => {
                above.push(quiet(BUSY.into()).into_any_element());
                bar(vec![self.reader_add_button(cx), button("find-stop", "Stop the other one").outline().on_click(cx.listener(|this, _, window, cx| this.reader_stops_reading(window, cx))).into_any_element()])
            }
            _ => match busy.filter(|b| b.runs()) {
                Some(other) => {
                    let named = named(&other.load);
                    match &other.step {
                        Step::Reads(model) => bar(vec![made(model, div().text_size(px(12.5)).child(format!("{} is still reading {named}…", name(model)))).into_any_element(), self.reader_stop_button(cx)]),
                        _ => bar(vec![quiet(format!("Adding {named}…")).into_any_element()]),
                    }
                }
                None => {
                    let said = self.market_judged(load).map(|v| small().when(doubts(v), |d| d.text_color(rgb(WAIT))).child(plain_line(&beforehand(v, n > 0), 200)).into_any_element());
                    above.extend(said);
                    bar(vec![self.reader_add_button(cx), div().min_w_0().child(self.market_judge_line(cx)).into_any_element()])
                }
            },
        };
        let failed = (!seen.failed.is_empty()).then(|| div().text_size(px(12.5)).text_color(rgb(BAD)).child(seen.failed.clone()));
        col().flex_none().gap(px(6.)).px_4().py(px(10.)).border_t_1().border_color(rgb(LINE)).children(above).child(bar).children(failed)
    }

    fn reader_add_button(&self, cx: &mut Context<Self>) -> AnyElement {
        button("find-add", "Add").primary().on_click(cx.listener(|this, _, window, cx| this.reader_adds(true, window, cx))).into_any_element()
    }

    fn reader_stop_button(&self, cx: &mut Context<Self>) -> AnyElement {
        button("find-stop", "Stop").outline().on_click(cx.listener(|this, _, window, cx| this.reader_stops_reading(window, cx))).into_any_element()
    }

    /// The buttons for one that is there already, and what stands over them.
    fn reader_foot_added(&self, seen: &Seen, whole: &Whole, pack: &Pack, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let line = |words: String, color: u32| div().text_size(px(12.5)).text_color(rgb(color)).child(words).into_any_element();
        let yours = |words: &'static str| {
            let id = pack.id.clone();
            button("find-yours", words).outline().on_click(cx.listener(move |this, _, window, cx| this.market_in_yours(id.clone(), window, cx))).into_any_element()
        };
        if !pack.off.is_empty() {
            return (vec![yours("Open in Yours")], vec![line(plain_line(&pack.off, 400), WAIT)]);
        }
        if pack.commit != whole.load.commit {
            return (vec![yours("Open in Yours")], vec![line(format!("You have this one, {}.", since(pack.added, now())), SOFT)]);
        }
        let fresh = seen.added.as_ref() == Some(pack);
        let ready = self.market_ready().iter().find(|r| r.pack == pack.id && r.when != When::Off);
        let id = pack.id.clone();
        let tries = ready.map(|_| button("find-try", "Try it").primary().on_click(cx.listener(move |this, _, window, cx| this.market_try(&id, "", window, cx))).into_any_element());
        let id = pack.id.clone();
        let undo = fresh.then(|| button("find-undo", "Undo").ghost().on_click(cx.listener(move |this, _, window, cx| this.reader_undo(id.clone(), window, cx))).into_any_element());
        let waits = waits(&whole.look).filter(|_| fresh);
        let yours = if waits.is_some() { Some(yours("Set them up")) } else { (!fresh).then(|| yours("Open in Yours")) };
        let nothing = self.market_judged(&whole.load).filter(|v| fresh && !doubts(v)).map(|v| small().child(plain_line(&found_nothing(v, !whole.look.odd.is_empty()), 200)).into_any_element());
        let said = ready.and_then(|r| self.added_typed(r)).map_or("Added.".into(), |name| format!("Added. Type /{name} in any chat."));
        let said = said + if pack.yes.is_empty() { "" } else { " You allowed its programs." };
        let left = tries.into_iter().chain([line(said, SOFT)]).chain(undo).chain(yours).collect();
        (left, waits.map(|w| line(w, SOFT)).into_iter().chain(nothing).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{Next, beforehand, doubts, found_nothing, from_whom, named, next, question, same, since, waits};
    use crate::market::{Kind, License, Load, Look, Maker, Odd, Point, Source, Verdict, Via, Word, lines, sample};
    use std::rc::Rc;
    use std::sync::Arc;

    fn of(name: &str) -> (Load, Look) {
        (sample::load(name), sample::look(name))
    }

    fn verdict(word: Word, points: usize, read: usize, of: usize) -> Verdict {
        let point = Point { what: "x".into(), file: String::new(), line: None };
        Verdict { model: "a/haiku".into(), name: "Haiku".into(), word, does: String::new(), points: vec![point; points], read, of, at: 0 }
    }

    #[test]
    fn each_sample_goes_its_way() {
        let fine = verdict(Word::Fine, 0, 1, 1);
        let ways = |name: &str| {
            let (load, look) = of(name);
            [next(&load, &look, true, None), next(&load, &look, true, Some(&fine)), next(&load, &look, false, None)]
        };
        // A pick with nothing odd about it needs no question.
        assert_eq!(ways("minutes"), [Next::Read, Next::Add, Next::Add]);
        assert_eq!(ways("long"), [Next::Read, Next::Add, Next::Add]);
        // Something odd is asked about, whatever the model says.
        for name in ["flow-chart", "letter", "writing-kit"] {
            assert_eq!(ways(name), [Next::Read, Next::Ask, Next::Ask], "{name}");
        }
        // A stop is never read, and no word lifts it.
        let never = || Next::Never("Luma does not add this. Its text has letters you cannot see.".into());
        assert_eq!(ways("hidden"), [never(), never(), never()]);
    }

    #[test]
    fn who_made_it_and_what_the_model_says_decide() {
        let (pick, mut look) = of("minutes");
        let careful = verdict(Word::Careful, 1, 1, 1);
        assert_eq!(next(&pick, &look, true, Some(&careful)), Next::Ask);
        // "Fine" with points is not fine.
        assert_eq!(next(&pick, &look, true, Some(&verdict(Word::Fine, 1, 1, 1))), Next::Ask);
        // Luma read its own picks, whoever wrote them and whatever row led to them.
        look.maker = Maker::Community;
        assert_eq!((next(&pick, &look, false, None), from_whom(&pick, &look), named(&pick)), (Next::Add, "", "Minutes from notes".into()));
        // But not another version, nor what lies there once it is no pick any more. Nothing is odd about it.
        let mut load = Load { via: Via::Pick, ..sample::newer("minutes") };
        assert_eq!((next(&load, &look, false, None), from_whom(&load, &look)), (Next::Ask, "Written by the community. Nobody at Luma has read it."));
        // A known address, and a version that its maker does not give out.
        (load.via, load.own, look.maker) = (Via::Pasted, false, Maker::Known);
        assert_eq!(next(&load, &look, false, None), Next::Ask);
        load.own = true;
        assert_eq!(next(&load, &look, false, None), Next::Add);
        (load.via, look.maker) = (Via::Pc, Maker::Unknown);
        assert_eq!((next(&load, &look, false, None), from_whom(&load, &look)), (Next::Ask, "It lies on this PC. Luma does not know who wrote it."));
        // Nothing in it can be used.
        look.parts.clear();
        assert_eq!(next(&load, &look, true, None), Next::Never(lines::usable(&look).unwrap_err()));
    }

    #[test]
    fn several_stops_are_all_named() {
        let (load, mut look) = of("hidden");
        look.odd.extend([Odd { stop: false, words: "Mild.".into(), ..Default::default() }, Odd { stop: true, words: "It wants to start with Windows.".into(), ..Default::default() }]);
        assert_eq!(next(&load, &look, true, None), Next::Never("Luma does not add this. Its text has letters you cannot see. It wants to start with Windows.".into()));
    }

    #[test]
    fn the_question_names_who_what_is_odd_and_what_the_model_found() {
        let ask = |name: &str, said: Option<Verdict>| {
            let (load, look) = of(name);
            question(&load, &look, said, Rc::new(|_, _, _, _, _| {}), Rc::new(|_, _, _| {}))
        };
        let letter = ask("letter", None);
        assert_eq!((letter.title.as_str(), letter.amber.len(), letter.said.is_none()), ("Add \"letter-kit\"?", of("letter").1.odd.len(), true));
        // "Fine" takes no line away, and it is not said in the question either.
        let fine = ask("letter", Some(verdict(Word::Fine, 0, 1, 1)));
        assert_eq!((fine.amber, fine.said.is_none()), (letter.amber, true));
        // The word that was just heard stands in it, whichever model the person picked since.
        assert!(ask("minutes", Some(verdict(Word::Careful, 1, 1, 1))).said.is_some_and(|s| s.verdict.points.len() == 1));
        assert_eq!(ask("minutes", Some(verdict(Word::Bad, 0, 1, 1))).title, "Haiku advises against Minutes from notes");
        assert_eq!(ask("letter", Some(verdict(Word::Bad, 0, 1, 1))).title, "Haiku advises against \"letter-kit\"");
    }

    #[test]
    fn what_a_model_read_is_said_in_plain_words() {
        let words = |read, of| found_nothing(&verdict(Word::Fine, 0, read, of), false);
        // Its "nothing odd" would stand right below what the rules found.
        assert_eq!(found_nothing(&verdict(Word::Fine, 0, 1, 1), true), "Haiku read its only file and found nothing more. That is no proof.");
        assert_eq!(words(1, 1), "Haiku read its only file and found nothing odd. That is no proof.");
        assert_eq!(words(5, 5), "Haiku read all 5 files and found nothing odd. That is no proof.");
        assert_eq!(words(31, 48), "Haiku read 31 of 48 files and found nothing odd. That is no proof.");
        assert!(!doubts(&verdict(Word::Fine, 0, 1, 1)) && doubts(&verdict(Word::Bad, 0, 1, 1)));
        assert_eq!([(Word::Bad, 1), (Word::Careful, 1), (Word::Fine, 1), (Word::Fine, 0)].map(|(word, points)| beforehand(&verdict(word, points, 1, 1), false)), [
            "Haiku advises against it. Add shows why.",
            "Haiku has something to say. Add shows it.",
            "Haiku found nothing odd, but not all of it was read. Add shows more.",
            "Haiku read its only file and found nothing odd. That is no proof.",
        ]);
    }

    #[test]
    fn what_waits_for_the_person_is_named() {
        let mut look = sample::look("writing-kit");
        assert_eq!(waits(&look).as_deref(), Some("Its programs, helpers and servers are off until you switch them on."));
        look.packed.clear();
        look.parts.retain(|p| !matches!(p.kind, Kind::Server(_)));
        assert_eq!(waits(&look).as_deref(), Some("Its helpers are off until you switch them on."));
        look.parts.retain(|p| p.kind == Kind::Skill);
        assert_eq!(waits(&look), None);
        // Those of a single skill are off too.
        assert_eq!(waits(&sample::look("flow-chart")).as_deref(), Some("Its programs are off until you switch them on."));
        assert_eq!(waits(&Look { packed: vec!["a.ttf".into()], ..look }).as_deref(), Some("Its packed files are off until you switch them on."));
    }

    #[test]
    fn a_day_is_said_without_its_time() {
        let day = 86_400;
        let now = 1_766_650_000;
        assert_eq!(since(now, now), "added today");
        let before = since(now - 22 * day, now);
        assert!(before.starts_with("added ") && before.ends_with(" Dec") && !before.contains(':'), "{before}");
    }

    #[test]
    fn a_folder_of_this_pc_is_only_the_same_as_itself() {
        let one = Arc::new(sample::load("minutes"));
        assert!(same(&one, &Arc::new(sample::load("minutes"))) && !same(&one, &Arc::new(sample::newer("minutes"))));
        let here = |title: &str| Arc::new(Load { from: Source { repo: String::new(), path: "D:\\work\\letters".into() }, via: Via::Pc, title: title.into(), commit: String::new(), license: License::Missing, ..sample::load("minutes") });
        let (a, b) = (here("a"), here("b"));
        assert!(same(&a, &a.clone()) && !same(&a, &b));
    }
}
