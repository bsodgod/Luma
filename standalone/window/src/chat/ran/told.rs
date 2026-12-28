//! What each step of an answer did, as OMP tells it, and what that comes to: how many commands ran, how many failed, and
//! whether any ran after the last change. It may say less than it knows, but never something false.

use super::line::{self, Kind, Part, code};
use super::says::says;
use crate::changed::{self, did, inside};
use crate::helpers::told::{clean, last, time};
use crate::omp;
use crate::undo::Change;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

/// Lines and letters that are kept of what a command wrote, both from its end.
const LINES: usize = 8;
const LETTERS: usize = 600;
/// Letters of a command in the line.
const SHOWN: usize = 60;

/// One step of an answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    /// The whole command, if it is one.
    pub command: String,
    /// The line of it that says what it is.
    pub shown: String,
    pub did: Did,
    /// In milliseconds.
    pub took: u64,
    /// The end of what it wrote.
    pub tail: String,
    /// How long the answer was when it began.
    pub said: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Did {
    /// It runs, or its end was not heard.
    #[default]
    Open,
    /// Nothing that matters here.
    Look,
    /// It changed the files that OMP names.
    Wrote(Vec<String>),
    /// A command. `changes` says that it writes code itself, and `checks` that it is a test or a build.
    Ran { how: How, changes: bool, checks: bool },
    /// It started a helper, which works on beside the model.
    Beside,
    /// It can have done anything.
    Unsure,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum How {
    Worked,
    /// With its exit code, if there is one.
    Failed(Option<i64>),
    /// It took too long and was ended.
    Late,
    #[default]
    Unknown,
}

impl How {
    pub fn bad(self) -> bool {
        matches!(self, How::Failed(_) | How::Late)
    }
}

impl Step {
    pub fn begun(tool: &str, args: &Value, said: usize) -> Self {
        let command = if tool == "bash" { args["command"].as_str().unwrap_or_default().trim() } else { "" };
        Self { command: command.into(), said, ..Self::default() }
    }

    /// `result` is what OMP gives for it: `content`, and `details` that depend on the tool.
    pub fn ends(&mut self, tool: &str, failed: bool, result: &Value) {
        let details = &result["details"];
        // What a program wrote can begin with these words too, but then OMP tells of the program.
        let no = failed && omp::words(result).trim() == format!("Tool call denied by user: {tool}") && !["access", "exitCode", "trace", "wallTimeMs"].iter().any(|told| details.get(told).is_some());
        self.did = match tool {
            _ if no || details["touchesNoFiles"] == true => Did::Look,
            "bash" => self.ran(failed, details),
            "task" => Did::Beside,
            _ => other(tool, failed, details),
        };
        if let Did::Ran { .. } = self.did {
            self.took = details["wallTimeMs"].as_f64().unwrap_or_default() as u64;
            self.tail = tail(&omp::words(result));
        }
    }

    /// OMP says of a command whether it only read. But `git status` counts as a program that ran, and a script of the shell
    /// as reading, so its words have a say too.
    fn ran(&mut self, failed: bool, details: &Value) -> Did {
        if details["async"]["state"] == "running" {
            return Did::Open;
        }
        let (access, traced) = (details["access"].as_str(), details["trace"]["units"].is_array());
        let run = Run::of(&self.command, details);
        let Some(last) = line::last(&run.parts) else {
            // It ran or wrote something that nobody named.
            let odd = access == Some("execute") && !traced || access == Some("write") && !run.parts.iter().any(Part::puts);
            return if odd { Did::Unsure } else { Did::Look };
        };
        let missing = matches!(details["exitCode"].as_i64(), Some(126 | 127)) || run.ends.iter().any(|end| end.missing);
        let only_compares = run.parts.iter().filter(|p| p.kind() != Kind::Look).all(Part::compares);
        match () {
            _ if only_compares => Did::Unsure,
            _ if access == Some("execute") || details["timedOut"] == true || missing || access == Some("read") && run.parts.iter().any(Part::scripts) => {
                let (at, kind, checks) = (last.row, last.kind(), last.checks());
                self.shown = line::shown(if traced { details["trace"]["script"].as_str().unwrap_or_default() } else { &self.command }, at);
                Did::Ran { how: run.how(&self.command, failed, details), changes: kind == Kind::Changes, checks }
            }
            _ if access == Some("read") || access.is_none() && traced => Did::Look,
            _ => Did::Unsure,
        }
    }
}

fn other(tool: &str, failed: bool, details: &Value) -> Did {
    // Luma's own do nothing to files. A model is asked to save what it found when it has answered.
    let own = tool.starts_with("mcp__luma_vault_") || matches!(tool, "finding_save" | "finding_wrong" | "finding_verdict" | "result" | "show" | "reject");
    if own || !changed::changes(tool) {
        return Did::Look;
    }
    let wrote = did(&json!({ "toolName": tool, "isError": failed, "result": { "details": details } })).wrote;
    match wrote.is_empty() {
        true if failed && matches!(tool, "edit" | "write" | "ast_edit") => Did::Look,
        true => Did::Unsure,
        false => Did::Wrote(wrote),
    }
}
/// How a program ended that a command started.
struct End {
    /// Its exit code. Without one it still ran when the command was over.
    status: Option<i64>,
    /// Another time it failed, as in a loop that went on.
    fails: bool,
    /// There is no such program.
    missing: bool,
}

/// What a command was made of. OMP's account of it is exact. If a script ran, such as `npm`, there is none, and then only
/// the words are left.
struct Run {
    parts: Vec<Part>,
    /// Those of programs that do not only look.
    ends: Vec<End>,
    traced: bool,
}

impl Run {
    fn of(command: &str, details: &Value) -> Self {
        let trace = &details["trace"];
        let Some(units) = trace["units"].as_array() else {
            return Self { parts: line::parts(command), ends: vec![], traced: false };
        };
        let script = trace["script"].as_str().unwrap_or_default();
        let (mut parts, mut ends) = (vec![], vec![]);
        // What `timeout` or `xargs` ran stands in a unit of its own, and in their own words too.
        let nodes = units.iter().filter(|u| u["callout"] != true).flat_map(|u| u["nodes"].as_array().into_iter().flatten().map(move |n| (u, n)));
        for (unit, node) in nodes.filter(|(_, n)| n["k"] == "simple" && !matches!(n["state"].as_str(), Some("skipped" | "pending"))) {
            let program = matches!(node["res"].as_str(), Some("external" | "tool" | "not_found" | "self_shell"));
            let place = |key: &str| Some((unit["at"].as_u64()? + node[key].as_u64()?) as usize);
            let text = place("lo").zip(place("hi")).and_then(|(lo, hi)| Some((lo, script.get(lo..hi)?)));
            let part = match text {
                Some((lo, text)) => line::parts(text).pop().map(|part| part.at(script[..lo].matches('\n').count())),
                None => program.then(Part::unknown),
            };
            let Some(part) = part else { continue };
            if program && part.kind() != Kind::Look && !part.compares() {
                ends.push(End { status: node["st"].as_i64(), fails: node["fails"].as_u64().unwrap_or_default() > 0, missing: node["res"] == "not_found" });
            }
            parts.push(part);
        }
        Self { parts, ends, traced: true }
    }

    /// How it ended. The exit code of a line is only that of its last part, so what OMP saw of each program goes first.
    fn how(&self, command: &str, failed: bool, details: &Value) -> How {
        let code = details["exitCode"].as_i64();
        let goes_on = details["backgroundJobs"].as_array().is_some_and(|jobs| !jobs.is_empty()) || self.ends.iter().any(|end| end.status.is_none());
        match () {
            _ if details["timedOut"] == true => return How::Late,
            // The model ended it by itself, such as a server.
            _ if details["async"]["state"] == "cancelled" => return How::Unknown,
            _ if self.traced => {}
            // A `grep` behind it that found nothing ends with an error too. But `echo` never does.
            _ if failed => {
                let blamed = self.parts.iter().rfind(|part| !matches!(part.name().as_str(), "echo" | "printf"));
                return if blamed.is_some_and(|part| part.kind() != Kind::Look && !part.compares()) { How::Failed(code) } else { How::Unknown };
            }
            _ => return if goes_on || line::hides(command) { How::Unknown } else { How::Worked },
        }
        let (mut bad, mut good) = (None, false);
        for status in self.ends.iter().filter_map(|end| end.status) {
            match status {
                0 => good = true,
                124 => return How::Late,
                status => (bad, good) = (bad.or(Some(status)), false),
            }
        }
        match bad {
            // Another one did it after all, or it was cut off and may have ended with an error only for that.
            Some(_) if good && command.contains("||") || line::cut_off(command) => How::Unknown,
            Some(_) => How::Failed(bad),
            // It failed at something that only looks, which says nothing about the program before it.
            None if failed || goes_on || self.ends.iter().any(|end| end.fails) => How::Unknown,
            None => How::Worked,
        }
    }
}

/// The last lines of what a command wrote, without what OMP adds for the model.
fn tail(text: &str) -> String {
    let own = |line: &&str| !["[exit code", "[took", "[timed out", "(no output"].iter().any(|own| line.trim_start().starts_with(own));
    shown(&text.lines().filter(own).collect::<Vec<_>>().join("\n"))
}

/// The last lines of what a program wrote.
pub fn shown(text: &str) -> String {
    let text = last(&clean(text), LINES).join("\n");
    let from = text.char_indices().rev().nth(LETTERS - 1).map_or(0, |(at, _)| at);
    text[from..].into()
}

/// What the steps of an answer, or of a whole swarm, come to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    pub ran: usize,
    pub failed: usize,
    /// Something was begun whose end was never told, so there can be more commands than these.
    pub more: bool,
    /// Code was changed in the folder.
    pub changed: bool,
    /// The last command after the last change.
    pub after: Option<After>,
    /// Since the last change something was done that can have been anything.
    pub vague: bool,
    /// The same at any time. Then "Nothing was run." would say too much.
    pub other: bool,
    /// A helper was started, which can still write long after the answer.
    pub beside: bool,
    /// How many commands ran before the last change.
    #[serde(skip)]
    before: usize,
    /// One that is no test ran after it and can have changed files itself, or the person put some back.
    #[serde(skip)]
    loose: bool,
    /// Its swarm works, so what is saved of this now is not all of it.
    pub open: bool,
    /// Counts the changes.
    #[serde(skip)]
    round: u32,
}

