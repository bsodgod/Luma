//! What a command line is, by its parts. One that only looks around or tidies up proves nothing and is not counted.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    /// It proves nothing and changes no code.
    #[default]
    Look,
    /// It starts a program, which may be a test.
    Runs,
    /// It writes code, or may, after all that it runs.
    Changes,
}

const LOOK: &[&str] = &[
    "cd", "ls", "dir", "cat", "type", "head", "tail", "grep", "findstr", "rg", "where", "which", "echo", "printf", "pwd", "wc", "uniq", "stat", "tree", "sleep", "wait", "kill", "taskkill", "tasklist", "mkdir", "true", "exit", "set",
    "export", "command", "cut", "tr", "date", "whoami", "hostname", "basename", "dirname", "realpath", "file", "du", "df", "clear", "cls", "uname", "pushd", "popd", "less", "more", "for", "done", "fi", "esac", "case", "in", "false",
    "read", "return", "break", "continue", ":",
];
const WRITE: &[&str] = &["rm", "mv", "cp", "touch", "patch", "chmod", "ln"];
/// What Git does without touching the files.
const GIT: &[&str] = &[
    "status", "diff", "log", "show", "branch", "rev-parse", "ls-files", "blame", "remote", "describe", "config", "add", "commit", "push", "fetch", "tag", "init", "grep", "cat-file", "ls-tree", "ls-remote", "shortlog", "reflog",
    "rev-list", "merge-base", "show-ref", "for-each-ref", "check-ignore", "diff-tree", "version", "help",
];
/// Programs that write code when this word comes first.
const SUB: &[(&str, &[&str])] = &[
    ("cargo", &["fix", "add", "remove", "update"]),
    ("npm", &["install", "i", "ci", "add"]),
    ("pnpm", &["install", "i", "add"]),
    ("yarn", &["install", "add"]),
    ("pip", &["install"]),
    ("dotnet", &["add", "restore"]),
    ("go", &["fmt", "get", "mod"]),
];
/// These run what is named in a project's own list, so its name says what it does.
const LISTS: &[&str] = &["npm", "pnpm", "yarn", "bun"];
/// What stands before the program that is meant.
const BEFORE: &[&str] = &["time", "timeout", "env", "nohup", "nice", "exec", "do", "then", "else", "elif", "if", "while", "until", "!"];
const CHECKS: &[&str] = &[
    "test", "tests", "pytest", "ctest", "vitest", "jest", "nextest", "unittest", "build", "make", "msbuild", "cmake", "ninja", "check", "cl", "clang", "clang++", "gcc", "g++", "tsc", "rustc", "javac", "clippy", "lint", "eslint", "mypy",
    "vet",
];
/// Their other words say what they do.
const TOLD: &[&str] = &["cargo", "npm", "pnpm", "yarn", "bun", "go", "dotnet", "mvn", "gradle", "gradlew", "just", "zig", "swift", "flutter", "dart", "deno", "bazel", "meson", "mix", "ruff", "prettier"];
/// They run a script, whose name says what it does.
const SCRIPTS: &[&str] = &["node", "python", "python3", "py", "bash", "sh", "powershell", "pwsh", "ruby", "perl", "php"];
/// These end with 1 when two things differ, which is no failure.
const COMPARE: &[&str] = &["test", "[", "[[", "diff", "cmp", "fc"];
/// Commands inside commands are read this deep. What comes from a model has no end by itself.
const DEEPEST: usize = 20;
const NOWHERE: &[&str] = &["/dev/null", "/dev/stdout", "/dev/stderr", "nul", "$null"];

/// Whether a change to this file can break a test: it is no note, no log, no lock file, and nothing that a build makes.
pub fn code(path: &str) -> bool {
    let name = path.replace(['"', '\''], "").rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    if name == "cmakelists.txt" || name.starts_with("requirements") {
        return true;
    }
    let last = name.rsplit_once('.').map_or("", |(_, last)| last);
    !matches!(last, "md" | "markdown" | "txt" | "rst" | "adoc" | "log" | "csv" | "out" | "lock" | "snap" | "obj" | "o" | "exe" | "dll" | "lib" | "pdb") && name != "package-lock.json"
}

