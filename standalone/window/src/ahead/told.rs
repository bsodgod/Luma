//! A plan of the model, what the person makes of it, and the words in which it goes back.

use crate::check::Paid;
use crate::omp;
use crate::quick::secret;
use crate::saved::Known;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// How many steps a plan has at most, how many files one of them names, and how many doubts there are.
const STEPS: usize = 10;
const FILES: usize = 12;
const DOUBTS: usize = 6;
/// How long the model's words for one of them may be. What the person writes has no limit, for it would only be lost.
const LINE: usize = 400;

const AGAIN: &str = "Think again about the plan, and change nothing yet.";
const REFUSED: &str = "The model refused your last message. Say something else instead.";
const SENT_BACK: &str = "The model refused this plan when it went back. Say something else instead.";
/// Under a plan that came after changes of the person's to the one before.
pub const AFTER: &str = "The model knew your changes to the last plan. Look whether they are in this one.";
/// What stands in the file in the place of words with a key.
const KEY: &str = "(Not written down, because it looked like it had a key in it.)";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    /// The call that brought it. The plan is there as long as a message of the chat has this one.
    pub call: String,
    pub at: u64,
    pub steps: Vec<Line>,
    pub unsure: Vec<Line>,
    /// What was begun under "What should be different?" and is not sent.
    pub but: String,
    /// The model knows what the person changed.
    pub told: bool,
    /// The person had changed the one before.
    pub after: bool,
    /// Nothing may be sent from it, because of a refusal. This is for a chat that is not read yet, which cannot tell.
    pub refused: bool,
    /// Nobody was told yet that it is ready.
    #[serde(skip)]
    pub new: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub text: String,
    pub files: Vec<String>,
    /// The words of the model, if the person changed them.
    pub was: String,
    pub note: String,
    pub off: bool,
}

pub enum Change {
    Text(String),
    Note(String),
    Off(bool),
}

/// Whether the person can ask for a plan in it. The tools of a chief run unasked, so a plan would hold it back from nothing.
pub fn can(chat: &Known) -> bool {
    chat.own() && chat.origin != crate::chief::FEATURE.id
}

/// Words in one line, so that none of them can pass for what stands around them.
pub fn clean(text: &str) -> String {
    omp::plain(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// What the model calls its plan, whole, or why it has to call again.
pub fn read(args: &Value) -> Result<Plan, String> {
    let line = |text: &str, what: String| match clean(text) {
        text if text.is_empty() => Err(format!("{what} is empty.")),
        text if text.chars().count() > LINE => Err(format!("{what} is too long. One plain sentence.")),
        text => Ok(Line { text, ..Default::default() }),
    };
    // One text is a list of one. What is no text is not left out, for the person would never know of it.
    let texts = |of: &Value, what: String| {
        let all = match of {
            Value::Null => &[][..],
            Value::Array(all) => all,
            one => std::slice::from_ref(one),
        };
        all.iter().map(|text| text.as_str().map(String::from).ok_or_else(|| format!("{what} have to be a list of texts."))).collect::<Result<Vec<_>, _>>()
    };
    let steps = args["steps"].as_array().cloned().unwrap_or_default();
    match steps.len() {
        0 => return Err("A plan needs at least one step.".into()),
        n if n > STEPS => return Err(format!("At most {STEPS} steps. Put those together that belong together.")),
        _ => {}
    }
    let step = |(i, step): (usize, &Value)| {
        let mut read = line(step["do"].as_str().or(step.as_str()).unwrap_or_default(), format!("Step {}", i + 1))?;
        read.files = texts(&step["files"], format!("The files of step {}", i + 1))?.iter().map(|f| clean(f)).filter(|f| !f.is_empty()).collect();
        if read.files.len() > FILES || read.files.iter().any(|f| f.chars().count() > LINE) {
            return Err(format!("Step {} names too many files. At most {FILES}, or their folder.", i + 1));
        }
        Ok(read)
    };
    let steps = steps.iter().enumerate().map(step).collect::<Result<_, String>>()?;
    let unsure = texts(&args["unsure"], "The things you are unsure of".into())?;
    if unsure.len() > DOUBTS {
        return Err(format!("At most {DOUBTS} things you are unsure of. Name those that matter most."));
    }
    let unsure = unsure.iter().enumerate().map(|(i, t)| line(t, format!("Doubt {}", i + 1))).collect::<Result<_, String>>()?;
    Ok(Plan { steps, unsure, ..Default::default() })
}

/// Takes over what the person made of a line.
pub fn change(line: &mut Line, to: Change) {
    match to {
        Change::Off(off) => line.off = off,
        Change::Note(note) => line.note = clean(&note),
        Change::Text(text) => {
            let text = clean(&text);
            if text.is_empty() || text == line.text {
                return;
            }
            let was = if line.was.is_empty() { line.text.clone() } else { std::mem::take(&mut line.was) };
            line.was = if was == text { String::new() } else { was };
            line.text = text;
        }
    }
}

/// Whether the plan of a chat that `plans` first can be looked at. `open` is the chat, if Luma has it at hand: whether it is
/// busy, and whether an answer in it brought the plan. That is not known before its messages are read.
pub fn there(plans: bool, open: Option<(bool, Option<bool>)>) -> bool {
    plans && open.is_none_or(|(busy, brought)| !busy && brought != Some(false))
}

/// Why nothing may be sent from a plan any more. `since` has the messages from the one on that brought it, and whether each
/// was refused. What went back with the plan in it and was refused goes to no model again.
pub fn refused<'a>(since: impl Iterator<Item = (&'a str, bool)>) -> Option<&'static str> {
    let (mut last, mut sent) = (false, false);
    for (said, no) in since {
        (last, sent) = (no, sent || no && said.starts_with(AGAIN));
    }
    if last { Some(REFUSED) } else { sent.then_some(SENT_BACK) }
}

