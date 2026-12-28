//! What stands in the field under Find: the address of a thing, or words to look for.

use super::place::{Sign, sign};
use crate::market::{Trouble, Want};

const NOTHING: &str = "This address leads to no skill or plugin.";
const FOLDER: &str = "This is a folder on your PC. You can add it under Yours.";

type Found = Option<Result<Want, Trouble>>;

/// The place that a text names, or why Luma cannot look there. Nothing: these are words to look for.
pub fn address(text: &str) -> Found {
    let text = text.trim().trim_matches(['`', '"', '\'', '<', '>']).trim();
    // It must not be sent to anybody as words to look for.
    if text.starts_with("\\\\") || matches!(text.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic()) {
        return Some(Err(Trouble::No(FOLDER.into())));
    }
    match text.split_whitespace().collect::<Vec<_>>().as_slice() {
        [one] => place(one),
        words => line(words),
    }
}

/// Whether GitHub could have a repository of this name.
pub fn is_repo(repo: &str) -> bool {
    let fits = |part: &str, most: usize, more: &str| (1..=most).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
    repo.split_once('/').is_some_and(|(owner, name)| fits(owner, 39, "-") && fits(name, 100, "-_.") && !name.chars().all(|c| c == '.'))
}

/// A version that never changes, and no branch.
pub fn is_commit(version: &str) -> bool {
    version.len() == 40 && version.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `npx skills add <address> --skill <name>`, which skills.sh gives to copy. It is only read; nothing is ever run.
fn line(words: &[&str]) -> Found {
    let words = words.strip_prefix(&["$"]).unwrap_or(words);
    let (before, after) = words.split_at(words.iter().position(|w| *w == "add")?);
    let (first, last) = (before.first()?, before.last()?);
    if !["npx", "bunx", "pnpx"].contains(first) || last.split('@').next() != Some("skills") {
        return None;
    }
    let (mut found, mut names, mut option) = (None, vec![], "");
    for word in after[1..].iter().map(|w| w.trim_matches(['"', '\''])) {
        if word.starts_with('-') {
            let (name, value) = word.split_once('=').unwrap_or((word, ""));
            option = name;
            names.extend(Some(value).filter(|v| name == "--skill" && !v.is_empty()));
        } else if let (None, Some(place)) = (&found, place(word)) {
            found = Some(place);
        } else if ["--skill", "-s"].contains(&option) {
            names.push(word);
        }
    }
    Some(found.unwrap_or(Err(Trouble::Elsewhere)).map(|mut want| {
        // Several names, or a star for all: the person picks.
        if let [name] = names.as_slice() && *name != "*" {
            want.skill = Some(name.to_string());
        }
        want
    }))
}

fn place(text: &str) -> Found {
    let text = text.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    let (web, rest) = match text.split_once("://") {
        Some((kind, rest)) => (Some(kind.to_ascii_lowercase()), rest.to_string()),
        None => (None, text.strip_prefix("git@github.com:").map_or(text.to_string(), |path| format!("github.com/{path}"))),
    };
    if web.as_ref().is_some_and(|kind| kind != "https" && kind != "http") {
        return Some(Err(Trouble::Elsewhere));
    }
    let (host, path) = rest.split_once('/').unwrap_or((&rest, ""));
    let host = host.to_ascii_lowercase();
    let parts: Vec<_> = path.split('/').filter(|p| !p.is_empty()).map(decoded).collect();
    let led = match host.strip_prefix("www.").unwrap_or(&host) {
        "github.com" => github(&parts),
        "raw.githubusercontent.com" => parts.split_at_checked(2).and_then(|(repo, rest)| version(wanted(repo)?, rest)),
        "skills.sh" => wanted(&parts).map(|want| Want { skill: parts.get(2).cloned(), ..want }),
        _ if web.is_some() || (is_site(&host) && !parts.is_empty()) => return Some(Err(Trouble::Elsewhere)),
        _ => return bare(&rest).map(Ok),
    };
    Some(led.ok_or_else(|| Trouble::No(NOTHING.into())))
}

/// Whether it is the name of a site, such as gitlab.com. An owner at GitHub has no dot in its name.
fn is_site(host: &str) -> bool {
    host.rsplit_once('.').is_some_and(|(name, end)| !name.is_empty() && end.len() > 1 && end.bytes().all(|b| b.is_ascii_alphabetic()))
}

/// `owner/name`, with `@skill`, `/skill` or the path of a folder behind it.
fn bare(text: &str) -> Option<Want> {
    let (text, skill) = match text.split_once('@') {
        Some((text, skill)) if text.matches('/').count() == 1 && !skill.is_empty() => (text, Some(skill.to_string())),
        _ => (text, None),
    };
    let parts: Vec<_> = text.split('/').map(String::from).collect();
    if ["tree", "blob"].iter().any(|kind| parts.get(2).is_some_and(|p| p == kind)) && parts.len() > 3 {
        return github(&parts);
    }
    let want = Want { skill, ..wanted(&parts)? };
    match &parts[2..] {
        [] => Some(want),
        [one] if sign(one).is_none() => Some(Want { skill: Some(one.clone()), ..want }).filter(|_| !one.is_empty()),
        path => at(want, path),
    }
}

/// The repository that the first two parts name.
fn wanted(parts: &[String]) -> Option<Want> {
    let [owner, name, ..] = parts else { return None };
    let repo = format!("{owner}/{}", name.strip_suffix(".git").unwrap_or(name));
    is_repo(&repo).then(|| Want { repo, ..Default::default() })
}

/// What stands behind `github.com/`. A page that shows no files, such as the issues, leads to the repository.
fn github(parts: &[String]) -> Option<Want> {
    let want = wanted(parts)?;
    match &parts[2..] {
        [kind, rest @ ..] if ["tree", "blob", "raw"].contains(&kind.as_str()) => version(want, rest),
        _ => Some(want),
    }
}

/// A version, and what lies there. The branches that are most often the main one stand for the newest version.
fn version(want: Want, parts: &[String]) -> Option<Want> {
    let parts = match parts {
        [refs, kind, rest @ ..] if refs == "refs" && (kind == "heads" || kind == "tags") => rest,
        _ => parts,
    };
    let Some((version, path)) = parts.split_first() else { return Some(want) };
    let commit = Some(version.clone()).filter(|v| !["HEAD", "main", "master"].contains(&v.as_str()));
    let want = Want { commit, ..want };
    if path.is_empty() { Some(want) } else { at(want, path) }
}

/// A folder. The file that makes it a skill or a plugin stands for its folder.
fn at(want: Want, parts: &[String]) -> Option<Want> {
    if parts.iter().any(|p| ["", ".", ".."].contains(&p.as_str())) {
        return None;
    }
    let path = parts.join("/");
    let path = match sign(&path) {
        Some(Sign::Skill(folder) | Sign::Plugin(folder)) => folder.to_string(),
        None => path,
    };
    Some(Want { path: Some(path), ..want })
}

/// A part of an address with its `%20` as letters. What makes no sense that way stays as it is.
fn decoded(part: &str) -> String {
    let mut rest = part.as_bytes();
    let mut out = vec![];
    while let Some((&first, after)) = rest.split_first() {
        let code = (first == b'%').then(|| std::str::from_utf8(after.get(..2)?).ok().filter(|two| two.bytes().all(|b| b.is_ascii_hexdigit()))).flatten();
        out.push(code.and_then(|two| u8::from_str_radix(two, 16).ok()).unwrap_or(first));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    String::from_utf8(out).unwrap_or_else(|_| part.into())
}

#[cfg(test)]
mod tests {
    use super::{FOLDER, NOTHING, address, decoded, is_commit, is_repo};
    use crate::market::{Trouble, Via, Want};

    /// What was read, in the order of the address: the repository, the version, the folder and the skill.
    fn read(text: &str) -> String {
        match address(text) {
            None => "words".into(),
            Some(Err(Trouble::Elsewhere)) => "elsewhere".into(),
            Some(Err(Trouble::No(why))) if why == NOTHING => "nothing".into(),
            Some(Err(Trouble::No(why))) if why == FOLDER => "folder".into(),
            Some(Err(why)) => panic!("{why:?}"),
            Some(Ok(Want { repo, path, skill, commit, what: None, via: Via::Pasted, entry: None, title })) if title.is_empty() => {
                let more = [("@", commit), (":", path), ("#", skill)].map(|(sign, part)| part.map(|p| format!(" {sign}{p}")).unwrap_or_default());
                repo + &more.concat()
            }
            Some(Ok(want)) => panic!("{want:?}"),
        }
    }

    #[test]
    fn an_address_is_told_from_words() {
        let commit = "719bc4d770751e89b8937629f83a2f87bcdef070";
        for (text, found) in [
            ("sample-known/skills", "sample-known/skills"),
            (" sample-known/skills/ ", "sample-known/skills"),
            ("sample-known/skills/minutes", "sample-known/skills #minutes"),
            ("sample-known/skills@minutes", "sample-known/skills #minutes"),
            ("sample-known/skills/skills/minutes", "sample-known/skills :skills/minutes"),
            ("a/b/SKILL.md", "a/b :"),
            ("a/b/tree/main/skills/x", "a/b :skills/x"),
            ("https://github.com/a/b", "a/b"),
            ("http://www.GitHub.com/a/b.git", "a/b"),
            ("github.com/a/b/?tab=readme-ov-file#usage", "a/b"),
            ("git@github.com:a/b.git", "a/b"),
            ("https://github.com/a/b/issues/3", "a/b"),
            ("https://github.com/a/b/tree/main/skills/pdf", "a/b :skills/pdf"),
            ("https://github.com/a/b/blob/master/skills/pdf/SKILL.md", "a/b :skills/pdf"),
            ("https://github.com/a/b/blob/main/skill.md", "a/b :"),
            ("https://github.com/a/b/blob/main/kit/.claude-plugin/plugin.json", "a/b :kit"),
            ("https://github.com/a/b/tree/main", "a/b"),
            ("https://github.com/a/b/tree/dev/x%20y/%C3%BC", "a/b @dev :x y/ü"),
            ("https://raw.githubusercontent.com/a/b/refs/heads/main/x/SKILL.md", "a/b :x"),
            ("https://skills.sh/sample-known/skills/minutes", "sample-known/skills #minutes"),
            ("www.skills.sh/a/b", "a/b"),
            ("`npx skills add https://github.com/anthropics/skills --skill pdf`", "anthropics/skills #pdf"),
            ("$ npx skills@latest add a/b@pdf -y", "a/b #pdf"),
            ("npx -y skills add -g --agent claude-code -s \"pdf\" a/b --copy", "a/b #pdf"),
            ("npx skills add a/b --skill=pdf", "a/b #pdf"),
            ("npx skills add a/b --skill '*'", "a/b"),
            ("npx skills add a/b --skill pdf docx", "a/b"),
            // Words, and what only looks like an address.
            ("minutes", "words"),
            ("", "words"),
            ("meeting and/or notes", "words"),
            ("github", "words"),
            ("a//b", "words"),
            ("a/..", "words"),
            ("-_-/b", "words"),
            ("npx something add a/b", "words"),
            ("how to add skills", "words"),
            ("npx skills find pdf", "words"),
            // Addresses that Luma cannot follow.
            ("https://elsewhere.example/a/b", "elsewhere"),
            ("gitlab.com/a/b", "elsewhere"),
            ("https://github.com.elsewhere.example/a/b", "elsewhere"),
            ("https://user@github.com/a/b", "elsewhere"),
            ("https://github.com:444/a/b", "elsewhere"),
            ("file:///C:/x", "elsewhere"),
            ("npx skills add ./own", "elsewhere"),
            ("npx skills add https://gitlab.com/a/b", "elsewhere"),
            ("https://github.com/features", "nothing"),
            ("https://skills.sh", "nothing"),
            ("https://github.com/a/b/tree/main/../x", "nothing"),
            ("https://github.com/a/b/tree/main/%2e%2e/x", "nothing"),
            ("D:\\my skills\\x", "folder"),
            ("\\\\nas\\share", "folder"),
        ] {
            assert_eq!(read(text), found, "{text}");
        }
        assert_eq!(read(&format!("https://github.com/a/b/tree/{commit}/x")), format!("a/b @{commit} :x"));
    }

    #[test]
    fn names_and_versions_are_checked() {
        assert!(["a/b", "A-1/b_.x", "a/.github"].iter().all(|r| is_repo(r)));
        assert!(["a", "a/", "/b", "a/b/c", "a.b/c", "a/..", "a b/c", "a/b?c", "ä/b"].iter().all(|r| !is_repo(r)) && !is_repo(&format!("{}/b", "a".repeat(40))));
        assert!(is_commit(&"0f".repeat(20)) && !is_commit(&"0F".repeat(20)) && !is_commit("main") && !is_commit(&"0".repeat(39)));
    }

    #[test]
    fn signs_become_letters_again() {
        assert_eq!(["a%20b", "%41.md", "100%", "%zz", "%C3%BC", "%ff", "%+1x", "%"].map(decoded), ["a b", "A.md", "100%", "%zz", "ü", "%ff", "%+1x", "%"]);
    }
}
