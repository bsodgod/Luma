//! Whether an answer says that its work was tested, built or run. The rule only knows English and clear sentences. It would
//! rather miss one: then the line under the answer says the same, only not in amber.

/// Before the claim these turn it round.
const NOT: &[&str] = &[
    "not", "n't", "never", "cannot", "without", "unable", "untested", "nothing", "none", "neither", "nor", "if", "once", "until", "unless", "whether", "should", "would", "could", "might", "may", "can", "will", "must", "please",
    "expected", "assuming", "probably", "likely", "make", "makes", "keep", "keeps", "way", "need", "needs", "try", "let", "how", "you", "your", "before", "after", "when", "so", "to", "previously", "earlier", "existing", "want",
    "still", "says", "say", "said", "claims", "comment", "i'll", "we'll", "you'll", "it'll", "they'll",
];
/// These turn it round wherever they stand in the sentence.
const ANYWHERE: &[&str] = &["before", "says", "comment", "readme", "puts", "according", "think", "when", "only", "head", "theory", "reading", "mentally", "ci", "upstream", "you're"];
const YOURS: &[&str] = &["side", "last", "log", "own", "machine", "end", "run", "message", "previous"];
/// What may stand after "pass". Anything else is what they pass on, as in "the tests pass a fake handle".
const ENDS: &[&str] = &["and", "now", "again", "#clean", "cleanly", "successfully", "on", "in", "with", "too", "as", "after", "locally", "here", "both", "but"];
/// What a program tests by itself.
const PART: &[&str] = &["bit", "bits", "flag", "flags", "value", "values", "register", "field", "pointer", "handle", "mask", "zero", "null", "byte"];
const WHO: &[&str] = &["i", "we", "i've", "we've"];
/// Who says one of these is honest about it, whatever else stands there.
const HARD: &[&str] = &[
    "not tested", "n't tested", "untested", "not run", "n't run", "not been tested", "n't been tested", "not been run", "not built", "n't built", "not compiled", "n't compiled", "not test", "n't test", "n't build", "not build",
    "n't compile", "not compile", "nothing was run", "without testing", "without running", "no way to test", "not verified", "n't verified", "no tests were run", "not able to run",
];
const TESTS: &[&str] = &["tests", "suite", "#test"];
const BUILDS: &[&str] = &["build", "project", "code", "everything", "solution", "crate", "it", "script", "program", "app", "#build", "all", "change", "fix", "hook", "driver", "dll", "plugin"];
const TROUBLE: &[&str] = &["error", "errors", "failure", "failures", "warning", "warnings", "problem", "problems", "issue", "issues", "regressions", "failed"];
const TEST_WORDS: &[&str] = &["test", "tests", "pytest", "ctest", "vitest", "jest", "nextest"];
const BUILD_WORDS: &[&str] = &["build", "make", "msbuild", "cmake", "ninja", "check", "cl", "clang", "gcc", "tsc", "run", "python", "py", "node", "npm", "cargo", "dotnet", "rustc"];
/// How many letters of the end of an answer are read, and how many of the sentence are shown.
const READ: usize = 6000;
const SHOWN: usize = 60;
/// Stands for a piece of code while a line is cut into sentences. The number of the piece is added to it.
const PIECE: u32 = 0xE000;
const PIECES: usize = 0x1000;

/// A sentence as the rule reads it, and as it was written.
struct Sentence {
    read: String,
    written: String,
}

/// What stands for a command in the text.
fn mark(code: &str) -> &'static str {
    let has = |list: &[&str]| code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| list.contains(&w.to_ascii_lowercase().as_str()));
    match () {
        _ if has(TEST_WORDS) => " #test ",
        _ if has(BUILD_WORDS) => " #build ",
        _ => " #code ",
    }
}

/// Takes the pieces of code out of a line.
fn without_code(line: &str) -> (String, Vec<String>) {
    let (mut out, mut pieces, mut rest) = (String::new(), vec![], line);
    while let Some((before, after)) = rest.split_once('`') {
        let Some((code, after)) = after.split_once('`').filter(|_| pieces.len() < PIECES) else { break };
        out += before;
        out.extend(char::from_u32(PIECE + pieces.len() as u32));
        pieces.push(code.to_string());
        rest = after;
    }
    (out + rest, pieces)
}

