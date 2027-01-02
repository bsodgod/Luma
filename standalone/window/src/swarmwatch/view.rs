//! What a swarm's page and its cards show of it, and the dialog in which the person writes.

use super::{Clash, heeds, refuse};
use crate::Luma;
use crate::board::plan::quoted;
use crate::board::wait::list;
use crate::board::{WIDTH, first_line, place};
use crate::chat::Chat;
use crate::dialog::{body, foot, once};
use crate::look::*;
use crate::settings::entry_more;
use crate::squad::{Got, Hears, Member, Phase, Said, Squad, State};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::Icon;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;

/// Lines about files that are shown before the rest is only counted, and files in each.
const LINES: usize = 3;
pub(super) const FILES: usize = 3;

/// The dialog in which the person writes to one of a swarm, or to all of it.
#[derive(Clone)]
pub struct Form {
    swarm: String,
    who: Option<usize>,
    /// What its button said when it opened. Whoever writes looks at the words, and an agent may end meanwhile.
    yes: &'static str,
}

/// How far words to one agent got, in words, and whether they were lost.
pub(super) fn reached(s: &Squad, said: &Said) -> (&'static str, bool) {
    match said.got {
        Got::Arrived => ("arrived", false),
        Got::Late => ("came too late", true),
        Got::Waits if said.who == 0 && s.hears(0) == Hears::Later => ("goes along when it joins the parts", false),
        Got::Waits if s.member(said.who).is_some_and(|m| m.state != State::Running) => ("goes along when it starts", false),
        Got::Waits | Got::Given | Got::Along => ("on its way", false),
    }
}

/// What was said to all of them, the latest last: when, the text, and how far it got.
pub(super) fn to_all(s: &Squad) -> Vec<(u64, String, String)> {
    let mut all: Vec<(u64, &str, Vec<Got>)> = vec![];
    for one in s.said.iter().filter(|one| one.all) {
        match all.iter_mut().find(|(at, text, _)| (*at, *text) == (one.at, &*one.text)) {
            Some((_, _, got)) => got.push(one.got),
            None => all.push((one.at, &one.text, vec![one.got])),
        }
    }
    let far = |got: &[Got]| {
        let count = |what: Got| got.iter().filter(|g| **g == what).count();
        match (count(Got::Arrived), count(Got::Late)) {
            (n, _) if n == got.len() => "arrived".into(),
            (0, 0) => "on its way".into(),
            (n, 0) => format!("arrived at {n} of {}", got.len()),
            (n, late) => format!("arrived at {n} of {}, too late for {late}", got.len()),
        }
    };
    all.into_iter().map(|(at, text, got)| (at, text.into(), far(&got))).collect()
}

/// What was said to more than one card shows, the latest last: to whom, the text, how far it got, and whether it was lost.
/// The lead has no card.
fn over_cards(s: &Squad) -> Vec<(&'static str, String, String, bool)> {
    let lead = s.said.iter().filter(|w| w.who == 0 && !w.all).map(|w| {
        let (far, lost) = reached(s, w);
        (w.at, ("You to the lead", w.text.clone(), far.to_string(), lost))
    });
    let mut said: Vec<_> = to_all(s).into_iter().map(|(at, text, far)| (at, ("You to all", text, far, false))).chain(lead).collect();
    said.sort_by_key(|(at, _)| *at);
    said.into_iter().map(|(_, one)| one).collect()
}

/// Those of them that were not told about it yet.
pub(super) fn untold(s: &Squad, clash: &Clash) -> Vec<usize> {
    clash.who.iter().copied().filter(|who| !s.knows.iter().any(|(place, one)| *place == clash.place && one == who)).collect()
}

/// Whether all of them were told about it.
pub(super) fn known(s: &Squad, clash: &Clash) -> bool {
    untold(s, clash).is_empty()
}

/// The files of the same agents together, so that they are told of them all at once. Those about which nothing is to be
/// done stand last.
pub(super) fn pairs<'a>(s: &Squad, all: &'a [Clash]) -> Vec<Vec<&'a Clash>> {
    let mut found: Vec<Vec<&Clash>> = vec![];
    for clash in all {
        match found.iter_mut().find(|both| both[0].who == clash.who && untold(s, both[0]) == untold(s, clash)) {
            Some(both) => both.push(clash),
            None => found.push(vec![clash]),
        }
    }
    found.sort_by_key(|both| tells(s, both[0]).is_none());
    found
}