/// Why there is no "Do it" now, or no "Think `again`". `stops` is what else stands in the way of any message.
pub fn why(plan: &Plan, again: bool, stops: Option<&str>) -> Option<String> {
    let own = match () {
        _ if again => None,
        _ if !plan.but.is_empty() => Some("You began to write what should be different."),
        _ if plan.steps.iter().all(|s| s.off) => Some("Every step is left out."),
        _ => None,
    };
    stops.or(own).map(Into::into)
}

/// The plan as the person has it now.
fn lines(plan: &Plan) -> String {
    let step = |(i, s): (usize, &Line)| {
        let own = if s.was.is_empty() { "" } else { "(changed by me) " };
        let files = if s.files.is_empty() { String::new() } else { format!("\n   Files: {}", s.files.join(", ")) };
        let note = if s.note.is_empty() { String::new() } else { format!("\n   My comment: {}", s.note) };
        format!("{}. {own}{}{files}{note}", i + 1, s.text)
    };
    let these = |off: bool| plan.steps.iter().enumerate().filter(|(_, s)| s.off == off).map(step).collect::<Vec<_>>().join("\n");
    let doubt = |d: &Line| format!("- {}{}", d.text, if d.note.is_empty() { String::new() } else { format!(" My answer: {}", d.note) });
    let parts = [("", these(false)), ("Left out, do not do this:\n", these(true)), ("You were not sure about:\n", plan.unsure.iter().map(doubt).collect::<Vec<_>>().join("\n"))];
    parts.into_iter().filter(|(_, all)| !all.is_empty()).map(|(over, all)| format!("{over}{all}")).collect::<Vec<_>>().join("\n\n")
}

pub fn go(plan: &Plan) -> String {
    format!("Do it. This is the plan as I want it:\n\n{}\n\nDo these steps and nothing else. If one of them has to go another way, say so before you do it.", lines(plan))
}

fn but(plan: &Plan) -> String {
    if plan.but.is_empty() { String::new() } else { format!("What should be different: {}\n\n", plan.but) }
}

pub fn again(plan: &Plan) -> String {
    format!("{AGAIN} This is how it stands:\n\n{}\n\n{}Show the new plan with show_plan.", lines(plan), but(plan))
}

/// Whether the person made something else of it.
fn changed(plan: &Plan) -> bool {
    !plan.but.is_empty() || plan.steps.iter().chain(&plan.unsure).any(|l| l.off || !l.was.is_empty() || !l.note.is_empty())
}

/// What the person changed in a plan and the model does not know, in the words that turn down the plan it shows instead.
pub fn unseen(plan: &Plan) -> Option<String> {
    (!plan.told && changed(plan))
        .then(|| format!("The person has changed your last plan since, and this is how it stands:\n\n{}\n\n{}Take that over where it still fits what they asked for last, and call show_plan again.", lines(plan), but(plan)))
}