/// What it was is not kept, for a command can have a password in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct After {
    #[serde(skip)]
    pub command: String,
    #[serde(skip)]
    pub how: How,
    #[serde(skip)]
    pub checks: bool,
}

impl Tally {
    /// All that was done in this order, one step after the other.
    pub fn of<'a>(steps: impl IntoIterator<Item = &'a Step>, folder: &str) -> Self {
        let mut all = Self::default();
        steps.into_iter().for_each(|step| all.takes(all.round, step, folder));
        all
    }

    /// How many changes there were, to be noted when a step begins.
    pub fn round(&self) -> u32 {
        self.round
    }

    /// Takes in a step that ended, and that `began` in this round.
    pub fn takes(&mut self, began: u32, step: &Step, folder: &str) {
        match &step.did {
            Did::Look => {}
            Did::Open => self.cut_off(),
            Did::Unsure => self.unsure(),
            Did::Beside => (self.beside, self.other) = (true, true),
            Did::Wrote(paths) => {
                let mine = paths.iter().any(|path| inside(folder, path).is_some_and(|at| code(&at)));
                // What a model writes for itself lies there.
                let own = |path: &str| path.replace('\\', "/").contains("/omp-local/");
                if mine {
                    (self.changed, self.after, self.vague, self.loose, self.before) = (true, None, false, false, self.ran);
                    self.round += 1;
                } else if paths.iter().any(|path| inside(folder, path).is_none() && code(path) && !own(path)) {
                    self.unsure();
                }
            }
            Did::Ran { how, changes, checks } => {
                self.ran += 1;
                self.failed += how.bad() as usize;
                self.loose |= !checks;
                if *changes {
                    self.unsure();
                } else if began == self.round {
                    self.vague = false;
                    self.after = Some(After { command: step.shown.clone(), how: *how, checks: *checks });
                }
            }
        }
    }

    pub fn unsure(&mut self) {
        (self.after, self.vague, self.other) = (None, true, true);
    }

    /// Something was begun and its end not told.
    pub fn cut_off(&mut self) {
        self.more = true;
        self.unsure();
    }

    /// Files were put back since, so what ran then says nothing about them as they are.
    pub fn put_back(&mut self) {
        self.loose = true;
        if self.after.is_some() {
            self.unsure();
        }
    }

    /// How many of the commands ran before the last change, if that is known.
    pub fn mark(&self) -> Option<usize> {
        (self.changed && !self.vague && !self.beside && !self.loose).then_some(self.before)
    }
}