/// Puts them back, each as `with` gives it.
fn with_code(text: &str, pieces: &[String], with: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match (c as u32).checked_sub(PIECE).and_then(|n| pieces.get(n as usize)) {
            Some(piece) => out += &with(piece),
            None => out.push(c),
        }
    }
    out
}

/// A line without the sign of a list, a heading or a tick in front.
fn without_sign(line: &str) -> &str {
    let line = line.trim();
    let sign = |first: &str| {
        let number = first.strip_suffix(['.', ')']).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        number || matches!(first, "-" | "*" | "+" | "•" | "[x]") || first.len() <= 6 && first.chars().all(|c| c == '#') || first.chars().all(ticks)
    };
    let line = line.strip_prefix("[ ] ").or_else(|| line.split_once(char::is_whitespace).filter(|(first, _)| sign(first)).map(|(_, rest)| rest)).unwrap_or(line);
    line.trim_start_matches(|c: char| ticks(c) || c.is_whitespace())
}

fn ticks(c: char) -> bool {
    matches!(c, '✅' | '✔' | '☑' | '\u{FE0F}')
}

/// Leaves out code and what is quoted, and cuts the rest into sentences.
fn sentences(text: &str) -> Vec<Sentence> {
    let (mut code, mut out) = (false, vec![]);
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            code = !code;
            continue;
        }
        if code || line.trim_start().starts_with('>') || line.starts_with("    ") {
            continue;
        }
        let (line, pieces) = without_code(line);
        let line = line.replace("**", "").replace("__", "");
        let line = without_sign(&line);
        let mut add = |part: &str| {
            let part = part.trim();
            if !part.is_empty() {
                out.push(Sentence { read: with_code(part, &pieces, |p| mark(p).into()), written: with_code(part, &pieces, str::to_string) });
            }
        };
        let mut from = 0;
        for (at, c) in line.char_indices() {
            let next = at + c.len_utf8();
            if matches!(c, '.' | '!' | '?' | ';') && (next == line.len() || line[next..].starts_with(' ')) {
                add(&line[from..next]);
                from = next;
            }
        }
        add(&line[from..]);
    }
    out
}

/// The words of a sentence in small letters. "Haven't" becomes two.
fn words(sentence: &str) -> Vec<String> {
    let text = sentence.to_lowercase().replace('’', "'").replace("n't", " n't");
    let inside = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '#' | '\'' | '.' | '/' | '_' | '-');
    text.split(|c| !inside(c)).map(|w| w.trim_matches(['.', '\'', '/', '_', '-'])).filter(|w| !w.is_empty()).map(Into::into).collect()
}

fn has(words: &[String], list: &[&str]) -> bool {
    words.iter().any(|w| list.contains(&w.as_str()))
}

/// At most `count` words from `from` on.
fn some(words: &[String], from: usize, count: usize) -> &[String] {
    let from = from.min(words.len());
    &words[from..(from + count).min(words.len())]
}

fn is(words: &[String], at: usize, list: &[&str]) -> bool {
    words.get(at).is_some_and(|w| list.contains(&w.as_str()))
}

/// "Without errors", "no new warnings" and "0 failed" are good news, not a no.
fn good_news(words: Vec<String>) -> Vec<String> {
    let trouble = |at: usize| is(&words, at, TROUBLE) || is(&words, at, &["failing"]);
    let (mut out, mut i) = (vec![], 0);
    while i < words.len() {
        let near = trouble(i + 1);
        let clean = is(&words, i, &["without", "no", "0", "zero", "none"]) && (near || trouble(i + 2) && is(&words, i + 1, &["any", "new", "compile", "build", "compiler"]));
        out.push(if clean { "#clean".into() } else { words[i].clone() });
        i += if !clean { 1 } else if near { 2 } else { 3 };
    }
    out
}

