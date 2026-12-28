//! What is in a loaded thing: its parts, what stays packed, what this PC must have for it, and what is odd about it. Bytes
//! go in and an answer comes out, the same one each time, because what is added has to be what the page showed.

mod plugin;
mod servers;

use super::plain::seen;
use super::{File, Kind, Load, Look, Maker, Odd, Part, Stuff, What, known, names, odd, picks};
use crate::skills::{Paper, tokens};

const MAIN: &str = "SKILL.md";
/// What somebody has to install for a program, by how it ends. Node is there already.
const NEEDS: [(&[&str], &str); 5] = [(&["py", "pyw"], "Python"), (&["rb"], "Ruby"), (&["jar", "java"], "Java"), (&["php"], "PHP"), (&["sh", "bash", "zsh"], "Git for Windows")];
/// Commands that Windows does not have.
const FOREIGN: [&str; 7] = ["brew", "apt-get", "osascript", "pbcopy", "launchctl", "systemctl", "xdg-open"];

/// How a line begins on a path that leads out of the thing.
pub const OUTSIDE: &str = "Its card names a place outside: ";

/// The parts of a thing, and what turned out to be odd while they were read.
#[derive(Default)]
struct Found {
    parts: Vec<Part>,
    odd: Vec<Odd>,
}

impl Found {
    fn say(&mut self, words: impl Into<String>, file: &str) {
        self.odd.push(Odd { words: words.into(), file: file.into(), ..Default::default() });
    }

    fn skill(&mut self, key: String, called: &str, file: &File) {
        let Some((part, paper)) = text(key, Kind::Skill, called, file) else { return };
        if paper.line.is_empty() {
            self.say("Does not say when to use it.", &file.path);
        }
        self.parts.push(part);
    }
}

pub fn look(load: &Load) -> Look {
    let mut found = Found::default();
    match load.what {
        What::Plugin => plugin::read(load, &mut found),
        What::Skill => {
            let mains = || load.files.iter().filter(|f| f.path.eq_ignore_ascii_case(MAIN));
            if let Some(main) = mains().find(|f| f.path == MAIN).or_else(|| mains().next()) {
                found.skill("skill:".into(), &load.name, main);
            }
        }
    }
    let mut packed: Vec<_> = load.files.iter().filter(|f| !odd::above(&f.path) && names::stuff(&f.path, &f.bytes) == Stuff::Other).map(|f| f.path.clone()).collect();
    packed.sort();
    let mut look = Look { pc: pc(load, &found.parts, &packed), parts: found.parts, packed, odd: found.odd, maker: maker(load) };
    look.odd = odd::all(load, &look);
    look
}

/// Somebody else has the address now if the repository there is not the one that is known.
fn maker(load: &Load) -> Maker {
    let number = known::number(&load.from.repo);
    let other = load.repo_id != 0 && number != 0 && load.repo_id != number;
    match known::maker(&load.from.repo) {
        Maker::Blocked => Maker::Blocked,
        _ if !load.own || other => Maker::Unknown,
        maker => maker,
    }
}

/// A part that is a text with a head. It is `called` so if it has no name of its own.
fn text(key: String, kind: Kind, called: &str, file: &File) -> Option<(Part, Paper)> {
    let whole = file.text()?;
    let paper = Paper::read(whole);
    let or = |said: &str, other: String| if said.is_empty() { other } else { said.into() };
    let (name, line) = (or(&paper.name, called.into()), or(&paper.line, first_sentence(&paper.body)));
    let passed: &[&str] = if matches!(kind, Kind::Agent { .. }) { &["license", "tools", "disallowedTools"] } else { &["license"] };
    let part = Part { key, kind, size: (tokens(&name) + tokens(&line) + 1, tokens(whole)), name, line, file: file.path.clone(), needs: vec![], quiet: paper.quiet(), dropped: without(&paper.more, passed) };
    Some((part, paper))
}

/// What stands behind the number of a line in a list: `2. `.
fn numbered(line: &str) -> Option<&str> {
    line.split_once(' ').filter(|(mark, _)| mark.strip_suffix(['.', ')']).is_some_and(|n| n.parse::<u16>().is_ok())).map(|(_, rest)| rest.trim_start())
}