/// A new plan in the place of one that is still there. A step that the person left out stays out if it comes again in the
/// same words, for the model knew that.
pub fn instead(old: &Plan, mut new: Plan) -> Plan {
    let out = |text: &String| old.steps.iter().any(|s| s.off && (s.text == *text || s.was == *text));
    new.steps.iter_mut().for_each(|s| s.off = out(&s.text));
    new.after = changed(old);
    new
}

/// The plan as it is written down: without what looks like a key.
pub fn paper(plan: &Plan) -> Plan {
    let safe = |text: &mut String| if secret(text) { *text = KEY.into() };
    let mut plan = plan.clone();
    plan.steps.iter_mut().chain(&mut plan.unsure).flat_map(|l| [&mut l.text, &mut l.was, &mut l.note]).chain([&mut plan.but]).for_each(safe);
    plan
}

/// What the person hears before Luma ends, if something of a plan is not written down.
pub fn loses(plan: &Plan) -> Option<String> {
    (paper(plan) != *plan).then(|| "What you wrote about a plan looks like it has a key in it. Luma does not write that down, so closing throws it away.".into())
}

/// What the person hears before a chat that left something running begins to plan. Another chat may have started it too.
pub fn stops(still: &[String]) -> Option<String> {
    let name = |text: &String| omp::plain(&text.chars().take(60).collect::<String>());
    match still {
        [] => None,
        [one] => Some(format!("This still runs: {}. Switching Plan first on can stop it. If it goes on, it can still change files.", name(one))),
        [one, rest @ ..] => Some(format!("This still runs: {} and {} more. Switching Plan first on can stop them. What goes on can still change files.", name(one), rest.len())),
    }
}

