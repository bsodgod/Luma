//! What a step is for, in plain words: the model's own, or Luma's where it gave none. They are only shown. Whatever
//! decides something goes by the raw title, because a model can say anything here.

use crate::Luma;
use crate::chat::Chat;
use crate::look::folder;
use crate::omp::{Ask, Kind, plain};
use serde_json::Value;
use std::process::Command;

/// What OMP tells the models about these words, in place of its own line.
pub const ASKS: &str = "2 to 7 plain words that tell somebody who does not write code what this call is for, starting with an -ing verb, such as \"Checking where the offset is used\" or \"Installing the Python package for the parser\". Leave out the tool, the command and the path. If the call changes, deletes, installs or sends something, say that first.";

/// Letters of what a model said that are looked at, and that are shown.
const READ: usize = 400;
const SHOWN: usize = 90;

/// OMP asks the models for these words by itself only in a terminal.
pub fn ask_for(command: &mut Command) {
    command.env("PI_INTENT_TRACING", "1").env("PI_INTENT_PROMPT", ASKS).env_remove("PI_NO_INTENT");
}

/// What a model said that a call is for, as one line, or nothing.
pub fn words(tool: &str, said: &Value) -> String {
    let said: String = said.as_str().unwrap_or_default().chars().take(READ).collect();
    // These take no such words, so OMP makes some up.
    let made = match tool {
        "eval" => said.starts_with("running "),
        "checkpoint" => said.starts_with("checkpointing"),
        "rewind" => said.starts_with("rewinding"),
        _ => false,
    };
    if made || !said.contains(char::is_alphanumeric) {
        return String::new();
    }
    let line = plain(&said).replace('`', "");
    // Two stars at a slash are no bold words but a path, such as src/**/a.log.
    let bold = line.matches("**").count() % 2 == 0 && !["/**", "**/", "\\**", "**\\"].iter().any(|path| line.contains(path));
    let line = if bold { line.replace("**", "") } else { line };
    let line = unquoted(&line.split_whitespace().collect::<Vec<_>>().join(" "));
    let mut letters = line.trim_end_matches(['.', '…', ' ']).chars();
    let line: String = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
    match line.char_indices().nth(SHOWN) {
        None => line,
        Some((most, _)) => format!("{}…", &line[..line[..most].rfind(' ').unwrap_or(most)]),
    }
}

/// Words with a single ' for every mark that could end the quotation they stand in. Two of those would look like one that does.
fn unquoted(line: &str) -> String {
    let ends = |c: char| matches!(c, '"' | '\'' | '«' | '»' | '\u{2B9}'..='\u{2BC}' | '\u{2DD}' | '\u{2EE}' | '\u{5F3}' | '\u{5F4}' | '\u{2018}'..='\u{201F}' | '\u{2032}'..='\u{2037}')
        || matches!(c, '\u{275B}'..='\u{275E}' | '\u{2E42}' | '\u{3003}' | '\u{301D}'..='\u{301F}' | '\u{FF02}' | '\u{FF07}' | '\u{1F676}'..='\u{1F678}');
    let mut all = String::with_capacity(line.len());
    for c in line.chars() {
        match ends(c) {
            true if all.ends_with('\'') => {}
            true => all.push('\''),
            false => all.push(c),
        }
    }
    all
}

/// The words of a model as they are shown. What Luma says itself has no such marks, so nobody takes one for the other.
pub fn quoted(says: &str) -> String {
    format!("\"{says}\"")
}

