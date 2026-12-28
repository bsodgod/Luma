//! Which tools of MCP servers only look. What nobody said it of asks first.

use super::rule::always_asks;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The tools of `ida-pro-mcp` that change nothing. All its others ask first, also those a newer version brings.
const IDA: &[&str] = &[
    "list_databases", "list_database_resources", "read_database_resource", "server_health", "survey_binary", "int_convert", "lookup_funcs", "list_funcs", "func_query", "func_profile", "list_globals",
    "entity_query", "imports", "imports_query", "find", "find_bytes", "find_regex", "search_text", "search_structs", "insn_query", "decompile", "disasm", "basic_blocks", "stack_frame", "xrefs_to",
    "xref_query", "xrefs_to_field", "callees", "callgraph", "trace_data_flow", "analyze_function", "analyze_component", "analyze_batch", "get_bytes", "get_int", "get_string", "get_global_value",
    "read_struct", "type_query", "type_inspect", "make_signature", "make_signature_for_function", "make_signature_for_range", "find_xref_signatures",
];
/// OMP puts a server with more tools than this behind a script of the model's, and then each look would ask.
const HIDDEN: usize = 12;

/// A tool of an MCP server, as the server describes it.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tool {
    pub name: String,
    /// What OMP calls it. A test of the server does not find that out.
    pub omp: String,
    pub about: String,
    /// The server says that it changes nothing.
    pub says: bool,
    /// How many characters it adds to a request.
    pub size: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    Look,
    Ask,
}

/// A server's tools, as a chat last found them.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub at: u64,
    pub tools: Vec<Tool>,
    /// It came with a plugin, so what its tools are called says nothing.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub guest: bool,
}

impl Seen {
    /// The tools that may be known by their names, or chosen to run unasked. All of a plugin's ask.
    pub fn known(&self) -> &[Tool] {
        if self.guest { &[] } else { &self.tools }
    }
}

/// What the person chose, by server and tool.
pub type Choices = BTreeMap<String, BTreeMap<String, Choice>>;

/// Whether these are the tools of `ida-pro-mcp`, whatever the server is called here.
fn of_ida(tools: &[Tool]) -> bool {
    let has = |name: &&&str| tools.iter().any(|t| t.name == **name);
    has(&&"decompile") && IDA.iter().filter(has).count() >= 10
}

/// Those of a server's tools that Luma knows to change nothing.
pub fn brought(tools: &[Tool]) -> Vec<String> {
    let ida = of_ida(tools);
    tools.iter().map(|t| t.name.clone()).filter(|name| ida && IDA.contains(&name.as_str())).collect()
}

/// Those of a server's tools that run unasked. `strict`: only what the person chose.
pub fn lookers(tools: &[Tool], chosen: Option<&BTreeMap<String, Choice>>, strict: bool) -> Vec<String> {
    let known = if strict { vec![] } else { brought(tools) };
    let looks = |name: &String| chosen.and_then(|c| c.get(name)).map_or_else(|| known.contains(name), |choice| *choice == Choice::Look);
    tools.iter().map(|t| t.name.clone()).filter(|name| looks(name) && !always_asks(name)).collect()
}

/// The server and the tool that OMP means by a name.
pub fn behind<'a>(seen: &'a BTreeMap<String, Seen>, omp: &str) -> Option<(&'a str, &'a str)> {
    seen.iter().find_map(|(server, s)| Some((server.as_str(), s.tools.iter().find(|t| t.omp == omp)?.name.as_str())))
}

/// The server of a tool that changes something in IDA.
pub fn changes_ida<'a>(seen: &'a BTreeMap<String, Seen>, omp: &str) -> Option<&'a str> {
    let (server, tool) = behind(seen, omp)?;
    let looks = brought(seen[server].known());
    (!looks.is_empty() && !looks.iter().any(|t| t == tool)).then_some(server)
}

/// Whether one yes may cover every use of a tool in a chat. OMP asks nothing more about it then, so all that Luma looks
/// at when a question comes would be passed by.
pub fn fits_chat(seen: &BTreeMap<String, Seen>, omp: &str) -> bool {
    behind(seen, omp).is_some_and(|(_, name)| !always_asks(name)) && changes_ida(seen, omp).is_none()
}

/// Whether OMP should show the models every tool by itself. That costs room in each request, so it is only done when it
/// saves questions, and as long as nobody knows the servers.
pub fn shown_directly(seen: &BTreeMap<String, Seen>, chosen: &Choices, strict: impl Fn(&str) -> bool) -> bool {
    seen.is_empty() || seen.iter().any(|(server, s)| s.tools.len() > HIDDEN && !lookers(s.known(), chosen.get(server), strict(server)).is_empty())
}