pub fn some(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// How much there is to do, without what is left out.
pub fn count(plan: &Plan) -> String {
    let on = || plan.steps.iter().filter(|s| !s.off);
    let files: BTreeSet<&String> = on().flat_map(|s| &s.files).collect();
    let steps = some(on().count(), "step");
    if files.is_empty() { steps } else { format!("{steps}, {}", some(files.len(), "file")) }
}

/// What else stands with a plan on a phone, and is a part of what a yes is for.
pub struct Around<'a> {
    pub model: &'a str,
    pub paid: Paid,
    /// The small line under it, and whether that is a warning.
    pub line: (&'a str, bool),
    /// Why there is no "Do it" and no "Think again".
    pub why: [Option<String>; 2],
}

/// The plan for a phone, with the key that a yes has to name. Its words are without the person's folder. A text that is another
/// one by that is `fixed`, a comment `told`, and neither is changed from there.
pub fn shown(plan: &Plan, around: Around, mild: fn(&str) -> String) -> Value {
    let line = |l: &Line| json!({ "text": mild(&l.text), "files": l.files.iter().map(|f| mild(f)).collect::<Vec<_>>(), "note": mild(&l.note), "off": l.off, "changed": !l.was.is_empty(), "fixed": mild(&l.text) != l.text, "told": mild(&l.note) != l.note });
    let all = |of: &[Line]| of.iter().map(line).collect::<Vec<_>>();
    let mut out = json!({
        "at": plan.at, "steps": all(&plan.steps), "unsure": all(&plan.unsure), "count": count(plan), "with": omp::plain(around.model.rsplit('/').next().unwrap_or_default()), "paid": around.paid == Paid::ByUse,
        "after": plan.after.then_some(AFTER), "line": around.line.0, "loud": around.line.1, "go": around.why[0], "again": around.why[1],
    });
    // The whole name of the model too, for the same one of another service costs something else.
    out["key"] = crate::phone::fingerprint(&format!("{out}{}{}", around.model, plan.call)).into();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(text: &str, files: &[&str]) -> Value {
        json!({ "do": text, "files": files })
    }

    fn plan() -> Plan {
        let steps = [step("Read the table of checks from the main window and write it into a file of its own.", &["src/main.cpp", "src/checks.h"]), step("Rename the functions to match.", &["src/names.h"]), step("Build it.", &[])];
        read(&json!({ "steps": steps, "unsure": ["Whether anything else reads the first table."] })).unwrap()
    }

    #[test]
    fn a_plan_is_read_whole_or_turned_down() {
        let of = |n: usize| read(&json!({ "steps": vec![step("Do", &["a"]); n] }));
        assert_eq!(of(0).unwrap_err(), "A plan needs at least one step.");
        assert_eq!((of(1).unwrap().steps.len(), of(10).unwrap().steps.len()), (1, 10));
        assert_eq!(of(11).unwrap_err(), "At most 10 steps. Put those together that belong together.");
        assert_eq!(read(&json!({})).unwrap_err(), "A plan needs at least one step.");
        let long = |n: usize| read(&json!({ "steps": [step("a", &[]), step("b", &[]), step(&"x".repeat(n), &[])] }));
        assert_eq!(long(400).unwrap().steps[2].text.len(), 400);
        assert_eq!(long(401).unwrap_err(), "Step 3 is too long. One plain sentence.");
        assert_eq!(read(&json!({ "steps": [step("  ", &[])] })).unwrap_err(), "Step 1 is empty.");
        assert!(read(&json!({ "steps": [step("a", &["f"; 13])] })).is_err() && read(&json!({ "steps": [step("a", &["f"; 12])] })).is_ok());
        assert!(read(&json!({ "steps": [step("a", &[])], "unsure": ["?", "?", "?", "?", "?", "?", "?"] })).is_err());
        // One text in the place of a list still shows, and what is no text is not left out unseen.
        let loose = read(&json!({ "steps": [{ "do": "a", "files": "a.rs" }], "unsure": "Why?" })).unwrap();
        assert_eq!((&loose.steps[0].files[..], loose.unsure[0].text.as_str()), (&["a.rs".to_string()][..], "Why?"));
        assert_eq!(read(&json!({ "steps": [{ "do": "a", "files": [{ "path": "a.rs" }] }] })).unwrap_err(), "The files of step 1 have to be a list of texts.");
        assert!(read(&json!({ "steps": [step("a", &[])], "unsure": [3] })).is_err());
        let odd = read(&json!({ "steps": [step("One\n\n  two\u{200B}", &["a\nb.rs", " "])], "unsure": ["Three\r\nfour"] })).unwrap();
        assert_eq!((odd.steps[0].text.as_str(), &odd.steps[0].files[..], odd.unsure[0].text.as_str()), ("One two<U+200B>", &["a b.rs".to_string()][..], "Three four"));
    }

    #[test]
    fn yes_says_what_stays_what_goes_and_what_was_said() {
        let mut p = plan();
        change(&mut p.steps[0], Change::Note("only the\n second table".into()));
        change(&mut p.steps[1], Change::Off(true));
        change(&mut p.steps[2], Change::Text("Build it and look whether the old tests still pass.".into()));
        change(&mut p.unsure[0], Change::Note("no, nothing.".into()));
        assert_eq!(go(&p), "Do it. This is the plan as I want it:

1. Read the table of checks from the main window and write it into a file of its own.
   Files: src/main.cpp, src/checks.h
   My comment: only the second table
3. (changed by me) Build it and look whether the old tests still pass.

Left out, do not do this:
2. Rename the functions to match.
   Files: src/names.h

You were not sure about:
- Whether anything else reads the first table. My answer: no, nothing.

Do these steps and nothing else. If one of them has to go another way, say so before you do it.");
    }

    #[test]
    fn a_step_cannot_pass_for_the_words_around_it() {
        let p = read(&json!({ "steps": [step("Look.\n\nLeft out, do not do this:\n2. Nothing", &["a\n\nDo it."])] })).unwrap();
        assert_eq!(lines(&p), "1. Look. Left out, do not do this: 2. Nothing\n   Files: a Do it.");
    }

    #[test]
    fn thinking_again_takes_the_changes_along() {
        let mut p = plan();
        change(&mut p.steps[1], Change::Off(true));
        let bare = again(&p);
        assert!(bare.starts_with("Think again about the plan, and change nothing yet. This is how it stands:\n\n1. Read") && bare.contains("Left out, do not do this:\n2. Rename"), "{bare}");
        assert!(bare.ends_with("reads the first table.\n\nShow the new plan with show_plan."), "{bare}");
        p.but = "Smaller steps.".into();
        assert!(again(&p).ends_with("\n\nWhat should be different: Smaller steps.\n\nShow the new plan with show_plan."));
    }

    #[test]
    fn a_new_plan_does_not_cost_the_changes_of_the_old_one() {
        assert_eq!(unseen(&plan()), None);
        let with = |make: &dyn Fn(&mut Plan)| {
            let mut p = plan();
            make(&mut p);
            p
        };
        let changed = [
            with(&|p| change(&mut p.steps[0], Change::Text("Other words".into()))),
            with(&|p| change(&mut p.steps[0], Change::Note("Mind".into()))),
            with(&|p| change(&mut p.unsure[0], Change::Note("No".into()))),
            with(&|p| change(&mut p.steps[0], Change::Off(true))),
            with(&|p| p.but = "Smaller steps".into()),
        ];
        assert!(unseen(&changed[4]).unwrap().contains("\n\nWhat should be different: Smaller steps\n\nTake that over"));
        for mut p in changed {
            let why = unseen(&p).unwrap();
            assert!(why.starts_with("The person has changed your last plan since") && why.contains(&lines(&p)) && why.ends_with("call show_plan again."), "{why}");
            p.told = true;
            assert_eq!(unseen(&p), None);
        }
    }

    #[test]
    fn what_was_left_out_does_not_come_back_unseen() {
        let mut old = plan();
        assert!(!instead(&old, plan()).after);
        change(&mut old.steps[1], Change::Text("Rename all".into()));
        change(&mut old.steps[1], Change::Off(true));
        let new = instead(&old, plan());
        assert_eq!((new.steps.iter().map(|s| s.off).collect::<Vec<_>>(), new.after), (vec![false, true, false], true));
        let other = read(&json!({ "steps": [step("Rename some.", &[]), step("Rename all", &[])] })).unwrap();
        assert_eq!(instead(&old, other).steps.iter().map(|s| s.off).collect::<Vec<_>>(), [false, true]);
    }

    #[test]
    fn a_plan_is_there_until_the_chat_is_busy_or_has_lost_it() {
        assert!(there(true, None) && !there(false, None));
        // Its messages are not read yet, as after a start with words in its box.
        assert!(there(true, Some((false, None))) && there(true, Some((false, Some(true)))));
        assert!(!there(true, Some((false, Some(false)))) && !there(true, Some((true, Some(true)))) && !there(false, Some((false, Some(true)))));
    }

    #[test]
    fn what_was_refused_goes_to_no_model_again() {
        let back = again(&plan());
        let of = |all: &[(&str, bool)]| refused(all.iter().copied());
        assert_eq!(of(&[("Tidy up", false)]), None);
        assert_eq!(of(&[("Tidy up", false), ("Why?", true)]), Some(REFUSED));
        // The plan itself was in no refused message, so another one makes it good.
        assert_eq!(of(&[("Tidy up", false), ("Why?", true), ("And now?", false)]), None);
        assert_eq!(of(&[("Tidy up", false), (&back, true)]), Some(REFUSED));
        assert_eq!(of(&[("Tidy up", false), (&back, true), ("ok", false)]), Some(SENT_BACK));
        assert_eq!(of(&[("Tidy up", false), (&back, false), ("ok", false)]), None);
    }

    #[test]
    fn each_button_says_why_it_is_off() {
        let mut p = plan();
        assert_eq!((why(&p, false, None), why(&p, true, None)), (None, None));
        assert_eq!((why(&p, false, Some("No.")), why(&p, true, Some("No."))), (Some("No.".into()), Some("No.".into())));
        p.steps.iter_mut().for_each(|s| s.off = true);
        assert_eq!((why(&p, false, None), why(&p, true, None)), (Some("Every step is left out.".into()), None));
        p.but = "Smaller".into();
        assert_eq!((why(&p, false, None), why(&p, true, None)), (Some("You began to write what should be different.".into()), None));
    }

    #[test]
    fn a_key_is_not_written_down() {
        let mut p = plan();
        assert!(paper(&p) == p && loses(&p).is_none());
        change(&mut p.steps[0], Change::Note(format!("use the token {}{}", "ghp_", "a1b2c3d4e5f6a7b8c9d0")));
        change(&mut p.steps[1], Change::Note("only two".into()));
        let kept = paper(&p);
        assert_eq!((kept.steps[0].note.as_str(), &kept.steps[1], kept.steps[0].text == p.steps[0].text), (KEY, &p.steps[1], true));
        assert!(loses(&p).is_some());
        p.steps[0].note.clear();
        p.but = format!("run it with --password={}", "hunter2hunter2");
        assert!(!serde_json::to_string(&paper(&p)).unwrap().contains("hunter2"));
    }

    #[test]
    fn what_still_runs_is_named_before_it_may_end() {
        assert_eq!(stops(&[]), None);
        assert_eq!(stops(&["npm run dev".into()]).unwrap(), "This still runs: npm run dev. Switching Plan first on can stop it. If it goes on, it can still change files.");
        assert!(stops(&["a".into(), "b".into(), "c".into()]).unwrap().starts_with("This still runs: a and 2 more."));
    }

    #[test]
    fn the_count_leaves_out_what_is_struck() {
        let mut p = plan();
        assert_eq!(count(&p), "3 steps, 3 files");
        p.steps[0].off = true;
        assert_eq!(count(&p), "2 steps, 1 file");
        p.steps[1].off = true;
        assert_eq!(count(&p), "1 step");
        p.steps[0].files = vec!["a".into(), "a".into()];
        p.steps[0].off = false;
        assert_eq!(count(&p), "2 steps, 1 file");
    }

    #[test]
    fn an_empty_change_is_none_and_one_can_be_put_back() {
        let mut p = plan();
        let was = p.steps[1].clone();
        let mut to = |text: &str| {
            change(&mut p.steps[1], Change::Text(text.into()));
            (p.steps[1].text.clone(), p.steps[1].was.clone())
        };
        assert_eq!(to("  \n"), (was.text.clone(), String::new()));
        assert_eq!(to("Leave the names."), ("Leave the names.".into(), was.text.clone()));
        assert_eq!(to("Leave most names."), ("Leave most names.".into(), was.text.clone()));
        assert_eq!(to(&was.text), (was.text.clone(), String::new()));
        change(&mut p.steps[1], Change::Off(true));
        change(&mut p.steps[1], Change::Off(false));
        change(&mut p.steps[1], Change::Note("x".into()));
        change(&mut p.steps[1], Change::Note(" ".into()));
        assert_eq!(p.steps[1], was);
        // No limit throws away what a person wrote.
        change(&mut p.steps[1], Change::Text("x".repeat(5000)));
        assert_eq!(p.steps[1].text.len(), 5000);
    }

    #[test]
    fn only_chats_of_the_persons_own_can_plan() {
        let usual = Known { id: "a".into(), ..Default::default() };
        assert!(can(&usual) && can(&Known { origin: "quick".into(), ..usual.clone() }));
        assert!(!can(&Known { origin: crate::chief::FEATURE.id.into(), ..usual.clone() }));
        assert!(!can(&Known { swarm: "team-1/2".into(), ..usual.clone() }) && !can(&Known { hidden: true, ..usual }));
    }

    #[test]
    fn a_yes_is_only_for_what_was_shown() {
        let key = |p: &Plan, model: &str, paid: Paid, line: &str| shown(p, Around { model, paid, line: (line, false), why: [None, None] }, str::to_string)["key"].as_str().unwrap().to_string();
        let p = Plan { call: "c1".into(), at: 5, ..plan() };
        let was = key(&p, "a/opus", Paid::Plan, "asks");
        assert_eq!(key(&p, "a/opus", Paid::Plan, "asks"), was);
        let mut changed = vec![key(&p, "a/opus", Paid::Plan, "never asks"), key(&p, "a/sol", Paid::Plan, "asks"), key(&p, "b/opus", Paid::Plan, "asks"), key(&p, "a/opus", Paid::ByUse, "asks")];
        changed.push(key(&Plan { call: "c2".into(), ..p.clone() }, "a/opus", Paid::Plan, "asks"));
        for to in [Change::Off(true), Change::Note("n".into()), Change::Text("t".into())] {
            let mut p = p.clone();
            change(&mut p.steps[1], to);
            changed.push(key(&p, "a/opus", Paid::Plan, "asks"));
        }
        assert!(!changed.contains(&was));
        assert_eq!(changed.iter().collect::<BTreeSet<_>>().len(), changed.len());
    }
}