/// One command of a line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    words: Vec<String>,
    /// What it says goes into a file.
    puts: bool,
    /// And that file is code.
    writes: bool,
    /// The line of the text in which it begins.
    pub row: usize,
}

/// Reads a text as a shell does, as far as it matters where a command begins and ends.
#[derive(Default)]
struct Reader {
    all: Vec<char>,
    at: usize,
    row: usize,
    out: Vec<Part>,
    /// The words that end the texts handed over with `<<` in this line. They begin in the next one.
    texts: Vec<String>,
    /// How many commands it stands inside of.
    depth: usize,
}

impl Reader {
    fn next(&mut self) -> Option<char> {
        let c = *self.all.get(self.at)?;
        self.at += 1;
        self.row += (c == '\n') as usize;
        Some(c)
    }

    /// Whether commands begin here that stand inside the words of another one.
    fn opens(&self) -> bool {
        self.sees('(') && self.depth < DEEPEST
    }

    fn sees(&self, c: char) -> bool {
        self.all.get(self.at) == Some(&c)
    }

    /// Commands up to `end`, or to the end of the text. Those inside the words of another one come before it.
    fn commands(&mut self, end: Option<char>) {
        self.depth += 1;
        let (mut part, mut word, mut deep) = (Part { row: self.row, ..Part::default() }, String::new(), 0);
        while let Some(c) = self.next() {
            match c {
                _ if Some(c) == end && deep == 0 => break,
                '\\' => match self.next() {
                    None | Some('\n') => {}
                    Some(c) => word.extend(['\\', c]),
                },
                '\'' => {
                    word.push(c);
                    while let Some(c) = self.next() {
                        word.push(c);
                        if c == '\'' {
                            break;
                        }
                    }
                }
                '"' => self.quoted(&mut word),
                '$' | '<' if self.opens() => self.inside(&mut word),
                '`' if self.depth < DEEPEST => self.commands(Some('`')),
                '#' if word.is_empty() => while !self.sees('\n') && self.next().is_some() {},
                '<' if self.sees('<') => self.handed_over(),
                '>' => {
                    // In `2>` the number is no word of its own.
                    if word.chars().all(|c| c.is_ascii_digit()) {
                        word.clear();
                    }
                    let to = self.target();
                    if !to.starts_with('&') {
                        part.puts = true;
                        part.writes |= !NOWHERE.contains(&to.to_lowercase().as_str()) && code(&to);
                    }
                    part.add(&mut word);
                }
                '&' if self.sees('>') => {}
                '\n' | ';' | '|' | '&' => {
                    part.add(&mut word);
                    self.done(&mut part);
                    if c == '\n' {
                        self.skip_texts();
                    }
                    part.row = self.row;
                }
                _ if c.is_whitespace() => {
                    part.add(&mut word);
                }
                _ => {
                    deep += (c == '(') as i32 - (c == ')') as i32;
                    word.push(c);
                }
            }
        }
        part.add(&mut word);
        self.done(&mut part);
        self.depth -= 1;
    }

    fn done(&mut self, part: &mut Part) {
        let part = std::mem::take(part);
        if !part.words.is_empty() || part.writes {
            self.out.push(part);
        }
    }

    /// The rest of a text between double quotes, in which commands can stand too.
    fn quoted(&mut self, word: &mut String) {
        word.push('"');
        while let Some(c) = self.next() {
            match c {
                '\\' => word.extend(Some(c).into_iter().chain(self.next())),
                '$' if self.opens() => self.inside(word),
                '`' if self.depth < DEEPEST => self.commands(Some('`')),
                _ => word.push(c),
            }
            if c == '"' {
                return;
            }
        }
    }

    /// `$(…)`: commands whose words become part of this one, or something to calculate.
    fn inside(&mut self, word: &mut String) {
        word.push('$');
        self.next();
        if !self.sees('(') {
            return self.commands(Some(')'));
        }
        let mut deep = 1;
        while deep > 0 && let Some(c) = self.next() {
            deep += (c == '(') as i32 - (c == ')') as i32;
        }
    }

    fn handed_over(&mut self) {
        self.next();
        // `<<<` hands over the word behind it.
        if self.sees('<') {
            self.next();
            return;
        }
        while self.sees('-') || self.sees(' ') {
            self.next();
        }
        let mut end = String::new();
        while let Some(&c) = self.all.get(self.at).filter(|c| !c.is_whitespace() && !matches!(c, ';' | '|' | '&' | '>' | '<' | ')')) {
            end.push(c);
            self.at += 1;
        }
        self.texts.push(end.replace(['"', '\'', '\\'], ""));
    }

