//! What a chief may do. A model must not talk its way past any of this, so all of it is worked out from plain facts, and
//! the tests go through the whole table.

use crate::omp::Mode;

/// So many of its chats and swarms work at the same time.
pub const AT_ONCE: usize = 6;
/// So many it starts, and so many messages it writes to them, before the person has to say something again.
pub const STARTS: usize = 20;
pub const WORDS: usize = 40;
/// A plan that is used up this far, in percent, is left for the person.
pub const PLAN: f32 = 80.;
/// How many more starts one yes can cover.
pub const MORE: usize = 5;
/// A swarm with more agents needs a yes every time.
pub const SWARM: usize = 8;

/// Whether it goes ahead, or the person is asked first. Everything else is refused, with the words the model gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Right {
    Goes,
    Asks,
}

/// Where a use of a tool came from.
#[derive(Clone, Copy)]
pub struct Caller {
    pub chief: bool,
    /// It is at work on an answer now.
    pub works: bool,
    /// Its own model did it, and not an agent that it started, or a script.
    pub itself: bool,
}

impl Caller {
    pub fn may(self) -> Result<(), &'static str> {
        match self {
            Self { chief: false, .. } => Err("Only a chief can do this."),
            Self { works: false, .. } => Err("Your answer has ended. Nothing can be started or changed any more."),
            Self { itself: false, .. } => Err("Only the chief itself can use this tool, as a call of its own. Agents that it started, and scripts, cannot."),
            _ => Ok(()),
        }
    }
}

fn rank(mode: Mode) -> u8 {
    match mode {
        Mode::Read => 0,
        Mode::Ask => 1,
        Mode::Full => 2,
    }
}

/// Whether access is no more than some other.
pub fn within(least: Mode, most: Mode) -> bool {
    rank(least) <= rank(most)
}

/// What there is to know about something that is to start.
#[derive(Clone, Copy)]
pub struct Start {
    pub chief: Mode,
    pub child: Mode,
    /// The person let this chief work in the folder before.
    pub known: bool,
    /// An earlier yes covers it.
    pub covered: bool,
    /// Its model is paid by use.
    pub paid: bool,
    /// Something this chief started was refused by its model, and the person has not written since. The same must not go to
    /// another model unseen.
    pub refused: bool,
    /// It is a swarm with many agents.
    pub large: bool,
}

impl Start {
    pub fn right(self) -> Result<Right, String> {
        if !within(self.child, self.chief) {
            return Err(format!("This chat has the access \"{}\", and what it starts never gets more. Use the same or less.", self.chief.name()));
        }
        let free = self.chief == Mode::Full && self.known || self.covered;
        Ok(if free && !self.paid && !self.refused && !self.large { Right::Goes } else { Right::Asks })
    }
}

/// What a chief does with a chat or swarm that is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Read,
    Tell,
    Stop,
    Wait,
}

/// What there is to know about that chat or swarm.
#[derive(Clone, Copy, Default)]
pub struct Target {
    /// This chief started it.
    pub own: bool,
    /// The person let this chief read it.
    pub open: bool,
    /// It waits for an answer of the person.
    pub asks: bool,
    /// Its model refused.
    pub refused: bool,
    /// Something else this chief started was refused, and the person has not written since. The same must not go to
    /// another model unseen.
    pub doubt: bool,
    /// The person has given it more access than the chief has, or a model that is paid by use.
    pub above: bool,
}

impl Target {
    pub fn right(self, deed: Deed) -> Result<Right, &'static str> {
        match deed {
            Deed::Read if self.own || self.open => Ok(Right::Goes),
            Deed::Read => Ok(Right::Asks),
            _ if !self.own => Err("You did not start this one, so you can only read it."),
            Deed::Tell if self.asks => Err("It waits for an answer of the person, and only they can give it. Write to it when it goes on."),
            Deed::Tell if self.above => Err("The person has given it more than this chat may give: more access, or a model that is paid by use. Only they can write to it now."),
            Deed::Tell if self.refused => Err("Its model refused. Do not ask again, neither here nor with another model. Tell the person."),
            Deed::Tell if self.doubt => Ok(Right::Asks),
            _ => Ok(Right::Goes),
        }
    }
}