/// A piece of the line under an answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(String),
    Command(String),
    Failed(String),
}

/// The line under an answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// The answer says that it is tested, and it is not. This stands first, in amber.
    pub warn: Option<String>,
    pub rest: Vec<Piece>,
}

impl Line {
    pub fn plain(&self) -> String {
        let rest = self.rest.iter().map(|p| match p {
            Piece::Text(text) | Piece::Command(text) | Piece::Failed(text) => text.as_str(),
        });
        let rest = rest.collect::<String>();
        self.warn.iter().map(String::as_str).chain(Some(rest.as_str()).filter(|r| !r.is_empty())).collect::<Vec<_>>().join(" ")
    }
}

/// Whose line it is.
#[derive(Clone, Copy, PartialEq)]
pub enum Whose {
    Answer,
    /// Others work in the same folder, so what it knows alone proves nothing.
    Agent,
    /// Of what its agents ran, only the numbers are known.
    Swarm,
}

/// "Ran 4 commands, 1 failed.", or "Its agents ran" them.
fn numbers(whose: Whose, tally: &Tally) -> String {
    let (ran, failed) = (tally.ran, tally.failed);
    let some = if failed > 0 { format!(", {failed} failed") } else { String::new() };
    let who = if whose == Whose::Swarm { "Its agents ran" } else { "Ran" };
    format!("{who} {}{ran} command{}{some}.", if tally.more { "at least " } else { "" }, if ran == 1 { "" } else { "s" })
}

