//! What a swarm changed, on its page, on a phone, and before it starts.

use super::{Cost, MISSING, Note, PROGRAMS, Round, Work, damaged as damaged_files, reason, summary};
use crate::bringin::size;
use crate::chat::changes::{Away, file_line, files, lines, names, seal, sum, told_file, told_lines, unclear, wait};
use crate::chat::mild;
use crate::look::*;
use crate::omp;
use crate::phone::{Back, UNKNOWN};
use crate::settings::entry_more;
use crate::squad::Squad;
use crate::undo::{self, Change};
use crate::{Luma, hub};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::{Disableable as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};

/// How many files the page names by itself, and a phone gets.
const FIRST: usize = 6;
const AWAY: usize = 400;

/// What is said before a swarm starts in a folder that cannot be copied, or not all of it.
pub(super) fn warning(fits: Result<Vec<String>, String>) -> Option<String> {
    let why = match fits {
        Ok(apart) if apart.is_empty() => return None,
        Ok(apart) => return Some(format!("Changes in folders with their own Git cannot be undone here: {}. Open such a folder itself to change that.", names(apart.iter()))),
        Err(why) => reason(why),
    };
    let short = match &*why {
        undo::BIG => "This folder is too big for Luma to copy it first.",
        undo::FULL => "The disk is almost full, so Luma makes no copies now.",
        undo::FAR => "This folder is on another computer.",
        MISSING => "Luma needs Git to copy the folder first, and did not find it on this PC.",
        _ => return Some(why),
    };
    Some(format!("Changes here cannot be undone. {short}"))
}

/// How long putting back will work, in days.
fn days(work: &Work, now: u64) -> u64 {
    work.answers.iter().map(|a| a.until()).min().unwrap_or_default().saturating_sub(now).div_ceil(86_400)
}

/// "Undo works for 14 more days. The copies of this folder take 3 MB."
fn until(work: &Work, now: u64) -> String {
    let days = days(work, now);
    format!("Undo works for {days} more day{}. The copies of this folder take {}.", if days == 1 { "" } else { "s" }, size(work.size))
}

/// Why there is nothing to list, if nothing went wrong.
fn nothing(note: &Note, now: u64) -> String {
    if note.thrown {
        return "Its changes were discarded.".into();
    }
    if now.saturating_sub(note.seen) < undo::DAYS * 86_400_000 {
        return "No files were changed.".into();
    }
    format!("Copies are deleted after {} days, so what this swarm changed is not listed any more.", undo::DAYS)
}

/// What is not in the list, and why there may be none now.
fn gaps(work: &Work, note: &Note, away: bool, copy: bool) -> Vec<String> {
    let stuck = work.stuck.iter().filter(|(why, _)| *why != note.not).map(|(why, _)| {
        // Git's own words may name a folder of this PC.
        let why = if away { String::new() } else { format!(" {}.", why.trim_end_matches('.')) };
        format!("What changed is not known yet.{why} Luma tries again every minute.")
    });
    note.gaps(away, copy).into_iter().chain(stuck).collect()
}

/// Nothing is left of what it changed, and nothing was put back.
fn empty(work: &Work) -> bool {
    work.files.is_empty() && work.back == 0
}

/// Stands for exactly these files and what was put back of them.
fn key(work: &Work) -> String {
    let back = undo::put_back(&work.answers.iter().map(|a| &**a).collect::<Vec<_>>());
    seal(&seal("", &back), &work.files)
}

impl Luma {
    /// Has the person pick what goes from the copy into the folder. There is none while the page still looks at what
    /// changed, or if nothing did.
    pub fn apply_button(&self, s: &Squad, name: &'static str, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.parts.changed.works.get(&s.id).filter(|w| matches!(w.round, Round::Rest) && !w.files.is_empty())?;
        let (id, off) = (s.id.clone(), !s.over() || self.bring_waits(s.place(), &s.project).is_some());
        let press = cx.listener(move |this, _, window, cx| {
            if let Some(open) = this.open_changed(&id) {
                this.pick_bring(open, window, cx);
            }
        });
        Some(button(name, "Apply").primary().disabled(off).tooltip("Pick what goes into your folder").on_click(press).into_any_element())
    }

    /// Under the summary on a swarm's page.
    pub(super) fn changed_panel(&self, s: &Squad, cx: &mut Context<Self>) -> Option<AnyElement> {
        let gone = s.apart.as_ref().filter(|a| a.state == crate::apart::State::Over);
        let gone = gone.map(|_| small().max_w(px(780.)).text_size(px(12.)).child(format!("Its copy of the folder is gone. If you give this {} more to do, it works in your folder itself.", if s.alone.is_some() { "agent" } else { "swarm" })));
        let panel = self.changed_files(s, cx);
        (panel.is_some() || gone.is_some()).then(|| col().gap_1().children(panel).children(gone).into_any_element())
    }

