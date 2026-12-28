//! Reads what a message brought along from before, and what the model looked up by itself.

use crate::chat::Message;
use crate::recipes::shown;

/// One thing from before, as the model got it.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// Such as "turn:12", or "note:" with a path.
    pub id: String,
    pub head: String,
    pub text: String,
    /// The model looked for it.
    pub found: bool,
}

/// The kinds of things from before. Others have such names too, such as a list's.
const KINDS: [&str; 4] = ["turn:", "finding:", "brought:", "note:"];

/// The name of one without how a finding stood, if it is of a kind from before.
fn named(id: &str) -> Option<&str> {
    let kind = KINDS.iter().find(|kind| id.starts_with(**kind))?;
    if *kind == "note:" {
        return id.ends_with(".md").then_some(id);
    }
    let id = id.split('/').next()?;
    let number = &id[kind.len()..];
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// The records of a text: "[ref] head", what it says under that, and a line without words before the next.
fn entries(text: &str, found: bool) -> Vec<Record> {
    let mut out: Vec<Record> = vec![];
    let mut fresh = true;
    for line in text.lines() {
        // A note's path may have a ] in it.
        let begins = || {
            let rest = line.strip_prefix('[')?;
            let (id, head) = if rest.starts_with("note:") { rest.split_once(".md] ").map(|(id, head)| (format!("{id}.md"), head)) } else { rest.split_once("] ").map(|(id, head)| (id.to_string(), head)) }?;
            Some((named(&id)?.to_string(), head.to_string()))
        };
        if let Some((id, head)) = fresh.then(begins).flatten() {
            out.push(Record { id, head, text: String::new(), found });
        } else if let Some(last) = out.last_mut() {
            last.text += line;
            last.text.push('\n');
        }
        fresh = line.trim().is_empty();
    }
    for one in &mut out {
        // What was cut off is told to the model in its own words.
        let cut = one.text.rfind(" [cut; history_read ").filter(|at| one.text[*at..].trim_end().ends_with(" for all of it]"));
        if let Some(at) = cut {
            one.text.truncate(at);
        }
        one.text.truncate(one.text.trim_end().len());
    }
    out
}

/// What stands in front of a message from before.
pub fn records(message: &str) -> Vec<Record> {
    if !message.starts_with("<past_records") {
        return vec![];
    }
    let all = message.split_once(">\n").and_then(|(_, rest)| rest.split_once("\n</past_records>")).map(|(all, _)| shown(all));
    all.map_or(vec![], |all| entries(&all, false))
}

/// What one step of an answer looked up.
fn looked<'a>(title: &'a str, said: &'a str) -> Vec<Record> {
    if title.starts_with("history_search") {
        return entries(said, true);
    }
    let id = title.strip_prefix("history_read ").map(|id| id.trim().trim_matches(['[', ']']));
    match id.and_then(named).filter(|_| !said.starts_with("There is no ")) {
        Some(id) => vec![Record { id: id.into(), head: String::new(), text: said.trim().into(), found: true }],
        None => vec![],
    }
}

/// All that an answer knew from before, each thing once. The agents of a swarm look up each other's results, and those are
/// not from before.
pub fn known(m: &Message, agent: bool) -> Vec<Record> {
    let mut all = m.knew.clone();
    for one in m.tools.iter().filter(|_| !agent).flat_map(|t| looked(&t.title, &t.said)) {
        if !all.iter().any(|a| a.id == one.id) {
            all.push(one);
        }
    }
    all
}

/// How many that are. It is asked in each frame, and most answers looked nothing up.
pub fn count(m: &Message, agent: bool) -> usize {
    if agent || !m.tools.iter().any(|t| t.title.starts_with("history_")) { m.knew.len() } else { known(m, agent).len() }
}

pub fn line(n: usize) -> String {
    format!("Knew {n} thing{} from before", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::{Record, count, known, line, records};
    use crate::chat::{Message, Tool, ToolState};

    fn record(id: &str, head: &str, text: &str, found: bool) -> Record {
        Record { id: id.into(), head: head.into(), text: text.into(), found }
    }

    fn step(title: &str, said: &str) -> Tool {
        Tool { id: String::new(), title: title.into(), says: String::new(), args: Default::default(), state: ToolState::Done, said: said.into(), step: Default::default() }
    }

    #[test]
    fn what_came_along_is_read_from_the_message() {
        let text = "<past_records note=\"Facts to check.\">\n[turn:12] 3 Dec asked: Where?\nIn maps.rs.\n\nLine 210.\n… [cut; history_read turn:12 for all of it]\n\n[finding:4/checked] Finding: ParseMap\nIt reads.\n\n[note:02-Notes/a] b.md] Vault note: a] b\nMail \u{2060}@me\n</past_records>\n\nChange it";
        let all = [record("turn:12", "3 Dec asked: Where?", "In maps.rs.\n\nLine 210.\n…", false), record("finding:4", "Finding: ParseMap", "It reads.", false), record("note:02-Notes/a] b.md", "Vault note: a] b", "Mail @me", false)];
        assert_eq!(records(text), all);
        // The end of an old chat has no names in it.
        let old = "<past_records note=\"The end of a chat from Codex\">\n[2026-12-03] User:\nHello\n\nAnswer:\nHi\n</past_records>\n\nGo on";
        assert!([old, "Hello", "<past_records note=\"\">\n[turn:1] a\nb", "Look: <past_records>\n[turn:1] a\nb\n</past_records>"].iter().all(|t| records(t).is_empty()));
    }

    #[test]
    fn what_the_model_looked_up_counts_too_but_not_twice() {
        let mut m = Message::default();
        m.knew = vec![record("turn:12", "a", "b", false)];
        assert_eq!((count(&m, false), known(&m, false).len()), (1, 1));
        m.tools = vec![
            step("history_search maps", "[turn:12] Where?\nIn maps.rs.\n\n[list:3] A list\nx\n\n[turn:14] And then?\nThere."),
            step("history_read turn:15/2", "# turn:15, 2026-12-03\nWords"),
            step("history_read turn:16", "There is no turn:16."),
            step("history_read list:12", "A list"),
            step("read turn:17", "x"),
        ];
        let ids: Vec<_> = known(&m, false).into_iter().map(|r| (r.id, r.found)).collect();
        assert_eq!(ids, [("turn:12".to_string(), false), ("turn:14".into(), true), ("turn:15".into(), true)]);
        assert_eq!((count(&m, false), count(&m, true)), (3, 1));
        assert_eq!([line(1), line(3)], ["Knew 1 thing from before", "Knew 3 things from before"]);
    }
}