/// The names of some files, and how many more there are.
pub(super) fn files(all: &[&Clash], most: usize) -> String {
    let shown = if all.len() > most { most - 1 } else { all.len() };
    let more = (shown < all.len()).then(|| format!("{} more files", all.len() - shown));
    list(&all[..shown].iter().map(|c| c.name.clone()).chain(more).collect::<Vec<_>>())
}

/// What the button under a clash says, if somebody can still do something about it.
pub(super) fn tells(s: &Squad, clash: &Clash) -> Option<String> {
    if known(s, clash) {
        return None;
    }
    match heeds(s, &untold(s, clash))[..] {
        [] => None,
        [0] => Some("Tell the lead".into()),
        [one] => Some(format!("Tell {}", quoted(&[&s.member(one)?.title]))),
        [_, _] => Some("Tell both".into()),
        _ => Some("Tell them".into()),
    }
}

/// What agents did that changed the same files.
pub(super) fn clash_line(s: &Squad, both: &[&Clash], most: usize) -> String {
    let names: Vec<&str> = both[0].who.iter().filter_map(|who| s.member(*who)).map(|m| m.title.as_str()).collect();
    format!("{} {} changed {}", quoted(&names), if names.len() == 2 { "both" } else { "all" }, files(both, most))
}

/// The title of the dialog, what stands under it, and its button.
pub(super) fn form_words(s: &Squad, who: Option<usize>) -> Option<(String, &'static str, &'static str)> {
    let Some(who) = who else {
        return Some(("Tell all agents".into(), "Those at work read it before their next step, the others when they start.", "Tell all"));
    };
    let m = s.member(who)?;
    let name = if who == 0 { "the lead".into() } else { quoted(&[&m.title]) };
    Some(match s.hears(who) {
        Hears::Soon => (format!("Tell {name}"), "It reads this before its next step.", "Tell it"),
        Hears::Later if who == 0 => (format!("Tell {name}"), "It reads this when it joins the parts.", "Tell it"),
        Hears::Later => (format!("Tell {name}"), "It reads this when it starts.", "Tell it"),
        Hears::Again if m.unwanted() => {
            let about = if m.guessed { "The model may have refused the old one, so it is not asked for that again. It gets only what you write here." } else { "The model refused the old one, so it is not asked for that again. It gets only what you write here." };
            (format!("A new task for {name}"), about, "Start it")
        }
        Hears::Again => (format!("Start {name} again?"), "It has ended. It starts again with this, and the lead then joins the parts once more.", "Start it again"),
        Hears::No => return None,
    })
}

/// All that the person said to one that ended before it read it, the oldest first. What Luma itself says to an agent is
/// not theirs, and an agent that was refused gets nothing of the old words again.
pub(super) fn came_late(s: &Squad, who: usize) -> String {
    if s.hears(who) != Hears::Again || s.member(who).is_some_and(Member::unwanted) {
        return String::new();
    }
    let own = |w: &&Said| w.who == who && w.got == Got::Late && !super::by_luma(&w.text);
    s.said.iter().filter(own).map(|w| w.text.as_str()).collect::<Vec<_>>().join("\n\n")
}

/// What opens the dialog for one of them.
pub(super) fn tell_label(s: &Squad, who: usize) -> &'static str {
    if s.hears(who) == Hears::Again && s.member(who).is_some_and(Member::unwanted) { "Another task…" } else { "Tell it…" }
}

/// Why nobody hears it now. The words stay in the dialog, so that they are not lost.
fn deaf_words(s: &Squad) -> &'static str {
    match s.phase {
        Phase::Finishing => "It has ended, and the lead joins the parts now. You can start it again with this once the lead is done.",
        _ if s.over() => "The swarm is over, so nobody reads this any more.",
        _ => "It cannot read this now.",
    }
}

