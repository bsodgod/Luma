//! Which questions the person may answer for good, and whether such an answer still holds.

use crate::omp::{Ask, Kind, plain};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Files by path, each with a checksum.
pub type Files = BTreeMap<String, String>;

/// A yes for good, in one folder: to one command, letter for letter, or to one tool of an MCP server.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub folder: String,
    pub tool: String,
    /// Whose tool it is. Another server can bring one that OMP calls the same.
    pub server: String,
    /// The command. A tool of an MCP server has none.
    pub text: String,
    /// What decides what the command does, by path, as it was at the yes.
    pub files: Files,
    pub made: u64,
    pub used: u64,
    pub last: u64,
}

impl Rule {
    /// Whether both say yes to the same thing.
    pub fn same(&self, other: &Rule) -> bool {
        (&self.folder, &self.tool, &self.server, &self.text) == (&other.folder, &other.tool, &other.server, &other.text)
    }
}

/// A command with one of these words can take something away, bring programs in, reach other computers or hide what it runs.
const NEVER: &[&str] = &[
    "rm", "rmdir", "rd", "del", "erase", "unlink", "delete", "remove", "drop", "purge", "prune", "shred", "wipe", "format", "mkfs", "dd", "fdisk", "diskpart", "truncate", "mv", "move", "ren", "rename",
    "clean", "reset", "restore", "revert", "apply", "push", "pull", "fetch", "clone", "sync", "publish", "deploy", "upload", "download", "login", "logout", "gh", "glab", "robocopy",
    "install", "uninstall", "reinstall", "add", "get", "update", "upgrade", "npx", "bunx", "uvx", "dlx", "pipx", "apt", "brew", "winget", "choco", "scoop", "docker", "podman",
    "ssh", "scp", "sftp", "rsync", "ftp", "telnet", "curl", "wget", "nc", "ncat", "netsh", "net", "psexec", "invoke", "iwr", "irm",
    "kill", "pkill", "taskkill", "shutdown", "reboot", "restart", "reg", "regedit", "sc", "sudo", "runas", "su", "chmod", "chown", "icacls", "takeown", "attrib", "schtasks", "crontab",
    "eval", "exec", "execute", "source", "xargs", "env", "omp", "key", "keys", "pem", "secrets", "credentials", "netrc", "rsa", "ecdsa", "ed25519", "pfx", "p12", "ppk", "kdbx",
    "cp", "copy", "xcopy", "tee", "ln", "mklink", "patch", "setx", "wmic", "msiexec", "rundll32", "regsvr32", "mshta", "certutil", "bitsadmin",
];
/// What git and the package managers may do for good. There are too many other ways to lose or to fetch something.
const ONLY: &[(&[&str], &[&str])] = &[
    (&["git"], &["status", "diff", "log", "show", "blame", "describe", "shortlog", "grep", "ls-files", "rev-parse"]),
    (&["npm", "pnpm", "yarn", "bun"], &["run", "test", "start"]),
];
/// What changes the shell itself. It stays open for the whole chat, so a later command may then mean something else.
const SHELL: &[&str] = &[
    "alias", "unalias", "bind", "builtin", "declare", "enable", "eval", "exec", "export", "for", "function", "getopts", "hash", "let", "local", "mapfile", "printf", "read", "readarray", "readonly", "select", "set", "shopt",
    "source", "trap", "typeset", "unset",
];
/// The same for the name of a tool, which would then run with anything the model gives it.
const NEVER_TOOLS: &[&str] = &[
    "delete", "del", "rm", "remove", "erase", "drop", "purge", "wipe", "format", "truncate", "reset", "install", "uninstall", "upgrade", "push", "publish", "deploy", "upload", "download", "send",
    "eval", "evaluate", "exec", "execute", "run", "invoke", "launch", "spawn", "shell", "script", "command", "cmd", "patch", "write", "overwrite", "edit", "merge", "clear", "destroy", "debug", "dbg", "kill",
    "shutdown", "ssh", "browser", "computer", "pay", "buy", "purchase", "refund", "transfer",
];
/// They run what a file says, so the file has to be there to be looked at.
const SHELLS: &[&str] = &["bash", "sh", "zsh", "wsl", "cmd", "powershell", "pwsh"];
const RUNS: &[&str] = &["python", "python3", "py", "node", "bun", "deno", "perl", "ruby", "php", "lua"];
/// What they add to the name of a file: `node go` runs `go.js`, and `python go` a folder's `__main__.py`.
const ENDS: &[&str] = &["", ".js", ".mjs", ".cjs", ".ts", ".py", ".sh", ".cmd", ".bat", ".ps1", "/index.js", "/__main__.py"];
/// Only show something, so no file decides what they do.
const SHOWS: &[&str] = &["ls", "dir", "cat", "type", "echo", "pwd", "rg", "grep", "findstr", "head", "tail", "wc", "git", "where", "which", "tree", "date", "hostname", "whoami"];
const BUILDS: &[&str] = &[
    "cargo.toml", "build.rs", "package.json", "makefile", "gnumakefile", "cmakelists.txt", "justfile", "taskfile.yml", "pyproject.toml", "setup.py", "setup.cfg", "conftest.py", "tox.ini", "pom.xml", "build.zig", "meson.build", "deno.json",
    "makefile.toml", "cmakepresets.json", "rakefile", "pytest.ini", ".npmrc", ".envrc", "rust-toolchain", "rust-toolchain.toml", "directory.build.rsp",
];
const BUILD_KINDS: &[&str] = &[".mk", ".vcxproj", ".csproj", ".props", ".targets", ".gradle", ".gradle.kts", ".cmake"];
const HEAVY: &[&str] = &["node_modules", "target", "dist", "out", "vendor", "venv", "__pycache__"];
/// Beyond this it would take too long to look, so there is no rule.
const MOST: (usize, usize) = (40_000, 2000);
/// A larger file is known by its size and time, because reading it would take too long.
const LARGE: u64 = 8 << 20;
/// The person waits for the question meanwhile.
const LONGEST: Duration = Duration::from_secs(5);

