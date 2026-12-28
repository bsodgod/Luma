//! What the person wrote in a dialog of a swarm and did not send. A click beside the dialog or Escape only closes it, and
//! the words are there again when it opens for the same. Cancel throws them away.

/// The swarm, which one of it, and whether it is a new task for one that a model refused.
pub type About = (String, Option<usize>, bool);

/// The text field itself is one for all, so what is in it is put aside when it opens for another.
#[derive(Default)]
pub struct Sheet {
    /// What the field is for, and what it opened with.
    now: Option<(About, String)>,
    left: Vec<(About, String)>,
}

fn written(text: &str, was: &str) -> bool {
    text != was && !text.trim().is_empty()
}

impl Sheet {
    /// What the field has to show now. `text` is what it still shows, `first` what it begins with.
    pub fn open(&mut self, text: &str, about: About, first: &str) -> String {
        if let Some((old, _)) = self.now.take().filter(|(_, was)| written(text, was)) {
            self.left.retain(|l| l.0 != old);
            self.left.push((old, text.into()));
        }
        let kept = self.left.iter().position(|l| l.0 == about).map(|at| self.left.remove(at).1);
        self.now = Some((about, first.into()));
        kept.unwrap_or_else(|| first.into())
    }

    /// It was sent, or the person threw it away.
    pub fn done(&mut self) {
        self.now = None;
    }

    /// Whether something would be lost, for a swarm that is still there.
    pub fn typed(&self, text: &str, there: impl Fn(&str) -> bool) -> bool {
        self.now.iter().any(|(about, was)| written(text, was) && there(&about.0)) || self.left.iter().any(|l| there(&l.0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::{About, Sheet};

    #[test]
    fn a_closed_dialog_keeps_the_words_for_the_one_they_are_for() {
        let about = |who: usize| -> About { ("team-1".into(), Some(who), false) };
        let mut s = Sheet::default();
        assert_eq!(s.open("", about(1), ""), "");
        // Written for the first, opened for the second, and back.
        assert_eq!(s.open("for one", about(2), "came late"), "came late");
        assert!(s.typed("came late", |_| true) && !s.typed("came late", |_| false));
        assert_eq!(s.open("came late", about(1), ""), "for one");
        // The same one again.
        assert_eq!(s.open("for one, more", about(1), ""), "for one, more");
        // A new task after a refusal does not begin with the words that belonged to the old one.
        assert_eq!(s.open("for one, more", ("team-1".into(), Some(1), true), ""), "");
        assert_eq!(s.open("", about(1), ""), "for one, more");
        s.done();
        assert!(!s.typed("for one, more", |_| true));
        assert_eq!(s.open("for one, more", about(1), ""), "");
        // Emptied by hand is thrown away.
        assert_eq!(s.open(" ", about(1), "late"), "late");
        assert!(!s.typed("late", |_| true));
    }
}