impl Luma {
    /// Opens the dialog. What came too late the last time stands in it.
    pub(super) fn watch_open(&mut self, id: &str, who: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.board.find(id) else { return };
        let late = who.map(|who| came_late(s, who)).unwrap_or_default();
        let about = (id.to_string(), who, who.and_then(|who| s.member(who)).is_some_and(Member::unwanted));
        let Some((_, _, yes)) = form_words(s, who) else { return };
        let w = &mut self.parts.swarmwatch;
        w.form = Some(Form { swarm: id.into(), who, yes });
        let text = w.sheet.open(&w.words.read(cx).value(), about, &late);
        w.words.update(cx, |words, cx| {
            words.set_value(text, window, cx);
            words.focus(window, cx);
        });
        cx.notify();
    }

    /// Does what the button says. Enter only does what it said when the dialog opened.
    pub(super) fn watch_send(&mut self, pressed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let w = &self.parts.swarmwatch;
        let (Some(Form { swarm, who, yes }), text) = (w.form.clone(), w.words.read(cx).value().to_string()) else { return };
        let same = self.board.find(&swarm).and_then(|s| form_words(s, who)).is_some_and(|now| now.2 == yes);
        if refuse(&text).is_some() || !pressed && !same {
            return;
        }
        match self.watch_tell(&swarm, who, &text, window, cx) {
            Ok(()) => {
                self.parts.swarmwatch.form = None;
                self.parts.swarmwatch.sheet.done();
            }
            Err(why) => self.fail(why, window, cx),
        }
        cx.notify();
    }