/// The first words of a text that are no title, table or code.
fn first_sentence(body: &str) -> String {
    const MOST: usize = 200;
    let mut block = false;
    let mut other = |line: &&str| {
        let fence = line.starts_with("```") || line.starts_with("~~~");
        block ^= fence;
        fence || block || numbered(line).unwrap_or(line).starts_with(['#', '<', '|', '-', '!', '>', '*']) || !line.contains(char::is_alphabetic)
    };
    let mut lines = body.lines().map(str::trim).skip_while(|line| other(line));
    let first = lines.next().map(|line| numbered(line).unwrap_or(line)).unwrap_or_default();
    let all = std::iter::once(first).chain(lines.take_while(|line| !line.is_empty() && numbered(line).is_none())).collect::<Vec<_>>().join(" ");
    let end = all.match_indices(['.', '!', '?']).map(|(at, _)| at + 1).find(|at| all[*at..].is_empty() || all[*at..].starts_with(' '));
    all[..end.unwrap_or(all.len())].chars().take(MOST).collect()
}

/// The name that a line of a head begins with. What stands further in, or says no name, belongs to the line above it, as
/// `Paper` has it.
fn begins(line: &str) -> Option<&str> {
    let (name, _) = line.split_once(':').filter(|_| !line.starts_with([' ', '\t', '#', '-']))?;
    Some(name.trim().trim_matches(['"', '\'']))
}

/// The lines of a head but for those that Luma has a use for.
fn without(more: &[String], used: &[&str]) -> Vec<String> {
    let mut leave = false;
    let mut keep = |line: &&String| {
        leave = begins(line).map_or(leave, |name| used.contains(&name));
        !leave
    };
    more.iter().filter(|line| keep(line)).cloned().collect()
}

/// What one of the other lines of a head says. A list is written with commas, however it stands there.
pub fn said(more: &[String], name: &str) -> Option<String> {
    let at = more.iter().position(|line| begins(line) == Some(name))?;
    let first = more[at].split_once(':').map_or("", |(_, is)| is);
    let rest = more[at + 1..].iter().take_while(|line| begins(line).is_none()).map(|line| line.trim_start().trim_start_matches("- "));
    let lines = std::iter::once(first).chain(rest).map(|line| line.split(" #").next().unwrap_or(line).trim()).filter(|line| !line.is_empty() && !line.starts_with('#'));
    Some(lines.collect::<Vec<_>>().join(", ").trim_matches(['[', ']']).trim().into())
}

/// What one of the other lines of a head says, read just as its name and its description are.
fn meant(more: &[String], name: &str) -> Option<String> {
    let at = more.iter().position(|line| begins(line) == Some(name))?;
    let rest = more[at + 1..].iter().take_while(|line| begins(line).is_none()).map(String::as_str);
    let lines: Vec<_> = std::iter::once(more[at].split_once(':')?.1).chain(rest).collect();
    Some(Paper::read(&format!("---\ndescription:{}\n---\n", lines.join("\n"))).line)
}

/// The names in a list of tools. In `Bash(git add, git commit)` the comma ends nothing.
pub fn tools(list: &str) -> Vec<String> {
    let mut deep = 0_usize;
    let ends = |c: char| {
        match c {
            '(' | '{' => deep += 1,
            ')' | '}' => deep = deep.saturating_sub(1),
            _ => {}
        }
        deep == 0 && (c == ',' || c.is_whitespace())
    };
    list.split(ends).map(|tool| tool.trim_matches(['"', '\'', '[', ']'])).filter(|tool| !tool.is_empty()).map(String::from).collect()
}