/// The words in a name, in small letters. `deleteFile` is one word, and also two.
fn parts(text: &str) -> Vec<String> {
    let mut humps = String::new();
    for c in text.chars() {
        if c.is_ascii_uppercase() && humps.ends_with(|before: char| before.is_ascii_lowercase()) {
            humps.push(' ');
        }
        humps.push(c);
    }
    let split = |text: &str| text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).collect::<Vec<_>>();
    [split(text), split(&humps)].concat()
}

/// Whether a tool of this name asks each time, whatever the person chose: it may run code, delete or reach out.
pub fn always_asks(tool: &str) -> bool {
    // `deletefile` says it, too.
    parts(tool).iter().any(|w| NEVER_TOOLS.iter().any(|never| w == never || never.len() > 4 && w.starts_with(never)))
}

/// A command's words as the shell takes them, so that quotes hide nothing: `r""m x` is `rm x`.
fn words(command: &str) -> Option<Vec<String>> {
    let (mut all, mut word, mut quote) = (vec![], None::<String>, None);
    for c in command.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c == ' ' => all.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    all.extend(word);
    (quote.is_none() && !all.is_empty()).then_some(all)
}

fn program(words: &[String]) -> String {
    let first = words.first().map_or("", String::as_str);
    first.rsplit('/').next().unwrap_or_default().to_ascii_lowercase().trim_end_matches(".exe").into()
}