    fn changed_files(&self, s: &Squad, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = &self.parts.changed;
        let (work, note) = (c.works.get(&s.id)?, c.notes.now.get(&s.id)?);
        match work.round {
            Round::Rest => {}
            Round::Closing => return Some(row().child(wait("Looking at what changed").py_0()).into_any_element()),
            Round::Without if !s.in_copy() && !note.not.is_empty() => return Some(small().max_w(px(780.)).child(note.not.clone()).into_any_element()),
            // The person talks on with an agent of a swarm that is over.
            Round::Copying | Round::Open(_) if !s.active() => return Some(small().child("An agent of this swarm is at work. What the swarm changed is listed here when that ends.").into_any_element()),
            _ => return None,
        }
        let gaps: Vec<_> = gaps(work, note, false, s.in_copy()).into_iter().map(|gap| small().text_size(px(12.)).child(omp::plain(&gap))).collect();
        let copy = s.in_copy();
        if empty(work) && !(copy && (note.more() || work.stuck.is_some())) {
            // With a plan that waits, no agent did anything yet.
            if s.shows_plan() && gaps.is_empty() {
                return None;
            }
            let none = gaps.is_empty().then(|| small().child(nothing(note, super::now())));
            return Some(col().max_w(px(780.)).gap_1().children(none).children(gaps).into_any_element());
        }
        let off = match copy {
            true if !s.over() => Some("The changes are in a copy of the folder. You can apply them once the swarm is done or stopped."),
            true => self.bring_waits(&note.folder, &s.project),
            false => self.at_work(&note.folder),
        };
        let undo = |again: bool, label: &'static str, cx: &mut Context<Self>| {
            let id = s.id.clone();
            let act = cx.listener(move |this, _, window, cx| if let Some(open) = this.open_changed(&id) { this.pick_undo(open, again, window, cx) });
            button(if again { "swarm-undo-that" } else { "swarm-undo" }, label).ghost().disabled(off.is_some()).on_click(act)
        };
        let all = &work.files;
        let head = (!all.is_empty()).then(|| {
            let id = s.id.clone();
            let explain = button("swarm-explain", "Explain").ghost().disabled(work.asking).tooltip("A new chat reads the changes and tells you in plain words").on_click(cx.listener(move |this, _, window, cx| this.explain_swarm(&id, window, cx)));
            let words = row().flex_1().min_w(px(180.)).gap_2().child(Icon::empty().path("icons/file-diff.svg").size(px(15.)).flex_none().text_color(rgb(DIM))).child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(summary(all))).child(lines(sum(all, |l| l.0), sum(all, |l| l.1)));
            row().flex_wrap().gap_x_2().gap_y_1().child(words).child(row().flex_none().mr(px(-9.)).when(copy, |d| d.gap_1().children(self.apply_button(s, "swarm-bring", cx))).when(!copy, |d| d.child(undo(false, "Undo", cx))).child(explain))
        });
        let first = &all[..all.len().min(FIRST)];
        let by = note.whose(s, first);
        let line = |(i, change): (usize, &Change)| {
            let id = s.id.clone();
            file_line(("swarm-file", i), change, &by).on_click(cx.listener(move |this, _, _, cx| this.show_changed(&id, Some(i), cx)))
        };
        let rows: Vec<_> = first.iter().enumerate().map(line).collect();
        let more = (all.len() > FIRST).then(|| {
            let id = s.id.clone();
            row().ml(px(-2.)).child(button("swarm-files", format!("Show all {}", all.len())).ghost().on_click(cx.listener(move |this, _, _, cx| this.show_changed(&id, None, cx))))
        });
        let list = (!all.is_empty()).then(|| col().mx(px(-6.)).children(rows).children(more));
        let back = (!copy && work.back > 0).then(|| row().flex_wrap().gap_x_2().child(small().child(format!("{} put back", files(work.back)))).child(undo(true, "Undo that", cx)));
        let foot = if copy {
            let (id, place) = (s.id.clone(), note.folder.clone());
            let show = button("show-copy", "Show in Explorer").ghost().on_click(move |_, _, cx| cx.open_with_system(std::path::Path::new(&place)));
            let discard = button("swarm-discard", if all.is_empty() { "Delete the copy" } else { "Discard" }).ghost().disabled(off.is_some()).on_click(cx.listener(move |this, _, _, cx| this.ask_discard(&id, cx)));
            let words = if all.is_empty() { "The copy of your folder is still there." } else { "These changes are in a copy. Your folder does not have them yet." };
            row().flex_wrap().gap_x_2().child(small().flex_1().min_w(px(180.)).child(words)).child(row().flex_none().mr(px(-9.)).child(discard).child(show)).into_any_element()
        } else {
            small().text_size(px(12.)).text_color(rgb(DIM)).child(until(work, super::now() / 1000)).into_any_element()
        };
        Some(panel().max_w(px(780.)).p(px(14.)).gap_2().children(head).children(list).children(back).children(off.map(|why| small().child(why))).children(gaps).child(foot).into_any_element())
    }

    /// Opens the list of all files, or the lines of one.
    fn show_changed(&mut self, id: &str, file: Option<usize>, cx: &mut Context<Self>) {
        let Some(open) = self.open_changed(id) else { return };
        self.list_changes(open, cx);
        if let Some(at) = file {
            self.show_file(at, cx);
        }
    }

    /// Over the form that starts a swarm.
    pub(super) fn changed_warning(&self, _: &mut Context<Self>) -> Option<AnyElement> {
        let (folder, _, why) = self.parts.changed.fits.as_ref()?;
        let why = why.as_ref().filter(|_| self.saved.project.as_ref() == Some(folder))?;
        Some(small().text_color(rgb(WAIT)).child(omp::plain(why)).into_any_element())
    }

    /// What Luma and its chats keep on this PC, and how much that takes, in Settings.
    pub(super) fn changed_cost(&self, _: &mut Context<Self>) -> Option<AnyElement> {
        let Cost { copies, history, damaged, talks, programs } = self.parts.changed.cost?;
        let more = format!("Luma copies a folder before a chat or a swarm changes files in it. A copy is deleted after {0} days, or sooner when they take more than 2 GB together, except those of a folder with a new one that day. What a swarm changed stays as long as the swarm is in the list, at most {0} days. \"Clear history\" on the Swarm page deletes that sooner.", undo::DAYS);
        let show = button("show-programs", "Show in Explorer").outline().on_click(|_, _, cx| {
            let agent = hub::agent();
            if let Some(folder) = PROGRAMS.iter().map(|name| agent.join(name)).find(|folder| folder.is_dir()) {
                cx.reveal_path(&folder);
            }
        });
        let aside = button("show-damaged", "Show in Explorer").outline().on_click(|_, _, cx| {
            if let Some(file) = damaged_files(&hub::home()).into_iter().min() {
                cx.reveal_path(&file);
            }
        });
        let all = col()
            .child(entry_more("Copies for Undo", format!("So you can take back what a model changed. Kept for up to {} days.", undo::DAYS), more, small().child(size(copies))))
            .children((history > 0).then(|| entry_more("History", "All messages, refusals and findings.", "\"Forget\" under Messages in the Vault makes room for new ones, and \"Forget all\" makes the file smaller.", small().child(size(history)))))
            .children((damaged > 0).then(|| entry_more("Damaged history", "Your messages as they were before Luma mended the file.", "It can still have words that you deleted since then. Delete it when you miss nothing.", row().gap_3().child(aside).child(small().child(size(damaged))))))
            .children((talks > 0).then(|| entry_more("Conversations", "What chats and agents said, with all tool results.", "OMP in a terminal uses them too.", small().child(size(talks)))))
            .children((programs > 0).then(|| entry_more("Programs taken apart", "A copy and a database of each one.", "They stay until you delete them.", row().gap_3().child(show).child(small().child(size(programs))))));
        Some(all.into_any_element())
    }

    pub(super) fn told_changed(&self, id: &str) -> Value {
        let c = &self.parts.changed;
        let Some(s) = self.board.find(id) else { return json!({ "gone": true }) };
        let (Some(work), Some(note)) = (c.works.get(id), c.notes.now.get(id)) else {
            return json!({ "id": id, "none": "Luma has no copies from before this swarm, so it cannot tell what changed." });
        };
        let copy = s.in_copy();
        let wait = match work.round {
            Round::Rest => None,
            Round::Closing | Round::Reading => Some("Looking at what changed…"),
            Round::Without => Some("The swarm is still at work."),
            Round::Copying | Round::Open(_) => Some("The swarm is still at work. What it changed is listed when it ends."),
        };
        let gaps: Vec<String> = gaps(work, note, true, s.in_copy()).iter().map(|gap| mild(&omp::plain(gap))).collect();
        if let Some(wait) = wait {
            return json!({ "id": id, "none": wait, "gaps": gaps });
        }
        if empty(work) && !(copy && (note.more() || work.stuck.is_some())) {
            let none = if gaps.is_empty() { nothing(note, super::now()) } else { String::new() };
            return json!({ "id": id, "none": none, "gaps": gaps });
        }
        let all = &work.files;
        let by = note.whose(s, &all[..all.len().min(AWAY)]);
        let told = |c: &Change| {
            let mut told = told_file(c, false);
            told["by"] = by.get(&c.path).map(|who| omp::plain(&who.text)).into();
            told
        };
        json!({
            "id": id, "key": key(work), "sum": summary(all), "n": all.len(), "files": all.iter().take(AWAY).map(told).collect::<Vec<_>>(),
            "copy": copy, "back": if copy { 0 } else { work.back }, "unclear": unclear(&by), "off": match copy {
                true if !s.over() => Some("The changes are in a copy of the folder. You can apply them once the swarm is done or stopped."),
                true => self.bring_waits(&note.folder, &s.project),
                false => self.at_work(&note.folder),
            },
            "gaps": gaps, "until": if copy { "These changes are in a copy. The folder does not have them yet.".into() } else { until(work, super::now() / 1000) },
        })
    }

    pub(super) fn changed_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let word = |key: &str| with[key].as_str().unwrap_or_default().to_string();
        let id = word("id");
        let c = &self.parts.changed;
        let (Some(s), Some(work), Some(note)) = (self.board.find(&id), c.works.get(&id), c.notes.now.get(&id)) else { return back.no("This swarm is no longer in the list.") };
        // Only about what it showed.
        if !matches!(work.round, Round::Rest) || key(work) != word("key") {
            return back.no("These changes are not the latest. Go back and open them again.");
        }
        let folder = note.folder.clone();
        match what {
            "diff" => {
                let path = word("path");
                let Some(change) = work.files.iter().find(|c| omp::plain(&c.path) == path).cloned() else { return back.no("This file is not in the list.") };
                cx.background_spawn(async move { back.give(Ok(told_lines(&folder, &change))) }).detach();
            }
            "bring" if s.in_copy() && s.over() => {
                let (into, changes) = (s.project.clone(), work.files.clone());
                self.bring_away(id, folder, into, changes, back, window, cx);
            }
            "discard" => back.done(self.discard(&id, window, cx)),
            "undo" if !s.in_copy() => {
                let again = with["again"] == true;
                let answers = work.answers();
                let (changes, by) = if again { (undo::put_back(&answers.iter().collect::<Vec<_>>()), Default::default()) } else { (work.files.clone(), note.whose(s, &work.files)) };
                self.put_back_away(Away { folder, answers, again, changes, by }, back, cx, move |this, answers, cx| this.swarm_put_back(&id, answers, cx));
            }
            _ => back.no(UNKNOWN),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Found;
    use super::{Note, Work, days, gaps, key, nothing, until, warning};
    use crate::undo::{self, Answer, Change};
    use std::time::Instant;

    #[test]
    fn a_folder_without_copies_is_named_before_the_start() {
        let said = |why: &str| warning(Err(why.into())).unwrap();
        assert_eq!(said(undo::BIG), "Changes here cannot be undone. This folder is too big for Luma to copy it first.");
        assert_eq!(said("Something else."), "Something else.");
        // Without Git there is no copy either, and that must not go unsaid.
        assert!(said("").starts_with("Changes here cannot be undone. Luma needs Git"));
        assert!(warning(Ok(vec![])).is_none() && warning(Ok(vec!["lib".into()])).is_some_and(|text| text.contains("undone here: lib.")));
    }

    #[test]
    fn a_swarm_whose_copies_are_gone_is_not_said_to_have_changed_nothing() {
        let note = Note { seen: 1000, ..Default::default() };
        assert_eq!(nothing(&note, 2000), "No files were changed.");
        assert!(nothing(&note, 1000 + undo::DAYS * 86_400_000).contains("deleted after 14 days"));
    }

    #[test]
    fn a_comparison_that_failed_is_told_and_only_once() {
        let mut note = Note::default();
        let work = Work { stuck: Some(("The folder is away".into(), Instant::now())), ..Default::default() };
        assert_eq!(gaps(&work, &note, false, false), ["What changed is not known yet. The folder is away. Luma tries again every minute."]);
        assert_eq!(gaps(&work, &note, true, false), ["What changed is not known yet. Luma tries again every minute."]);
        note.not = "The folder is away".into();
        assert_eq!(gaps(&work, &note, false, false), ["The folder is away"]);
    }

    #[test]
    fn how_long_undo_works_is_said() {
        let mut work = Work::default();
        let mut answer = Answer::default();
        answer.files = vec![Change { path: "a".into(), old: "1".into(), new: "2".into(), ..Default::default() }];
        work.found(Found { files: answer.files.clone(), answers: vec![answer.clone()], size: 3_400_000 });
        assert_eq!((days(&work, 0), days(&work, 86_400 / 2), days(&work, undo::DAYS * 86_400)), (14, 14, 0));
        assert_eq!(until(&work, 13 * 86_400), "Undo works for 1 more day. The copies of this folder take 3 MB.");
        // A phone can only ask for something about what it showed.
        let before = key(&work);
        answer.back = answer.files.clone();
        work.set(vec![answer], vec![]);
        assert!(key(&work) != before && work.back == 1);
    }
}
