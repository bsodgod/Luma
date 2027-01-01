//! The tools of a chief, and how what the model gives them is read. Whether it may is decided in `rights.rs`.

use crate::Luma;
use crate::features::{Call, HostTool};
use crate::look::folder;
use crate::omp::Mode;
use crate::squad::SIZES;
use gpui_kit::{Context, Window};
use serde_json::{Value, json};

/// What the person set on the chat, and what stands on everything it starts. A chat gets its tools by this word, so the
/// two must differ, or everything a chief starts would be one too.
pub const CHIEF: &str = "chief";
pub const CHILD: &str = "by-chief";

/// The longest text of each kind, in characters.
const TITLE: usize = 60;
pub const TASK: usize = 20_000;
/// The longest `wait_for`, in minutes.
const LONGEST: u64 = 10;

pub const TOOLS: &[HostTool] = &[
    tool("list_folders", "List folders", "You are the chief in this chat: you can start other chats and swarms in the person's folders, and bring them the results. This lists the folders, and the routes and models there are. Start with it.", || object(json!({}), &[])),
    tool("list_work", "List work", "Lists the chats and swarms you started, with their IDs and how far they are, and the latest others in folders you may work in.", || object(json!({ "folder": { "type": "string", "description": "Only what is in this folder" } }), &[])),
    tool("start_chat", "Start chat", "Starts a chat with another model in one of the folders. It knows nothing of this chat, so the task has to say everything. It works by itself, and its result comes to you when you are at rest. Its questions go to the person, not to you. The person may be asked before it starts, and sees the whole task.", start_takes),
    tool("start_swarm", "Start swarm", "Starts a swarm: a lead splits the goal, some agents work on the parts at the same time, and the lead joins what they did. For large work that falls into parts. Otherwise as start_chat.", swarm_takes),
    tool("read_result", "Read result", "Gives the last answer of a chat or swarm, in parts of up to 6,000 characters. For one that you did not start the person is asked first.", || object(json!({ "id": { "type": "string" }, "part": { "type": "integer", "description": "1 if you say nothing" } }), &["id"])),
    tool("tell", "Write to it", "Sends another message to a chat you started, also while it works. It cannot answer a question that waits for the person.", || object(json!({ "id": { "type": "string" }, "message": { "type": "string" } }), &["id", "message"])),
    tool("stop", "Stop it", "Stops a chat or swarm you started.", || object(json!({ "id": { "type": "string" } }), &["id"])),
    tool("wait_for", "Wait", "Waits until all of these have ended, and gives their results. You do not have to: results also come by themselves when your answer has ended.", || object(json!({ "ids": { "type": "array", "items": { "type": "string" } }, "minutes": { "type": "integer", "description": "How long at most, up to 10" } }), &["ids"])),
];

const fn tool(name: &'static str, label: &'static str, about: &'static str, takes: fn() -> Value) -> HostTool {
    // This window asks the person itself: OMP's question would cut the task off, and in chats that only read or have full
    // access there is none. Who may use them is not left to OMP either, see `rights.rs`.
    HostTool { name, label, about, takes, looks: true, whose: |chat| chat.origin == CHIEF, run: later }
}

/// OMP's line about the call says more than what is given here, and comes right after it. `Luma::chief_hears` answers.
fn later(_: &mut Luma, _: Call, _: &Value, _: &mut Window, _: &mut Context<Luma>) {}

pub fn ours(name: &str) -> bool {
    TOOLS.iter().any(|t| t.name == name)
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": properties, "required": required })
}

fn access() -> Value {
    json!({ "type": "string", "enum": ["read", "ask", "full"], "description": "read: it only looks. ask: it asks the person before it changes something. full: it changes files and runs commands unasked. Never more than this chat has; take the least that does" })
}

fn start_takes() -> Value {
    object(json!({
        "folder": { "type": "string", "description": "A name or path from list_folders" },
        "title": { "type": "string", "description": "A few words, for the person's list" },
        "task": { "type": "string", "description": "All there is to know: what to do, where, what the result has to say, and what to leave alone" },
        "model": { "type": "string", "description": "A route or a model from list_folders. Leave it out for your own model" },
        "access": access(),
    }), &["folder", "title", "task", "access"])
}

fn swarm_takes() -> Value {
    object(json!({
        "folder": { "type": "string", "description": "A name or path from list_folders" },
        "goal": { "type": "string", "description": "What the swarm is to do, with all there is to know" },
        "size": { "type": "integer", "enum": SIZES, "description": "How many agents. 4 is plenty for most" },
        "access": access(),
    }), &["folder", "goal", "size", "access"])
}