/// Whether a command is one plain step, with nothing in it that may do more than it says.
fn harmless(command: &str) -> bool {
    // Signs with which a shell joins commands, reads files, fills in names or hides letters.
    let signs = |c: char| c.is_control() || "&|;<>`$%\\*?[]{}()~!#^".contains(c);
    if command.len() > 500 || plain(command) != command || command.contains(signs) {
        return false;
    }
    let Some(words) = words(command) else { return false };
    let (program, lower) = (program(&words), words.iter().map(|w| w.to_ascii_lowercase()).collect::<Vec<_>>());
    // Another computer's folder or address, and code within the command.
    let away = words.iter().any(|w| w.contains("//") || w.contains('@'));
    let prints = ["node", "bun", "deno", "perl", "ruby"].contains(&program.as_str());
    let code = lower.iter().skip(1).any(|w| match w.as_str() {
        "-c" | "/c" | "/k" | "-e" | "-ec" | "-command" | "-encodedcommand" | "-enc" | "--eval" => true,
        "-p" | "-pe" | "--print" => prints,
        w => w.starts_with("--output") || program == "cargo" && w.starts_with("--config") || ["sed", "perl"].contains(&program.as_str()) && w.starts_with('-') && w.contains('i'),
    });
    let only = ONLY.iter().find(|(programs, _)| programs.contains(&program.as_str())).is_none_or(|(_, may)| lower.get(1).is_some_and(|w| may.contains(&w.as_str())));
    only && !away && !code && !program.contains('=') && !words.iter().flat_map(|w| parts(w)).any(|w| NEVER.contains(&w.as_str()))
}

/// Whether a command may leave the shell of its chat another one, such as with a name that now stands for something else.
pub fn bends_shell(command: &str) -> bool {
    let bare = command.replace(['"', '\'', '\\'], "");
    let names = |w: &str| w.split_once('=').is_some_and(|(name, _)| name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'));
    // As a command it reads in a file; anywhere else it is a folder.
    let reads = |step: &str| step.split_whitespace().find(|w| !["then", "do", "else", "time", "command"].contains(w)) == Some(".");
    let changes = |w: &str| SHELL.contains(&w) || names(w);
    bare.contains("()") || bare.split(&[';', '|', '&', '(', ')', '{', '}', '`', '\n']).any(|step| reads(step) || step.split(|c: char| c.is_whitespace() || "<>$".contains(c)).any(changes))
}

/// What a rule for this call would say; none if it has to ask each time.
pub fn text(tool: &str, input: &Value) -> Option<String> {
    if tool.starts_with("mcp__") {
        return (!tool.starts_with("mcp__luma_") && !always_asks(tool)).then(String::new);
    }
    let input = input.as_object().filter(|_| tool == "bash")?;
    // What a rule would not say, such as a folder or a name to keep running by, makes it another command.
    let known = |(key, value): (&String, &Value)| key == "command" || key == "timeout" && value.is_number() || value.is_null() || value == false || value == "";
    let command = input.get("command")?.as_str()?;
    (input.iter().all(known) && harmless(command)).then(|| command.into())
}

/// Whether OMP asks no more than "may this run?", and about this very command. It gives a reason when there is more to it,
/// such as a folder with keys. A tool that is given nothing has only its name there.
pub fn bare(ask: &Ask, tool: &str, text: &str) -> bool {
    let mut lines = ask.text.lines();
    let (first, next) = (lines.next(), lines.next());
    let same = if text.is_empty() { next.is_none_or(|l| l == "Arguments:") } else { next == Some(&format!("Command: {text}")) };
    ask.kind == Kind::Approval && first == Some(&format!("Allow tool: {tool}")) && same && ask.options.iter().any(|o| o == "Approve")
}

/// How the folder is built, down to its third floor; none if there is too much to look at.
fn build_files(folder: &Path, from: Instant) -> Option<Vec<PathBuf>> {
    let (mut found, mut seen, mut next) = (vec![], 0, vec![(folder.to_path_buf(), 0)]);
    while let Some((dir, deep)) = next.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            seen += 1;
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if seen > MOST.0 || found.len() > MOST.1 || from.elapsed() > LONGEST {
                return None;
            }
            let builds = BUILDS.contains(&name.as_str()) || BUILD_KINDS.iter().any(|kind| name.ends_with(kind)) || name.contains(".config.") || dir.ends_with(".cargo") && name.starts_with("config");
            let Ok(kind) = entry.file_type() else { continue };
            if builds && !kind.is_dir() {
                found.push(entry.path());
            } else if kind.is_dir() && deep < 3 && (name == ".cargo" || !name.starts_with('.') && !HEAVY.contains(&name.as_str())) {
                next.push((entry.path(), deep + 1));
            }
        }
    }
    Some(found)
}