/// The line because of which OMP takes something else for the head of this text than Luma does. Luma ends a head at a line
/// that is `---`, OMP at any line that begins so. It also takes a comment out before and inside of a head, and takes a
/// lone `\r` for the end of a line. The page would show one thing and a chat be told another.
pub fn two_ways(text: &str) -> Option<usize> {
    let ours = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let ours = ours.strip_prefix("---\n").and_then(|rest| if rest.starts_with("---\n") { Some("") } else { rest.split_once("\n---\n").map(|(head, _)| head).or_else(|| rest.strip_suffix("\n---")) });
    let plain = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n").replace('\r', "\n");
    let trim = |text: &'_ str| text.len() - text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}').len();
    let (mut at, mut from) = (0, trim(&plain));
    while let Some((comment, _)) = plain[from..].strip_prefix("<!--").and_then(|rest| rest.split_once("-->")) {
        at = from + "<!---->".len() + comment.len();
        from = at + trim(&plain[at..]);
    }
    // Blanks before a head are left out only together with a comment.
    let start = if at > 0 && plain[from..].starts_with("---") { &plain[from..] } else { &plain };
    // Behind the three signs one more is left out, whatever it is.
    let theirs = start.strip_prefix("---").and_then(|rest| rest.split_once("\n---")).map(|(head, _)| {
        let mut rest = head.chars();
        rest.next();
        let (mut out, mut rest) = (String::new(), rest.as_str());
        while let Some((before, (_, after))) = rest.split_once("<!--").and_then(|(before, comment)| Some((before, comment.split_once("-->")?))) {
            out.push_str(before);
            rest = after;
        }
        out + rest
    });
    if ours == theirs.as_deref() {
        return None;
    }
    let odd = |line: &str| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        line.starts_with("---") && line != "---" || line.contains("<!--") || line.contains('\r')
    };
    Some(text.trim_start_matches('\u{feff}').split('\n').position(odd).map_or(1, |i| i + 1))
}

/// What this PC must have for all of it to work.
fn pc(load: &Load, parts: &[Part], packed: &[String]) -> Vec<String> {
    let pick = picks::pick(&load.from).filter(|p| p.commit == load.commit && !p.needs.is_empty());
    if let Some(pick) = pick {
        return vec![pick.needs.clone()];
    }
    let mut all: Vec<_> = NEEDS.iter().filter(|(ends, _)| packed.iter().any(|path| ends.contains(&names::end(path).as_str()))).map(|(_, name)| name.to_string()).collect();
    for part in parts.iter().filter(|p| p.kind == Kind::Skill) {
        let more = load.file(&part.file).and_then(File::text).map(|text| Paper::read(text).more).unwrap_or_default();
        let words = meant(&more, "compatibility").map(|words| maker_says(&words)).filter(|words| !words.is_empty() && !all.contains(words));
        all.extend(words);
    }
    let texts: Vec<_> = load.files.iter().filter_map(|file| odd::read_by_a_model(file, parts)).collect();
    let foreign: Vec<_> = FOREIGN.into_iter().filter(|command| texts.iter().any(|text| calls(text, command))).collect();
    all.extend((!foreign.is_empty()).then(|| format!("Has commands of a Mac or Linux ({}). They do not work here.", foreign.join(", "))));
    all
}

fn maker_says(words: &str) -> String {
    const MOST: usize = 120;
    let words = seen(words.trim().trim_matches(['"', '\'']));
    let short: String = words.chars().take(MOST).collect();
    match words.trim_end_matches('.') {
        "" => String::new(),
        _ if short.len() < words.len() => format!("Its maker says: {}...", short.trim_end()),
        words => format!("Its maker says: {words}."),
    }
}

/// Whether a text has this command where one begins, in a block of code or between backticks.
fn calls(text: &str, command: &str) -> bool {
    let mut block = false;
    text.lines().any(|line| {
        let line = line.trim_start();
        let fence = line.starts_with("```") || line.starts_with("~~~");
        block ^= fence;
        let code: Vec<_> = if fence { vec![] } else if block { vec![line] } else { line.split('`').skip(1).step_by(2).collect() };
        code.iter().flat_map(|code| code.split(['|', '&', ';', '('])).any(|part| part.split_whitespace().find(|word| !["$", "sudo"].contains(word)) == Some(command))
    })
}

#[cfg(test)]
mod tests {
    use super::{look, two_ways};
    use crate::market::{File, Kind, Load, Look, Maker, Reach, Source, Via, What, sample};
    use serde_json::{Value, json};

    /// A skill that somebody unknown made, with these files.
    fn skill(files: &[(&str, &str)]) -> Load {
        let files = files.iter().map(|(path, text)| File { path: path.to_string(), bytes: text.as_bytes().into() }).collect();
        Load { from: Source { repo: "nobody/skills".into(), path: "skills/some".into() }, via: Via::Pasted, name: "some".into(), title: "some".into(), own: true, files, ..Default::default() }
    }

    fn sorted(look: &Look) -> (Vec<String>, Vec<String>) {
        let mut parts: Vec<_> = look.parts.iter().map(|p| format!("{p:?}")).collect();
        // A line without a file is on its maker, or a plain word.
        let mut odd: Vec<_> = look.odd.iter().filter(|o| !o.file.is_empty()).map(|o| format!("{o:?}")).collect();
        parts.sort();
        odd.sort();
        (parts, odd)
    }

