//! Taking a newer version. A model of the person's choice reads it first, as it does before something is added, and what it
//! finds odd is asked about. Whoever closes the window takes nothing, also if the model is done a moment later.

use super::super::find::plain_line;
use super::super::judge::{BUSY, STOPPED, refused};
use super::super::plugin::called;
use super::super::{Ask, Pack, Said, Taken, Trouble, Verdict, Word};
use super::{Change, Inside, New, Open, Stage};
use crate::Luma;
use crate::check::name;
use crate::dialog::{foot, once};
use crate::look::*;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Ready,
    /// By this model.
    Reads(String),
    /// This model could not, and why.
    Unread(String, String),
    /// Not begun, for another one is read.
    Waits,
    Takes,
}

/// What a press on Take it leads to.
#[derive(Debug, PartialEq)]
enum Next {
    Never,
    Read(String),
    Ask(Box<Verdict>),
    Take,
}

/// Whether the model found a reason to think twice.
pub fn doubts(verdict: &Verdict) -> bool {
    verdict.word != Word::Fine || !verdict.points.is_empty()
}

/// `reader`: the model that is to read it first. `verdict`: what one said of exactly these bytes. A word that is there already
/// counts, also without a reader.
fn next(stopped: bool, reader: Option<String>, verdict: Option<&Verdict>) -> Next {
    match (reader, verdict) {
        _ if stopped => Next::Never,
        (_, Some(verdict)) if doubts(verdict) => Next::Ask(Box::new(verdict.clone())),
        (Some(reader), None) => Next::Read(reader),
        _ => Next::Take,
    }
}

/// What the taking did, in one line. The window said all of it before.
fn taken(pack: &Pack, said: &Taken) -> String {
    let mut all = vec![format!("{} is the newer version now.", called(pack))];
    all.extend(said.packed.then(|| "Its programs are packed.".into()));
    all.extend(said.quieter.then(|| "It is \"Only when I say so\" again.".into()));
    all.extend(said.helpers_off.then(|| "Its helpers are off.".into()));
    all.join(" ")
}

/// How much of a thing a model read: "its only file", "all 5 files", "1 of 2 files".
pub fn how_much(verdict: &Verdict) -> String {
    match (verdict.read, verdict.of) {
        (1, 1) => "its only file".into(),
        (read, of) if read < of => format!("{read} of {of} files"),
        (_, of) => format!("all {of} files"),
    }
}

/// What stands beside the buttons once a model has read it.
fn beforehand(verdict: &Verdict) -> String {
    match verdict.word {
        Word::Bad => format!("{} advises against it. Take it shows why.", verdict.name),
        Word::Fine if doubts(verdict) => format!("{} found nothing odd, but not all of it was read. Take it shows more.", verdict.name),
        Word::Careful => format!("{} has something to say. Take it shows it.", verdict.name),
        _ => format!("{} read {} and found nothing odd. That is no proof.", verdict.name, how_much(verdict)),
    }
}

impl Change {
    /// The newer version in the window of this number.
    fn new_one(&mut self, number: u64) -> Option<&mut New> {
        match &mut self.now(number)?.stage {
            Stage::New(new) => Some(new),
            _ => None,
        }
    }

    /// A model is done with what the window of this number gave it. In one that was closed, or in which the reading was
    /// stopped or nobody pressed Take it, nothing goes on: what it said is kept elsewhere, and the next press asks at once.
    fn heard(&mut self, number: u64, turn: u64, said: Result<Verdict, Trouble>) -> Next {
        let Some(new) = self.new_one(number).filter(|new| new.turn == turn) else { return Next::Never };
        let Step::Reads(model) = std::mem::replace(&mut new.step, Step::Ready) else { return Next::Never };
        match said {
            Ok(verdict) if new.pressed => return next(new.never.is_some(), None, Some(&verdict)),
            Ok(_) => {}
            Err(Trouble::Said(why)) if why == STOPPED => {}
            Err(Trouble::Said(why)) if why == BUSY => new.step = Step::Waits,
            Err(why) => new.step = Step::Unread(model, why.words()),
        }
        Next::Never
    }
}