    fn skip_texts(&mut self) {
        for end in std::mem::take(&mut self.texts) {
            loop {
                let mut row = String::new();
                while let Some(c) = self.next().filter(|c| *c != '\n') {
                    row.push(c);
                }
                if row.trim() == end || self.at >= self.all.len() {
                    break;
                }
            }
        }
    }

    /// Where the output goes that a `>` sends away.
    fn target(&mut self) -> String {
        while self.all.get(self.at).is_some_and(|c| matches!(c, '>' | '|' | ' ' | '\t')) {
            self.at += 1;
        }
        let mut to = String::new();
        if let Some(q) = self.all.get(self.at).copied().filter(|c| matches!(c, '"' | '\'')) {
            self.at += 1;
            while let Some(c) = self.next().filter(|c| *c != q) {
                to.push(c);
            }
            return to;
        }
        while let Some(&c) = self.all.get(self.at).filter(|c| !c.is_whitespace() && !matches!(c, ';' | '|' | ')') && (**c != '&' || to.is_empty())) {
            to.push(c);
            self.at += 1;
        }
        to
    }
}

/// The commands of a text.
pub fn parts(text: &str) -> Vec<Part> {
    let mut reader = Reader { all: text.chars().filter(|c| *c != '\r').collect(), ..Reader::default() };
    reader.commands(None);
    reader.out
}