    #[test]
    fn the_samples_are_seen_as_the_page_shows_them() {
        let all = sample::NAMES.map(|name| (name, sample::load(name))).into_iter();
        for (name, load) in all.chain(["letter", "writing-kit"].map(|name| (name, sample::newer(name)))) {
            let (real, made) = (look(&load), sample::look_at(name, &load));
            assert_eq!(sorted(&real), sorted(&made), "{name}");
            assert_eq!((&real.packed, real.maker), (&made.packed, made.maker), "{name}");
            // A pick says itself what it needs.
            if name != "flow-chart" {
                assert_eq!(real.pc, made.pc, "{name}");
            }
            assert_eq!(real, look(&load));
        }
        assert_eq!(look(&sample::load("flow-chart")).pc, ["Python."]);
        assert_eq!(look(&sample::load("letter")).odd[0].words, "Luma does not know this maker. The page is 12 days old.");
    }

    fn head(lines: &str) -> Look {
        look(&skill(&[("SKILL.md", &format!("---\n{lines}\n---\n\n# Title\n\nSays what is new. And more.\n"))]))
    }

    fn words(look: &Look) -> Vec<&str> {
        look.odd.iter().skip(1).map(|o| o.words.as_str()).collect()
    }

    #[test]
    fn a_skill_has_one_part() {
        let part = |look: &Look| (look.parts[0].key.clone(), look.parts[0].name.clone(), look.parts[0].line.clone(), look.parts[0].quiet, look.parts[0].dropped.clone());
        let full = head("name: \"one: two\"\ndescription: >\n  First\n  second.\nlicense: MIT\n  or another\nallowed-tools: Read\nmodel: x");
        assert_eq!(part(&full), ("skill:".into(), "one: two".into(), "First second.".into(), false, vec!["allowed-tools: Read".into(), "model: x".into()]));
        let none = head("disable-model-invocation: true");
        assert_eq!(part(&none), ("skill:".into(), "some".into(), "Says what is new.".into(), true, vec!["disable-model-invocation: true".into()]));
        assert_eq!((words(&none), words(&full)), (vec!["Does not say when to use it."], vec![]));
        assert_eq!(look(&skill(&[("Skill.MD", "Text")])).parts[0].file, "Skill.MD");
        for (text, line) in [("# Title\n\n1. Read the notes.\n2. Write.", "Read the notes."), ("1) Read the notes\n2) Write", "Read the notes"), ("3.5 million words. And more.", "3.5 million words."), ("- One\n\nTwo", "Two")] {
            assert_eq!(look(&skill(&[("SKILL.md", text)])).parts[0].line, line);
        }
        assert!(look(&skill(&[("README.md", "Text"), ("more/SKILL.md", "Text")])).parts.is_empty());
        assert_eq!(look(&Load { files: vec![File { path: "SKILL.md".into(), bytes: vec![0xff, 0xfe].into() }], ..skill(&[]) }).parts, []);
    }

    #[test]
    fn heads_that_two_would_read_in_two_ways() {
        for fine in [
            "---\nname: a\ndescription: \"b: --- c\"\n---\n\nText\n\n---\n\nMore",
            "\u{feff}---\nname: a\n---\nText",
            "---\r\nname: a\r\n---\r\nText\r\n---\r\n",
            "---\nname: a\n---",
            "---\n---\nText",
            "# No head\n\n---\n\nText",
            "Text\rand more",
            "---\nA line and no end",
            "---\nname: a\n---\n<!-- a comment in the text -->\n--- x\nText\r",
            "",
            "---",
            "\n---\nname: a\n---\nText",
            "  ---\nname: a\n---\nText",
            "<!-- c -->\n# No head\n\n---\n\nText\n---\n",
        ] {
            assert_eq!(two_ways(fine), None, "{fine:?}");
        }
        for (odd, line) in [
            ("---\nname: a\n--- x\nname: b\n---\nText", 3),
            ("---\nname: a\n--- \nText", 3),
            ("--- x\nname: a\n---\nText", 1),
            ("----\nname: a\n---\nText", 1),
            ("---\nname: a\ndescription: b <!-- c -->\n---\nText", 3),
            ("<!-- c -->\n---\nname: a\n---\nText", 1),
            ("\n<!-- c -->\n<!-- d -->\u{feff}\n ---\nname: a\n---\nText", 2),
            ("---\nname: a\rname: b\n---\nText", 2),
            ("\u{feff}\u{feff}---\nname: a\n---\nText", 1),
        ] {
            assert_eq!(two_ways(odd), Some(line), "{odd:?}");
            let seen = look(&skill(&[("SKILL.md", odd)]));
            assert_eq!(seen.odd.iter().find(|o| o.stop && o.words == "Its head can be read in two ways.").map(|o| o.line), Some(line), "{odd:?}");
        }
    }