fn sum(path: &Path) -> Option<String> {
    let about = path.metadata().ok()?;
    if about.len() > LARGE {
        return Some(format!("{} {}", about.len(), about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos()));
    }
    let text: String = std::fs::read(path).ok()?.into_iter().map(char::from).collect();
    crate::phone::fingerprint(&text)
}

/// The files that decide what a command does, by path, and a checksum of each. None if that cannot be told. It reads many
/// files, so it belongs in the background.
pub fn files(folder: &Path, command: &str) -> Option<Files> {
    let from = Instant::now();
    let words = words(command).unwrap_or_default();
    let program = program(&words);
    // A program of the folder can have the name of one that only shows something.
    if words.is_empty() || SHOWS.contains(&program.as_str()) && !words[0].contains('/') {
        return Some(Files::new());
    }
    // `python -m a.b` runs a/b.py if the folder has it.
    let module = words.iter().skip_while(|w| *w != "-m").nth(1).map(|name| name.replace('.', "/")).filter(|name| !name.starts_with('/'));
    let named: Vec<_> = words.iter().chain(&module).flat_map(|w| ENDS.iter().map(move |end| folder.join(format!("{w}{end}")))).filter(|path| path.is_file()).collect();
    let runs = SHELLS.contains(&program.as_str()) || RUNS.contains(&program.as_str()) && module.is_none() && words.iter().skip(1).any(|w| !w.starts_with('-'));
    if named.is_empty() && runs {
        return None;
    }
    let name = |path: &Path| path.strip_prefix(folder).unwrap_or(path).to_string_lossy().replace('\\', "/");
    let one = |path: PathBuf| sum(&path).filter(|_| from.elapsed() < LONGEST).map(|sum| (name(&path), sum));
    named.into_iter().chain(build_files(folder, from)?).map(one).collect()
}

