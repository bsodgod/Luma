//! What a plugin of one's own holds, and writing it down.

use super::free_name;
use crate::keep;
use crate::market::{Trouble, local};
use crate::quick::secret;
use crate::recipes::holds_keys;
use crate::skills::{Inside, Paper, fit, slug};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const MIT: &str = "Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
";
const MAIN: &str = "SKILL.md";

/// Something of the person's that can go in.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// `shared`: other programs use it too, so somebody else may have written it.
    Skill { name: String, line: String, file: PathBuf, shared: bool },
    Command { name: String, line: String, text: String },
}

impl Part {
    /// Its name, and what it is.
    pub fn shown(&self) -> (String, String) {
        let (name, line, what) = match self {
            Self::Skill { name, line, shared: true, .. } => (name, line, "Skill, shared with other programs"),
            Self::Skill { name, line, .. } => (name, line, "Skill"),
            Self::Command { name, line, .. } => (name, line, "Recipe, becomes a command"),
        };
        (name.clone(), if line.is_empty() { what.into() } else { format!("{what} · {line}") })
    }

    /// Whether both are the same thing, though its text may be another one now.
    pub fn same(&self, other: &Part) -> bool {
        match (self, other) {
            (Self::Skill { file, .. }, Self::Skill { file: other, .. }) => file == other,
            (Self::Command { name, .. }, Self::Command { name: other, .. }) => name == other,
            _ => false,
        }
    }
}

/// What the person filled in.
pub struct Wish {
    pub name: String,
    pub line: String,
    pub by: String,
    pub free: bool,
    pub parts: Vec<Part>,
}