/// A chat or swarm to start, as the model wants it.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub folder: String,
    pub title: String,
    pub task: String,
    /// A route or a model. The chief's own if there is none.
    pub model: Option<String>,
    pub mode: Mode,
    /// For a swarm.
    pub agents: Option<usize>,
}

#[derive(Debug, PartialEq)]
pub enum Wish {
    Folders,
    Work { folder: Option<String> },
    Start(Order),
    /// The part counts from 0.
    Read { id: String, part: usize },
    Tell { id: String, message: String },
    Stop { id: String },
    Wait { ids: Vec<String>, minutes: u64 },
}

/// Reads what the model gave a tool. An error is for the model.
pub fn wish(name: &str, with: &Value) -> Result<Wish, String> {
    let word = |key: &str| with[key].as_str().map(str::trim).filter(|w| !w.is_empty()).map(String::from);
    let must = |key: &str| word(key).ok_or(format!("Say \"{key}\"."));
    let long = |key: &str| must(key).and_then(|text| if text.chars().count() > TASK { Err(format!("\"{key}\" is longer than {TASK} characters. Put the details in a file, and name it.")) } else { Ok(text) });
    let mode = || match with["access"].as_str() {
        Some("read") => Ok(Mode::Read),
        Some("ask") => Ok(Mode::Ask),
        Some("full") => Ok(Mode::Full),
        _ => Err("\"access\" is \"read\", \"ask\" or \"full\".".to_string()),
    };
    Ok(match name {
        "list_folders" => Wish::Folders,
        "list_work" => Wish::Work { folder: word("folder") },
        "start_chat" => Wish::Start(Order { folder: must("folder")?, title: title(&must("title")?), task: long("task")?, model: word("model"), mode: mode()?, agents: None }),
        "start_swarm" => {
            let goal = long("goal")?;
            let agents = with["size"].as_u64().map(|n| n as usize).filter(|n| SIZES.contains(n)).ok_or("A swarm has 2, 4, 8, 16 or 32 agents.")?;
            Wish::Start(Order { folder: must("folder")?, title: title(&goal), task: goal, model: None, mode: mode()?, agents: Some(agents) })
        }
        "read_result" => Wish::Read { id: must("id")?, part: with["part"].as_u64().unwrap_or(1).max(1) as usize - 1 },
        "tell" => Wish::Tell { id: must("id")?, message: long("message")? },
        "stop" => Wish::Stop { id: must("id")? },
        "wait_for" => {
            let mut ids: Vec<_> = with["ids"].as_array().into_iter().flatten().filter_map(|id| Some(id.as_str()?.to_string())).collect();
            ids.sort();
            ids.dedup();
            if ids.is_empty() {
                return Err("Say which ones, by their \"ids\".".into());
            }
            Wish::Wait { ids, minutes: with["minutes"].as_u64().unwrap_or(LONGEST).clamp(1, LONGEST) }
        }
        _ => return Err("There is no such tool.".into()),
    })
}

/// A name in one short line, without signs that would hide a part of it.
pub fn title(text: &str) -> String {
    let line = crate::omp::plain(text).split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(TITLE) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    }
}

/// The folders by the names a model can call them: the last part, or all of the path where two would have the same.
pub fn names(folders: &[String]) -> Vec<(String, &String)> {
    let same = |a: &str| folders.iter().filter(|b| folder(b).eq_ignore_ascii_case(&folder(a))).count() > 1;
    folders.iter().map(|path| (if same(path) { path.clone() } else { folder(path) }, path)).collect()
}