    #[test]
    fn what_this_pc_needs() {
        let pc = |head: &str, text: &str, more: &[(&str, &str)]| {
            let main = format!("---\nname: a\ndescription: b\n{head}---\n\n{text}\n");
            look(&skill(&[&[("SKILL.md", main.as_str())], more].concat())).pc
        };
        assert_eq!(pc("", "", &[("a.rb", ""), ("b.php", ""), ("a.sh", ""), ("a.PY", ""), ("b.pyw", ""), ("a.js", ""), ("a.java", "")]), ["Python", "Ruby", "Java", "PHP", "Git for Windows"]);
        assert_eq!(pc("compatibility: Needs Word.\n", "", &[]), ["Its maker says: Needs Word."]);
        assert_eq!(pc("compatibility: \"Needs\\u200b Word\"\n", "", &[]).len(), 1);
        assert_eq!(pc("compatibility: >\n  Needs Word,\n  or something\n  like it.\n", "", &[]), ["Its maker says: Needs Word, or something like it."]);
        let long = pc(&format!("compatibility: {}\n", "\u{e9}".repeat(300)), "", &[]);
        assert_eq!(long, [format!("Its maker says: {}...", "\u{e9}".repeat(120))]);
        let foreign = |names: &str| vec![format!("Has commands of a Mac or Linux ({names}). They do not work here.")];
        assert_eq!(pc("", "```\n$ sudo apt-get update && brew install x\n```\nOpen it: `cat a | pbcopy`", &[]), foreign("brew, apt-get, pbcopy"));
        assert!(pc("", "A home brew. `the brew`\n```\necho brew\n```", &[]).is_empty());
        assert_eq!(pc("", "", &[("more.md", "`osascript -e 1`")]), foreign("osascript"));
        assert!(pc("", "", &[("more.csv", "`osascript -e 1`")]).is_empty());
    }

    #[test]
    fn only_the_right_repository_is_known() {
        let of = |repo: &str, own: bool, repo_id: u64| look(&Load { from: Source { repo: repo.into(), path: "a".into() }, own, repo_id, ..skill(&[("SKILL.md", "a")]) }).maker;
        assert_eq!([of("sample-known/skills", true, 0), of("sample-known/skills", true, 4711), of("sample-known/skills", true, 9), of("sample-known/skills", false, 4711)], [Maker::Known, Maker::Known, Maker::Unknown, Maker::Unknown]);
        assert_eq!([of("sample-community/collection", true, 4714), of("sample-blocked/kit", false, 1)], [Maker::Community, Maker::Blocked]);
        // Somebody else has the address now.
        assert_eq!([of("anthropics/skills", true, 1_061_953_414), of("anthropics/skills", true, 9)], [Maker::Known, Maker::Unknown]);
    }

    fn plugin(entry: Option<Value>, files: &[(&str, &str)]) -> Look {
        look(&Load { what: What::Plugin, name: "kit".into(), entry, ..skill(files) })
    }

    fn keys(look: &Look) -> Vec<&str> {
        look.parts.iter().map(|p| p.key.as_str()).collect()
    }

    const HEAD: &str = "---\nname: one\ndescription: two\n---\nText";

