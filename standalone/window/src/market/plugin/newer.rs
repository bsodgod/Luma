//! Looking whether there is a newer version of what was added: once a day when Yours is opened, and for a single thing when the
//! person asks. Nothing is loaded or taken by that.

use super::super::change::NEWEST;
use super::super::{Load, Newest, Opened, Pack, Record, Reply, Row, Trouble, Via, Want, What, now};
use crate::Luma;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};

const DAY: u64 = 86_400;
/// `market_newest` looks at so many repositories in one go, and does not say which it left out.
const MOST: usize = 20;
/// So often a thing can be missing in the answers until the daily look goes on without it.
const TRIES: u8 = 2;

#[derive(Default)]
pub struct Looks {
    /// It is asked now.
    runs: bool,
    /// How often each thing was asked about in vain since the last whole look. Those with an answer have all `TRIES`.
    asked: HashMap<String, u8>,
    /// What a list says of a newer version, by the thing. It is not kept, and is asked for anew when it is needed.
    wants: HashMap<String, Want>,
}

/// Whether a day has passed. A clock that was wrong once does not put it off for years.
fn due(looked: u64, now: u64) -> bool {
    looked > now || now - looked >= DAY
}

/// The next things to ask about, those of so many repositories as one go takes. Each day begins with another one, for GitHub
/// can want a pause before all had their turn.
fn next(packs: &[Pack], asked: &HashMap<String, u8>, now: u64) -> Vec<Pack> {
    let mut all: Vec<_> = packs.iter().filter(|p| asks(p)).collect();
    if !all.is_empty() {
        let first = (now / DAY) as usize % all.len();
        all.rotate_left(first);
    }
    let mut repos = HashSet::new();
    all.retain(|p| {
        let repo = p.from.repo.to_lowercase();
        let turn = asked.get(&p.id).is_none_or(|n| *n < TRIES) && (repos.len() < MOST || repos.contains(&repo));
        if turn {
            repos.insert(repo);
        }
        turn
    });
    all.into_iter().cloned().collect()
}

/// Not what is from this PC, and not what Luma switched off.
fn asks(pack: &Pack) -> bool {
    pack.via != Via::Pc && pack.off.is_empty()
}

/// Writes down what GitHub said of a thing. `pressed`: the person asks for it, so also a version that they did not want
/// before is offered.
fn heard(pack: &mut Pack, said: &Newest, pressed: bool) {
    pack.gone = said.gone;
    if let Some(repo) = said.want.as_ref().map(|w| &w.repo).filter(|repo| !repo.is_empty()) {
        pack.from.repo = repo.clone();
    }
    let other = !said.gone && !said.commit.is_empty() && said.commit != pack.commit;
    if pressed && other && pack.skipped == said.commit {
        pack.skipped.clear();
    }
    pack.newer = if other && pack.skipped != said.commit { said.commit.clone() } else { String::new() };
}

/// Writes down one answer of the daily look. `whom` are those that were asked about, each with the version it had: about
/// another one that came meanwhile it says nothing.
fn all_heard(record: &mut Record, whom: &[(String, String)], said: &[(String, Newest)]) {
    for (id, newest) in said {
        if let Some(pack) = record.packs.iter_mut().find(|p| whom.contains(&(p.id.clone(), p.commit.clone())) && p.id == *id) {
            heard(pack, newest, false);
        }
    }
}

/// What was said about one thing that the person asked for. It is only an error if nothing newer was known.
fn said_of(id: &str, said: Result<Vec<(String, Newest)>, Trouble>, known: bool) -> Result<Option<Newest>, Trouble> {
    let one = said.and_then(|said| said.into_iter().find(|(of, _)| of == id).map(|(_, newest)| newest).ok_or(Trouble::Ended));
    match one {
        Err(_) if known => Ok(None),
        one => one.map(Some),
    }
}

/// What has to be loaded for the version that is offered.
fn want(pack: &Pack, listed: Option<&Want>) -> Want {
    match listed.filter(|w| w.commit.as_ref() == Some(&pack.newer)) {
        Some(want) => Want { title: pack.title.clone(), ..want.clone() },
        None => Want { repo: pack.from.repo.clone(), path: Some(pack.from.path.clone()), skill: None, commit: Some(pack.newer.clone()), what: Some(pack.what), via: pack.via, entry: None, title: pack.title.clone() },
    }
}

/// What a list says of a plugin besides what it says itself.
fn named_in(rows: Vec<Row>, want: &Want) -> Option<serde_json::Value> {
    let of = |row: &Row| row.want.path == want.path && row.want.commit == want.commit;
    rows.into_iter().find(of).and_then(|row| row.want.entry)
}

