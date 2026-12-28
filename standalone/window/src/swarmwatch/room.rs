//! How many agents of a swarm work at the same time.

use crate::versus::memory::SIZE;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// More than this at once is never started.
pub const MOST: usize = 24;
/// What the backend keeps by itself.
const USUAL: usize = 8;
/// How many of one maker, when it goes by the memory.
pub const EACH: usize = 6;
/// Of the memory, for the person and what else is open.
const KEEP: u64 = 4 << 30;
/// How long a new one takes to fill its part of the memory, in milliseconds.
pub const FILLS: u64 = 20_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Many {
    /// The number that is set for all agents.
    #[default]
    Usual,
    /// As many as fit.
    Fit,
    Most(usize),
}

impl Many {
    /// Reads an answer of the settings. Only what the backend does not take itself is kept here.
    pub fn read(word: &Value) -> Self {
        match word.as_u64() {
            Some(n) if n as usize > USUAL => Self::Most((n as usize).min(MOST)),
            None if word == "fit" => Self::Fit,
            _ => Self::Usual,
        }
    }

    /// The same as an answer, if it is not the usual one.
    pub fn word(self) -> Option<Value> {
        match self {
            Self::Usual => None,
            Self::Fit => Some("fit".into()),
            Self::Most(n) => Some(n.into()),
        }
    }
}

/// How many can be at work with so much `free` memory. Of those that are, the `young` have not filled their part yet.
pub fn fits(free: u64, young: usize, running: usize) -> usize {
    let more = (free.saturating_sub(KEEP) / SIZE) as usize;
    (running + more.saturating_sub(young)).clamp(1, MOST)
}

#[cfg(test)]
mod tests {
    use super::{Many, fits};
    use serde_json::json;

    const GB: u64 = 1 << 30;

    #[test]
    fn as_many_as_fit_leaves_memory_for_the_person() {
        // 4 GB stay free, and each agent takes 400 MB.
        assert_eq!([0, 4 * GB, 5 * GB, 8 * GB, 64 * GB].map(|free| fits(free, 0, 0)), [1, 1, 2, 10, 24]);
        // Those at work have their memory already.
        assert_eq!([4 * GB, 5 * GB].map(|free| fits(free, 0, 6)), [6, 8]);
        // Two that just started will still take theirs.
        assert_eq!([4 * GB, 5 * GB, 6 * GB].map(|free| fits(free, 2, 6)), [6, 6, 9]);
        assert_eq!(fits(GB, 3, 3), 3);
    }

    #[test]
    fn the_answers_of_the_settings_are_read_and_said_again() {
        for (word, many) in [(json!(4), Many::Usual), (json!(8), Many::Usual), (json!(16), Many::Most(16)), (json!(900), Many::Most(24)), (json!("fit"), Many::Fit), (json!(null), Many::Usual)] {
            assert_eq!(Many::read(&word), many, "{word}");
        }
        assert_eq!((Many::Fit.word(), Many::Most(16).word(), Many::Usual.word()), (Some(json!("fit")), Some(json!(16)), None));
    }
}
