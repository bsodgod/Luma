//! Signs that an agent is stuck, from its steps and the clock. No model is asked, and nothing happens by itself.

use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

const MINUTE: u64 = 60_000;
/// The same step so often in a row, or two in turn for so many steps, is a circle.
const SAME: usize = 4;
const IN_TURN: usize = 6;
const FAILS: usize = 5;
const QUIET: u64 = 5 * MINUTE;
const LONG: u64 = 15 * MINUTE;
/// Tools that run something, or wait for what runs.
const RUNS: [&str; 4] = ["bash", "eval", "debug", "wait"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sign {
    Circles,
    Fails,
    /// No word and no step for so many minutes.
    Quiet(u64),
    /// The same command for so many.
    Long(u64),
}

impl Sign {
    pub fn text(self) -> String {
        match self {
            Self::Circles => "Goes in circles".into(),
            Self::Fails => "Fails again and again".into(),
            Self::Quiet(n) => format!("Quiet for {n} min"),
            Self::Long(n) => format!("The same command for {n} min"),
        }
    }

    /// What the person says to it with one click. A model that is silent reads nothing before it speaks again.
    pub fn nudge(self) -> Option<&'static str> {
        match self {
            Self::Circles => Some("You repeat yourself. Say what blocks you and try another way."),
            Self::Fails => Some("Your last steps all failed. Say what blocks you and try another way."),
            Self::Long(_) => Some("This command has been running for a long time. Look whether it hangs, and if it does, stop it and try another way."),
            Self::Quiet(_) => None,
        }
    }
}

struct Step {
    what: u64,
    came: u64,
    failed: bool,
}

/// What is known of an agent at work. All times are in milliseconds since 1970.
#[derive(Default)]
pub struct Track {
    steps: VecDeque<Step>,
    /// What runs now, by its ID: what it is, whether it is a command, and since when.
    open: HashMap<String, (u64, bool, u64)>,
    /// Commands that go on beside its other steps, by OMP's name for them.
    beside: HashSet<String>,
    /// The model was asked and has not ended its message yet.
    asked: bool,
    /// When something last came from it.
    heard: u64,
}

fn mark(parts: &[&str]) -> u64 {
    let mut hash = DefaultHasher::new();
    parts.hash(&mut hash);
    hash.finish()
}

/// What a step came to, without numbers: the time that something took is another one each time.
fn came(result: &Value) -> String {
    let text = result["content"].as_array().into_iter().flatten().filter_map(|part| part["text"].as_str()).collect::<String>();
    text.chars().filter(|c| !c.is_ascii_digit()).collect()
}

impl Track {
    pub fn new(now: u64) -> Self {
        Self { heard: now, ..Default::default() }
    }

    /// Takes in a frame of its OMP.
    pub fn hear(&mut self, raw: &Value, now: u64) {
        let (kind, id, tool) = (raw["type"].as_str().unwrap_or_default(), raw["toolCallId"].as_str().unwrap_or_default(), raw["toolName"].as_str().unwrap_or_default());
        match kind {
            "tool_execution_start" => drop(self.open.insert(id.into(), (mark(&[tool, &raw["args"].to_string()]), RUNS.contains(&tool), now))),
            "tool_execution_end" => {
                let what = self.open.remove(id).map(|o| o.0);
                let details = &raw["result"]["details"];
                self.settle(&details["jobs"]);
                if let Some(job) = details["async"]["jobId"].as_str().filter(|_| details["async"]["state"] == "running") {
                    self.beside.insert(job.into());
                    self.heard = now;
                    return;
                }
                // Whoever waits for a command looks at it again and again.
                if let Some(what) = what.filter(|_| tool != "wait") {
                    self.steps.push_back(Step { what, came: mark(&[&came(&raw["result"])]), failed: raw["isError"] == true });
                    self.steps.drain(..self.steps.len().saturating_sub(IN_TURN));
                }
            }
            "message_start" if raw["message"]["role"] == "user" => self.steps.clear(),
            "turn_start" => self.asked = true,
            "message_start" | "message_end" if raw["message"]["role"] == "assistant" => self.asked = kind == "message_start",
            "message_start" => self.settle(&raw["message"]["details"]["jobs"]),
            _ if ["message_", "tool_", "turn_", "agent_"].iter().any(|k| kind.starts_with(k)) => {}
            _ => return,
        }
        self.heard = now;
    }

    /// Takes away the commands that ended, out of what OMP says about some.
    fn settle(&mut self, jobs: &Value) {
        for job in jobs.as_array().into_iter().flatten().filter(|job| job["status"] != "running") {
            let id = job["jobId"].as_str().or(job["id"].as_str());
            self.beside.remove(id.unwrap_or_default());
        }
    }

    /// Whether its tools run. The model has answered then, and is asked again only after them.
    pub fn at_tools(&self) -> bool {
        !self.asked && !self.open.is_empty()
    }

    /// The clock went on while the computer slept, or while the agent waited for the person.
    pub fn wait(&mut self, time: u64) {
        self.heard += time;
        self.open.values_mut().for_each(|o| o.2 += time);
    }

