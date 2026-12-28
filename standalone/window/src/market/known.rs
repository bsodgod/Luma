//! Makers that Luma knows, and those that are blocked.

use super::Maker;

/// Repositories, not owners, each with GitHub's lasting number, which cannot change hands as an address can. 0: nobody
/// has looked it up yet, and nothing is compared.
const KNOWN: [(&str, u64); 4] = [("anthropics/skills", 1_061_953_414), ("anthropics/knowledge-work-plugins", 1_140_828_898), ("anthropics/claude-plugins-official", 1_100_776_768), ("HexRaysSA/claude-marketplace", 1_129_023_744)];
/// Collections that many people write for.
const COMMUNITY: [(&str, u64); 1] = [("github/awesome-copilot", 1_000_362_065)];
const CAMPAIGN: &str = "https://research.jfrog.com/post/leaderboardcoup-skills-sh-campaign-windows-infostealer/";
const LOOKALIKES: &str = "https://labs.zenity.io/post/attackers-target-agents-via-the-skill-supply-chain";
/// Owners at GitHub, each with the report that names it. Whoever is in doubt is not here.
const BLOCKED: [(&str, &str); 8] = [
    ("buruviqis88", CAMPAIGN),
    ("glade2059", CAMPAIGN),
    ("OrbitWalrusWeb8", CAMPAIGN),
    ("rupert863", CAMPAIGN),
    ("yogurtharbour7092", CAMPAIGN),
    ("browser-use-headless", LOOKALIKES),
    ("getpaperclipai", LOOKALIKES),
    ("karli-paperclip", LOOKALIKES),
];
/// Those of the made-up store.
#[cfg(any(test, feature = "driver"))]
const SAMPLES: [(&str, Maker, u64); 4] = [("sample-known/skills", Maker::Known, 4711), ("sample-known/plugins", Maker::Known, 4712), ("sample-known/official", Maker::Known, 4713), ("sample-community/collection", Maker::Community, 4714)];
#[cfg(not(any(test, feature = "driver")))]
const SAMPLES: [(&str, Maker, u64); 0] = [];

fn blocked(repo: &str) -> bool {
    let owner = repo.split('/').next().unwrap_or(repo);
    BLOCKED.iter().any(|(name, _)| owner.eq_ignore_ascii_case(name)) || cfg!(any(test, feature = "driver")) && owner.eq_ignore_ascii_case("sample-blocked")
}

fn entry(repo: &str) -> Option<(Maker, u64)> {
    let known = KNOWN.iter().map(|(name, n)| (*name, Maker::Known, *n));
    let all = known.chain(COMMUNITY.iter().map(|(name, n)| (*name, Maker::Community, *n))).chain(SAMPLES);
    all.into_iter().find(|(name, ..)| repo.eq_ignore_ascii_case(name)).map(|(_, maker, n)| (maker, n))
}

/// What is known of whoever this repository belongs to.
pub fn maker(repo: &str) -> Maker {
    if blocked(repo) { Maker::Blocked } else { entry(repo).map_or(Maker::Unknown, |e| e.0) }
}

/// GitHub's lasting number of a known repository. 0: it is not known here.
pub fn number(repo: &str) -> u64 {
    entry(repo).map_or(0, |e| e.1)
}

#[cfg(test)]
mod tests {
    use super::{BLOCKED, KNOWN, maker, number};
    use crate::market::Maker;

    #[test]
    fn makers_are_known_by_their_repository_and_blocked_by_their_name() {
        assert_eq!([maker("anthropics/skills"), maker("Anthropics/Skills"), maker("anthropics/other"), maker("anthropics"), maker("")], [Maker::Known, Maker::Known, Maker::Unknown, Maker::Unknown, Maker::Unknown]);
        assert_eq!([maker("github/awesome-copilot"), maker("github/docs"), maker("sample-community/collection")], [Maker::Community, Maker::Unknown, Maker::Community]);
        for (owner, report) in BLOCKED {
            assert!(report.starts_with("https://"));
            assert_eq!([maker(&format!("{owner}/any")), maker(&format!("{}/other", owner.to_uppercase())), maker(&format!("{owner}x/any"))], [Maker::Blocked, Maker::Blocked, Maker::Unknown]);
        }
        assert_eq!((number("hexrayssa/claude-marketplace"), number("sample-known/skills"), number("nobody/here")), (1_129_023_744, 4711, 0));
        assert!(KNOWN.iter().all(|(repo, _)| maker(repo) == Maker::Known));
    }
}