impl Wish {
    pub fn fits(&self) -> Result<(), String> {
        fit(&self.name)?;
        if self.name != slug(&self.name) {
            return Err(format!("Other programs want a name in small letters, such as {}.", slug(&self.name)));
        }
        match () {
            _ if self.line.is_empty() => Err("Say in one line what it is for.".into()),
            _ if self.free && self.by.is_empty() => Err("The MIT license names who made it. Fill in your name, or a name that others know you by.".into()),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Made {
    name: String,
    /// By their paths, with `/`.
    files: BTreeMap<String, Vec<u8>>,
    /// What the person should look at before it is given away.
    pub doubts: Vec<String>,
    /// What did not come along.
    pub left: Vec<String>,
}

/// Puts it together. `home` is the person's own folder, whose name often is theirs.
pub fn make(wish: &Wish, year: &str, home: Option<&str>) -> Result<Made, String> {
    let mut made = Made { name: wish.name.clone(), ..Default::default() };
    let (mut skills, mut commands, mut list) = (BTreeSet::new(), BTreeSet::new(), String::new());
    for part in &wish.parts {
        match part {
            Part::Skill { name, line, file, .. } => {
                // The second one of a name has its place in front.
                let folder = free_name(name.rsplit('/').next().unwrap_or(name), &skills);
                let text = fs::read(file).map_err(|e| format!("{name} cannot be read: {e}"))?;
                let dir = file.parent().unwrap_or(file);
                let inside = Inside::of(dir).map_err(|e| format!("{name} cannot be read: {e}"))?;
                if inside.over {
                    return Err(format!("There is too much in the folder of {name} for a plugin."));
                }
                if inside.links > 0 {
                    made.left.push(format!("{name} has links to other places, and those were left out."));
                }
                made.files.insert(format!("skills/{folder}/{MAIN}"), text);
                for extra in inside.files {
                    let path = extra.name();
                    if holds_keys(&path) {
                        made.left.push(format!("{path} of {name} was left out, because such files hold keys."));
                        continue;
                    }
                    let bytes = fs::read(dir.join(&extra.path)).map_err(|e| format!("{path} of {name} cannot be read: {e}"))?;
                    made.files.insert(format!("skills/{folder}/{path}"), bytes);
                }
                list += &format!("- **{folder}** (skill): {line}\n");
                skills.insert(folder);
            }
            Part::Command { name, line, text } => {
                let file = free_name(name, &commands);
                let paper = Paper { name: file.clone(), line: if line.is_empty() { name.clone() } else { line.clone() }, body: text.clone(), more: vec![] };
                list += &format!("- **/{file}** (command): {}\n", paper.line);
                made.files.insert(format!("commands/{file}.md"), paper.write().into_bytes());
                commands.insert(file);
            }
        }
    }
    let mut card = json!({ "name": wish.name, "description": wish.line, "version": "1.0.0" });
    if !wish.by.is_empty() {
        card["author"] = json!({ "name": wish.by });
    }
    if wish.free {
        card["license"] = json!("MIT");
        made.files.insert("LICENSE".into(), format!("MIT License\n\nCopyright (c) {year} {}\n\n{MIT}", wish.by).into_bytes());
    }
    // With this list, Claude Code takes the plugin right from a repository on GitHub.
    let owner = if wish.by.is_empty() { &wish.name } else { &wish.by };
    let shelf = json!({ "name": wish.name, "owner": { "name": owner }, "plugins": [{ "name": wish.name, "source": "./", "description": wish.line }] });
    for (path, value) in [(".claude-plugin/plugin.json", card), (".claude-plugin/marketplace.json", shelf)] {
        made.files.insert(path.into(), (serde_json::to_string_pretty(&value).map_err(|e| e.to_string())? + "\n").into_bytes());
    }
    made.files.insert("README.md".into(), format!("# {}\n\n{}\n\n## What is in it\n\n{list}", wish.name, wish.line).into_bytes());
    made.doubts = doubts(&made.files, home);
    Ok(made)
}

/// What looks as if it should stay on this PC.
fn doubts(files: &BTreeMap<String, Vec<u8>>, home: Option<&str>) -> Vec<String> {
    let flat = |text: &str| text.to_lowercase().replace("\\\\", "/").replace('\\', "/");
    let home = home.map(flat).filter(|home| home.len() > 3);
    let mut all = vec![];
    for (path, bytes) in files {
        let text = String::from_utf8_lossy(bytes);
        if secret(&text) {
            all.push(format!("{path} looks as if there is a key or a password in it."));
        }
        if home.as_ref().is_some_and(|home| flat(&text).contains(home.as_str())) {
            all.push(format!("{path} names your own folder on this PC."));
        }
    }
    all
}

/// Writes it into a new folder there, and reads it as Luma would if somebody added it. What does not pass goes again.
pub fn write(made: &Made, place: &Path) -> Result<PathBuf, String> {
    let to = place.join(&made.name);
    let not = |e: std::io::Error| format!("{} could not be written: {e}", to.display());
    fs::create_dir(&to).map_err(|e| if e.kind() == ErrorKind::AlreadyExists { format!("There is a folder {} already. Pick another place, or another name.", to.display()) } else { not(e) })?;
    let fill = || -> Result<(), String> {
        for (path, bytes) in &made.files {
            let file = to.join(path);
            fs::create_dir_all(file.parent().unwrap_or(&to)).map_err(not)?;
            keep::write(&file, bytes).map_err(not)?;
        }
        local::load(&to).map(drop).map_err(|why: Trouble| why.words())
    };
    // It was made a moment ago, so nothing of the person's is in it.
    fill().inspect_err(|_| drop(fs::remove_dir_all(&to)))?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::{Made, Part, Wish, make, write};
    use crate::market::{Kind, What, local, read};
    use std::fs;
    use std::path::PathBuf;

    /// A folder that goes when the test is over.
    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("luma-own-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn skill(&self, name: &str, more: &[(&str, &str)]) -> Part {
            let dir = self.0.join("mine").join(name);
            for (path, text) in more.iter().chain(&[("SKILL.md", format!("---\nname: {name}\ndescription: \"Use it for {name}.\"\n---\n\nDo it.\n").as_str())]) {
                fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
                fs::write(dir.join(path), text).unwrap();
            }
            Part::Skill { name: name.into(), line: format!("Use it for {name}."), file: dir.join("SKILL.md"), shared: false }
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn wish(parts: Vec<Part>) -> Wish {
        Wish { name: "desk-kit".into(), line: "Keeps a desk in order.".into(), by: "Someone".into(), free: true, parts }
    }

    fn command(name: &str, text: &str) -> Part {
        Part::Command { name: name.into(), line: String::new(), text: text.into() }
    }

    fn made(wish: &Wish) -> Made {
        make(wish, "2026", Some(r"C:\Users\somebody")).unwrap()
    }

    #[test]
    fn luma_reads_what_it_made() {
        let place = Place::new("reads");
        let all = made(&wish(vec![place.skill("tidy", &[("more/list.md", "A list.")]), command("Weekly look", "Look at $ARGUMENTS.")]));
        assert!(all.doubts.is_empty() && all.left.is_empty(), "{:?}", all.doubts);
        let to = write(&all, &place.0).unwrap();
        let load = local::load(&to).unwrap();
        let look = read::look(&load);
        assert_eq!((load.what, load.title.as_str()), (What::Plugin, "desk-kit"));
        let names: Vec<_> = look.parts.iter().map(|p| (p.kind == Kind::Skill, p.name.as_str())).collect();
        assert_eq!(names, [(true, "tidy"), (false, "weekly-look")], "{:?}", look.parts);
        assert!(look.odd.is_empty(), "{:?}", look.odd);
        assert!(fs::read_to_string(to.join("LICENSE")).unwrap().contains("Copyright (c) 2026 Someone"));
        // It never writes over anything.
        assert!(write(&all, &place.0).unwrap_err().contains("already"));
        assert!(to.join("skills/tidy/more/list.md").is_file());
    }

    #[test]
    fn keys_stay_here() {
        let place = Place::new("keys");
        let key = format!("Use ghp_{} here", "a1".repeat(18));
        let all = made(&wish(vec![place.skill("send", &[(".env", "A=b"), ("how.md", &key), ("where.json", r#"{"at":"c:\\users\\Somebody\\x"}"#)])]));
        assert!(!all.files.keys().any(|path| path.ends_with(".env")) && all.left.len() == 1);
        assert_eq!(all.doubts, ["skills/send/how.md looks as if there is a key or a password in it.", "skills/send/where.json names your own folder on this PC."]);
    }

    #[test]
    fn two_of_one_name_both_go_in() {
        let place = Place::new("twice");
        let mut other = place.skill("tidy-2", &[]);
        if let Part::Skill { name, .. } = &mut other {
            *name = "agents/tidy".into();
        }
        let all = made(&wish(vec![place.skill("tidy", &[]), other, command("A", "1"), command("a", "2")]));
        for path in ["skills/tidy/SKILL.md", "skills/tidy-2/SKILL.md", "commands/a.md", "commands/a-2.md"] {
            assert!(all.files.contains_key(path), "{path} {:?}", all.files.keys());
        }
    }

    #[test]
    fn what_is_missing_is_said() {
        let with = |change: fn(&mut Wish)| {
            let mut wish = wish(vec![]);
            change(&mut wish);
            wish.fits().err().unwrap_or_default()
        };
        assert_eq!(with(|_| {}), "");
        assert!(with(|w| w.name.clear()).contains("name") && with(|w| w.name = "Desk-Kit".into()).contains("desk-kit"));
        assert!(with(|w| w.line.clear()).contains("one line") && with(|w| w.by.clear()).contains("MIT"));
        assert_eq!(with(|w| (w.by.clear(), w.free = false).0), "");
    }
}
