//! The MCP servers, as a phone gets them. Their addresses, programs and secrets stay on the PC.

use super::Mcp;
use crate::Luma;
use crate::hub::Snapshot;
use crate::phone::{Back, UNKNOWN};
use gpui_kit::{Context, Window};
use serde_json::{Value, json};

const GONE: &str = "This server is not there any more.";

/// What Luma keeps about a server, as far as it is for a phone.
fn told(s: &Snapshot, id: &str, m: &Mcp) -> Value {
    let route = |id: &String| match s.categories.get(id).map(|r| &r.label).filter(|l| !l.is_empty()) {
        _ if id == "*" => "All routes".to_string(),
        label => label.unwrap_or(id).clone(),
    };
    let missing: Vec<_> = m.secret_env_keys.iter().filter(|key| !m.secret_env_status.get(*key).is_some_and(|s| s.has_value)).collect();
    json!({ "id": id, "name": m.name.as_deref().filter(|n| !n.is_empty()).unwrap_or(id), "about": m.description, "tools": m.tools(), "routes": m.categories.iter().map(route).collect::<Vec<_>>(), "missing": missing })
}

/// What became of a test, in Luma's own words, for the backend's can name the address or the program.
fn tried(status: &str, tools: Option<u64>) -> Result<String, String> {
    match (status, tools) {
        ("online" | "ready", Some(1)) => Ok("It works and has 1 tool.".into()),
        ("online" | "ready", Some(n)) if n > 0 => Ok(format!("It works and has {n} tools.")),
        ("online" | "ready", _) => Ok("It works, but has no tools.".into()),
        ("offline", _) => Err("It cannot be reached from the PC.".into()),
        ("missing", _) => Err("Its program was not found on the PC.".into()),
        _ => Err("It is there, but gave no answer.".into()),
    }
}

impl Luma {
    pub fn told_mcps(&self) -> Value {
        let s = &self.state.snapshot;
        let one = |(id, m): (&String, &Mcp)| {
            let mut out = told(s, id, m);
            (out["on"], out["state"], out["busy"]) = (self.mcp_on(id, m.enabled).into(), self.mcp_state(id, m).into(), self.tries_mcp(id).into());
            out
        };
        json!({ "mcps": s.mcps.iter().map(one).collect::<Vec<_>>() })
    }

    pub fn mcp_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = with["id"].as_str().filter(|id| self.state.snapshot.mcps.contains_key(*id)).map(str::to_string) else { return back.no(GONE) };
        match (what, with["on"].as_bool()) {
            ("switch", Some(on)) => self.put_mcp(id, on, window, cx, |_, answer, _, _| back.done(answer.map(drop))),
            ("test", _) if self.tries_mcp(&id) => back.no("It is being tested already."),
            ("test", _) => {
                // What the backend says starts like this, with one word for how it went.
                let head = format!("{id}: ");
                self.try_mcp(id, window, cx, move |_, answer, _, _| {
                    let said = match &answer {
                        Ok(answer) => tried(answer.data["result"]["status"].as_str().unwrap_or_default(), answer.data["result"]["toolCount"].as_u64()),
                        Err(why) => match why.strip_prefix(&head).and_then(|line| line.split(' ').next()) {
                            Some(status) => tried(status, None),
                            None => Err(why.clone()),
                        },
                    };
                    back.give(said.map(|said| json!({ "said": said })));
                });
            }
            _ => back.no(UNKNOWN),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{told, tried};
    use crate::hub::Snapshot;
    use serde_json::{from_value, json};

    #[test]
    fn a_phone_sees_which_secrets_are_missing_and_nothing_to_steal() {
        let s: Snapshot = from_value(json!({
            "categories": { "coding": { "label": "Coding" } },
            "mcps": {
                "git": { "id": "git", "name": "Git", "description": "Reads code", "categories": ["coding", "gone"], "transport": "stdio", "command": "C:\\Users\\me\\x.exe", "args": ["--token", "abc"], "secretEnvKeys": ["TOKEN", "OTHER"], "secretEnvStatus": { "OTHER": { "hasValue": true } }, "toolCount": 3 },
                "web": { "id": "web", "categories": ["*"], "transport": "http", "url": "https://me:abc@host/mcp", "toolCount": 0 },
            },
        }))
        .unwrap();
        let see = |id: &str| told(&s, id, &s.mcps[id]);
        assert_eq!(see("git"), json!({ "id": "git", "name": "Git", "about": "Reads code", "tools": 3, "routes": ["Coding", "gone"], "missing": ["TOKEN"] }));
        assert_eq!(see("web"), json!({ "id": "web", "name": "web", "about": "", "tools": null, "routes": ["All routes"], "missing": [] }));
    }

    #[test]
    fn a_test_ends_in_plain_words() {
        assert_eq!([tried("online", Some(5)), tried("ready", Some(1))], ["It works and has 5 tools.", "It works and has 1 tool."].map(|said| Ok(said.into())));
        assert!(["offline", "missing", "unknown", ""].iter().all(|status| tried(status, Some(5)).is_err()));
    }
}
