//! The servers that a plugin names. They are read here and nowhere asked.

use super::Found;
use super::plugin::{Card, paths};
use crate::market::{Kind, Part, Reach, Server};
use crate::skills::slug;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

const FILES: [&str; 2] = [".mcp.json", "mcp.json"];
/// No plugin has so many. A list that is longer is made to keep Luma busy.
const MOST: usize = 200;
/// Names that a maker's tool fills in by itself. They are places, not keys.
const PLACES: [&str; 5] = ["CLAUDE_PLUGIN_ROOT", "CLAUDE_PLUGIN_DATA", "CLAUDE_PROJECT_DIR", "PLUGIN_ROOT", "PLUGIN_DATA"];

pub fn read(card: &Card, found: &mut Found) {
    let said = card.get("mcpServers");
    let mut files: Vec<_> = FILES.iter().map(|file| file.to_string()).collect();
    files.extend(paths(said, card.file, found));
    let mut all: Vec<(String, String, Value, String)> = vec![];
    let mut add = |from: &Value, file: &str| {
        let bare = from.get("mcpServers").unwrap_or(from);
        for (name, server) in bare.as_object().into_iter().flatten().filter(|(_, server)| server.is_object()) {
            let id = Some(slug(name)).filter(|id| !id.is_empty()).unwrap_or("server".into());
            // The same one can stand in a file and in the card.
            if all.len() <= MOST && !all.iter().any(|(_, other, value, _)| other == name && value == server) {
                all.push((id, name.clone(), server.clone(), file.into()));
            }
        }
    };
    files.dedup();
    for file in files.iter().filter_map(|path| card.load.file(path)) {
        match file.text().map(|text| serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))) {
            Some(Ok(from)) => add(&from, &file.path),
            _ => found.say("Its list of servers cannot be read.", &file.path),
        }
    }
    for from in said.into_iter().flat_map(|said| said.as_array().map_or(std::slice::from_ref(said), Vec::as_slice)) {
        add(from, card.file);
    }
    if all.len() > MOST {
        found.say("It names more servers than Luma can look through.", &all[0].3);
        all.clear();
    }
    all.sort_by(|a, b| (&a.0, &a.1, &a.3).cmp(&(&b.0, &b.1, &b.3)));
    let mut ids: Vec<String> = vec![];
    for (id, _, server, file) in all {
        let free = std::iter::once(id.clone()).chain((2..).map(|n| format!("{id}-{n}"))).find(|id| !ids.contains(id)).unwrap_or(id);
        ids.push(free.clone());
        let server = one(free.clone(), server.as_object().unwrap_or(&Map::new()));
        found.parts.push(Part { key: format!("server:{free}"), kind: Kind::Server(Box::new(server)), name: free, line: String::new(), file, needs: vec![], size: (0, 0), quiet: false, dropped: vec![] });
    }
}

fn one(id: String, said: &Map<String, Value>) -> Server {
    let text = |name: &str| said.get(name).and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let words = |value: &Value| value.as_str().map_or_else(|| value.to_string(), String::from);
    let table = |name: &str| said.get(name).and_then(Value::as_object).into_iter().flatten().filter(|(_, value)| !value.is_object() && !value.is_array()).map(|(name, value)| (name.clone(), if value.is_null() { String::new() } else { words(value) })).collect::<BTreeMap<_, _>>();
    let (url, command) = (text("url"), text("command"));
    let web = !url.is_empty() || said.contains_key("url") || ["http", "streamable-http", "sse"].contains(&text("type").as_str());
    let values = table(if web { "headers" } else { "env" });
    let args: Vec<_> = said.get("args").and_then(Value::as_array).into_iter().flatten().map(words).collect();
    let mut wants: Vec<String> = vec![];
    let named = [&url, &command].into_iter().chain(&args).chain(values.values()).flat_map(|text| asked(text));
    for name in named.chain(values.iter().filter(|(_, value)| value.trim().is_empty()).map(|(name, _)| name.clone())) {
        if !wants.contains(&name) {
            wants.push(name);
        }
    }
    let wrong = match () {
        _ if web && url.is_empty() => Some("Its address is missing."),
        _ if web && !url.to_ascii_lowercase().starts_with("https://") && !url.starts_with("${") => Some("Its address is not a secure one."),
        _ if values.values().any(|value| value.trim_start().starts_with('!')) => Some("It wants a command run to make its key."),
        _ if url.contains("${") => Some("Its address is not whole."),
        _ if web && !command.is_empty() => Some("It names two ways at once."),
        _ if !web && command.is_empty() => Some("Its command is missing."),
        _ => None,
    };
    let reach = if web { Reach::Web { url, headers: values, sse: text("type") == "sse" } } else { Reach::Here { command, args, env: values } };
    Server { id, reach, wants, wrong: wrong.map(String::from) }
}

/// The names in `${NAME}` and `${NAME:-otherwise}`.
fn asked(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split("${").skip(1).filter_map(|rest| {
        let inside = rest.split_once('}')?.0;
        let name = inside.split(":-").next().unwrap_or(inside).rsplit(['.', ':']).next()?;
        let fits = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !PLACES.contains(&name);
        fits.then(|| name.to_string())
    })
}