impl Luma {
    /// Asks for newer versions of what was added. Runs when Yours is opened, and asks once a day at most. What goes wrong is
    /// not said, for nobody asked for it.
    pub fn market_look_newer(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let market = &mut self.parts.market;
        if market.view.looks.runs || !market.kept.now.packs.iter().any(asks) || !due(market.kept.now.looked, now()) {
            return;
        }
        market.view.looks.runs = true;
        cx.spawn(async move |this, cx| {
            while let Ok(Some((whom, said))) = this.update(cx, |this, cx| this.newer_asks(cx)) {
                let said = said.await;
                let Ok(true) = this.update(cx, |this, cx| this.newer_hears(&whom, said, cx)) else { break };
            }
            let _ = this.update(cx, |this, _| this.parts.market.view.looks.runs = false);
        })
        .detach();
    }

    /// Asks about the next ones, given with the version that each has. If none is left the look is done for a day, and only
    /// then: one evening without a connection would cost one.
    fn newer_asks(&mut self, cx: &mut Context<Self>) -> Option<(Vec<(String, String)>, Reply<Vec<(String, Newest)>>)> {
        let (market, now) = (&mut self.parts.market, now());
        let packs = next(&market.kept.now.packs, &market.view.looks.asked, now);
        if packs.is_empty() {
            market.view.looks.asked.clear();
            let _ = self.market_keep(|record| record.looked = now);
            return None;
        }
        Some((packs.iter().map(|p| (p.id.clone(), p.commit.clone())).collect(), self.market_newest(packs, cx)))
    }

    /// Whether it goes on after this answer.
    fn newer_hears(&mut self, whom: &[(String, String)], said: Result<Vec<(String, Newest)>, Trouble>, cx: &mut Context<Self>) -> bool {
        let Ok(said) = said else { return false };
        self.parts.market.view.looks.hears(whom, &said);
        cx.notify();
        self.market_keep(|record| all_heard(record, whom, &said)).is_ok()
    }