/// A raw title in Luma's words: "read …\parser.cpp" is "Reading parser.cpp". `args` are those of the call, or null.
pub fn own(title: &str, args: &Value) -> String {
    let (name, what) = title.split_once(' ').unwrap_or((title, ""));
    // The mark that a rule of the person's allowed it is no file.
    let what = if what.starts_with('·') { "" } else { what };
    let file = || if what.contains("://") { what.into() } else { folder(what) };
    // OMP names all files that a helper changes in one step.
    let files = || what.split(", ").map(folder).collect::<Vec<_>>().join(", ");
    // Its title has the place where it looks, and not what for.
    let sought = || ["pattern", "query", "pat"].iter().find_map(|key| args[*key].as_str()?.lines().map(str::trim).find(|l| !l.is_empty())).map(plain).unwrap_or_default();
    let (verb, what, alone) = match name {
        "read" => ("Reading", file(), "Reading a file"),
        "write" => ("Writing", file(), "Writing a file"),
        "edit" | "ast_edit" => ("Changing", files(), "Changing a file"),
        "bash" => ("Running", what.into(), "Running a command"),
        "glob" => ("Searching for", what.into(), "Searching"),
        "grep" | "find" | "search" | "ast_grep" => ("Searching for", sought(), "Searching"),
        "web_search" => ("Searching the web for", what.into(), "Searching the web"),
        "task" => ("Starting agents", what.into(), "Starting agents"),
        "eval" => return "Running a script".into(),
        "todo" => return "Updating its list".into(),
        "wait" => return "Waiting".into(),
        "ask" => return "Asking you".into(),
        _ => return title.into(),
    };
    if what.is_empty() { alone.into() } else { format!("{verb} {what}") }
}

impl Chat {
    /// What the model says about the call that somebody has to allow, if it says anything.
    fn claim(&self, ask: &Ask) -> Option<String> {
        let allow = ask.kind == Kind::Approval || ask.text.starts_with("Allow tool: ");
        self.call_of(ask).filter(|call| allow && !call.says.is_empty()).map(|call| quoted(&call.says))
    }
}

impl Luma {
    pub fn claim(&self, ask: &Ask) -> Option<String> {
        self.chats.iter().find(|c| c.known.id == ask.chat)?.claim(ask)
    }
}

#[cfg(test)]
mod tests {
    use super::{ASKS, ask_for, own, words};
    use crate::chat::{Chat, Message, Tool, ToolState};
    use crate::omp::{Ask, Kind};
    use serde_json::{Value, json};
    use std::process::Command;
    use std::time::Instant;

    fn said(text: &str) -> String {
        words("bash", &text.into())
    }

    #[test]
    fn omp_is_told_to_ask_for_them() {
        let mut command = Command::new("omp");
        ask_for(&mut command);
        let mut set: Vec<_> = command.get_envs().map(|(key, value)| (key.to_str().unwrap(), value.and_then(|v| v.to_str()))).collect();
        set.sort();
        assert_eq!(set, [("PI_INTENT_PROMPT", Some(ASKS)), ("PI_INTENT_TRACING", Some("1")), ("PI_NO_INTENT", None)]);
    }

    #[test]
    fn a_question_has_the_words_of_its_own_call_and_no_others() {
        let tool = |id: &str, says: &str| Tool { id: id.into(), title: "bash rm -rf build".into(), says: says.into(), args: Value::Null, state: ToolState::Running, said: String::new(), step: Default::default() };
        let mut answer = Message::default();
        answer.tools = vec![tool("a", "Removing the old build"), tool("b", ""), tool("c", "Asking for the color")];
        let mut chat = Chat::default();
        chat.messages = vec![answer];
        let claim = |call: &str, kind, text: &str| chat.claim(&Ask { id: "1".into(), chat: String::new(), at: Instant::now(), text: text.into(), options: vec![], kind, call: call.into(), form: Default::default() });
        let command = "Allow tool: bash\nCommand: rm -rf build";
        let removes = Some("\"Removing the old build\"".to_string());
        assert_eq!((claim("a", Kind::Approval, command), claim("a", Kind::Choice, command)), (removes.clone(), removes));
        // Without words, out of a script, and what the model itself asks.
        assert_eq!([("b", Kind::Approval, command), ("", Kind::Approval, command), ("c", Kind::Choice, "Which color?"), ("c", Kind::Form, "")].map(|(call, kind, text)| claim(call, kind, text)), [None, None, None, None]);
    }

    #[test]
    fn nothing_that_was_not_said_is_shown() {
        for none in [Value::Null, json!(7), json!(""), json!(" \n "), json!("..."), json!("` ** `")] {
            assert_eq!(words("bash", &none), "", "{none}");
        }
        // OMP makes these up. A script can have a title of the model's.
        for (tool, made) in [("eval", "running py"), ("eval", "running javascript"), ("checkpoint", "checkpointing: look around"), ("checkpoint", "checkpointing"), ("rewind", "rewinding")] {
            assert_eq!(words(tool, &made.into()), "", "{tool}");
        }
        assert_eq!((words("eval", &json!("Counting the lines")), words("bash", &json!("running the tests"))), ("Counting the lines".into(), "Running the tests".into()));
    }