    pub(super) fn watch_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let w = &self.parts.swarmwatch;
        let form = w.form.as_ref()?;
        let s = self.board.find(&form.swarm)?;
        let now = form_words(s, form.who);
        let deaf = now.is_none();
        let (title, about, yes) = now.unwrap_or_else(|| ("Nobody can read this now".into(), deaf_words(s), form.yes));
        let text = w.words.read(cx).value().to_string();
        let wrong = refuse(&text);
        let moved = (!deaf && yes != form.yes).then_some("The agent moved on while you wrote. Press the button if you still want this.");
        let hint = wrong.filter(|_| !text.trim().is_empty()).or(moved).map(|why| small().text_color(rgb(WAIT)).child(why));
        let content = body("tell-agent").child(Textarea::new(&w.words).bg(rgb(INSET))).children(hint);
        let send = button("tell-send", yes).primary().disabled(deaf || wrong.is_some()).on_click(once(cx, |this, window, cx| this.watch_send(true, window, cx)));
        Some(self.modal(520., title, about, content, foot().justify_end().child(self.throw_away(|this| this.parts.swarmwatch.sheet.done(), cx)).child(send), cx))
    }

    /// The button beside "Open lead" for all that still hear something.
    pub fn watch_tell_all(&self, s: &Squad, cx: &mut Context<Self>) -> Option<Button> {
        if s.alone.is_some() {
            return None;
        }
        let hears = |who: usize| matches!(s.hears(who), Hears::Soon | Hears::Later);
        let who = if (1..=s.agents.len()).any(hears) { None } else { Some(Some(0).filter(|_| hears(0))?) };
        let id = s.id.clone();
        Some(button("tell-all", if who.is_none() { "Tell all…" } else { "Tell the lead…" }).ghost().on_click(once(cx, move |this, window, cx| this.watch_open(&id, who, window, cx))))
    }

    /// The same over the chat of one of them, whose box takes nothing while the swarm works. Until it has read the latest
    /// words, they stand there too.
    pub fn watch_tell_here(&self, s: &Squad, who: usize, cx: &mut Context<Self>) -> (Option<String>, Option<Button>) {
        let said = s.said.iter().rev().find(|w| w.who == who && w.got != Got::Arrived).filter(|_| !s.over()).map(|w| format!("You: {} · {}", first_line(&w.text), reached(s, w).0));
        let id = s.id.clone();
        let tell = (!s.over() && s.hears(who) != Hears::No).then(|| button("tell-here", tell_label(s, who)).outline().on_click(once(cx, move |this, window, cx| this.watch_open(&id, Some(who), window, cx))));
        (said, tell)
    }

    /// Why the box of an agent's chat takes nothing, and where one can write to it instead.
    pub fn watch_where(&self, chat: &Chat) -> String {
        let tell = place(&chat.known.swarm).and_then(|(id, who)| Some((self.board.find(id)?, who))).filter(|(s, who)| !s.over() && s.hears(*who) != Hears::No);
        tell.map_or("Its swarm still needs this chat.".into(), |(s, who)| format!("Use “{}” at the top to say something to this agent.", tell_label(s, who)))
    }

    /// Whether the box of an agent's chat can be used while its swarm works.
    pub fn watch_hears(&self, chat: &Chat) -> bool {
        place(&chat.known.swarm).and_then(|(id, who)| Some(self.board.find(id)?.hears(who))).is_some_and(|h| h != Hears::No)
    }

    /// On an agent's card: what it was told, what is odd about it, and the way to tell it something.
    pub(super) fn watch_agent(&self, s: &Squad, who: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let hears = s.hears(who);
        let press = |name: &'static str, label: &'static str, act: fn(&mut Self, &str, usize, &mut Window, &mut Context<Self>)| {
            let id = s.id.clone();
            button(SharedString::from(format!("{name}-{who}")), label).on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                // The card under it would open its chat.
                cx.stop_propagation();
                if click.click_count() < 2 {
                    act(this, &id, who, window, cx);
                }
            }))
        };
        let sign = self.watch_sign(s, who);
        let odd = sign.map(|sign| {
            let nudge = sign.nudge().map(|_| press("nudge", "Nudge", |this, id, who, window, cx| if let Err(why) = this.watch_nudge(id, who, window, cx) { this.fail(why, window, cx) }).outline());
            let look = press("look", "Look", |this, id, who, window, cx| this.open_member(&format!("{id}/{who}"), window, cx)).outline();
            let stop = press("stop", "Stop", |this, id, who, window, cx| this.stop_member(&format!("{id}/{who}"), window, cx)).outline();
            (sign.text(), row().flex_wrap().gap(px(6.)).children(nudge).child(look).child(stop))
        });
        let said = s.said.iter().rev().find(|w| w.who == who && !w.all).map(|w| {
            let (far, lost) = reached(s, w);
            row().gap_1().child(small().min_w_0().truncate().child(format!("You: {}", first_line(&w.text)))).child(small().flex_none().text_color(rgb(if lost { WAIT } else { DIM })).child(format!("· {far}")))
        });
        let tell = (hears != Hears::No).then(|| press("tell", tell_label(s, who), |this, id, who, window, cx| this.watch_open(id, Some(who), window, cx)).ghost().text_color(rgb(SOFT)));
        let (sign, buttons) = match odd {
            Some((sign, buttons)) => (Some(small().text_color(rgb(WAIT)).child(sign)), Some(buttons.children(tell))),
            None => (None, tell.map(|tell| row().ml(px(-9.)).mb(px(-5.)).child(tell))),
        };
        (sign.is_some() || said.is_some() || buttons.is_some()).then(|| col().gap(px(5.)).children(sign).children(said).children(buttons).into_any_element())
    }

    /// Over the agents: what all of them were told, which files two of them changed, and their notes.
    pub(super) fn watch_swarm(&self, s: &Squad, cx: &mut Context<Self>) -> Option<AnyElement> {
        let said: Vec<_> = over_cards(s).into_iter().rev().take(2).rev().map(|(to, text, far, lost)| {
            row().gap_1().child(small().min_w_0().truncate().child(format!("{to}: {}", first_line(&text)))).child(small().flex_none().text_color(rgb(if lost { WAIT } else { DIM })).child(format!("· {far}")))
        }).collect();
        let clashes = self.parts.swarmwatch.clashes.get(&s.id).map(|all| self.watch_clashes(s, all, cx));
        let notes = (!s.notes.is_empty()).then(|| self.watch_notes(s, cx));
        (!said.is_empty() || clashes.is_some() || notes.is_some()).then(|| col().max_w(WIDTH).gap_2().children(said).children(clashes).children(notes).into_any_element())
    }

    fn watch_clashes(&self, s: &Squad, all: &[Clash], cx: &mut Context<Self>) -> Div {
        let line = |(i, both): (usize, &Vec<&Clash>)| {
            let tell = tells(s, both[0]);
            let (id, file) = (s.id.clone(), both[0].place.clone());
            let words = row().items_start().flex_1().min_w(px(220.)).gap_2().child(div().pt(px(6.)).child(dot(if tell.is_some() { WAIT } else { EDGE }))).child(div().flex_1().min_w_0().child(clash_line(s, both, FILES)));
            let words = words.child(small().flex_none().children(known(s, both[0]).then_some("They know")));
            let tell = tell.map(|label| button(("tell-both", i), label).outline().on_click(once(cx, move |this, window, cx| if let Err(why) = this.watch_warn(&id, &file, window, cx) { this.fail(why, window, cx) })));
            row().flex_wrap().gap_x_3().gap_y_1().child(words).children(tell)
        };
        let all = pairs(s, all);
        let more: usize = all.iter().skip(LINES).map(Vec::len).sum();
        let more = (more > 0).then(|| small().pl(px(15.)).child(format!("And {more} more {}", if more == 1 { "file" } else { "files" })));
        let foot = small().text_size(px(12.)).text_color(rgb(DIM)).pl(px(15.)).child("What commands change is not seen here.");
        panel().px(px(14.)).py(px(10.)).gap_1().children(all.iter().take(LINES).enumerate().map(line)).children(more).child(foot)
    }

    fn watch_notes(&self, s: &Squad, cx: &mut Context<Self>) -> Div {
        let (id, open) = (s.id.clone(), self.parts.swarmwatch.open.as_ref() == Some(&s.id));
        let head = keyed(row().id("agents-notes")).test_support().aria_label("Notes between the agents").gap_2().cursor_pointer().text_color(rgb(SOFT)).hover(|d| d.text_color(rgb(TEXT)));
        let head = head.child(Icon::empty().path(if open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }).size(px(13.)).flex_none()).child(format!("Notes between the agents · {}", s.notes.len()));
        let head = head.on_click(cx.listener(move |this, _, _, cx| {
            let w = &mut this.parts.swarmwatch;
            w.open = if open { None } else { Some(id.clone()) };
            cx.notify();
        }));
        let one = |note: &crate::squad::Posted| {
            let who = s.member(note.by).map(|m| m.title.clone()).unwrap_or_default();
            col().py(px(6.)).border_t_1().border_color(rgb(LINE)).child(small().text_size(px(12.)).child(who)).child(div().child(note.text.clone()))
        };
        let list = open.then(|| div().id("agents-notes-list").max_h(px(260.)).overflow_y_scroll().child(col().children(s.notes.iter().map(one))));
        col().gap_1().child(row().child(head)).children(list)
    }

    pub(super) fn watch_setting(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let switch = Switch::new("agents-notes-on").checked(self.parts.swarmwatch.notes()).on_click(cx.listener(|this, on: &bool, window, cx| {
            let kept = &mut this.parts.swarmwatch.kept;
            kept.now.notes = *on;
            if let Err(why) = kept.save() {
                this.fail(why, window, cx);
            }
            cx.notify();
        }));
        Some(entry_more("Notes between agents", "They leave short facts for each other while they work.", "You can read them too. It counts for new swarms.", switch).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{FILES, clash_line, deaf_words, form_words, over_cards, pairs, reached, tells, to_all};
    use crate::squad::{Got, Member, Phase, Squad, State};
    use crate::swarmwatch::Clash;

    fn squad() -> Squad {
        let agent = |title: &str, state| Member { title: title.into(), state, ..Default::default() };
        Squad { phase: Phase::Working, lead: Member { title: "Lead".into(), state: State::Done, ..Default::default() }, agents: vec![agent("Parser", State::Running), agent("Tests", State::Running), agent("Docs", State::Waiting)], ..Default::default() }
    }

    #[test]
    fn the_page_says_how_far_the_words_got() {
        let mut s = squad();
        s.say(1, "a", 1, false);
        s.say(3, "b", 2, false);
        assert_eq!([reached(&s, &s.said[0]).0, reached(&s, &s.said[1]).0], ["on its way", "goes along when it starts"]);
        s.said.clear();
        s.say_to_all("short names", 3);
        s.say_to_all("short names", 9);
        assert_eq!(to_all(&s), [(3, "short names".into(), "on its way".into()), (9, "short names".into(), "on its way".into())]);
        s.said.truncate(4);
        s.said[1].got = Got::Arrived;
        assert_eq!(to_all(&s)[0].2, "arrived at 1 of 4");
        s.said[2].got = Got::Late;
        assert_eq!(to_all(&s)[0].2, "arrived at 1 of 4, too late for 1");
        s.said.iter_mut().for_each(|w| w.got = Got::Arrived);
        assert_eq!(to_all(&s)[0].2, "arrived");
    }

    #[test]
    fn what_the_lead_was_told_stands_over_the_cards() {
        let mut s = squad();
        s.say_to_all("short names", 1);
        s.say(1, "only for the parser", 2, false);
        s.say(0, "one page", 3, false);
        let said: Vec<_> = over_cards(&s).into_iter().map(|(to, text, far, _)| format!("{to}: {text}, {far}")).collect();
        assert_eq!(said, ["You to all: short names, on its way", "You to the lead: one page, goes along when it joins the parts"]);
    }

    #[test]
    fn a_clash_offers_to_tell_those_that_can_still_heed_it() {
        let mut s = squad();
        let clash = Clash { place: "a.rs".into(), name: "A.rs".into(), who: vec![1, 2] };
        assert_eq!((clash_line(&s, &[&clash], FILES).as_str(), tells(&s, &clash).as_deref()), ("\u{201c}Parser\u{201d} and \u{201c}Tests\u{201d} both changed A.rs", Some("Tell both")));
        s.agents[0].state = State::Done;
        assert_eq!(tells(&s, &clash).as_deref(), Some("Tell \u{201c}Tests\u{201d}"));
        s.agents[1].state = State::Done;
        assert_eq!(tells(&s, &clash).as_deref(), Some("Tell the lead"));
        s.knows = vec![("a.rs".into(), 1), ("a.rs".into(), 2)];
        assert_eq!(tells(&s, &clash), None);
        // A third one that changes it later does not know yet, and only that one is told.
        let third = Clash { who: vec![1, 2, 3], ..clash };
        let title = s.agents[2].title.clone();
        assert_eq!(tells(&s, &third), Some(format!("Tell \u{201c}{title}\u{201d}")));
    }

    #[test]
    fn the_files_of_the_same_two_stand_on_one_line() {
        let mut s = squad();
        let clash = |name: &str, who: &[usize]| Clash { place: name.to_lowercase(), name: name.into(), who: who.into() };
        let all = [clash("A.rs", &[1, 2]), clash("B.rs", &[1, 2]), clash("C.rs", &[2, 3]), clash("D.rs", &[1, 2]), clash("E.rs", &[1, 2]), clash("F.rs", &[1, 2])];
        s.knows = vec![("a.rs".into(), 1), ("a.rs".into(), 2)];
        let lines: Vec<_> = pairs(&s, &all).iter().map(|both| (clash_line(&s, both, FILES).split("changed ").nth(1).unwrap().to_string(), tells(&s, both[0]).is_some())).collect();
        assert_eq!(lines, [("B.rs, D.rs and 2 more files".into(), true), ("C.rs".into(), true), ("A.rs".into(), false)]);
    }

    #[test]
    fn the_dialog_says_what_will_happen() {
        let mut s = squad();
        let yes = |s: &Squad, who| form_words(s, who).map(|w| w.2);
        assert_eq!([yes(&s, None), yes(&s, Some(1)), yes(&s, Some(0)), yes(&s, Some(9))], [Some("Tell all"), Some("Tell it"), Some("Tell it"), None]);
        s.agents[0].state = State::Failed;
        assert_eq!(yes(&s, Some(1)), Some("Start it again"));
        s.agents[0].refused = true;
        assert_eq!(yes(&s, Some(1)), Some("Start it"));
        // While the lead joins the parts, an agent that ended has to wait for that.
        s.phase = Phase::Finishing;
        assert!(yes(&s, Some(1)).is_none() && deaf_words(&s).starts_with("It has ended, and the lead joins"));
    }
}