    pub fn sign(&self, now: u64) -> Option<Sign> {
        let all: Vec<_> = self.steps.iter().rev().map(|s| (s.what, s.came)).collect();
        // The last `most` steps are the same as those `apart` before them.
        let again = |most: usize, apart: usize| all.len() >= most && (apart..most).all(|i| all[i] == all[i - apart]);
        if again(SAME, 1) || again(IN_TURN, 2) {
            return Some(Sign::Circles);
        }
        if self.steps.len() >= FAILS && self.steps.iter().rev().take(FAILS).all(|s| s.failed) {
            return Some(Sign::Fails);
        }
        let long = self.open.values().filter(|o| o.1).map(|o| now.saturating_sub(o.2)).max();
        if let Some(long) = long.filter(|t| *t >= LONG) {
            return Some(Sign::Long(long / MINUTE));
        }
        let quiet = now.saturating_sub(self.heard);
        // It has said what it had to say, and only a command goes on. A model that was asked is another matter.
        let waits = !self.asked && !self.beside.is_empty();
        match self.open.is_empty() {
            true if !waits && quiet >= QUIET => Some(Sign::Quiet(quiet / MINUTE)),
            true if waits && quiet >= LONG => Some(Sign::Long(quiet / MINUTE)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MINUTE, Sign, Track};
    use serde_json::{Value, json};

    fn start(id: &str, tool: &str, args: Value) -> Value {
        json!({ "type": "tool_execution_start", "toolCallId": id, "toolName": tool, "args": args })
    }

    fn end(id: &str, tool: &str, said: &str, failed: bool) -> Value {
        json!({ "type": "tool_execution_end", "toolCallId": id, "toolName": tool, "isError": failed, "result": { "content": [{ "type": "text", "text": said }] } })
    }

    /// Takes these steps: the tool with its input, what came of it, and whether it failed.
    fn after(steps: &[(&str, &str, &str, bool)]) -> Track {
        let mut track = Track::new(0);
        for (i, (tool, input, said, failed)) in steps.iter().enumerate() {
            track.hear(&start(&i.to_string(), tool, json!({ "input": input })), 0);
            track.hear(&end(&i.to_string(), tool, said, *failed), 0);
        }
        track
    }

    #[test]
    fn the_same_step_four_times_is_a_circle() {
        let same = ("bash", "cargo test", "1 failed in 3.2 s", false);
        assert_eq!(after(&[same; 3]).sign(0), None);
        assert_eq!(after(&[same, same, ("bash", "cargo test", "1 failed in 4.7 s", false), same]).sign(0), Some(Sign::Circles));
        // Something else came of it, or something was done in between.
        assert_eq!(after(&[same, same, same, ("bash", "cargo test", "all passed", false)]).sign(0), None);
        assert_eq!(after(&[same, same, ("edit", "a.rs", "changed", false), same, same]).sign(0), None);
        // Another file is another step, also when both are empty.
        assert_eq!(after(&[("read", "a", "", false), ("read", "b", "", false), ("read", "c", "", false), ("read", "d", "", false)]).sign(0), None);
    }

    #[test]
    fn two_steps_in_turn_are_a_circle_too() {
        let (a, b) = (("read", "a.rs", "x", false), ("grep", "x", "nothing", false));
        assert_eq!(after(&[a, b, a, b, a]).sign(0), None);
        assert_eq!(after(&[("edit", "z", "", false), a, b, a, b, a, b]).sign(0), Some(Sign::Circles));
        assert_eq!(after(&[a, b, a, ("grep", "x", "a line", false), a, b]).sign(0), None);
    }

    #[test]
    fn five_failed_steps_in_a_row_are_a_sign() {
        let step = |input: &'static str, failed| ("edit", input, input, failed);
        assert_eq!(after(&[step("a", true), step("b", true), step("c", true), step("d", true)]).sign(0), None);
        assert_eq!(after(&[step("a", true), step("b", true), step("c", true), step("d", true), step("e", true)]).sign(0), Some(Sign::Fails));
        assert_eq!(after(&[step("a", true), step("b", true), step("c", false), step("d", true), step("e", true)]).sign(0), None);
    }

    #[test]
    fn a_long_build_is_not_quiet_but_it_is_said_after_a_while() {
        let mut track = Track::new(0);
        track.hear(&json!({ "type": "message_update" }), MINUTE);
        assert_eq!((track.sign(6 * MINUTE - 1), track.sign(6 * MINUTE), track.sign(8 * MINUTE)), (None, Some(Sign::Quiet(5)), Some(Sign::Quiet(7))));
        // What is no word of the model does not count as one.
        track.hear(&json!({ "type": "extension_ui_request" }), 6 * MINUTE);
        assert_eq!(track.sign(6 * MINUTE), Some(Sign::Quiet(5)));
        track.hear(&start("b", "bash", json!({ "command": "cargo build" })), 7 * MINUTE);
        assert_eq!((track.sign(14 * MINUTE), track.sign(22 * MINUTE - 1), track.sign(23 * MINUTE)), (None, None, Some(Sign::Long(16))));
        track.hear(&end("b", "bash", "ok", false), 24 * MINUTE);
        assert_eq!(track.sign(24 * MINUTE), None);
        // Agents of its own may work for long.
        track.hear(&start("t", "task", json!({})), 24 * MINUTE);
        assert_eq!(track.sign(90 * MINUTE), None);
    }

    #[test]
    fn a_command_that_goes_on_beside_the_steps_is_not_quiet_either() {
        let moved = |id: &str| json!({ "type": "tool_execution_end", "toolCallId": id, "toolName": "bash", "isError": false, "result": { "content": [], "details": { "async": { "state": "running", "jobId": "build-1" } } } });
        let mut track = Track::new(0);
        track.hear(&start("b", "bash", json!({ "command": "cargo build" })), 0);
        track.hear(&moved("b"), MINUTE);
        assert_eq!((track.sign(10 * MINUTE), track.sign(16 * MINUTE)), (None, Some(Sign::Long(15))));
        // With other steps in between it may go on for as long as it likes.
        track.hear(&json!({ "type": "message_update" }), 16 * MINUTE);
        assert_eq!(track.sign(20 * MINUTE), None);
        let looked = |status: &str| json!({ "type": "tool_execution_end", "toolCallId": "w", "toolName": "wait", "result": { "details": { "jobs": [{ "id": "build-1", "status": status }] } } });
        track.hear(&looked("running"), 20 * MINUTE);
        assert_eq!(track.sign(26 * MINUTE), None);
        track.hear(&looked("completed"), 26 * MINUTE);
        assert_eq!(track.sign(31 * MINUTE), Some(Sign::Quiet(5)));
        track.hear(&start("c", "bash", json!({})), 31 * MINUTE);
        track.hear(&moved("c"), 31 * MINUTE);
        track.hear(&json!({ "type": "message_start", "message": { "role": "custom", "details": { "jobs": [{ "jobId": "build-1", "status": "completed" }] } } }), 32 * MINUTE);
        assert_eq!(track.sign(37 * MINUTE), Some(Sign::Quiet(5)));
    }

    #[test]
    fn a_model_that_does_not_answer_is_quiet_whatever_runs_beside_it() {
        // Words of the person send a command that runs to the side, and OMP tells of its end only once the model has answered.
        let mut track = Track::new(0);
        track.hear(&start("b", "bash", json!({})), 0);
        track.hear(&json!({ "type": "tool_execution_end", "toolCallId": "b", "toolName": "bash", "result": { "details": { "async": { "state": "running", "jobId": "build-1" } } } }), 0);
        track.hear(&json!({ "type": "turn_start" }), 0);
        track.hear(&json!({ "type": "message_start", "message": { "role": "user" } }), 0);
        assert_eq!((track.sign(4 * MINUTE), track.sign(5 * MINUTE)), (None, Some(Sign::Quiet(5))));
        // Now it has answered, and waits for the command.
        track.hear(&json!({ "type": "message_start", "message": { "role": "assistant" } }), 6 * MINUTE);
        track.hear(&json!({ "type": "message_end", "message": { "role": "assistant" } }), 6 * MINUTE);
        assert_eq!((track.sign(20 * MINUTE), track.sign(21 * MINUTE)), (None, Some(Sign::Long(15))));
    }

    #[test]
    fn time_in_which_it_could_do_nothing_does_not_count() {
        let mut track = Track::new(0);
        track.hear(&start("b", "bash", json!({})), 0);
        track.wait(20 * MINUTE);
        assert_eq!((track.sign(30 * MINUTE), track.sign(35 * MINUTE)), (None, Some(Sign::Long(15))));
    }

    #[test]
    fn a_word_of_the_person_starts_the_count_anew() {
        let mut track = after(&[("bash", "x", "", true); 5]);
        assert_eq!(track.sign(0), Some(Sign::Circles));
        track.hear(&json!({ "type": "message_start", "message": { "role": "user" } }), 0);
        assert_eq!(track.sign(0), None);
        assert!(Sign::Circles.nudge().is_some() && Sign::Quiet(5).nudge().is_none());
    }

    #[test]
    fn words_go_in_only_while_tools_run() {
        let mut track = Track::new(0);
        let mut at = |raw: serde_json::Value| {
            track.hear(&raw, 0);
            track.at_tools()
        };
        let model = |kind: &str| json!({ "type": kind, "message": { "role": "assistant" } });
        assert!(!at(json!({ "type": "agent_start" })) && !at(model("message_start")));
        // Some models have their tools run before they end their message, and can still refuse then.
        assert!(!at(start("a", "read", json!({}))) && at(model("message_end")) && at(start("b", "bash", json!({}))));
        assert!(at(end("a", "read", "", false)) && !at(end("b", "bash", "", false)));
        assert!(!at(json!({ "type": "turn_start" })) && !at(model("message_start")) && !at(model("message_end")));
    }
}
