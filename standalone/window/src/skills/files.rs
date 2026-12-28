//! Skills as files: what stands at the top of a SKILL.md, how one is written, and how a folder is copied or thrown away.

use crate::keep;
use std::fs;
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use windows_sys::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW};

/// So many files, and so many bytes, may come along with a skill.
const MOST: (usize, u64) = (200, 20 * 1024 * 1024);
/// No instructions are longer than this.
const LONGEST: u64 = 1024 * 1024;
/// How the files end that can be run.
const PROGRAMS: [&str; 20] = ["py", "pyw", "js", "mjs", "cjs", "ts", "ps1", "psm1", "sh", "bat", "cmd", "exe", "com", "scr", "msi", "dll", "vbs", "jar", "lnk", "rb"];
/// Names that Windows keeps for its devices.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
pub const MAIN: &str = "SKILL.md";

/// A SKILL.md, taken apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paper {
    pub name: String,
    /// When to use it.
    pub line: String,
    pub body: String,
    /// The other lines at its top, as they stand there.
    pub more: Vec<String>,
}

impl Paper {
    pub fn read(text: &str) -> Self {
        let text = text.trim_start_matches('\u{FEFF}').replace("\r\n", "\n");
        let top = text.strip_prefix("---\n").and_then(|rest| if let Some(rest) = rest.strip_prefix("---\n") { Some(("", rest)) } else { rest.split_once("\n---\n").or_else(|| Some((rest.strip_suffix("\n---")?, ""))) });
        let Some((top, body)) = top else { return Self { body: text.trim_matches('\n').into(), ..Default::default() } };
        let mut paper = Self { body: body.trim_matches('\n').into(), ..Default::default() };
        // What stands further in, or says no name, belongs to the line above it.
        let mut parts: Vec<Vec<&str>> = vec![];
        for line in top.lines() {
            match parts.last_mut() {
                Some(last) if line.is_empty() || line.starts_with([' ', '\t', '#', '-']) || !line.contains(':') => last.push(line),
                _ => parts.push(vec![line]),
            }
        }
        for part in parts {
            match part[0].split_once(':').map(|(name, _)| name.trim().trim_matches(['"', '\''])) {
                Some("name") => paper.name = value(&part),
                Some("description") => paper.line = value(&part),
                _ => paper.more.extend(part.into_iter().map(String::from)),
            }
        }
        paper
    }

    pub fn write(&self) -> String {
        let quoted = |text: &str| serde_json::Value::from(text).to_string();
        // Without quotes, OMP would take these for something else than words.
        let odd = !self.name.starts_with(|c: char| c.is_ascii_alphabetic()) || ["true", "false", "null", "yes", "no", "on", "off"].contains(&self.name.to_lowercase().as_str());
        let name = if odd { quoted(&self.name) } else { self.name.clone() };
        let more: String = self.more.iter().map(|line| format!("{line}\n")).collect();
        format!("---\nname: {name}\ndescription: {}\n{more}---\n\n{}\n", quoted(&self.line), self.body.trim_matches('\n'))
    }

    /// It says itself that no model may pick it.
    pub fn quiet(&self) -> bool {
        ["hide", "disable-model-invocation", "disableModelInvocation"].iter().any(|name| self.says(name, "true"))
    }

    /// Whether one of the other lines at its top says this.
    pub fn says(&self, name: &str, is: &str) -> bool {
        self.more.iter().filter_map(|l| l.split_once(':')).any(|(n, i)| n.trim().trim_matches(['"', '\'']) == name && i.split(" #").next().is_some_and(|i| i.trim() == is))
    }
}