/// The first file that is not as it was.
pub fn changed(was: &Files, is: &Files) -> Option<String> {
    let new = is.iter().find(|(name, sum)| was.get(*name) != Some(sum)).map(|(name, _)| name);
    new.or_else(|| was.keys().find(|name| !is.contains_key(*name))).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::Form;
    use serde_json::json;

    fn command(command: &str) -> Option<String> {
        text("bash", &json!({ "command": command }))
    }

    #[test]
    fn one_plain_command_may_run_for_good() {
        for fine in ["cargo test", "cargo test --all -- --nocapture", "cargo build --release -p window", "npm run build", "git status", "python -m pytest tests/one.py", "./build.sh", "make -j8", "cargo fmt --check", "git diff --stat", "msbuild app.vcxproj /p:Configuration=Release", "cmake --build out --config Release", "pytest -k 'not slow'"] {
            assert_eq!(command(fine).as_deref(), Some(fine));
        }
    }

    #[test]
    fn what_may_do_more_than_it_says_asks_each_time() {
        let joined = ["a && b", "a | b", "a; b", "a > b", "a < b", "a `b`", "a $(b)", "a $B", "a\nb", "a\rb", "a %B%", "a &", "ls *", "ls ~", "a {b,c}", r"r\m x", "a 'b"];
        let away = ["git push", "GIT PUSH", "ssh box ls", "curl x.y", r"dir \\server\share", "ls //server/share", "cat file://x/y", "git fetch me@box:x"];
        let harm = ["shutDown now", "cp a b", "sed -i s/a/b/ x", "cat id_rsa", "npm run pushAll", "rm -rf x", "rm.exe x", "/usr/bin/rm x", "cargo clean", "git reset --hard", "git checkout .", "git pull", "gh pr list", "format c:", "npm install", "npm i x add", "npx tool", "cargo install x", "taskkill 1", "find . -delete", "find . -exec x", "r\"\"m x", "'rm' x", "git branch -D x", "git -C .. status", "git diff --output=x", "npm i x", "npm ci", "yarn", "cat .env", "cat server.key", "cargo --config=x test"];
        let code = ["python -c 1", "node -e 1", "node -p 1", "powershell -Command x", "cmd /c x", "bash -c x", "git -c a.b=c status", "PATH=x cargo test"];
        for odd in joined.iter().chain(&away).chain(&harm).chain(&code).chain(&["", " ", "a\u{202E}b"]) {
            assert_eq!(command(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_shell_that_may_mean_something_else_is_noticed() {
        for bent in ["export A=1", "cd x && PATH=/x", "cargo() { rm x; }", "alias ls=x", "a; e\"xpor\"t B=1", ". ./setup.sh", "cd x && . y", "if a; then . y; fi", "source x", "printf -v PATH x", "function ls { x; }", "read PATH"] {
            assert!(bends_shell(bent), "{bent}");
        }
        for same in ["cargo test", "cd x && ls | head -5", "git log --format=%h", "cmake -DX=1 .", "grep -r x . | head", "cat a.txt > b.txt"] {
            assert!(!bends_shell(same), "{same}");
        }
    }

    #[test]
    fn a_command_with_more_to_it_is_another_one() {
        assert_eq!(text("bash", &json!({ "command": "cargo test", "timeout": 60, "pty": false, "name": "" })).as_deref(), Some("cargo test"));
        for more in [json!({ "cwd": "C:/" }), json!({ "env": { "A": "b" } }), json!({ "name": "web" }), json!({ "pty": true }), json!({ "timeout": "x" })] {
            let mut input = json!({ "command": "cargo test" });
            input.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            assert_eq!(text("bash", &input), None, "{input}");
        }
        assert_eq!([text("bash", &json!({})), text("bash", &Value::Null)], [None, None]);
    }

    #[test]
    fn only_some_tools_may_run_for_good() {
        assert_eq!([text("mcp__ida_pro_mcp_rename", &json!({})), text("mcp__notes_set_title", &json!({ "a": 1 }))], [Some(String::new()), Some(String::new())]);
        let never = ["eval", "edit", "write", "browser", "computer", "debug", "task", "ast_edit", "read", "mcp__luma_vault_write", "mcp__ida_pro_mcp_py_eval", "mcp__ida_pro_mcp_py_exec_file", "mcp__ida_pro_mcp_patch_asm", "mcp__ida_pro_mcp_dbg_start", "mcp__git_push", "mcp__fs_delete_file", "mcp__shell_open", "mcp__chat_send_message", "mcp__shop_pay", "mcp__disk_clear", "mcp__disk_deletefile", "mcp__x_removeAll"];
        for tool in never {
            assert_eq!(text(tool, &json!({ "command": "ls" })), None, "{tool}");
        }
    }

    fn ask(text: &str) -> Ask {
        Ask { id: "1".into(), chat: "c".into(), at: Instant::now(), text: text.into(), options: vec!["Approve".into(), "Deny".into()], kind: Kind::Approval, call: "x".into(), form: Form::default() }
    }

    #[test]
    fn only_the_bare_question_is_answered_for_the_person() {
        let ls = "Allow tool: bash\nCommand: ls";
        assert!(bare(&ask(ls), "bash", "ls") && bare(&ask(&format!("{ls}\n\ntimeout:\n60")), "bash", "ls"));
        assert!(!bare(&ask("Allow tool: bash\nReason: Restricted folder: ~/.ssh\nCommand: ls"), "bash", "ls"));
        assert!(!bare(&ask(ls), "eval", "ls") && !bare(&ask("Allow tool: bash"), "bash", "ls") && !bare(&ask("Allow tool: bash \nCommand: ls"), "bash", "ls"));
        // Two calls that have one name: the question is about the other one.
        assert!(!bare(&ask("Allow tool: bash\nCommand: rm x"), "bash", "ls") && !bare(&ask("Allow tool: bash\nCommand: ls\u{20}"), "bash", "ls"));
        assert!(!bare(&Ask { kind: Kind::Choice, ..ask(ls) }, "bash", "ls") && !bare(&Ask { options: vec!["Yes".into()], ..ask(ls) }, "bash", "ls"));
    }

    #[test]
    fn a_tool_that_is_given_nothing_may_run_for_good_too() {
        assert!(bare(&ask("Allow tool: mcp__a_b"), "mcp__a_b", "") && bare(&ask("Allow tool: mcp__a_b\nArguments:\n{}"), "mcp__a_b", ""));
        assert!(!bare(&ask("Allow tool: mcp__a_b\nReason: x"), "mcp__a_b", "") && !bare(&ask("Allow tool: mcp__a_bc"), "mcp__a_b", ""));
    }

    #[test]
    fn a_changed_build_or_script_is_noticed() {
        let folder = std::env::temp_dir().join(format!("luma-rule-{}", std::process::id()));
        let put = |name: &str, text: &str| {
            std::fs::create_dir_all(folder.join(name).parent().unwrap()).unwrap();
            std::fs::write(folder.join(name), text).unwrap();
        };
        put("Cargo.toml", "one");
        put("part/build.rs", "one");
        put("target/deep/Cargo.toml", "one");
        put("tools/go.sh", "one");
        put("notes.md", "one");
        let sums = |command: &str| files(&folder, command).unwrap();
        let was = sums("cargo test");
        assert_eq!(was.keys().collect::<Vec<_>>(), ["Cargo.toml", "part/build.rs"]);
        put("notes.md", "two");
        assert_eq!(changed(&was, &sums("cargo test")), None);
        put("part/build.rs", "two");
        assert_eq!(changed(&was, &sums("cargo test")).as_deref(), Some("part/build.rs"));
        put("part/build.rs", "one");
        put("part/package.json", "new");
        assert_eq!(changed(&was, &sums("cargo test")).as_deref(), Some("part/package.json"));
        std::fs::remove_file(folder.join("part/package.json")).unwrap();
        std::fs::remove_file(folder.join("Cargo.toml")).unwrap();
        assert_eq!(changed(&was, &sums("cargo test")).as_deref(), Some("Cargo.toml"));
        let script = sums("bash tools/go.sh");
        put("tools/go.sh", "two");
        assert_eq!(changed(&script, &sums("bash tools/go.sh")).as_deref(), Some("tools/go.sh"));
        put("tools/date", "one");
        let shows = sums("tools/date");
        put("tools/date", "two");
        assert_eq!(changed(&shows, &sums("tools/date")).as_deref(), Some("tools/date"));
        assert!(sums("date").is_empty());
        put("tools/two words.py", "one");
        assert_eq!(sums("python 'tools/two words.py'").keys().last().map(String::as_str), Some("tools/two words.py"));
        assert!(files(&folder, "bash tools/gone.sh").is_none() && sums("git status").is_empty() && sums("").is_empty());
        // The name of a script without its end, a module, and a script that is not there.
        put("tools/run.js", "one");
        put("tools/go.py", "one");
        assert!(sums("node tools/run").contains_key("tools/run.js") && sums("python -m tools.go").contains_key("tools/go.py"));
        assert!(files(&folder, "node tools/gone").is_none() && files(&folder, "node --version").is_some() && files(&folder, "python -m pytest").is_some());
        // A large one is not read.
        std::fs::File::create(folder.join("demo.bin")).unwrap().set_len(LARGE + 1).unwrap();
        assert!(sums("node tools/run demo.bin")["demo.bin"].starts_with(&format!("{} ", LARGE + 1)));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