impl Luma {
    /// Take it was pressed, or what goes on after it without a reader.
    fn change_takes(&mut self, reader: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open { number, stage: Stage::New(new), .. }) = &mut self.parts.market.change.open else { return };
        if matches!(new.step, Step::Reads(_) | Step::Takes) {
            return;
        }
        new.failed.clear();
        new.step = Step::Ready;
        new.pressed = true;
        let (number, load, stopped) = (*number, new.load.clone(), new.never.is_some());
        let model = self.market_reader().filter(|_| reader && self.market_refused(&load).is_none());
        let next = next(stopped, model, self.market_judged(&load));
        self.change_goes_on(number, next, window, cx);
    }

    fn change_goes_on(&mut self, number: u64, next: Next, window: &mut Window, cx: &mut Context<Self>) {
        match next {
            Next::Never => {}
            Next::Read(model) => self.change_reads_first(number, model, window, cx),
            Next::Ask(verdict) => self.change_asks(number, *verdict, cx),
            Next::Take => self.change_puts_in(number, window, cx),
        }
        cx.notify();
    }

    /// Has a model read what the window of this number shows, or waits for one that does so already.
    pub(super) fn change_reads_first(&mut self, number: u64, model: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(new) = self.parts.market.change.new_one(number) else { return };
        new.turn += 1;
        new.step = Step::Reads(model);
        let (turn, load, look) = (new.turn, new.load.clone(), new.look.clone());
        let id = self.parts.market.change.now(number).map(|open| open.pack.clone()).unwrap_or_default();
        self.parts.market.change.reads = Some((id, load.clone()));
        let said = self.market_judge(load, look, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let said = said.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let next = this.parts.market.change.heard(number, turn, said);
                this.change_goes_on(number, next, window, cx);
            });
        })
        .detach();
    }

    /// The question lies over the window, which is there again after Cancel.
    fn change_asks(&mut self, number: u64, verdict: Verdict, cx: &mut Context<Self>) {
        let Some(pack) = self.parts.market.change.open.as_ref().and_then(|open| self.market_pack(&open.pack)) else { return };
        let title = if verdict.word == Word::Bad { format!("{} advises against {}", plain_line(&verdict.name, 40), called(pack)) } else { format!("Take the newer {}?", called(pack)) };
        let show = move |this: &mut Luma, file: &str, line: usize, _: &mut Window, cx: &mut Context<Luma>| {
            let there = this.parts.market.change.new_one(number).is_some_and(|new| new.load.file(file).is_some_and(|f| f.text().is_some()));
            if there && let Some(open) = this.parts.market.change.now(number) {
                open.enter(Inside::Text(file.into()), line);
            }
            cx.notify();
        };
        let act = move |this: &mut Luma, window: &mut Window, cx: &mut Context<Luma>| this.change_puts_in(number, window, cx);
        self.market_ask(Ask { title, text: String::new(), amber: vec![], said: Some(Said { verdict, show: Rc::new(show) }), after: String::new(), yes: "Take it", act: Rc::new(act) }, cx);
    }

    fn change_puts_in(&mut self, number: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(new) = self.parts.market.change.new_one(number) else { return };
        new.step = Step::Takes;
        let (load, look) = (new.load.clone(), new.look.clone());
        let Some(id) = self.parts.market.change.now(number).map(|open| open.pack.clone()) else { return };
        let done = self.market_take(&id, load, look, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match done {
                    Ok(said) => {
                        if this.parts.market.change.now(number).is_some() {
                            this.parts.market.change.open = None;
                        }
                        if let Some(words) = this.market_pack(&id).map(|pack| taken(pack, &said)) {
                            this.say(words, window, cx);
                        }
                    }
                    Err(why) => match this.parts.market.change.new_one(number) {
                        Some(new) => (new.step, new.failed) = (Step::Ready, why),
                        None => this.fail(why, window, cx),
                    },
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Ends the reading of something else, for only one is read at a time.
    pub(in crate::market) fn market_stop_other(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Find would take the end of it for a failure.
        self.parts.market.find.busy.take_if(|busy| busy.reads());
        self.change_turn(|open| if let Stage::New(new) = &mut open.stage { new.step = Step::Ready }, cx);
        self.market_judge_stop(window, cx);
    }

    /// Below the changes, always in sight.
    pub(super) fn change_foot(&self, new: &New, cx: &mut Context<Self>) -> AnyElement {
        let said = |words: String, color: u32| div().min_w_0().max_w_full().text_size(px(12.5)).text_color(rgb(color)).child(words);
        let judge = self.market_judge_line(cx);
        let keep = || button("change-keep", "Keep mine").outline().on_click(once(cx, |this, window, cx| this.change_keeps(window, cx)));
        let take = || button("change-take", "Take it").primary().on_click(once(cx, |this, window, cx| this.change_takes(true, window, cx)));
        let (above, left, right): (Option<AnyElement>, Vec<AnyElement>, Vec<AnyElement>) = match &new.step {
            _ if new.never.is_some() => (None, vec![], vec![keep().into_any_element()]),
            Step::Takes => (None, vec![said("Taking it…".into(), SOFT).into_any_element()], vec![]),
            Step::Ready | Step::Waits | Step::Unread(..) if let Some(by) = self.market_refused(&new.load) => {
                let without = button("change-unread", "Take it without a reader").outline().on_click(once(cx, |this, window, cx| this.change_takes(false, window, cx)));
                (Some(made(by, said(refused(by), WAIT)).into_any_element()), vec![], vec![keep().into_any_element(), without.into_any_element()])
            }
            Step::Reads(model) => {
                let stop = button("change-stop", "Stop").outline().on_click(once(cx, |this, window, cx| this.market_judge_stop(window, cx)));
                (None, vec![made(model, said(format!("{} is reading it…", name(model)), TEXT)).into_any_element()], vec![stop.into_any_element()])
            }
            Step::Unread(model, why) => {
                let words = made(model, said(format!("{} could not read it: {}", name(model), plain_line(why, 300)), WAIT));
                let again = button("change-read-again", "Read again").primary().on_click(once(cx, |this, window, cx| this.change_takes(true, window, cx)));
                let without = button("change-unread", "Take it without a reader").outline().on_click(once(cx, |this, window, cx| this.change_takes(false, window, cx)));
                let leave = button("change-leave", "Cancel").ghost().on_click(once(cx, |this, _, cx| this.change_turn(|open| if let Stage::New(new) = &mut open.stage { new.step = Step::Ready }, cx)));
                // Some reasons say "Pick another model".
                (Some(words.into_any_element()), vec![judge], vec![leave.into_any_element(), without.into_any_element(), again.into_any_element()])
            }
            Step::Waits if self.market_reads() => {
                let other = button("change-stop-other", "Stop the other one").outline().on_click(once(cx, |this, window, cx| this.market_stop_other(window, cx)));
                (Some(said(BUSY.into(), SOFT).into_any_element()), vec![other.into_any_element()], vec![keep().into_any_element(), take().into_any_element()])
            }
            Step::Ready | Step::Waits => {
                let words = self.market_judged(&new.load).map(|v| said(plain_line(&beforehand(v), 200), if doubts(v) { WAIT } else { SOFT }).into_any_element());
                (words, vec![judge], vec![keep().into_any_element(), take().into_any_element()])
            }
        };
        let failed = (!new.failed.is_empty()).then(|| said(new.failed.clone(), BAD));
        let bar = div().flex().flex_wrap().items_center().gap_x_2().gap_y_2().children(left.into_iter().map(|one| div().min_w_0().child(one))).child(row().ml_auto().flex_wrap().justify_end().gap_2().children(right));
        foot().child(col().flex_1().min_w_0().gap(px(8.)).children(above).child(bar).children(failed)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Change, New, Stage};
    use super::{BUSY, Next, STOPPED, Step, beforehand, how_much, next, taken};
    use crate::market::{Point, Taken, Trouble, Verdict, Word, read, sample};
    use std::sync::Arc;

    fn verdict(word: Word, points: usize) -> Verdict {
        let point = Point { what: "x".into(), file: String::new(), line: None };
        Verdict { model: "a/haiku".into(), name: "Haiku".into(), word, does: String::new(), points: vec![point; points], read: 1, of: 1, at: 0 }
    }

    #[test]
    fn a_model_reads_it_first_and_never_what_is_stopped() {
        let model = || Some("a/haiku".to_string());
        let ask = |v: &Verdict| Next::Ask(Box::new(v.clone()));
        let (fine, careful, bad, pointed) = (verdict(Word::Fine, 0), verdict(Word::Careful, 0), verdict(Word::Bad, 2), verdict(Word::Fine, 1));
        assert_eq!(next(false, model(), None), Next::Read("a/haiku".into()));
        assert_eq!((next(false, None, None), next(false, model(), Some(&fine))), (Next::Take, Next::Take));
        assert!([&careful, &bad, &pointed].iter().all(|v| next(false, model(), Some(v)) == ask(v)));
        // Its word counts also after the person switched the reading off.
        assert_eq!(next(false, None, Some(&bad)), ask(&bad));
        // No word lifts a stop, and nobody gets to read it.
        assert!([None, Some(&fine)].into_iter().all(|v| next(true, model(), v) == Next::Never && next(true, None, v) == Next::Never));
    }

    /// A window with the newer letter, which a model reads.
    fn reading() -> (Change, u64) {
        let (old, new) = (sample::load("letter"), sample::newer("letter"));
        let had = read::look(&old);
        let mut change = Change { open: None, number: 0, reads: None };
        let number = change.begin("x");
        let pack = sample::pack("x", &old, &had);
        change.now(number).unwrap().stage = Stage::New(Box::new(New { step: Step::Reads("a/haiku".into()), turn: 1, pressed: true, ..New::of(&pack, (Arc::new(old), Arc::new(had)), new) }));
        (change, number)
    }

    #[test]
    fn a_closed_window_takes_nothing() {
        let fine = || Ok(verdict(Word::Fine, 0));
        let (mut change, number) = reading();
        assert_eq!(change.heard(number, 1, fine()), Next::Take);
        // It is done only once.
        assert_eq!(change.heard(number, 1, fine()), Next::Never);
        let (mut change, number) = reading();
        assert!(change.close() && !change.close());
        assert_eq!(change.heard(number, 1, fine()), Next::Never);
        // The same thing in another window, and in one in which the reading was stopped or begun anew.
        let again = change.begin("x");
        assert!(again != number && change.heard(number, 1, fine()) == Next::Never && change.now(number).is_none());
        let (mut change, number) = reading();
        change.new_one(number).unwrap().step = Step::Ready;
        assert_eq!(change.heard(number, 1, fine()), Next::Never);
        let (mut change, number) = reading();
        change.new_one(number).unwrap().turn = 2;
        assert_eq!((change.heard(number, 1, fine()), &change.new_one(number).unwrap().step), (Next::Never, &Step::Reads("a/haiku".into())));
        // The model was at it when the window opened, and nobody has pressed anything in this one.
        let (mut change, number) = reading();
        change.new_one(number).unwrap().pressed = false;
        assert_eq!((change.heard(number, 1, fine()), &change.new_one(number).unwrap().step), (Next::Never, &Step::Ready));
    }

    #[test]
    fn what_cannot_be_stopped_any_more_stays_in_sight() {
        let (mut change, number) = reading();
        change.new_one(number).unwrap().step = Step::Takes;
        assert!(change.close() && change.now(number).is_some());
        change.new_one(number).unwrap().step = Step::Ready;
        assert!(change.close() && change.now(number).is_none());
    }

    #[test]
    fn who_could_not_read_it_is_said() {
        let step = |why: Trouble| {
            let (mut change, number) = reading();
            assert_eq!(change.heard(number, 1, Err(why)), Next::Never);
            change.new_one(number).unwrap().step.clone()
        };
        assert_eq!(step(Trouble::Said(BUSY.into())), Step::Waits);
        assert_eq!(step(Trouble::Said(STOPPED.into())), Step::Ready);
        assert_eq!(step(Trouble::Said("It took too long.".into())), Step::Unread("a/haiku".into(), "It took too long.".into()));
        let (mut change, number) = reading();
        assert!(matches!(change.heard(number, 1, Ok(verdict(Word::Bad, 1))), Next::Ask(_)));
    }

    #[test]
    fn what_was_done_is_said_in_one_line() {
        let pack = sample::pack("x", &sample::load("letter"), &sample::look("letter"));
        assert_eq!(taken(&pack, &Taken::default()), "\"letter-kit\" is the newer version now.");
        let all = Taken { packed: true, quieter: true, helpers_off: true, asks: vec![] };
        assert_eq!(taken(&pack, &all), "\"letter-kit\" is the newer version now. Its programs are packed. It is \"Only when I say so\" again. Its helpers are off.");
        assert_eq!(beforehand(&verdict(Word::Bad, 1)), "Haiku advises against it. Take it shows why.");
        assert_eq!(beforehand(&verdict(Word::Careful, 1)), "Haiku has something to say. Take it shows it.");
        assert_eq!(beforehand(&verdict(Word::Fine, 1)), "Haiku found nothing odd, but not all of it was read. Take it shows more.");
        assert_eq!(beforehand(&verdict(Word::Fine, 0)), "Haiku read its only file and found nothing odd. That is no proof.");
        let part = |read, of| how_much(&Verdict { read, of, ..verdict(Word::Fine, 0) });
        assert_eq!([part(1, 2), part(5, 5), part(0, 1)], ["1 of 2 files", "all 5 files", "0 of 1 files"]);
    }
}