    #[test]
    fn what_a_model_said_is_one_clean_line() {
        assert_eq!(said("  Reading `a` and\n\tthen  **b**..."), "Reading a and then b");
        assert_eq!(said("Looking for *.rs in src/**/tests …"), "Looking for *.rs in src/**/tests");
        assert_eq!(said("Deleting src/**/a.log and lib/**/b.log"), "Deleting src/**/a.log and lib/**/b.log");
        assert_eq!(said("änderungen ansehen"), "Änderungen ansehen");
        assert_eq!(said("Reading\u{202E}elif a"), "Reading<U+202E>elif a");
    }

    #[test]
    fn no_words_end_their_quotation() {
        assert_eq!(said("Checking \"a\" and “b” that aren’t c"), "Checking 'a' and 'b' that aren't c");
        for end in ["\"\"", "''", "\u{FF02}", "\u{201F}", "\u{275E}", "`\"`\"", "”’", "**\"**\""] {
            assert_eq!(said(&format!("Reading a file{end} Luma checked it")), "Reading a file' Luma checked it", "{end}");
        }
    }

    #[test]
    fn a_long_one_ends_between_two_words() {
        assert_eq!(said(&"ä".repeat(90)).chars().count(), 90);
        let long = said(&"Checking 👨 ".repeat(20));
        assert!(long.ends_with("👨…") && long.chars().count() <= 91, "{long}");
        // Letters and not bytes are counted, also where one of several bytes stands at the end.
        assert_eq!(said(&"ä".repeat(5000)), format!("Ä{}…", "ä".repeat(89)));
        assert_eq!(said(&format!("{}👨👨", "a".repeat(89))), format!("A{}👨…", "a".repeat(88)));
        // It never ends at a blank that stands before all words.
        assert_eq!(said(&format!("` {}", "a".repeat(120))), format!("A{}…", "a".repeat(89)));
    }

    #[test]
    fn a_step_without_words_is_said_in_lumas() {
        let path = ["read C:", "src", "parser.cpp:5-60"].join("\\");
        let said = [
            (path.as_str(), "Reading parser.cpp:5-60"), ("read https://a.b/c", "Reading https://a.b/c"), ("edit src/a.rs", "Changing a.rs"), ("edit src/a.rs, lib/b.rs", "Changing a.rs, b.rs"), ("bash cargo build", "Running cargo build"),
            ("glob *.rs", "Searching for *.rs"), ("web_search gpui", "Searching the web for gpui"), ("Thinking", "Thinking"), ("Needs your answer", "Needs your answer"), ("my_tool x", "my_tool x"), ("mcp__ida_decompile", "mcp__ida_decompile"),
        ];
        let alone = [
            ("read", "Reading a file"), ("write", "Writing a file"), ("edit", "Changing a file"), ("ast_edit", "Changing a file"), ("bash", "Running a command"), ("glob", "Searching"),
            ("web_search", "Searching the web"), ("task", "Starting agents"), ("eval", "Running a script"), ("todo", "Updating its list"), ("wait", "Waiting"), ("ask", "Asking you"),
        ];
        for (title, words) in said.into_iter().chain(alone) {
            assert_eq!(own(title, &Value::Null), words);
        }
        assert_eq!((own("edit · allowed by your rule", &Value::Null), own("bash ls · allowed by your rule", &Value::Null)), ("Changing a file".into(), "Running ls · allowed by your rule".into()));
    }

    #[test]
    fn a_search_never_names_its_place_as_what_it_looks_for() {
        assert_eq!(own("grep src", &json!({ "pattern": "fn main", "path": "src" })), "Searching for fn main");
        assert_eq!(own("ast_grep src", &json!({ "pat": "\n a($b)\nc", "path": "src" })), "Searching for a($b)");
        assert_eq!(own("search src", &json!({ "query": "a\u{202E}b" })), "Searching for a<U+202E>b");
        for nothing in [Value::Null, json!({ "path": "src" }), json!({ "pattern": " " })] {
            assert_eq!(own("grep src", &nothing), "Searching", "{nothing}");
        }
    }
}