/// Why nothing more can start now. `works` are at work or wait for a yes, and `begun` started since the person last wrote.
pub fn room(works: usize, begun: usize) -> Result<(), String> {
    match () {
        _ if begun >= STARTS => Err(format!("You have started {STARTS}, and that is all until the person writes in this chat again. Tell them how far you got.")),
        _ if works >= AT_ONCE => Err(format!("{AT_ONCE} are at work already, and that is the most at once. Wait for one of them, or stop one.")),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODES: [Mode; 3] = [Mode::Read, Mode::Ask, Mode::Full];

    fn start(chief: Mode, child: Mode) -> Start {
        Start { chief, child, known: true, covered: false, paid: false, refused: false, large: false }
    }

    /// The table of the plan: a line for each access of a chief, a column for each access of what it starts, in a folder it
    /// knows and in a new one. "-" is refused, "?" asks the person, "+" goes.
    #[test]
    fn the_table_of_rights() {
        let sign = |s: Start| match s.right() {
            Err(_) => '-',
            Ok(Right::Asks) => '?',
            Ok(Right::Goes) => '+',
        };
        let line = |chief: Mode| -> String { [true, false].into_iter().flat_map(|known| MODES.map(|child| sign(Start { known, ..start(chief, child) }))).collect() };
        assert_eq!(MODES.map(line), ["?--?--", "??-??-", "+++???"]);
        // An earlier yes covers more of the same, but never more access.
        let covered = |chief: Mode| -> String { MODES.map(|child| sign(Start { known: false, covered: true, ..start(chief, child) })).into_iter().collect() };
        assert_eq!(MODES.map(covered), ["+--", "++-", "+++"]);
        // Whatever costs money, comes after a refusal or is large is asked about, also with full access and an earlier yes.
        for chief in MODES {
            for child in MODES {
                let free = Start { covered: true, ..start(chief, child) };
                for s in [Start { paid: true, ..free }, Start { refused: true, ..free }, Start { large: true, ..free }] {
                    assert_eq!(sign(s), if within(child, chief) { '?' } else { '-' }, "{chief:?} {child:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_gets_more_access_than_its_chief() {
        for (i, chief) in MODES.into_iter().enumerate() {
            for (j, child) in MODES.into_iter().enumerate() {
                assert_eq!(within(child, chief), j <= i);
                for bits in 0..32 {
                    let on = |bit: u32| bits >> bit & 1 == 1;
                    let s = Start { chief, child, known: on(0), covered: on(1), paid: on(2), refused: on(3), large: on(4) };
                    assert_eq!(s.right().is_ok(), j <= i, "{chief:?} {child:?} {bits}");
                }
            }
        }
    }

    #[test]
    fn only_the_chief_itself_calls_while_it_answers() {
        for bits in 0..8 {
            let on = |bit: u32| bits >> bit & 1 == 1;
            assert_eq!(Caller { chief: on(0), works: on(1), itself: on(2) }.may().is_ok(), bits == 7);
        }
        assert!(Caller { chief: true, works: true, itself: false }.may().unwrap_err().contains("chief itself"));
    }

    #[test]
    fn what_others_started_can_only_be_read_and_only_after_a_yes() {
        let (own, foreign) = (Target { own: true, ..Default::default() }, Target::default());
        assert_eq!([Deed::Read, Deed::Tell, Deed::Stop, Deed::Wait].map(|d| own.right(d)), [Ok(Right::Goes); 4]);
        assert_eq!(foreign.right(Deed::Read), Ok(Right::Asks));
        for open in [false, true] {
            assert!([Deed::Tell, Deed::Stop, Deed::Wait].iter().all(|d| Target { open, ..foreign }.right(*d).is_err()));
        }
        assert_eq!(Target { open: true, ..foreign }.right(Deed::Read), Ok(Right::Goes));
    }

    #[test]
    fn a_question_and_a_refusal_are_for_the_person() {
        let own = Target { own: true, ..Default::default() };
        assert!(Target { asks: true, ..own }.right(Deed::Tell).unwrap_err().contains("only they"));
        assert!(Target { refused: true, ..own }.right(Deed::Tell).unwrap_err().contains("nor with another model"));
        // What one model refused cannot go to the next one as a message, unless the person sees it first.
        assert_eq!(Target { doubt: true, ..own }.right(Deed::Tell), Ok(Right::Asks));
        assert!(Target { doubt: true, refused: true, ..own }.right(Deed::Tell).is_err() && Target { doubt: true, asks: true, ..own }.right(Deed::Tell).is_err());
        // It can still be stopped, waited for and read.
        assert!([Deed::Read, Deed::Stop, Deed::Wait].iter().all(|d| Target { asks: true, refused: true, ..own }.right(*d) == Ok(Right::Goes)));
    }

    #[test]
    fn what_the_person_raised_later_is_out_of_reach() {
        let above = Target { own: true, above: true, ..Default::default() };
        assert!(above.right(Deed::Tell).unwrap_err().contains("Only they"));
        assert!([Deed::Read, Deed::Stop, Deed::Wait].iter().all(|d| above.right(*d) == Ok(Right::Goes)));
    }

    #[test]
    fn there_is_only_so_much_room() {
        assert!(room(AT_ONCE - 1, STARTS - 1).is_ok());
        assert!(room(AT_ONCE, 0).unwrap_err().contains("at once"));
        assert!(room(0, STARTS).unwrap_err().contains("writes in this chat again"));
    }
}