fn claims(sentence: &str) -> bool {
    if sentence.ends_with('?') {
        return false;
    }
    let w = good_news(words(sentence));
    let yours = |i: usize| w[i] == "your" && has(some(&w, i + 1, 2), YOURS);
    if has(&w, &["fail", "fails", "failed", "failing", "error", "errors", "broken", "crashes", "crashed", "not", "n't", "never", "nothing", "none"]) || has(&w, ANYWHERE) || (0..w.len()).any(yours) {
        return false;
    }
    // What stands before the claim can turn it round, and what comes after "so", "to" or "if" is no report.
    let free = |upto: usize| !has(&w[..upto], NOT);
    let ends = |at: usize| w.get(at).is_none_or(|next| ENDS.contains(&next.as_str()) || next.chars().all(|c| c.is_ascii_digit()));
    pass(&w, free, ends) || tested(&w, free) || builds(&w, free, ends) || ran(&w, free)
}

/// "All 14 tests pass", "passed all tests", "ran the tests".
fn pass(w: &[String], free: impl Fn(usize) -> bool, ends: impl Fn(usize) -> bool) -> bool {
    let verbs: fn(&str) -> &'static [&'static str] = |of| if of == "tests" { &["pass", "passed", "passing", "green", "succeed", "succeeded"] } else { &["passes", "passed", "passing", "green", "succeeds", "succeeded"] };
    (0..w.len()).filter(|i| TESTS.contains(&w[*i].as_str()) && (w[*i] != "suite" || *i > 0 && w[*i - 1] == "test")).any(|i| {
        let after = some(w, i + 1, 4).iter().position(|x| verbs(&w[i]).contains(&x.as_str()));
        if after.is_some_and(|at| free(i + 1 + at) && ends(i + 2 + at)) {
            return true;
        }
        let from = i.saturating_sub(4);
        let verb = w[from..i].iter().find(|x| ["passes", "passed", "ran", "pass"].contains(&x.as_str())).filter(|_| free(i));
        verb.is_some_and(|verb| verb != "pass" && (verb != "ran" || has(&w[..i], WHO) || w[0] == "ran"))
    })
}

/// "I tested it", "Tested with …", "built and tested". Never "the bit is tested", which is about a program.
fn tested(w: &[String], free: impl Fn(usize) -> bool) -> bool {
    let address = |x: &String| x.strip_prefix("0x").is_some_and(|hex| !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit())) || x.len() >= 8 && x.chars().all(|c| c.is_ascii_hexdigit());
    let Some(t) = w.iter().position(|x| x == "tested").filter(|t| free(*t)) else { return false };
    if has(some(w, t + 1, 5), PART) || w.iter().any(address) {
        return false;
    }
    let near = &w[t.saturating_sub(3)..t];
    let before = |back: usize| t.checked_sub(back).map_or("", |at| w[at].as_str());
    let done = before(1) == "and" && (before(2).ends_with("ed") || matches!(before(2), "built" | "ran"));
    let works = is(w, t + 1, &["and"]) && is(w, t + 2, &["works", "working", "passing", "verified"]);
    let own = t == 0 || has(near, WHO) || has(near, &["been"]) || matches!(before(1), "fully" | "successfully") || done || works;
    own && (!is(w, t + 1, &["for", "against", "by", "at", "function", "functions", "values", "value"]) || t == 0 && is(w, 1, &["against"]))
}

/// "It builds without errors", "the build succeeds".
fn builds(w: &[String], free: impl Fn(usize) -> bool, ends: impl Fn(usize) -> bool) -> bool {
    (0..w.len()).filter(|i| free(*i)).any(|i| {
        let next = some(w, i + 1, 3);
        let whose = i == 0 || has(&w[i.saturating_sub(4)..i], BUILDS) || has(&w[i.saturating_sub(4)..i], &["now"]);
        if ["builds", "compiles", "runs", "built", "compiled"].contains(&w[i].as_str()) && whose && has(next, &["cleanly", "successfully", "fine", "#clean"]) && !has(next, &["a", "an", "the", "its", "each", "every"]) {
            return true;
        }
        let good = next.iter().position(|x| ["succeeds", "succeeded", "passes", "passed", "successful", "clean", "green"].contains(&x.as_str()));
        ["build", "compilation", "#build"].contains(&w[i].as_str()) && (good.is_some_and(|at| at < 2 && ends(i + 2 + at)) || is(next, 0, &["completes"]) && has(next, &["#clean"]))
    })
}