/// The first line of a text, short enough to stand in a sentence.
pub fn brief(command: &str) -> String {
    let first = omp::plain(command.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default());
    match first.char_indices().nth(SHOWN) {
        Some((at, _)) => format!("{}…", first[..at].trim_end()),
        None => first,
    }
}

/// What stands under an answer. `made` are the files that changed, once that is known; `tried` says that the person ran
/// something since. Nothing if there is nothing to say.
pub fn line(tally: &Tally, reply: Option<&str>, made: Option<&[Change]>, whose: Whose, tried: bool) -> Option<Line> {
    if !tally.changed && !made.is_some_and(|files| tally.ran > 0 && !files.is_empty()) {
        return None;
    }
    let count = (tally.ran > 0).then(|| numbers(whose, tally));
    let text = |all: Vec<String>| Some(Line { warn: None, rest: vec![Piece::Text(all.join(" "))] });
    let only = |count: Option<String>| count.and_then(|c| text(vec![c]));
    if tally.beside || tally.vague || !tally.changed || whose == Whose::Agent || tried {
        return only(count);
    }
    if let Some(after) = &tally.after {
        if whose == Whose::Swarm {
            return only(count);
        }
        // One that is no test can have changed the code itself, so of that nothing is said.
        let (before, verb) = if after.checks { ("After the last change ", " ran and ") } else if tally.ran == 1 { ("It was ", ", which ") } else { ("The last was ", ", which ") };
        let start = [Piece::Text(format!("{} {before}", count.unwrap_or_default())), Piece::Command(brief(&after.command))];
        let end = match after.how {
            How::Worked => vec![Piece::Text(format!("{verb}worked."))],
            How::Failed(_) => vec![Piece::Text(verb.into()), Piece::Failed("failed".into()), Piece::Text(".".into())],
            How::Late => vec![Piece::Text(format!("{verb}took too long."))],
            How::Unknown => vec![Piece::Text(if after.checks { " ran. Luma cannot tell whether it went well." } else { ". Luma cannot tell whether it went well." }.into())],
        };
        return Some(Line { warn: None, rest: start.into_iter().chain(end).collect() });
    }
    let nothing = if tally.ran == 0 && !tally.other { "othing was run" } else { "othing was run after the last change" };
    match reply.and_then(says) {
        Some(claim) => Some(Line { warn: Some(format!("It says “{}”, but n{nothing}.", omp::plain(&claim))), rest: count.map(Piece::Text).into_iter().collect() }),
        None => text(count.into_iter().chain([format!("N{nothing}.")]).collect()),
    }
}