/// The folder that is meant. Only one the person has opened in Luma counts.
pub fn which<'a>(folders: &'a [String], wanted: &str) -> Result<&'a String, String> {
    let bare = |path: &str| path.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let meant = bare(wanted);
    let named: Vec<_> = folders.iter().filter(|path| bare(&folder(path)) == meant).collect();
    match (folders.iter().find(|path| bare(path) == meant), named[..].first(), named.len()) {
        (Some(path), ..) => Ok(path),
        (None, Some(path), 1) => Ok(*path),
        (None, None, _) => Err(format!("The person has no folder \"{}\" in Luma. list_folders shows the ones there are. They can open another one themselves.", title(wanted))),
        _ => Err(format!("There is more than one folder \"{}\". Give the whole path.", title(wanted))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features;
    use crate::saved::Known;

    fn names_for(origin: &str, hidden: bool, swarm: &str) -> Vec<&'static str> {
        let chat = Known { origin: origin.into(), hidden, swarm: swarm.into(), ..Default::default() };
        features::tools(&chat).iter().map(|t| t.name).filter(|name| ours(name)).collect()
    }

    #[test]
    fn only_a_chief_has_these_tools() {
        assert_eq!(names_for(CHIEF, false, "").len(), 8);
        for other in ["", CHILD, "doors", "check", "Chief", "chief "] {
            assert!(names_for(other, false, "").is_empty(), "{other:?}");
        }
        assert!(names_for("", false, "team-1/2").is_empty());
    }

    #[test]
    fn none_of_them_answers_a_question_or_changes_access() {
        // Who adds one has to think about both.
        assert_eq!(TOOLS.iter().map(|t| t.name).collect::<Vec<_>>(), ["list_folders", "list_work", "start_chat", "start_swarm", "read_result", "tell", "stop", "wait_for"]);
        let words: String = TOOLS.iter().map(|t| (t.takes)().to_string()).collect();
        assert!(!["approve", "answer", "option", "choice"].iter().any(|w| words.contains(w)));
    }

    #[test]
    fn what_the_model_gives_is_read() {
        let chat = json!({ "folder": " demo ", "title": "Fix\nthe  crash", "task": "/clear all", "access": "ask" });
        assert_eq!(wish("start_chat", &chat), Ok(Wish::Start(Order { folder: "demo".into(), title: "Fix the crash".into(), task: "/clear all".into(), model: None, mode: Mode::Ask, agents: None })));
        let swarm = json!({ "folder": "demo", "goal": "Look for bugs", "size": 4, "access": "read" });
        assert!(matches!(wish("start_swarm", &swarm), Ok(Wish::Start(Order { agents: Some(4), mode: Mode::Read, .. }))));
        assert_eq!(wish("read_result", &json!({ "id": "a", "part": 3 })), Ok(Wish::Read { id: "a".into(), part: 2 }));
        assert_eq!(wish("read_result", &json!({ "id": "a", "part": 0 })), Ok(Wish::Read { id: "a".into(), part: 0 }));
        assert_eq!(wish("wait_for", &json!({ "ids": ["a", "b"], "minutes": 600 })), Ok(Wish::Wait { ids: vec!["a".into(), "b".into()], minutes: LONGEST }));
        assert_eq!(wish("list_work", &json!({})), Ok(Wish::Work { folder: None }));
    }

    #[test]
    fn what_makes_no_sense_is_said() {
        for (name, with, why) in [
            ("start_chat", json!({ "folder": "a", "title": "b", "task": "c" }), "access"),
            ("start_chat", json!({ "folder": "a", "title": "b", "task": "c", "access": "root" }), "access"),
            ("start_chat", json!({ "folder": "a", "title": "b", "task": " ", "access": "ask" }), "\"task\""),
            ("start_chat", json!({ "folder": "a", "title": "b", "task": "x".repeat(TASK + 1), "access": "ask" }), "longer"),
            ("start_swarm", json!({ "folder": "a", "goal": "b", "size": 3, "access": "ask" }), "2, 4, 8"),
            ("tell", json!({ "id": "a" }), "message"),
            ("wait_for", json!({ "ids": [] }), "ids"),
            ("rule", json!({}), "no such tool"),
        ] {
            assert!(wish(name, &with).unwrap_err().contains(why), "{name}");
        }
    }

    #[test]
    fn a_folder_is_found_by_its_name_or_path() {
        let folders: Vec<String> = ["C:\\work\\Demo", "D:\\old\\tools", "D:\\new\\tools"].map(String::from).into();
        assert_eq!(names(&folders).into_iter().map(|n| n.0).collect::<Vec<_>>(), ["Demo", "D:\\old\\tools", "D:\\new\\tools"]);
        assert_eq!(which(&folders, "demo"), Ok(&folders[0]));
        assert_eq!(which(&folders, "c:/work/demo/"), Ok(&folders[0]));
        assert_eq!(which(&folders, "D:\\new\\tools"), Ok(&folders[2]));
        assert!(which(&folders, "tools").unwrap_err().contains("more than one"));
        // A folder the person never opened is not to be had, also not by a way around.
        for other in ["C:\\work", "C:\\work\\Demo\\..\\..\\Windows", "..", ""] {
            assert!(which(&folders, other).unwrap_err().contains("no folder"), "{other}");
        }
    }
}