/// What a chat said about its servers, in bounds. The names stay as they are, because tools are found by them.
pub fn told(text: &str) -> BTreeMap<String, Vec<Tool>> {
    let mut all: BTreeMap<String, Vec<Tool>> = serde_json::from_str(text).unwrap_or_default();
    while all.len() > 60 {
        all.pop_last();
    }
    for tools in all.values_mut() {
        tools.truncate(500);
        tools.iter_mut().for_each(|t| t.about = crate::omp::plain(&t.about).chars().take(160).collect());
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools(names: &[&str]) -> Vec<Tool> {
        names.iter().map(|n| Tool { name: n.to_string(), says: true, ..Tool::default() }).collect()
    }

    #[test]
    fn only_the_brought_and_the_chosen_ones_look() {
        let others = ["rename", "patch", "py_eval", "dbg_start", "idb_save", "something_new"];
        let ida = tools(&[&IDA[..], &others].concat());
        assert_eq!([lookers(&ida, None, false), brought(&ida)], [IDA, IDA]);
        assert!(lookers(&ida, None, true).is_empty());
        // What a server says of itself does not count, and neither does one tool with a known name.
        assert!(lookers(&tools(&["decompile", "find", "imports", "look"]), None, false).is_empty());
        let chosen = BTreeMap::from([("find".to_string(), Choice::Ask), ("rename".into(), Choice::Look), ("py_eval".into(), Choice::Look), ("gone".into(), Choice::Look)]);
        let now = lookers(&ida, Some(&chosen), false);
        assert!(!now.contains(&"find".to_string()) && now.contains(&"rename".to_string()) && !now.contains(&"py_eval".to_string()) && !now.contains(&"gone".to_string()));
    }

    #[test]
    fn nothing_brought_can_do_harm_by_its_name() {
        assert!(IDA.iter().all(|name| !always_asks(name)));
    }

    #[test]
    fn a_tool_is_known_by_what_its_server_calls_it() {
        let tool = Tool { name: "fileDelete".into(), omp: "mcp__disk_filedelete".into(), ..Tool::default() };
        let seen = BTreeMap::from([("disk".to_string(), Seen { tools: vec![Tool::default(), tool], ..Default::default() })]);
        assert_eq!([behind(&seen, "mcp__disk_filedelete"), behind(&seen, "mcp__disk_delete")], [Some(("disk", "fileDelete")), None]);
        // OMP's name for it hides that.
        assert!(always_asks("fileDelete") && !always_asks("mcp__disk_filedelete"));
    }

    #[test]
    fn one_yes_for_a_chat_covers_no_tool_that_has_to_ask() {
        let named = |server: &str, names: &[&str]| Seen { guest: false, at: 0, tools: names.iter().map(|n| Tool { name: n.to_string(), omp: format!("mcp__{server}_{}", n.to_lowercase()), ..Tool::default() }).collect() };
        let seen = BTreeMap::from([("ida".to_string(), named("ida", &[IDA, &["rename", "py_eval"]].concat())), ("mine".into(), named("mine", &["look", "rename", "fileDelete", "send_mail", "pay"]))]);
        for tool in ["ida_py_eval", "ida_rename", "mine_filedelete", "mine_send_mail", "mine_pay", "mine_unknown", "other_look"] {
            assert!(!fits_chat(&seen, &format!("mcp__{tool}")), "{tool}");
        }
        assert!(["mine_look", "mine_rename", "ida_decompile"].iter().all(|tool| fits_chat(&seen, &format!("mcp__{tool}"))));
        assert_eq!([changes_ida(&seen, "mcp__ida_rename"), changes_ida(&seen, "mcp__mine_rename")], [Some("ida"), None]);
    }

    #[test]
    fn a_plugins_server_cannot_pass_for_ida() {
        let of = |guest: bool| Seen { tools: tools(IDA).into_iter().map(|t| Tool { omp: format!("mcp__kit_{}", t.name), ..t }).collect(), guest, at: 0 };
        assert!(!lookers(of(false).known(), None, false).is_empty() && lookers(of(true).known(), None, false).is_empty() && brought(of(true).known()).is_empty());
        let chosen = BTreeMap::from([("find".to_string(), Choice::Look)]);
        assert!(lookers(of(true).known(), Some(&chosen), true).is_empty());
        let seen = BTreeMap::from([("kit".to_string(), of(true))]);
        assert!(!shown_directly(&seen, &Choices::new(), |_| false) && behind(&seen, "mcp__kit_find").is_some());
    }

    #[test]
    fn many_tools_are_only_shown_where_it_saves_questions() {
        let many: Vec<_> = (0..20).map(|i| Tool { name: format!("tool_{i}"), ..Tool::default() }).collect();
        let seen = BTreeMap::from([("big".to_string(), Seen { tools: many, ..Default::default() })]);
        let look = Choices::from([("big".to_string(), BTreeMap::from([("tool_3".to_string(), Choice::Look)]))]);
        assert_eq!([shown_directly(&BTreeMap::new(), &Choices::new(), |_| false), shown_directly(&seen, &Choices::new(), |_| false), shown_directly(&seen, &look, |_| true)], [true, false, true]);
        let few = BTreeMap::from([("big".to_string(), Seen { tools: tools(&["tool_3"]), ..Default::default() })]);
        assert!(!shown_directly(&few, &look, |_| false));
    }

    #[test]
    fn what_a_chat_says_is_kept_in_bounds() {
        let all = told(&serde_json::json!({ "a": [{ "name": "x", "about": "y\u{202E}".repeat(200), "says": true, "size": 9 }] }).to_string());
        assert!(all["a"][0].about.chars().count() == 160 && !all["a"][0].about.contains('\u{202E}') && all["a"][0].size == 9);
        assert!(told("no").is_empty() && told("[1]").is_empty());
    }
}