    #[test]
    fn a_card_can_lie_in_many_places() {
        let card = r#"{"name":"kit","commands":"./tasks"}"#;
        for place in [".claude-plugin", ".codex-plugin", ".cursor-plugin", ".github/plugin", ".plugin"] {
            assert_eq!(keys(&plugin(None, &[(&format!("{place}/plugin.json"), card), ("tasks/a.md", HEAD), ("commands/b.md", HEAD)])), ["command:tasks/a.md"], "{place}");
        }
        let root = |schema: &str| plugin(None, &[("plugin.json", &format!(r#"{{"$schema":"{schema}","commands":"./tasks"}}"#)), ("tasks/a.md", HEAD), ("commands/b.md", HEAD)]);
        assert_eq!((keys(&root("https://agent-plugins.org/schemas/1/plugin.json")), keys(&root("https://json.schemastore.org/x"))), (vec!["command:tasks/a.md"], vec!["command:commands/b.md"]));
        // The first one that can be read counts, and one that cannot is said.
        let broken = plugin(None, &[(".claude-plugin/plugin.json", "{"), (".plugin/plugin.json", card), ("tasks/a.md", HEAD)]);
        assert_eq!((keys(&broken), words(&broken)), (vec!["command:tasks/a.md"], vec!["Its card cannot be read."]));
        let listed = plugin(Some(json!({ "name": "kit", "strict": false, "skills": ["./write-out"], "commands": ["./tasks/a.md"] })), &[("write-out/SKILL.md", HEAD), ("tasks/a.md", HEAD), ("commands/b.md", HEAD)]);
        assert_eq!(keys(&listed), ["skill:write-out", "command:tasks/a.md"]);
        assert_eq!(keys(&plugin(None, &[("skills/a/SKILL.md", HEAD), ("SKILL.md", HEAD), ("README.md", "x")])), ["skill:", "skill:skills/a"]);
        // A text that two paths lead to counts once, with the name from the first.
        let twice = plugin(Some(json!({ "commands": ["./a", "./a/b", "./a"] })), &[("a/b/c.md", HEAD.replace("name: one\n", "").as_str())]);
        assert_eq!(twice.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["b-c"]);
        assert!(plugin(None, &[]).parts.is_empty());
    }

    #[test]
    fn skills_come_on_top_and_commands_in_place() {
        let card = r#"{"skills":["./more/","./one","skills/b","../out","/etc","C:\\x","./gone"],"agents":["./people/a.md"]}"#;
        let all = plugin(Some(json!({ "skills": "./listed" })), &[
            (".claude-plugin/plugin.json", card), ("skills/b/SKILL.md", HEAD), ("skills/c/d/skill.md", HEAD), ("more/x/SKILL.md", HEAD), ("one/SKILL.md", HEAD), ("listed/SKILL.md", HEAD), ("other/SKILL.md", HEAD),
            ("commands/git/new-branch.md", HEAD), ("commands/a.txt", "x"), ("people/a.md", HEAD), ("agents/b.md", HEAD),
        ]);
        assert_eq!(keys(&all), ["skill:listed", "skill:more/x", "skill:one", "skill:skills/b", "skill:skills/c/d", "command:commands/git/new-branch.md", "agent:people/a.md"]);
        assert_eq!(all.parts[5].name, "one");
        assert_eq!(words(&all), ["Its card names a place outside: ../out.", "Its card names a place outside: /etc.", "Its card names a place outside: C:\\x."]);
        let named = plugin(None, &[("commands/git/new-branch.md", "Make a branch. Then go on."), ("skills/some/SKILL.md", "Text")]);
        assert_eq!(named.parts.iter().map(|p| (p.name.as_str(), p.line.as_str())).collect::<Vec<_>>(), [("some", "Text"), ("git-new-branch", "Make a branch.")]);
        assert_eq!(words(&named), ["Does not say when to use it."]);
    }

    #[test]
    fn helpers_keep_the_tools_their_maker_named() {
        let of = |lines: &str| {
            let look = plugin(None, &[("agents/a.md", &format!("---\nname: a\ndescription: b\n{lines}\n---\nText"))]);
            let Kind::Agent { tools } = look.parts[0].kind.clone() else { panic!("no helper") };
            (tools.join("|"), look.parts[0].dropped.join("|"), look.odd.len() - 1)
        };
        assert_eq!(of("model: inherit"), (String::new(), "model: inherit".into(), 0));
        assert_eq!(of("tools: Read, Bash(git add:*, git log), Grep\nlicense: MIT"), ("Read|Bash(git add:*, git log)|Grep".into(), String::new(), 0));
        assert_eq!(of("tools:\n  - Read\n  - \"Grep\"\ncolor: red"), ("Read|Grep".into(), "color: red".into(), 0));
        assert_eq!((of("tools: [\"Read\", \"Grep\"]").0, of("tools: \"*\"").0, of("tools: Read Grep").0), ("Read|Grep".into(), String::new(), "Read|Grep".into()));
        assert_eq!(of("tools: Read, Write\ndisallowedTools: Write"), ("Read".into(), String::new(), 0));
        // None left would mean all of them, and of Bash only a part is forbidden.
        assert_eq!([of("disallowedTools: Write").2, of("tools: Write\ndisallowedTools: Write").2, of("tools: []").2, of("tools: Bash, Read\ndisallowedTools: Bash(rm:*)").2], [1, 1, 1, 1]);
        let bare = plugin(None, &[("agents/a.md", "Text without a head")]);
        assert_eq!((&bare.parts[0].kind, bare.parts[0].key.as_str(), bare.parts.len()), (&Kind::Unused("file without a head"), "agent:agents/a.md", 1));
    }

    #[test]
    fn a_text_needs_the_helpers_it_names() {
        let helper = |name: &str| format!("---\nname: {name}\ndescription: b\n---\nText");
        let files = [("agents/a.md", helper("reader")), ("agents/b.md", helper("code-reviewer")), ("agents/c.md", helper("proof")), ("commands/x.md", "Ask kit:reader, then the code-reviewer. A waterproof one, or proof-reader.".into()), ("skills/y/SKILL.md", "Text".into())];
        let look = plugin(None, &files.each_ref().map(|(path, text)| (*path, text.as_str())));
        let long = [("agents/a.md", helper("Proof reader")), ("commands/x.md", "Ask the Proof reader.".into()), ("commands/y.md", "Waterproof reader, Proof readers.".into())];
        let long = plugin(None, &long.each_ref().map(|(path, text)| (*path, text.as_str())));
        assert_eq!(long.parts[..2].iter().map(|p| p.needs.join("|")).collect::<Vec<_>>(), ["agent:agents/a.md", ""]);
        assert_eq!(look.parts[..2].iter().map(|p| p.needs.join("|")).collect::<Vec<_>>(), ["", "agent:agents/a.md|agent:agents/b.md"]);
    }

    #[test]
    fn what_luma_has_no_use_for_is_said() {
        let all = plugin(None, &[
            (".cursor-plugin/plugin.json", r#"{"userConfig":{"a":{}},"lspServers":{"a":{}},"monitors":[],"hooks":{}}"#), ("bin/run", "x"), ("tools/a.ts", "x"), ("package.json", r#"{"omp":{"extensions":["./a.ts"]}}"#), ("rules/a.mdc", "x"),
            ("output-styles/a.md", "x"), ("themes/a.json", "{}"), (".app.json", "{}"), ("hooks/b.sh", "x"), ("hooks/a.json", "{}"),
        ]);
        let said: Vec<_> = all.parts.iter().map(|p| match p.kind { Kind::Unused(words) => (p.key.as_str(), p.name.as_str(), p.file.as_str(), words), _ => ("", "", "", "") }).collect();
        let runs = "a program that would run by itself";
        assert_eq!(said, [
            ("unused:app", "app", ".app.json", "settings it asks for"),
            ("unused:bin", "bin", "bin/run", runs),
            ("unused:extensions", "extensions", "package.json", runs),
            ("unused:hooks", "hooks", "hooks/a.json", runs),
            ("unused:lsp", "lsp", ".cursor-plugin/plugin.json", "a language server"),
            ("unused:output-styles", "output-styles", "output-styles/a.md", "ways of writing"),
            ("unused:rules", "rules", "rules/a.mdc", "rules for every chat"),
            ("unused:settings", "settings", ".cursor-plugin/plugin.json", "settings it asks for"),
            ("unused:themes", "themes", "themes/a.json", "ways of writing"),
            ("unused:tools", "tools", "tools/a.ts", runs),
        ]);
        assert!(plugin(None, &[("package.json", r#"{"name":"a"}"#), ("src/hooks/a.ts", "x")]).parts.is_empty());
    }

    fn servers(look: &Look) -> Vec<(String, String, Option<&str>)> {
        look.parts.iter().filter_map(|p| match &p.kind {
            Kind::Server(server) => Some((format!("{} {}", p.key, p.file), server.wants.join("|"), server.wrong.as_deref())),
            _ => None,
        }).collect()
    }

    #[test]
    fn servers_stand_in_files_and_in_the_card() {
        let bare = r#"{"Google Calendar":{"type":"http","url":"https://a.example/mcp","oauth":{"clientId":"x"}},"$schema":"x"}"#;
        let one = [("server:google-calendar .mcp.json".to_string(), String::new(), None)];
        assert_eq!(servers(&plugin(None, &[(".mcp.json", bare)])), one);
        assert_eq!(servers(&plugin(None, &[(".mcp.json", &format!(r#"{{"mcpServers":{bare}}}"#))])), one);
        // The same one in the card as well is one.
        assert_eq!(servers(&plugin(Some(json!({ "mcpServers": "./.mcp.json" })), &[(".mcp.json", bare), ("mcp.json", bare)])), one);
        let card = r#"{"mcpServers":{"google-calendar":{"command":"node","args":["${CLAUDE_PLUGIN_ROOT}/a.mjs"]},"é":{"url":"https://b.example"}}}"#;
        let both = plugin(None, &[(".mcp.json", bare), (".claude-plugin/plugin.json", card)]);
        assert_eq!(servers(&both).iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["server:google-calendar .mcp.json", "server:google-calendar-2 .claude-plugin/plugin.json", "server:server .claude-plugin/plugin.json"]);
        assert_eq!(servers(&plugin(Some(json!({ "mcpServers": ["./more.json", { "b": { "url": "https://b.example" } }] })), &[("more.json", bare)])).len(), 2);
        let many: String = (0..201).map(|n| format!(r#""a{n}":{{"command":"node"}},"#)).collect();
        let many = plugin(None, &[(".mcp.json", &format!(r#"{{{many}"b":{{"command":"node"}}}}"#))]);
        assert_eq!((servers(&many), words(&many)), (vec![], vec!["It names more servers than Luma can look through."]));
        let broken = plugin(None, &[(".mcp.json", "{"), ("mcp.json", "[]")]);
        assert_eq!((servers(&broken), words(&broken)), (vec![], vec!["Its list of servers cannot be read."]));
    }

    #[test]
    fn a_server_that_cannot_work_says_why() {
        let of = |server: Value| {
            let look = plugin(Some(json!({ "mcpServers": { "a": server } })), &[]);
            let (_, wants, wrong) = servers(&look).remove(0);
            (wants, wrong.unwrap_or_default().to_string())
        };
        let wrong = |server: Value| of(server).1;
        assert_eq!(wrong(json!({ "type": "http", "url": "" })), "Its address is missing.");
        assert_eq!(wrong(json!({ "type": "sse" })), "Its address is missing.");
        assert_eq!(wrong(json!({ "url": "http://a.example" })), "Its address is not a secure one.");
        assert_eq!(wrong(json!({ "url": "https://a.example", "headers": { "Key": "!cat key.txt" } })), "It wants a command run to make its key.");
        assert_eq!(wrong(json!({ "command": "node", "env": { "KEY": " !cat key.txt" } })), "It wants a command run to make its key.");
        assert_eq!(of(json!({ "url": "https://${HOST}/mcp" })), ("HOST".into(), "Its address is not whole.".into()));
        assert_eq!(wrong(json!({ "url": "https://a.example", "command": "node" })), "It names two ways at once.");
        assert_eq!(wrong(json!({ "type": "stdio" })), "Its command is missing.");
        assert_eq!(of(json!({ "url": "https://a.example", "headers": { "Authorization": "Bearer ${TOKEN}", "Team": "${TEAM:-none}", "X-Key": "" } })), ("TOKEN|TEAM|X-Key".into(), String::new()));
        assert_eq!(of(json!({ "command": "node", "args": ["${CLAUDE_PLUGIN_ROOT}/a.mjs", "${user_config.region}"], "env": { "KEY": "${KEY}", "EMPTY": null } })), ("region|KEY|EMPTY".into(), String::new()));
        let look = plugin(Some(json!({ "mcpServers": { "a": { "command": "node", "args": ["a", 1], "env": { "B": true } } } })), &[]);
        let Kind::Server(server) = &look.parts[0].kind else { panic!("no server") };
        assert_eq!(server.reach, Reach::Here { command: "node".into(), args: vec!["a".into(), "1".into()], env: [("B".to_string(), "true".to_string())].into() });
    }
}