    /// Asks about one thing, whenever the person wants to know, and opens the window if there is something.
    pub(super) fn newer_look(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pack) = self.market_pack(&id).cloned() else { return };
        self.pack_busy(&id, "Looking for a newer version…", cx);
        let said = self.market_newest(vec![pack], cx);
        cx.spawn_in(window, async move |this, cx| {
            let said = said.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let here = this.pack_done(&id, "", cx);
                let missed = this.newer_heard_of(&id, said, cx);
                let Some(pack) = this.market_pack(&id) else { return };
                match missed {
                    Err(why) => drop(this.pack_done(&id, &why.words(), cx)),
                    // The page says it.
                    _ if pack.gone => {}
                    _ if pack.newer.is_empty() => this.say(NEWEST, window, cx),
                    // Nothing opens over what the person does elsewhere. The page has a button for it.
                    _ if here && !this.dialog_open => this.market_change(&id, window, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// Writes down what was said about one thing that the person asked for.
    pub(in crate::market) fn newer_heard_of(&mut self, id: &str, said: Result<Vec<(String, Newest)>, Trouble>, cx: &mut Context<Self>) -> Result<(), Trouble> {
        let known = self.market_pack(id).is_some_and(|p| !p.newer.is_empty());
        let Some(newest) = said_of(id, said, known)? else { return Ok(()) };
        self.parts.market.view.looks.keep(id, &newest);
        let kept = self.market_keep(|record| record.packs.iter_mut().filter(|p| p.id == id).for_each(|pack| heard(pack, &newest, true)));
        cx.notify();
        kept.map_err(Trouble::Other)
    }

    /// What has to be loaded for the version that is offered for it.
    pub(in crate::market) fn newer_want(&self, pack: &Pack) -> Want {
        want(pack, self.parts.market.view.looks.wants.get(&pack.id))
    }

    /// Loads one version of an added thing. A list can have `named` parts of a plugin that its own card does not, so what the
    /// list says is looked up first.
    pub(in crate::market) async fn newer_load(this: &WeakEntity<Self>, mut want: Want, named: bool, cx: &mut AsyncApp) -> Result<Load, Trouble> {
        let ended = |_| Trouble::Ended;
        if named && want.what == Some(What::Plugin) && want.entry.is_none() && want.via != Via::Pick {
            if want.via == Via::List {
                for list in ["work", "official"] {
                    let mut rows = this.update(cx, |this, cx| this.market_list(list, cx)).map_err(ended)?.await?.all;
                    rows.retain(|row| row.want.repo.eq_ignore_ascii_case(&want.repo));
                    want.entry = named_in(rows, &want).or(want.entry);
                }
            } else {
                // Its repository can have a list of its own, and that is only read for a repository as a whole.
                let all = Want { path: None, what: None, ..want.clone() };
                match this.update(cx, |this, cx| this.market_open(&all, cx)).map_err(ended)?.await {
                    Ok(Opened::One(load)) if want.path.as_ref() == Some(&load.from.path) => return Ok(*load),
                    Ok(Opened::Many(rows)) => want.entry = named_in(rows, &want),
                    Ok(_) | Err(Trouble::Gone | Trouble::No(_)) => {}
                    Err(why) => return Err(why),
                }
            }
        }
        match this.update(cx, |this, cx| this.market_open(&want, cx)).map_err(ended)?.await? {
            Opened::One(load) => Ok(*load),
            Opened::Many(_) => Err(Trouble::No("There are several things at its address now. Look for it under Find.".into())),
        }
    }
}

impl Looks {
    fn keep(&mut self, id: &str, newest: &Newest) {
        match &newest.want {
            Some(want) => drop(self.wants.insert(id.into(), want.clone())),
            None => drop(self.wants.remove(id)),
        }
    }

    /// Counts the ones that were asked about in vain, and those with an answer as done.
    fn hears(&mut self, whom: &[(String, String)], said: &[(String, Newest)]) {
        said.iter().for_each(|(id, newest)| self.keep(id, newest));
        for (id, _) in whom {
            let tries = self.asked.entry(id.clone()).or_default();
            *tries = if said.iter().any(|(of, _)| of == id) { TRIES } else { *tries + 1 };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DAY, Looks, all_heard, due, heard, named_in, next, said_of, want};
    use crate::market::{Maker, Newest, Pack, Record, Row, Source, Trouble, Via, Want, What};
    use serde_json::json;

    fn pack(id: &str) -> Pack {
        Pack { id: id.into(), from: Source { repo: format!("owner/{id}"), path: "skills/x".into() }, via: Via::Search, commit: "aaa".into(), title: "X".into(), ..Default::default() }
    }

    fn newest(commit: &str) -> Newest {
        Newest { commit: commit.into(), ..Default::default() }
    }

    fn after(mut pack: Pack, said: Newest, pressed: bool) -> Pack {
        heard(&mut pack, &said, pressed);
        pack
    }

    #[test]
    fn an_answer_is_written_into_the_thing() {
        // The one that is kept: whatever was offered before is not there any more, but the thing is.
        let old = Pack { newer: "bbb".into(), gone: true, ..pack("a") };
        assert_eq!(after(old.clone(), newest("aaa"), false), pack("a"));
        assert_eq!(after(old.clone(), newest("ccc"), false), Pack { newer: "ccc".into(), ..pack("a") });
        let gone = Newest { commit: "aaa".into(), gone: true, want: None };
        assert_eq!(after(Pack { newer: "bbb".into(), ..pack("a") }, gone, false), Pack { gone: true, ..pack("a") });
        assert_eq!(after(pack("a"), Newest::default(), false), pack("a"));
    }

    #[test]
    fn what_was_not_wanted_is_offered_only_when_asked_for() {
        let skipped = Pack { skipped: "bbb".into(), ..pack("a") };
        assert_eq!(after(skipped.clone(), newest("bbb"), false), skipped);
        assert_eq!(after(skipped.clone(), newest("bbb"), true), Pack { newer: "bbb".into(), ..pack("a") });
        // The next one is offered by itself.
        assert_eq!(after(skipped.clone(), newest("ccc"), false), Pack { newer: "ccc".into(), ..skipped });
    }

    #[test]
    fn a_new_name_of_the_repository_is_followed() {
        let said = |commit: &str| Newest { commit: commit.into(), gone: false, want: Some(Want { repo: "owner/new".into(), ..Default::default() }) };
        let moved = after(pack("a"), said("aaa"), false);
        assert_eq!((moved.from.repo.as_str(), moved.from.path.as_str(), moved.newer.as_str()), ("owner/new", "skills/x", ""));
        assert_eq!(after(pack("a"), said("bbb"), false).newer, "bbb");
    }

    fn ids(packs: &[Pack]) -> Vec<&str> {
        packs.iter().map(|p| p.id.as_str()).collect()
    }

    fn versions(packs: &[Pack]) -> Vec<(String, String)> {
        packs.iter().map(|p| (p.id.clone(), p.commit.clone())).collect()
    }

    /// One whole look, in which these things never get an answer: how often it asked, and whom each time.
    fn look(record: &mut Record, now: u64, never: &[&str]) -> Vec<Vec<String>> {
        let (mut looks, mut all) = (Looks::default(), vec![]);
        loop {
            let packs = next(&record.packs, &looks.asked, now);
            if packs.is_empty() {
                return all;
            }
            all.push(ids(&packs).into_iter().map(String::from).collect());
            let said: Vec<_> = packs.iter().filter(|p| !never.contains(&p.id.as_str())).map(|p| (p.id.clone(), newest("bbb"))).collect();
            looks.hears(&versions(&packs), &said);
            all_heard(record, &versions(&packs), &said);
        }
    }

    #[test]
    fn what_has_no_answer_does_not_hold_up_the_others() {
        let mut record = Record { packs: vec![pack("a"), pack("b"), Pack { via: Via::Pc, ..pack("c") }, Pack { off: "Why.".into(), ..pack("d") }], ..Default::default() };
        // Its answer is missing twice, and it stays as it was.
        record.packs[1].newer = "kept".into();
        assert_eq!(look(&mut record, 0, &["b"]), [vec!["a", "b"], vec!["b"]]);
        assert_eq!((record.packs[0].newer.as_str(), record.packs[1].newer.as_str()), ("bbb", "kept"));
        // What was switched off or removed since does not hold up the end either.
        let mut looks = Looks::default();
        looks.hears(&versions(&record.packs[..2]), &[("a".into(), newest("aaa"))]);
        assert_eq!(ids(&next(&record.packs, &looks.asked, 0)), ["b"]);
        record.packs[1].off = "Why.".into();
        assert!(next(&record.packs, &looks.asked, 0).is_empty());
    }

    #[test]
    fn more_than_twenty_repositories_have_their_turn_one_after_the_other() {
        let mut record = Record { packs: (0..45).map(|n| pack(&n.to_string())).collect(), ..Default::default() };
        // Those of one repository go together.
        record.packs[44].from.repo = "Owner/0".into();
        let asked = look(&mut record, 0, &["3"]);
        assert_eq!(asked.iter().map(Vec::len).collect::<Vec<_>>(), [21, 20, 5]);
        assert!(asked[0].contains(&"44".into()) && asked[1].contains(&"3".into()) && record.packs.iter().all(|p| p.newer == if p.id == "3" { "" } else { "bbb" }));
        // The next day begins elsewhere, so that a pause does not always meet the same ones.
        assert_eq!(next(&record.packs, &Default::default(), DAY)[0].id, "1");
    }

    #[test]
    fn an_answer_is_about_the_version_that_was_asked_about() {
        let mut record = Record { packs: vec![pack("a")], ..Default::default() };
        let whom = versions(&record.packs);
        // The old one was put back while GitHub was asked.
        record.packs[0].commit = "000".into();
        all_heard(&mut record, &whom, &[("a".into(), newest("aaa"))]);
        assert_eq!(record.packs[0].newer, "");
    }

    #[test]
    fn an_error_counts_only_if_nothing_newer_was_known() {
        let answer = || Ok(vec![("b".into(), newest("x")), ("a".into(), newest("bbb"))]);
        assert_eq!(said_of("a", answer(), false), Ok(Some(newest("bbb"))));
        assert_eq!((said_of("c", answer(), false), said_of("c", answer(), true)), (Err(Trouble::Ended), Ok(None)));
        assert_eq!((said_of("a", Err(Trouble::NoNode), false), said_of("a", Err(Trouble::NoNode), true)), (Err(Trouble::NoNode), Ok(None)));
    }

    #[test]
    fn what_a_list_names_goes_along_for_the_very_version() {
        let wants = |path: &str, commit: &str, entry| Want { repo: "o/r".into(), path: Some(path.into()), commit: Some(commit.into()), entry, ..Default::default() };
        let row = |path: &str| Row { title: String::new(), line: String::new(), name: String::new(), group: String::new(), what: What::Plugin, want: wants(path, "bbb", Some(json!({ "name": path }))), maker: Maker::Unknown };
        let rows = || vec![row("a"), row("b")];
        assert_eq!(named_in(rows(), &wants("b", "bbb", None)), Some(json!({ "name": "b" })));
        assert_eq!((named_in(rows(), &wants("b", "ccc", None)), named_in(rows(), &wants("c", "bbb", None))), (None, None));
    }

    #[test]
    fn once_a_day() {
        let now = 1_800_000_000;
        assert_eq!([due(0, now), due(now - DAY, now), due(now - DAY + 1, now), due(now, now), due(now + 9 * DAY, now)], [true, true, false, false, true]);
    }

    #[test]
    fn what_a_list_says_of_it_goes_along() {
        let offered = Pack { newer: "bbb".into(), what: What::Plugin, via: Via::List, ..pack("a") };
        let plain = want(&offered, None);
        assert_eq!((plain.repo.as_str(), plain.path.as_deref(), plain.commit.as_deref(), plain.what, plain.via, plain.entry.is_none()), ("owner/a", Some("skills/x"), Some("bbb"), Some(What::Plugin), Via::List, true));
        let listed = Want { commit: Some("bbb".into()), entry: Some(json!({ "name": "x" })), title: "Theirs".into(), ..plain.clone() };
        let got = want(&offered, Some(&listed));
        assert_eq!((got.entry.is_some(), got.title.as_str()), (true, "X"));
        // One of another version says nothing about this one.
        assert_eq!(want(&Pack { newer: "ccc".into(), ..offered }, Some(&listed)).entry, None);
    }
}