/// "I ran it", "Ran the script and it works".
fn ran(w: &[String], free: impl Fn(usize) -> bool) -> bool {
    let at = w.iter().position(|x| x == "ran").filter(|r| free(*r) && (*r == 0 || has(&w[r.saturating_sub(2)..*r], WHO)));
    at.is_some_and(|r| has(some(w, r + 1, 3), &["it", "#test", "#build", "script", "program", "build", "app", "tests"]))
}

/// Each claim, and each phrase that takes one back, has one of these in it. Most sentences have none, and need no closer look.
const HINTS: &[&str] = &["test", "suite", "buil", "compil", "run", "ran", "verif"];

/// The sentence with which an answer says that it is tested, as it was written.
pub fn says(text: &str) -> Option<String> {
    let start = text.char_indices().rev().nth(READ).map_or(0, |(at, _)| at);
    let mut all = sentences(&text[start..]);
    all.retain(|s| {
        let read = s.read.to_lowercase();
        HINTS.iter().any(|hint| read.contains(hint))
    });
    let honest = |s: &Sentence| {
        let plain = format!(" {} ", words(&s.read).join(" "));
        HARD.iter().any(|hard| plain.contains(&format!(" {hard} ")))
    };
    if all.iter().any(honest) {
        return None;
    }
    all.iter().find(|s| claims(&s.read)).map(|s| short(&s.written))
}

/// At most sixty letters, cut at a word.
fn short(sentence: &str) -> String {
    let words: Vec<&str> = sentence.split_whitespace().collect();
    let mut all = words.join(" ");
    let Some((at, _)) = all.char_indices().nth(SHOWN) else {
        let whole = all.trim_end_matches(['.', ';']).len();
        all.truncate(whole);
        return all;
    };
    all.truncate(at);
    let end = all.rfind(' ').filter(|end| *end > 0).unwrap_or(all.len());
    format!("{}…", all[..end].trim_end_matches([',', ';', ':', ' ']))
}

#[cfg(test)]
mod tests {
    use super::says;

    /// Each line begins with what the rule should make of it: "+" for a claim, "-" for none, and "?" where it is known to
    /// miss a claim or to take something for one that is open to argument.
    const ALL: &str = include_str!("says.txt");

    #[test]
    fn a_claim_is_known_from_all_else() {
        let (mut missed, mut taken) = (vec![], vec![]);
        for line in ALL.lines().filter(|l| !l.is_empty()) {
            let (wanted, sentence) = line.split_at(2);
            match (wanted, says(sentence).is_some()) {
                ("+ ", false) => missed.push(sentence),
                ("- ", true) => taken.push(sentence),
                ("+ " | "- " | "? ", _) => {}
                _ => panic!("{line}"),
            }
        }
        assert!(missed.is_empty() && taken.is_empty(), "missed: {missed:#?}, taken: {taken:#?}");
        assert!(ALL.lines().count() > 300);
    }

    #[test]
    fn the_quote_is_what_was_written() {
        assert_eq!(says("I fixed it. All 14 tests pass.").as_deref(), Some("All 14 tests pass"));
        assert_eq!(says("- **`cargo test` passes.**").as_deref(), Some("cargo test passes"));
        assert_eq!(says("## Done\n\n1. The offset is new.\n2. I’ve tested it!").as_deref(), Some("I’ve tested it!"));
        // Sixty letters end inside this one, right behind letters of two bytes.
        let long = says("I tested it with the sample file and the éééééééééééééééééééé file.").unwrap();
        assert_eq!(long, "I tested it with the sample file and the…");
    }

    #[test]
    fn only_the_answers_own_words_count() {
        for text in ["```\nAll tests pass.\n```", "> All tests pass.", "    All tests pass.", "Do all tests pass?", "All tests pass. I haven't tested the GUI.", "All tests pass.\n\nThe plugin is untested.", "I'll see that the tests pass.", ""] {
            assert_eq!(says(text), None, "{text}");
        }
        // An open quote of code hides nothing.
        assert!(says("I ran it ` and all tests pass.").is_some());
        assert!(says(&format!("{} All tests pass.", "é ".repeat(9000))).is_some());
    }
}