/// What a line of the top says, with the lines that belong to it.
fn value(part: &[&str]) -> String {
    let first = part[0].split_once(':').map_or("", |(_, is)| is.trim());
    let rest = part[1..].iter().map(|l| l.trim());
    let joined = |with: &str| std::iter::once(first).chain(rest.clone()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(with);
    match first.chars().next() {
        Some('|') if part.len() > 1 => rest.collect::<Vec<_>>().join("\n").trim().into(),
        Some('>') if part.len() > 1 => rest.filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "),
        Some('"') => {
            let all = joined(" ");
            // A comment may follow.
            let said = serde_json::Deserializer::from_str(&all).into_iter::<String>().next();
            said.and_then(Result::ok).unwrap_or_else(|| all.trim_matches('"').into())
        }
        Some('\'') => joined(" ").trim_matches('\'').replace("''", "'"),
        _ => joined(" ").split(" #").next().unwrap_or_default().trim().into(),
    }
}

/// A name made of any words.
pub fn slug(words: &str) -> String {
    let marks: String = words.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let name = marks.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
    name.chars().take(48).collect::<String>().trim_end_matches('-').into()
}

/// Whether a skill can have this name, which is also the name of its folder.
pub fn fit(name: &str) -> Result<(), String> {
    let lower = name.to_lowercase();
    let device = DEVICES.contains(&lower.as_str()) || (lower.len() == 4 && (lower.starts_with("com") || lower.starts_with("lpt")) && lower.ends_with(|c: char| c.is_ascii_digit()));
    match () {
        _ if name.is_empty() => Err("Give it a name.".into()),
        _ if name.len() > 64 => Err("The name is too long. 64 characters are the most.".into()),
        _ if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || name.starts_with('-') => Err(format!("A name has letters, digits and - only, such as {}.", Some(slug(name)).filter(|s| !s.is_empty()).unwrap_or("pdf-tables".into()))),
        _ if device => Err("Windows keeps that name for itself. Pick another one.".into()),
        _ => Ok(()),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Extra {
    /// From the skill's folder.
    pub path: PathBuf,
    pub size: u64,
}

impl Extra {
    pub fn name(&self) -> String {
        self.path.to_string_lossy().replace('\\', "/")
    }

    pub fn runs(&self) -> bool {
        self.path.extension().is_some_and(|e| PROGRAMS.contains(&e.to_string_lossy().to_lowercase().as_str()))
    }
}

/// What lies in a skill's folder beside its SKILL.md.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inside {
    pub files: Vec<Extra>,
    /// Links lead out of the folder, so they are left out.
    pub links: usize,
    /// There is more than a skill may have.
    pub over: bool,
}

impl Inside {
    pub fn of(dir: &Path) -> std::io::Result<Self> {
        let (mut all, mut next, mut seen, mut size) = (Self::default(), vec![PathBuf::new()], 0, 0);
        while let Some(at) = next.pop() {
            for entry in fs::read_dir(dir.join(&at))? {
                let entry = entry?;
                let (kind, path) = (entry.file_type()?, at.join(entry.file_name()));
                seen += 1;
                if seen > MOST.0 * 2 || all.files.len() >= MOST.0 {
                    all.over = true;
                    return Ok(all);
                }
                if kind.is_symlink() {
                    all.links += 1;
                } else if kind.is_dir() {
                    // Its history is of no use to a model.
                    next.extend((path != Path::new(".git")).then_some(path));
                } else if !path.as_os_str().eq_ignore_ascii_case(MAIN) {
                    let file = Extra { size: entry.metadata()?.len(), path };
                    size += file.size;
                    all.files.push(file);
                    if size > MOST.1 {
                        all.over = true;
                        return Ok(all);
                    }
                }
            }
        }
        all.files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(all)
    }

    /// What can be seen of it. A folder that cannot be read counts as one with more in it.
    pub fn seen(file: &Path) -> Self {
        Self::of(file.parent().unwrap_or(file)).unwrap_or(Self { over: true, ..Default::default() })
    }

    /// There is something beside the SKILL.md.
    pub fn some(&self) -> bool {
        !self.files.is_empty() || self.links > 0 || self.over
    }

    pub fn programs(&self) -> usize {
        self.files.iter().filter(|f| f.runs()).count()
    }
}

/// The text of a SKILL.md, or of any other file that holds instructions.
pub fn text(file: &Path) -> Result<String, String> {
    let size = fs::metadata(file).map_err(|e| format!("{} cannot be read: {e}", file.display()))?.len();
    if size > LONGEST {
        return Err(format!("{} is longer than 1 MB, which is too much for a skill.", file.display()));
    }
    let bytes = fs::read(file).map_err(|e| format!("{} cannot be read: {e}", file.display()))?;
    if bytes.contains(&0) {
        return Err(format!("{} is not a text.", file.display()));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Makes a new skill of a text, with these other texts beside it, each by its name.
pub fn add(shelf: &Path, name: &str, text: &str, more: &[(&str, &str)]) -> Result<PathBuf, String> {
    fit(name)?;
    let to = shelf.join(name);
    let not = |e: std::io::Error| format!("{} could not be written: {e}", to.display());
    fs::create_dir_all(shelf).map_err(not)?;
    fs::create_dir(&to).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { format!("You already have a skill named {name}. Give this one another name.") } else { not(e) })?;
    let fill = || -> Result<(), String> {
        for (name, text) in more {
            keep::write(&to.join(name), text.as_bytes()).map_err(not)?;
        }
        // OMP takes the folder for a skill once this is there, so it comes last.
        keep::write(&to.join(MAIN), text.as_bytes()).map_err(not)
    };
    fill().inspect_err(|_| {
        let _ = fs::remove_dir_all(&to);
    })?;
    Ok(to.join(MAIN))
}

/// Writes a skill of the person's anew, unless its file no longer says what it `was`.
pub fn change(shelf: &Path, file: &Path, was: &str, new: &str) -> Result<PathBuf, String> {
    if !on(shelf, file) {
        return Err(format!("{} is not there any more.", file.display()));
    }
    if text(file)? != was {
        return Err("Another program changed this skill after you opened it here. Copy what you wrote, press Cancel, and then Edit again.".into());
    }
    keep::write(file, new.as_bytes()).map_err(|e| format!("{} could not be saved: {e}", file.display()))?;
    Ok(file.into())
}

/// Whether this SKILL.md lies in a folder of its own right on the shelf, and not behind a link.
pub fn on(shelf: &Path, file: &Path) -> bool {
    let Some(dir) = file.parent().filter(|dir| dir.parent() == Some(shelf)) else { return false };
    fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}

/// Puts a skill's folder into the recycle bin. Where there is none, Windows itself asks before it deletes anything.
pub fn recycle(shelf: &Path, file: &Path) -> Result<(), String> {
    to_bin(file.parent().filter(|_| on(shelf, file)).ok_or("This skill does not lie in your OMP folder.")?)
}

/// Puts one file or one folder into the recycle bin.
pub fn to_bin(path: &Path) -> Result<(), String> {
    // Windows takes a list here, and an empty name ends it. It knows no other slash than its own.
    let from: Vec<u16> = path.components().collect::<PathBuf>().as_os_str().encode_wide().chain([0, 0]).collect();
    let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING;
    let mut ask = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: from.as_ptr(), fFlags: flags as u16, ..Default::default() };
    // SAFETY: `ask` and the list in `from`, which ends in two zeros, live until the call is over.
    let code = unsafe { SHFileOperationW(&mut ask) };
    match code {
        0 if ask.fAnyOperationsAborted == 0 => Ok(()),
        0 => Err("It was not removed.".into()),
        code => Err(format!("Windows could not put {} into the recycle bin (error {code}).", path.display())),
    }
}

/// The skills in a folder of them. Links are not followed.
pub fn shelf(dir: &Path) -> Vec<(PathBuf, Paper)> {
    let folders = fs::read_dir(dir).into_iter().flatten().flatten().take(500).filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    let mut all: Vec<_> = folders.map(|e| e.path().join(MAIN)).filter(|file| fs::symlink_metadata(file).is_ok_and(|m| m.is_file())).filter_map(|file| text(&file).ok().map(|text| (file, Paper::read(&text)))).collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

#[cfg(test)]
mod tests {
    use super::{Extra, Inside, MAIN, MOST, Paper, add, change, fit, on, shelf, slug};
    use std::fs;
    use std::path::PathBuf;

    /// An empty folder of its own, gone when the test is over.
    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let at = std::env::temp_dir().join(format!("luma-skills-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&at);
            fs::create_dir_all(&at).unwrap();
            Self(at)
        }

        fn put(&self, path: &str, text: &str) -> PathBuf {
            let at = self.0.join(path);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(&at, text).unwrap();
            at
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn paper(name: &str, line: &str) -> Paper {
        Paper { name: name.into(), line: line.into(), body: "# Steps\n\n---\n\n1. Do it.".into(), more: vec![] }
    }

    #[test]
    fn what_is_written_is_read_back() {
        for line in ["plain", "Use it when: \"quoted\" and 'so'", "a: b # no comment", "two\nlines\r\nof it", "", "- list", "ends in \\", "{x} [y] *z &a !b |c >d %e @f `g`", "Größe, 日本, 🙂"] {
            for name in ["pdf-tables", "123", "true", "1e5"] {
                let one = paper(name, line);
                assert_eq!(Paper::read(&one.write()), one);
            }
        }
        let more = Paper { more: vec!["license: MIT".into(), "metadata:".into(), "  author: \"me: you\"".into(), "hide: true".into()], ..paper("a", "b") };
        assert_eq!(Paper::read(&more.write()), more);
        assert!(more.quiet() && !paper("a", "b").quiet());
        // A name in quotes is the same one, and is not written twice.
        let quoted = Paper::read("---\n\"name\": a\n'description': b\n\"hide\": true # so\n---\n\nx");
        assert_eq!((quoted.name.as_str(), quoted.line.as_str(), quoted.quiet()), ("a", "b", true));
    }

    #[test]
    fn the_ways_others_write_it() {
        let line = |top: &str| Paper::read(&format!("\u{FEFF}---\r\nname: x\r\n{top}\r\nlicense: MIT\r\n---\r\n\r\nBody\r\n"));
        for (top, says) in [
            ("description: Use it # sometimes", "Use it"),
            ("description: 'It''s for: this'", "It's for: this"),
            ("description: \"a\\tb\" # why", "a\tb"),
            ("description: >-\n  one\n  two", "one two"),
            ("description: |\n  one\n  two", "one\ntwo"),
            ("description: one\n  goes on", "one goes on"),
            ("description:", ""),
        ] {
            let it = line(top);
            assert_eq!((it.name.as_str(), it.line.as_str(), it.body.as_str(), it.more.len()), ("x", says, "Body", 1), "{top}");
        }
        assert_eq!(Paper::read("no top\n---\nat all").body, "no top\n---\nat all");
        assert_eq!(Paper::read("---\nname: a\n---").name, "a");
        assert_eq!(Paper::read("---\n---\nB"), Paper { body: "B".into(), ..Default::default() });
        assert_eq!(Paper::read("---\nnever ends").body, "---\nnever ends");
        assert_eq!(Paper::read(""), Paper::default());
    }

    #[test]
    fn names_are_safe_for_a_folder() {
        for name in ["a", "pdf-tables", "PDF2", &"x".repeat(64)] {
            assert_eq!(fit(name), Ok(()));
        }
        for name in ["", "..", "a/b", "a\\b", "a b", "a.b", "-a", "c:", "nul", "COM1", "lpt9", "é", "a\n", &"x".repeat(65)] {
            assert!(fit(name).is_err(), "{name:?}");
        }
        assert_eq!([slug("PDF Tables!"), slug("  ../..  "), slug("a_b--c")], ["pdf-tables", "", "a-b-c"]);
        assert!(slug(&"ab ".repeat(40)).len() <= 48);
    }

    #[test]
    fn what_lies_beside_a_skill_is_seen_and_no_link_is_followed() {
        let place = Place::new("beside");
        place.put("out/secret.txt", "no");
        place.put("tables/SKILL.md", &paper("tables", "for tables").write());
        place.put("tables/scripts/run.PY", "print()");
        place.put("tables/notes.txt", "hm");
        place.put("tables/.git/config", "x");
        // Without the right to make links there are none to leave out.
        let linked = std::os::windows::fs::symlink_dir(place.0.join("out"), place.0.join("tables/out")).is_ok();
        let inside = Inside::of(&place.0.join("tables")).unwrap();
        assert_eq!(inside.files.iter().map(Extra::name).collect::<Vec<_>>(), ["notes.txt", "scripts/run.PY"]);
        assert_eq!((inside.links, inside.programs(), inside.over), (usize::from(linked), 1, false));
        for n in 0..=MOST.0 {
            place.put(&format!("much/{n}.txt"), "");
        }
        assert!(Inside::of(&place.0.join("much")).unwrap().over);
        fs::File::create(place.put("big/big.bin", "")).unwrap().set_len(MOST.1 + 1).unwrap();
        assert!(Inside::of(&place.0.join("big")).unwrap().over);
    }

    #[test]
    fn a_new_one_takes_a_free_name() {
        let place = Place::new("add");
        let own = place.0.join("own");
        let file = add(&own, "tables", &paper("tables", "for tables").write(), &[("LICENSE", "MIT")]).unwrap();
        assert!(on(&own, &file) && fs::read_to_string(own.join("tables/LICENSE")).unwrap() == "MIT");
        assert_eq!(shelf(&own)[0].1, paper("tables", "for tables"));
        assert!(add(&own, "tables", "x", &[]).unwrap_err().contains("already"));
        assert!(add(&own, "..", "x", &[]).is_err());
        // Half of one is none.
        assert!(add(&own, "half", "x", &[("no/such/folder", "x")]).is_err() && !own.join("half").exists());
    }

    #[test]
    fn what_another_program_wrote_is_not_written_over() {
        let place = Place::new("change");
        let (own, file) = (place.0.join("own"), place.put("own/a/SKILL.md", "old"));
        assert_eq!(change(&own, &file, "old", "mine"), Ok(file.clone()));
        assert!(change(&own, &file, "old", "again").unwrap_err().contains("Another program"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine");
        assert!(change(&own, &place.put("else/a/SKILL.md", "old"), "old", "x").is_err());
        fs::remove_dir_all(own.join("a")).unwrap();
        assert!(change(&own, &file, "mine", "x").is_err() && !file.exists());
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_not_an_empty_one() {
        let place = Place::new("seen");
        assert!(Inside::seen(&place.0.join("gone/SKILL.md")).some());
        assert!(!Inside::seen(&place.put("a/SKILL.md", "x")).some());
    }

    #[test]
    fn only_what_lies_on_the_shelf_can_be_removed() {
        let place = Place::new("shelf");
        let own = place.put("own/a/SKILL.md", "x");
        let deep = place.put("own/a/b/SKILL.md", "x");
        let out = place.put("else/a/SKILL.md", "x");
        let shelf = place.0.join("own");
        assert_eq!([on(&shelf, &own), on(&shelf, &deep), on(&shelf, &out), on(&shelf, &shelf.join(MAIN)), on(&shelf, &shelf.join("gone/SKILL.md"))], [true, false, false, false, false]);
    }
}