/// The program of a word, in small letters and without its folder.
fn name(word: &str) -> String {
    let name = bare(word).rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    [".exe", ".cmd"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(&name).into()
}

/// A word without the quotes and brackets around it.
fn bare(word: &str) -> &str {
    word.trim_start_matches(['"', '\'', '(', '{']).trim_end_matches(['"', '\'', ')', '}'])
}

/// Whether a name says that this tests or builds. `run_tests.py` does, and `fix_tests.py` may do anything.
fn named(word: &str) -> bool {
    let name = name(word);
    let stem = name.trim_start_matches('-');
    let stem = stem.split_once('.').map_or(stem, |(stem, _)| stem);
    let mut all = stem.split(|c: char| !c.is_alphanumeric()).skip_while(|w| *w == "run");
    CHECKS.contains(&stem) || all.next().is_some_and(|w| CHECKS.contains(&w))
}

impl Part {
    /// One whose words nobody told.
    pub fn unknown() -> Self {
        Self { words: vec!["?".into()], ..Self::default() }
    }

    pub fn at(self, row: usize) -> Self {
        Self { row, ..self }
    }

    fn add(&mut self, word: &mut String) {
        if !word.is_empty() {
            self.words.push(std::mem::take(word));
        }
    }

    /// Its words from the program on, without what stands before that.
    fn own(&self) -> &[String] {
        let mut words = &self.words[..];
        while let [first, next, ..] = words {
            let sets = first.split_once('=').is_some_and(|(name, _)| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_'));
            let time = first.trim_end_matches('s').chars().all(|c| c.is_ascii_digit());
            let brackets = first.chars().all(|c| matches!(c, '(' | '{' | '}'));
            let skip = match name(first).as_str() {
                "python" | "python3" | "py" if next == "-m" => 2,
                "uv" | "poetry" | "pipenv" if next == "run" => 2,
                "npm" | "pnpm" | "yarn" | "bun" if matches!(next.as_str(), "exec" | "dlx" | "x") => 2,
                "npx" | "bunx" | "xargs" => 1 + words[1..].iter().take_while(|w| w.starts_with('-')).count(),
                "command" if !next.starts_with('-') => 1,
                _ if sets || time || brackets || BEFORE.contains(&first.as_str()) => 1,
                _ => break,
            };
            words = words.get(skip..).unwrap_or_default();
        }
        words
    }

    pub fn name(&self) -> String {
        name(self.own().first().map(String::as_str).unwrap_or_default())
    }

    /// Whether it may have written into some file that is no code, as it says itself.
    pub fn puts(&self) -> bool {
        self.puts || matches!(self.name().as_str(), "mkdir" | "tee")
    }

    pub fn compares(&self) -> bool {
        COMPARE.contains(&self.name().as_str())
    }

    /// Whether it runs a script of the shell. OMP does that by itself and takes it for reading.
    pub fn scripts(&self) -> bool {
        matches!(self.name().as_str(), "bash" | "sh" | "source" | "." | "eval")
    }

    /// Whether it is a test or a build. All else may have written code itself, whatever it is called.
    pub fn checks(&self) -> bool {
        let (name, words) = (self.name(), self.own());
        let mut others = words.iter().skip(1);
        match () {
            _ if self.kind() != Kind::Runs => false,
            _ if SCRIPTS.contains(&name.as_str()) => others.clone().any(|w| w == "--test") || others.find(|w| !w.starts_with('-')).is_some_and(|w| named(w)),
            _ if TOLD.contains(&name.as_str()) => others.any(|w| named(w)),
            _ => named(&name),
        }
    }

    pub fn kind(&self) -> Kind {
        if self.writes {
            return Kind::Changes;
        }
        let (name, words) = (self.name(), self.own());
        let has = |test: &dyn Fn(&str) -> bool| words.iter().skip(1).any(|w| test(bare(w)));
        let first = words.iter().skip(1).map(|w| bare(w)).find(|w| !w.starts_with(['-', '+']));
        let short = |letter: char| has(&|w| w.starts_with('-') && !w.starts_with("--") && w.contains(letter));
        let (or_look, or_runs) = (|yes: bool| if yes { Kind::Changes } else { Kind::Look }, |yes: bool| if yes { Kind::Changes } else { Kind::Runs });
        // A formatter that only says what it would change.
        let dry = has(&|w| matches!(w, "--check" | "--diff" | "--dry-run" | "--verify-no-changes" | "--list-different"));
        let version = match words {
            [_, w] => matches!(bare(w), "--version" | "--help") || matches!(bare(w), "-v" | "-V") && matches!(name.as_str(), "node" | "npm" | "pnpm" | "yarn" | "python" | "python3" | "py" | "cargo" | "rustc"),
            _ => false,
        };
        match name.as_str() {
            // Only a bracket that closes, or a program that is not there.
            "" => Kind::Look,
            _ if version => Kind::Look,
            "git" => match git(words) {
                Some(("stash" | "worktree", then)) => or_look(!matches!(then, "list" | "show")),
                does => or_look(does.is_some_and(|(does, _)| !GIT.contains(&does))),
            },
            "sed" => or_look(short('i') || has(&|w| w.starts_with("--in-place"))),
            "sort" => or_look(short('o') || has(&|w| w.starts_with("--output"))),
            "tee" => or_look(words.iter().skip(1).any(|to| code(to))),
            "find" if has(&|w| w == "-delete") => Kind::Changes,
            // What it runs for each file.
            "find" => match words.iter().position(|w| w.starts_with("-exec") || w.starts_with("-ok")) {
                Some(at) => Part { words: words[at + 1..].to_vec(), ..Part::default() }.kind(),
                None => Kind::Look,
            },
            "awk" if !has(&|w| w.contains('>') || w.contains("system")) => Kind::Look,
            "prettier" => or_runs(!dry && (short('w') || has(&|w| w == "--write"))),
            "gofmt" => or_runs(short('w')),
            "clang-format" => or_runs(!dry && short('i')),
            "black" | "rustfmt" => or_runs(!dry),
            "cargo" | "ruff" | "dotnet" if matches!(first, Some("fmt" | "format")) => or_runs(!dry),
            _ if has(&|w| w == "--fix" || w == "--write") || WRITE.contains(&name.as_str()) => Kind::Changes,
            _ if SUB.iter().any(|(program, does)| *program == name && first.is_some_and(|w| does.contains(&w))) => Kind::Changes,
            _ if LISTS.contains(&name.as_str()) && has(&|w| w.split([':', '-', '_']).any(|w| matches!(w, "fix" | "format" | "fmt" | "write"))) => Kind::Changes,
            _ if LOOK.contains(&name.as_str()) => Kind::Look,
            _ => Kind::Runs,
        }
    }
}

/// What Git is told to do, after its own settings, and the word behind that.
fn git(words: &[String]) -> Option<(&str, &str)> {
    let mut words = words.iter().skip(1);
    while let Some(word) = words.next() {
        match word.as_str() {
            "-C" | "-c" => drop(words.next()),
            other if other.starts_with('-') => {}
            other => return Some((bare(other), words.next().map_or("", |w| bare(w)))),
        }
    }
    None
}

/// The last part that does not only look. It decides what the whole is.
pub fn last(all: &[Part]) -> Option<&Part> {
    all.iter().rfind(|part| part.kind() != Kind::Look)
}

/// Whether the line has something that keeps one program's failure from being that of the whole.
pub fn hides(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('!') || ["&&", ">&", "&>"].iter().fold(line.to_string(), |line, whole| line.replace(whole, "")).contains(['|', ';', '&', '\n', '`']) || line.contains("$(")
}

/// Whether a program in it is cut off as soon as enough was read of it.
pub fn cut_off(line: &str) -> bool {
    line.split('|').skip(1).any(|part| part.split_whitespace().next() == Some("head"))
}

/// The line of a text in which something happened, without its comment. "…" says that there are more.
pub fn shown(text: &str, row: usize) -> String {
    let rows: Vec<_> = text.lines().map(without_comment).collect();
    let more = rows.iter().enumerate().any(|(i, other)| i != row && !other.is_empty());
    format!("{}{}", rows.get(row).unwrap_or(&""), if more { " …" } else { "" })
}

fn without_comment(row: &str) -> &str {
    let (mut quote, mut before) = (None, ' ');
    for (at, c) in row.char_indices() {
        match quote {
            Some(q) if q == c => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None if c == '#' && before.is_whitespace() => return row[..at].trim(),
            _ => {}
        }
        before = c;
    }
    row.trim()
}

#[cfg(test)]
mod tests {
    use super::Kind::{Changes, Look, Runs};
    use super::*;

    fn kind(line: &str) -> Kind {
        last(&parts(line)).map(Part::kind).unwrap_or_default()
    }

    fn checks(line: &str) -> bool {
        last(&parts(line)).is_some_and(Part::checks)
    }

    #[test]
    fn a_line_is_what_its_last_part_does_that_does_not_only_look() {
        let all = [
            ("ls && cat one.js", Look),
            ("git status", Look),
            ("git -C . diff --stat", Look),
            ("git --no-pager diff", Look),
            ("git add -A && git commit -qm x", Look),
            ("ls one.js > /dev/null 2>&1", Look),
            ("sleep 1", Look),
            ("mkdir -p a/b", Look),
            ("cd a && ls", Look),
            ("git commit -m \"run; cargo test > all\"", Look),
            ("cat a | grep -n 'x; y' | head -3", Look),
            ("sed -n 1,5p a.rs", Look),
            ("cargo test", Runs),
            ("cargo test 2>&1 | tail -20", Runs),
            ("cargo test; echo \"exit $?\"", Runs),
            ("git status && cargo test", Runs),
            ("cd a && RUST_LOG=1 cargo build", Runs),
            ("cargo fmt && cargo test", Runs),
            ("cargo test && git commit -qam x", Runs),
            ("python - <<'EOF'\nprint(1)\nEOF", Runs),
            ("cat > t.py <<EOF\nimport os\nEOF\npython t.py", Runs),
            ("timeout 60 ./build/app.exe", Runs),
            ("\"C:/x y/cl.exe\" /c a.cpp", Runs),
            ("npm run build", Runs),
            ("node -e \"a > b; c\"", Runs),
            ("cargo test &> /dev/null", Runs),
            ("./build.sh", Runs),
            ("git checkout -- a.rs", Changes),
            ("git stash", Changes),
            ("git show HEAD:fix.js > one.js", Changes),
            ("echo x > y.js && git add -A", Changes),
            ("node -p 1 >/dev/null; sed -i 's/7/8/' one.js", Changes),
            ("cargo test && cargo fmt", Changes),
            ("npm install", Changes),
            ("cargo test > log.txt; cat log.txt", Runs),
            ("cargo test 2>&1 | tee build.log", Runs),
            ("cat a.rs | tee b.rs", Changes),
            ("echo hi >notes.txt", Look),
            ("echo hi 2>>\"a b.rs\"", Changes),
            ("cargo test 2>&1 >/dev/null | tail -3", Runs),
            ("python t.py; cat > a.rs <<'EOF'\nfn main() {}\nEOF", Changes),
            ("prettier --write a.js", Changes),
            // Beyond the prototype: what stands around commands in longer scripts.
            ("# how it stands\ngit status  # and more", Look),
            ("git status \\\n  --short", Look),
            ("cargo test \\\n  --release", Runs),
            ("(cd a && git status)", Look),
            ("for f in a b; do git diff $f; done", Look),
            ("if [ -f a ]; then cargo test; fi", Runs),
            ("find . -name '*.rs' | wc -l", Look),
            ("find . -name '*.orig' -delete", Changes),
            ("cargo +nightly fmt", Changes),
            ("cargo clippy --fix --allow-dirty", Changes),
            ("git commit -m \"$(cat <<'EOF'\nRun the tests; cargo test\nEOF\n)\"", Look),
            ("", Look),
            ("node -v", Look),
            ("pytest -v", Runs),
            ("git grep foo", Look),
            ("git stash list", Look),
            ("command cargo test", Runs),
            ("command -v cargo", Look),
            ("echo \"$(npm test)\"", Runs),
            ("echo `npm test`", Runs),
            ("echo $((1 << 4))\nls", Look),
            ("grep -n \"cout << x\" a.cpp\nsed -i 's/x/y/' a.cpp", Changes),
            ("git commit -m \"$(cat <<'EOF'\nIt's a \"test\"; cargo test > a.rs\nEOF\n)\" && git push", Look),
            ("sed --in-place=.bak s/7/8/ a.js", Changes),
            ("sort -o a.js a.js", Changes),
            ("sort a.txt", Look),
            ("npx prettier --write a.js", Changes),
            ("npx prettier --check .", Runs),
            ("python -m black src", Changes),
            ("python -m black --check src", Runs),
            ("python -m pip install x", Changes),
            ("npm run lint:fix", Changes),
            ("cargo fmt --check", Runs),
            ("cargo test && cargo fmt -- --check", Runs),
            ("find . -name '*.rs' -exec grep x {} \\;", Look),
            ("ls | xargs -n 1 rm", Changes),
            ("diff <(node a.js) b.txt", Runs),
        ];
        for (line, wanted) in all {
            assert_eq!(kind(line), wanted, "{line}");
        }
    }

    #[test]
    fn notes_and_what_a_build_makes_are_no_code() {
        for path in ["src/a.RS", "CMakeLists.txt", r"a\requirements-dev.txt", "Makefile", "a.json", "\"a b.rs\"", "Cargo.toml"] {
            assert!(code(path), "{path}");
        }
        for path in ["Cargo.lock", "README.md", "notes.TXT", "a/package-lock.json", "app.exe", "run.log"] {
            assert!(!code(path), "{path}");
        }
    }

    #[test]
    fn a_test_or_a_build_is_known() {
        for line in ["cargo test", "npm run build", "python -m pytest -q", "cd a && msbuild a.sln", "node check.js", "python scripts/run_tests.py", "./build.sh", "cmake --build out", "npx tsc", "cargo fmt --check", "node --test"] {
            assert!(checks(line), "{line}");
        }
        for line in ["node fix.js", "python fix_tests.py", "node scripts/build/rename.js", "node -v", "git commit -m \"a test\" && node fix.js", "ls tests", "cargo test; node fix.js", "./app tests"] {
            assert!(!checks(line), "{line}");
        }
    }

    #[test]
    fn what_hides_how_a_program_ended() {
        for line in ["npm test | tail -5", "a\nb", "npm test & wait", "npm test &", "! npm test", "npm test; ls", "echo $(npm test)"] {
            assert!(hides(line), "{line}");
        }
        assert!(!hides("npm test\n") && !hides("cd a && npm test 2>&1") && !hides("npm test &> a.log"));
        assert!(cut_off("cargo test | head -5") && cut_off("a |head") && !cut_off("cat head | tail"));
    }

    #[test]
    fn no_text_of_a_model_is_too_deep_to_read() {
        for text in ["$(".repeat(100_000), "\"$(`".repeat(50_000), "<<".into(), "<<a\nb".into(), "echo $((".into(), "a >".into(), "'".into(), "\\".into()] {
            parts(&text);
        }
    }
}