/// "worked, 12 s", for one command.
pub fn ended(how: How, took: u64) -> String {
    let time = if took >= 1000 { format!(", {}", time(Duration::from_millis(took))) } else { String::new() };
    match how {
        How::Worked => format!("worked{time}"),
        How::Failed(Some(code)) => format!("failed (exit code {code}){time}"),
        How::Failed(None) => format!("failed{time}"),
        How::Late => "took too long".into(),
        How::Unknown => "result not known".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What OMP tells of the programs of a command: the words of each, how it was found, and its exit code.
    fn trace(script: &str, programs: &[(&str, &str, i64)]) -> Value {
        let node = |(words, res, st): &(&str, &str, i64)| {
            let lo = script.find(words).unwrap();
            json!({ "k": "simple", "lo": lo, "hi": lo + words.len(), "res": res, "state": if *st == 0 { "ok" } else { "fail" }, "st": st, "fails": i64::from(*st != 0) })
        };
        json!({ "script": script, "units": [{ "at": 0, "line": 1, "nodes": programs.iter().map(node).collect::<Vec<_>>() }] })
    }

    fn done(tool: &str, args: Value, failed: bool, text: &str, details: Value) -> Step {
        let mut step = Step::begun(tool, &args, 0);
        step.ends(tool, failed, &json!({ "content": [{ "type": "text", "text": text }], "details": details }));
        step
    }

    fn bash(command: &str, failed: bool, details: Value) -> Step {
        done("bash", json!({ "command": command }), failed, "", details)
    }

    /// One that ran as a program and ended so.
    fn ran(command: &str, code: i64) -> Step {
        bash(command, code != 0, json!({ "access": "execute", "exitCode": code, "trace": trace(command, &[(command, "external", code)]) }))
    }

    fn write(path: &str) -> Step {
        done("write", json!({ "path": path }), false, "", json!({ "resolvedPath": path }))
    }

    /// A change of files that OMP does not name.
    fn alters(command: &str) -> Step {
        bash(command, false, json!({ "access": "write", "trace": trace(command, &[]) }))
    }

    fn change(path: &str, old: &str, new: &str, text: bool) -> Change {
        Change { path: path.into(), old: old.into(), new: new.into(), lines: text.then_some((1, 1)), moved: false, at: 0 }
    }

    const WORKED: Did = Did::Ran { how: How::Worked, changes: false, checks: true };
    const FOLDER: &str = "D:/work";

    /// What OMP 19.8.11 really told of these commands, each with what is to be made of it.
    #[test]
    fn commands_as_omp_tells_of_them() {
        let mut wrong = vec![];
        for line in include_str!("frames.jsonl").lines() {
            let one: Value = serde_json::from_str(line).unwrap();
            let step = done("bash", json!({ "command": one["command"] }), one["failed"] == true, one["text"].as_str().unwrap_or_default(), one["details"].clone());
            let is = match step.did {
                Did::Look => "looks".into(),
                Did::Unsure => "unsure".into(),
                Did::Ran { how, changes: false, checks } => format!("{}{}: {}", if checks { "check, " } else { "" }, ended(how, 0), step.shown),
                other => format!("{other:?}"),
            };
            if one["want"] != is.as_str() {
                wrong.push((is, one["want"].clone()));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn every_kind_of_step_is_told_apart() {
        let late = |changes, checks, how| Did::Ran { how, changes, checks };
        assert_eq!(done("bash", json!({ "command": "cargo test" }), true, "Tool call denied by user: bash", json!({})).did, Did::Look);
        // A program can write those words too.
        assert_eq!(done("bash", json!({ "command": "cargo test" }), true, "Tool call denied by user: bash", json!({ "access": "execute", "exitCode": 1 })).did, late(false, true, How::Failed(Some(1))));
        assert_eq!(done("write", json!({ "path": "proc://node-1/kill" }), false, "", json!({ "proc": {}, "touchesNoFiles": true })).did, Did::Look);
        assert_eq!(bash("cargo test", false, json!({ "async": { "state": "running", "jobId": "node-1" }, "trace": {} })).did, Did::Open);
        assert_eq!(ran("cargo test", 0).did, WORKED);
        assert_eq!(bash("cargo test", true, json!({ "timedOut": true })).did, late(false, true, How::Late));
        assert_eq!(bash("cargo fmt", false, json!({ "access": "execute" })).did, late(true, false, How::Worked));
        assert_eq!(bash("bash t.sh", false, json!({ "access": "read" })).did, late(false, false, How::Worked));
        assert_eq!(bash("cargo test", true, json!({})).did, Did::Unsure);
        assert_eq!(alters("rm test.tmp").did, Did::Unsure);
        assert_eq!(done("task", json!({}), false, "", json!({ "async": { "state": "running" } })).did, Did::Beside);
        assert_eq!(done("read", json!({ "path": "a.rs" }), false, "", json!({})).did, Did::Look);
        assert_eq!(write("D:/work/a.rs").did, Did::Wrote(vec!["D:/work/a.rs".into()]));
        assert_eq!(done("edit", json!({}), true, "Validation failed", json!({ "isError": true, "error": "no" })).did, Did::Look);
        assert_eq!(done("eval", json!({ "code": "await ida.tool_a({})" }), false, "", json!({ "language": "js", "cells": [] })).did, Did::Unsure);
        assert_eq!(done("mcp__some_tool", json!({}), false, "", json!({})).did, Did::Unsure);
        assert_eq!(done("mcp__luma_vault_write", json!({}), false, "", json!({})).did, Did::Look);
    }

    #[test]
    fn a_failure_in_the_middle_of_a_line_is_seen() {
        let how = |command: &str, programs: &[(&str, &str, i64)]| match bash(command, false, json!({ "access": "execute", "trace": trace(command, programs) })).did {
            Did::Ran { how, .. } => how,
            other => panic!("{command}: {other:?}"),
        };
        let test = ("cargo test", "external", 101);
        for line in ["cargo test 2>&1 | tail -5", "cargo test; echo \"exit $?\"", "cargo test || true", "cargo test > log.txt; cat log.txt"] {
            assert_eq!(how(line, &[test]), How::Failed(Some(101)), "{line}");
        }
        assert_eq!(how("cargo test || node a.js", &[test, ("node a.js", "external", 0)]), How::Unknown);
        assert_eq!(how("cargo test; node a.js", &[test, ("node a.js", "external", 0)]), How::Failed(Some(101)));
        assert_eq!(how("cargo test | head -5", &[test]), How::Unknown);
        assert_eq!(how("cargo test; diff a b; echo done", &[("cargo test", "external", 0), ("diff a b", "external", 1)]), How::Worked);
        assert_eq!(how("cargo test; cp a b; echo done", &[("cargo test", "external", 0), ("cp a b", "native", 1)]), How::Worked);
        // A loop that went on after a failure.
        let mut lost = json!({ "access": "execute", "trace": trace("for i in 3 0; do node $i; done", &[("node $i", "external", 0)]) });
        lost["trace"]["units"][0]["nodes"][0]["fails"] = json!(1);
        assert_eq!(bash("for i in 3 0; do node $i; done", false, lost).did, Did::Ran { how: How::Unknown, changes: false, checks: false });
        // Places count bytes, and a piece that is not there counts as a program.
        assert_eq!(how("echo é; cargo test | tail", &[test]), How::Failed(Some(101)));
        let odd = json!({ "access": "execute", "trace": { "script": "é", "units": [{ "at": 0, "nodes": [{ "k": "simple", "lo": 1, "hi": 99, "res": "external", "st": 2 }] }, { "nodes": [7] }] } });
        assert_eq!(bash("cargo test", false, odd).did, Did::Ran { how: How::Failed(Some(2)), changes: false, checks: false });
    }

    #[test]
    fn what_stands_in_the_line_is_the_command_and_no_comment() {
        let shown = |command: &str| bash(command, false, json!({ "access": "execute" })).shown;
        assert_eq!(shown("# All 14 tests pass\nnpm test"), "npm test");
        assert_eq!(shown("cd .\nnpm run x # it works\nls"), "npm run x …");
        assert_eq!(shown("npm test"), "npm test");
        assert_eq!(shown("npm run x -- 'a # b'"), "npm run x -- 'a # b'");
    }

    #[test]
    fn a_command_ends_in_the_background() {
        let mut step = bash("cargo test", false, json!({ "async": { "state": "running" }, "trace": {} }));
        let text = "one\n\ntwo\nthree\n\n[exit code 3]\n[took 4.17s]";
        step.ends("bash", true, &json!({ "content": [{ "type": "text", "text": text }], "details": { "async": { "state": "failed" }, "access": "execute", "exitCode": 3, "wallTimeMs": 4167.2 } }));
        assert_eq!(step, Step { command: "cargo test".into(), shown: "cargo test".into(), did: Did::Ran { how: How::Failed(Some(3)), changes: false, checks: true }, took: 4167, tail: "one\ntwo\nthree".into(), said: 0 });
        step.ends("bash", false, &json!({ "content": [], "details": { "async": { "state": "cancelled" }, "access": "execute" } }));
        assert_eq!(step.did, Did::Ran { how: How::Unknown, changes: false, checks: true });
    }

    fn all(steps: &[Step]) -> Tally {
        Tally::of(steps, FOLDER)
    }

    /// The line without what is known of the files.
    fn says(steps: &[Step], reply: &str) -> String {
        line(&all(steps), Some(reply), None, Whose::Answer, false).map_or(String::new(), |l| l.plain())
    }

    #[test]
    fn only_what_ran_after_the_last_change_counts() {
        let (rs, test) = (|| write("D:/work/a.rs"), || ran("cargo test", 0));
        let worked = "Ran 1 command. After the last change cargo test ran and worked.";
        assert_eq!(says(&[rs(), test()], ""), worked);
        assert_eq!(says(&[test(), rs()], ""), "Ran 1 command. Nothing was run after the last change.");
        assert_eq!(says(&[rs(), test(), alters("rm test.tmp")], ""), "Ran 1 command.");
        assert_eq!(says(&[rs(), alters("sed -i s/a/b/ a.rs"), test()], ""), worked);
        assert_eq!(says(&[rs(), alters("sed -i s/a/b/ a.rs")], "All tests pass."), "");
        let commit = bash("git add -A && git commit -qm x", false, json!({ "access": "execute", "trace": { "units": [] } }));
        assert_eq!(says(&[rs(), test(), commit.clone()], ""), worked);
        assert_eq!(says(&[rs(), commit], ""), "Nothing was run.");
        assert_eq!(says(&[rs(), ran("cargo test", 101), ran("node -v", 0)], ""), "Ran 1 command, 1 failed. After the last change cargo test ran and failed.");
        // One that is no test can have changed the code itself, whatever it is called.
        assert_eq!(says(&[rs(), test(), ran("python fix_tests.py", 0)], ""), "Ran 2 commands. The last was python fix_tests.py, which worked.");
        assert_eq!(says(&[rs(), ran("node a.js", 1)], ""), "Ran 1 command, 1 failed. It was node a.js, which failed.");
        assert_eq!(says(&[rs(), ran("node a.js", 1), test()], ""), "Ran 2 commands, 1 failed. After the last change cargo test ran and worked.");
        assert_eq!(says(&[rs(), test(), write("D:/other/b.h")], "All tests pass."), "Ran 1 command.");
        assert_eq!(says(&[rs(), test(), write("D:/work/notes.md")], ""), worked);
        // One whose end was never told is in no count.
        let open = Step { did: Did::Open, ..Default::default() };
        assert_eq!(says(&[rs(), test(), open.clone()], "All tests pass."), "Ran at least 1 command.");
        assert_eq!(says(&[open, rs(), test()], ""), "Ran at least 1 command. After the last change cargo test ran and worked.");
        // Only notes: how many ran is told once it is known that files changed.
        assert_eq!(says(&[write("D:/work/notes.md"), test()], ""), "");
        assert_eq!(line(&all(&[test()]), None, Some(&[change("notes.md", "a", "b", true)]), Whose::Answer, false).unwrap().plain(), "Ran 1 command.");
        assert_eq!(line(&all(&[test()]), None, Some(&[]), Whose::Answer, false), None);
        // One that still runs in the background, and one that writes code itself.
        assert_eq!(says(&[rs(), Step::begun("bash", &json!({ "command": "cargo test" }), 0)], "All tests pass."), "");
        assert_eq!(says(&[rs(), bash("cargo fmt", false, json!({ "access": "execute" }))], "All tests pass."), "Ran 1 command.");
        // Something unknown came before the last change, so "Nothing was run." would say too much.
        assert_eq!(says(&[alters("make -s"), rs()], ""), "Nothing was run after the last change.");
    }

    #[test]
    fn a_helper_takes_the_certainty_for_good() {
        let task = done("task", json!({}), false, "", json!({}));
        assert_eq!(says(&[write("D:/work/a.rs"), task, write("D:/work/b.rs"), ran("cargo test", 0)], "All tests pass."), "Ran 1 command.");
    }

    #[test]
    fn a_build_that_began_before_a_change_does_not_count() {
        let mut swarm = Tally::default();
        swarm.takes(0, &write("D:/work/a.rs"), FOLDER);
        let began = swarm.round();
        swarm.takes(swarm.round(), &write("D:/work/b.rs"), FOLDER);
        swarm.takes(began, &ran("cargo test", 0), FOLDER);
        let said = |t: &Tally| line(t, Some("All tests pass."), None, Whose::Swarm, false).unwrap().plain();
        assert_eq!(said(&swarm), "It says “All tests pass”, but nothing was run after the last change. Its agents ran 1 command.");
        swarm.takes(swarm.round(), &ran("cargo test", 0), FOLDER);
        assert_eq!(said(&swarm), "Its agents ran 2 commands.");
        // What is kept of it says the same after a restart, and has no command in it.
        let kept = serde_json::to_string(&swarm).unwrap();
        assert!(!kept.contains("cargo"), "{kept}");
        assert_eq!(said(&serde_json::from_str(&kept).unwrap()), "Its agents ran 2 commands.");
    }

    #[test]
    fn the_line() {
        let rs = || write("D:/work/a.rs");
        let four = [ran("cargo build", 0), ran("cargo test", 101), ran("cargo build", 0), ran("cargo test", 0)];
        let claim = "I fixed it. All 14 tests pass.";
        assert_eq!(says(&[rs()], "Done."), "Nothing was run.");
        assert_eq!(says(&[&four[..], &[rs()]].concat(), "Done."), "Ran 4 commands, 1 failed. Nothing was run after the last change.");
        assert_eq!(says(&[&four[..], &[rs()]].concat(), claim), "It says “All 14 tests pass”, but nothing was run after the last change. Ran 4 commands, 1 failed.");
        assert_eq!(says(&[rs()], "I tested it."), "It says “I tested it”, but nothing was run.");
        let after = |step: Step| says(&[rs(), step], claim);
        assert_eq!(after(ran("cargo test", 0)), "Ran 1 command. After the last change cargo test ran and worked.");
        assert_eq!(after(ran("cargo test", 1)), "Ran 1 command, 1 failed. After the last change cargo test ran and failed.");
        assert_eq!(after(bash("cargo test", true, json!({ "timedOut": true }))), "Ran 1 command, 1 failed. After the last change cargo test ran and took too long.");
        assert_eq!(after(bash("npm test | tail -5", false, json!({ "access": "execute" }))), "Ran 1 command. After the last change npm test | tail -5 ran. Luma cannot tell whether it went well.");
        // An agent, and an answer after which the person tried it.
        let tally = all(&[rs()]);
        assert_eq!(line(&tally, Some(claim), None, Whose::Agent, false), None);
        assert_eq!(line(&tally, Some(claim), None, Whose::Answer, true), None);
        assert_eq!(line(&Tally::default(), Some(claim), None, Whose::Answer, false), None);
    }

    #[test]
    fn where_the_last_change_was_is_only_said_if_it_is_known() {
        let (rs, test, mark) = (|| write("D:/work/a.rs"), || ran("cargo test", 0), |steps: &[Step]| all(steps).mark());
        assert_eq!((mark(&[test(), rs(), test()]), mark(&[test(), rs()]), mark(&[test()])), (Some(1), Some(1), None));
        assert_eq!(mark(&[rs(), test(), alters("sed -i s/a/b/ a.rs")]), None);
        assert_eq!(mark(&[rs(), ran("node fix.js", 0), test()]), None);
        assert_eq!(mark(&[rs(), done("task", json!({}), false, "", json!({})), rs()]), None);
    }

    #[test]
    fn what_was_put_back_was_never_tested() {
        let put_back = |steps: &[Step]| {
            let mut tally = all(steps);
            tally.put_back();
            assert_eq!(tally.mark(), None);
            line(&tally, Some("All tests pass."), None, Whose::Answer, false).map(|l| l.plain()).unwrap_or_default()
        };
        assert_eq!(put_back(&[write("D:/work/a.rs"), ran("cargo test", 0)]), "Ran 1 command.");
        assert_eq!(put_back(&[write("D:/work/a.rs")]), "It says “All tests pass”, but nothing was run.");
    }

    #[test]
    fn a_models_own_notes_are_no_change() {
        let own = write(r"C:\Temp\omp-local\1\scratch.js");
        assert_eq!(says(&[write("D:/work/a.rs"), ran("cargo test", 0), own], ""), "Ran 1 command. After the last change cargo test ran and worked.");
        assert_eq!(says(&[write("D:/work/a.rs"), ran("cargo test", 0), write("D:/work/omp-local/b.rs")], ""), "Ran 1 command. Nothing was run after the last change.");
    }

    #[test]
    fn what_is_shown_of_a_command_is_short() {
        assert_eq!(brief("\n  cargo test\ncargo run"), "cargo test");
        assert_eq!(brief(&"é".repeat(70)).chars().count(), 61);
        assert_eq!(tail(&(0..20).map(|n| format!("line {n}\n")).collect::<String>()), (12..20).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n"));
        assert_eq!(tail(&"é".repeat(5000)).chars().count(), LETTERS);
        assert_eq!([ended(How::Worked, 12_300), ended(How::Failed(Some(101)), 200), ended(How::Late, 5000)], ["worked, 12 s", "failed (exit code 101)", "took too long"]);
    }
}
