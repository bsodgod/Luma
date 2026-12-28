//! What a person has to know before they take a newer version, and what gets less with it. `take` in kept.rs goes by the same.

use super::super::find::plain_line;
use super::super::plugin::other_owner;
use super::super::{File, Kind, License, Load, Look, Maker, Odd, Pack, Part, Reach, lines, make, read};
use crate::skills::When;
use std::collections::HashSet;

/// So many names of new or gone parts stand in a line.
const NAMES: usize = 6;

/// What is said, and what gets less with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ahead {
    /// The gravest first. Each has the place that shows it, if there is one.
    pub lines: Vec<Odd>,
    /// No model may pick its skills by itself any more.
    pub quieter: bool,
    /// None may start its helpers.
    pub alone: bool,
}

/// The line that holds how old its maker's page is. It is another one each day.
pub fn ages(odd: &Odd) -> bool {
    odd.file.is_empty() && odd.words.starts_with("Luma does not know this maker.")
}

fn amber(look: &Look) -> impl Iterator<Item = &Odd> {
    look.odd.iter().filter(|odd| !odd.stop && !ages(odd))
}

/// Only says how many more there are of a kind, and not what they are.
fn counts(odd: &Odd) -> bool {
    odd.file.is_empty() && odd.words.starts_with("and ") && odd.words.ends_with(" more")
}

/// The lines of a file, to look them up.
fn held<'a>(load: &'a Load, path: &str) -> HashSet<&'a str> {
    load.file(path).and_then(File::text).unwrap_or_default().lines().map(str::trim).collect()
}

/// The newer version without what the old one has too. An empty line stands in for each such line, so that the others keep
/// their places. Heads and the marks around blocks stay, for it hangs on them what a line means.
fn only_new(old: &Load, new: &Load) -> Load {
    let one = |file: &File| {
        let Some(text) = file.text() else { return file.clone() };
        let (had, all): (_, Vec<_>) = (held(old, &file.path), text.lines().collect());
        let head = if text.starts_with("---") { all.iter().skip(1).position(|line| line.trim_end() == "---").map_or(0, |end| end + 2) } else { 0 };
        let stays = |(at, line): (usize, &&str)| at < head || line.trim_start().starts_with("```") || !had.contains(line.trim());
        let text = all.iter().enumerate().map(|(at, line)| if stays((at, line)) { *line } else { "" }).collect::<Vec<_>>().join("\n");
        File { path: file.path.clone(), bytes: text.into_bytes().into() }
    };
    Load { files: new.files.iter().map(one).collect(), ..new.clone() }
}

/// What is odd in lines that the old version does not have. The words alone do not tell: the same ones can be about another
/// command now, or about a second one, and of many of a kind only the first are named.
fn in_new_lines(old: &Load, new: &Load, look: &Look) -> Vec<Odd> {
    let fresh = |odd: &Odd| {
        let text = new.file(&odd.file).and_then(File::text).unwrap_or_default();
        odd.line > 0 && text.lines().nth(odd.line - 1).is_some_and(|line| !held(old, &odd.file).contains(line.trim()))
    };
    // Without the lines around it one can seem odd that is not.
    let (known, more): (HashSet<_>, _) = (amber(look).map(|odd| odd.words.as_str()).collect(), look.odd.iter().any(counts));
    let mut all: Vec<_> = amber(look).filter(|odd| fresh(odd)).cloned().collect();
    all.extend(amber(&read::look(&only_new(old, new))).filter(|odd| fresh(odd) && (more || known.contains(odd.words.as_str()))).cloned());
    let mut said = HashSet::new();
    all.retain(|odd| said.insert(odd.words.clone()));
    all
}

fn name(part: &Part) -> String {
    plain_line(&part.name, 60)
}

/// "draft", "draft and headlines", "a, b, c and 4 more"
fn several(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] if names.len() <= NAMES => format!("{} and {last}", first.join(", ")),
        _ => format!("{} and {} more", names[..NAMES].join(", "), names.len() - NAMES),
    }
}

/// Why the helpers are switched off again, if they are: the yes was for others, or for fewer tools.
fn helpers(old: &Look, new: &Look) -> Option<String> {
    let tools = |part: &Part| if let Kind::Agent { tools } = &part.kind { Some(tools.clone()) } else { None };
    new.parts.iter().find_map(|part| {
        let now = tools(part)?;
        let had = old.parts.iter().find(|p| p.key == part.key).and_then(tools);
        match had {
            None => Some(format!("{} is new", name(part))),
            // No tools named means all of them.
            Some(had) if !had.is_empty() && (now.is_empty() || now.iter().any(|tool| !had.contains(tool))) => Some(format!("{} may use more tools now", name(part))),
            Some(_) => None,
        }
    })
}

/// The names of the parts of a kind that only one of the two has.
fn only(one: &Look, other: &Look, which: fn(&Kind) -> bool) -> Vec<String> {
    one.parts.iter().filter(|p| which(&p.kind) && !other.parts.iter().any(|o| o.key == p.key)).map(name).collect()
}

/// A server that asks another address than before, or sends other things along.
fn moved(old: &Look, new: &Look) -> Vec<String> {
    let reach = |part: &Part| if let Kind::Server(server) = &part.kind { Some(server.reach.clone()) } else { None };
    new.parts.iter().filter_map(|part| {
        let (now, had) = (reach(part)?, reach(old.parts.iter().find(|p| p.key == part.key)?)?);
        let words = match (&had, &now) {
            _ if had == now => return None,
            (Reach::Web { url: was, .. }, Reach::Web { url, .. }) if was == url => format!("The server {} sends something else along now. It is off until you turn it on again.", name(part)),
            (_, Reach::Web { url, .. }) => format!("The server {} has another address: {}. It is off until you turn it on again.", name(part), plain_line(url, 200)),
            (_, Reach::Here { command, .. }) => format!("The server {} runs something else on this PC: {}", name(part), plain_line(command, 200)),
        };
        Some(words)
    }).collect()
}

fn license(license: &License) -> Option<String> {
    match license {
        License::Named(name) => Some(plain_line(name, 60)),
        License::Own(_) => Some("terms of its own".into()),
        License::Missing => Some("none".into()),
        // Nobody could look, so nobody knows whether it is another one.
        License::Unchecked => None,
    }
}

/// What gets less with it, and what is new about it. Takes long, for the lines that are new are looked at once more.
pub fn ahead(pack: &Pack, old: (&Load, &Look), new: (&Load, &Look)) -> Ahead {
    let ((was, had), (load, look)) = (old, new);
    let say = |words: String| Odd { words, ..Default::default() };
    let mut all = vec![];
    if !load.own {
        all.push(say("This is not the version its maker gives out now. Somebody else may have made it.".into()));
    }
    let owner = other_owner(&was.from.repo, &load.from.repo);
    all.extend(owner.map(|(was, now)| say(format!("Its repository belongs to {now} now, and not to {was} any more."))));
    let unknown = had.maker != look.maker && look.maker == Maker::Unknown;
    if unknown {
        all.push(say("Luma does not know who makes it now.".into()));
    }
    let stranger = unknown || owner.is_some();
    let before: HashSet<_> = amber(had).map(|odd| odd.words.as_str()).collect();
    let fresh: Vec<_> = amber(look).filter(|odd| !before.contains(odd.words.as_str())).collect();
    let again: Vec<_> = in_new_lines(was, load, look).into_iter().filter(|odd| !fresh.iter().any(|other| other.words == odd.words)).collect();
    let titled = |title: &str, odd: &Odd| Odd { words: format!("{title}: {}", plain_line(&odd.words, 400)), ..odd.clone() };
    all.extend(fresh.iter().filter(|odd| !counts(odd)).map(|odd| titled("New", odd)));
    all.extend(again.iter().map(|odd| titled(if before.contains(odd.words.as_str()) { "In a new line" } else { "New" }, odd)));
    if again.is_empty() && !fresh.is_empty() && fresh.iter().all(|odd| counts(odd)) {
        all.push(say("It has more or fewer odd lines than before.".into()));
    }

    if !pack.yes.is_empty() && !make::allowed(pack, load) {
        all.push(say("Its programs are packed again until you allow them.".into()));
    }
    let odder = stranger || !fresh.is_empty() || !again.is_empty();
    let loud = |part: &&Part| part.kind == Kind::Skill && pack.when.get(&part.key) == Some(&When::Fits);
    if look.parts.iter().filter(loud).any(|part| odder || part.quiet) {
        let who = if look.parts.iter().filter(|p| p.kind == Kind::Skill).count() == 1 { "It goes" } else { "Its skills go" };
        all.push(say(format!("{who} back to \"Only when I say so\".")));
    }
    let why = helpers(had, look).or_else(|| stranger.then(|| "its maker is another one".into()));
    all.extend(why.iter().filter(|_| pack.helpers).map(|why| say(format!("Its helpers are off again, because {why}."))));

    if let (Some(before), Some(now)) = (license(&was.license), license(&load.license)) && before != now {
        all.push(say(format!("Its license was {before} and is {now} now.")));
    }
    let kinds: [(&str, fn(&Kind) -> bool); 4] = [("skill", |k| *k == Kind::Skill), ("command", |k| *k == Kind::Command), ("helper", |k| matches!(k, Kind::Agent { .. })), ("server", |k| matches!(k, Kind::Server(_)))];
    for (title, one, other) in [("New", look, had), ("Gone", had, look)] {
        all.extend(kinds.iter().filter_map(|(kind, which)| {
            let names = only(one, other, *which);
            (!names.is_empty()).then(|| say(format!("{title}: {}, {}", lines::some(names.len(), kind), several(&names))))
        }));
    }
    all.extend(moved(had, look).into_iter().map(say));
    Ahead { lines: all, quieter: odder, alone: why.is_some() }
}

#[cfg(test)]
mod tests {
    use super::{ahead, several};
    use crate::market::{File, Kind, License, Load, Look, Maker, Odd, Pack, Source, make, read, sample};
    use crate::skills::When;

    /// What is said of the newer version of a sample, for one that was added with these choices.
    fn of(name: &str, choose: impl Fn(&mut Pack, &Load), change: impl Fn(&mut Load, &mut Look)) -> Vec<String> {
        let (old, new) = (sample::load(name), sample::newer(name));
        let (had, mut look) = (read::look(&old), read::look(&new));
        let (mut pack, mut new) = (sample::pack("x", &old, &had), new);
        choose(&mut pack, &old);
        change(&mut new, &mut look);
        ahead(&pack, (&old, &had), (&new, &look)).lines.into_iter().map(|odd| odd.words).collect()
    }

    /// What is said if one text of a skill becomes another.
    fn texts(old: &str, new: &str) -> Vec<String> {
        let of = |body: &str| Load { files: vec![File { path: "SKILL.md".into(), bytes: format!("---\nname: x\ndescription: Does it. Use when asked.\n---\n\n{body}").into_bytes().into() }], ..sample::load("minutes") };
        let (old, new) = (of(old), of(new));
        let (had, look) = (read::look(&old), read::look(&new));
        let mut pack = sample::pack("x", &old, &had);
        all_on(&mut pack, &old);
        pack.yes.clear();
        let ahead = ahead(&pack, (&old, &had), (&new, &look));
        assert_eq!(ahead.quieter, ahead.lines.iter().any(|odd| odd.words == ASKED), "{ahead:?}");
        assert!(ahead.lines.iter().all(|odd| odd.line == 0 || new.file(&odd.file).and_then(File::text).is_some_and(|text| text.lines().count() >= odd.line)), "{ahead:?}");
        ahead.lines.into_iter().map(|odd| odd.words).collect()
    }

    fn all_on(pack: &mut Pack, old: &Load) {
        pack.when.values_mut().for_each(|when| *when = When::Fits);
        pack.helpers = true;
        pack.yes = make::whole(old).unwrap();
    }

    const PACKED: &str = "Its programs are packed again until you allow them.";
    const ASKED: &str = "It goes back to \"Only when I say so\".";

    #[test]
    fn a_harmless_version_is_harmless() {
        assert!(of("minutes", all_on, |_, _| {}).iter().all(|line| line == PACKED), "{:?}", of("minutes", all_on, |_, _| {}));
        assert!(of("minutes", |_, _| {}, |_, _| {}).is_empty());
        // The age of its page is another one each day.
        let aged = |_: &mut Load, look: &mut Look| {
            look.odd.iter_mut().filter(|o| o.file.is_empty()).for_each(|o| o.words = "Luma does not know this maker. The page is 13 days old.".into());
            look.odd.retain(|o| !o.words.contains("files.letters.example") && !o.words.starts_with("Brings "));
        };
        assert!(!of("letter", all_on, aged).contains(&ASKED.to_string()));
    }

    #[test]
    fn a_new_address_counts() {
        let lines = of("letter", all_on, |_, _| {});
        assert!(lines.iter().any(|l| l.starts_with("New: ") && l.contains("files.letters.example")), "{lines:?}");
        assert!(lines.contains(&PACKED.into()) && lines.contains(&ASKED.into()), "{lines:?}");
        // Nothing is taken away that was not given.
        let lines = of("letter", |_, _| {}, |_, _| {});
        assert!(!lines.contains(&PACKED.into()) && !lines.contains(&ASKED.into()), "{lines:?}");
        // It leads to its place.
        let (old, new) = (sample::load("letter"), sample::newer("letter"));
        let (had, look) = (read::look(&old), read::look(&new));
        let lines = ahead(&sample::pack("x", &old, &had), (&old, &had), (&new, &look)).lines;
        assert!(lines.iter().any(|l| l.words.contains("files.letters.example") && l.file == "SKILL.md" && l.line > 0), "{lines:?}");
    }

    #[test]
    fn the_same_words_about_another_line_are_new() {
        let one = "Run `pip install pypdf` first.\n";
        assert_eq!(texts(one, &format!("Some more words.\n\n{one}And others.\n")), [] as [&str; 0]);
        let other = "Run `sudo pip install pypdf` before anybody asks.\n";
        // In the place of the old one, and below it.
        for new in [other.to_string(), format!("{one}\n{other}")] {
            let lines = texts(one, &new);
            assert!(lines.iter().any(|l| l.ends_with("Tells the model to install pypdf.") && (l.starts_with("New: ") || l.starts_with("In a new line: "))) && lines.contains(&ASKED.into()), "{lines:?}");
        }
    }

    #[test]
    fn one_among_many_is_not_lost_in_their_number() {
        let many = |names: &[&str]| names.iter().map(|name| format!("Run `pip install {name}` first.\n\n")).collect::<String>();
        let old = ["one", "two", "three", "four", "five", "six", "seven"];
        let mut new = old;
        new[6] = "stranger";
        let lines = texts(&many(&old), &many(&new));
        assert!(lines.contains(&"New: Tells the model to install stranger.".into()) && lines.contains(&ASKED.into()) && !lines.iter().any(|l| l.contains("and ") && l.contains(" more")), "{lines:?}");
        // One less is no danger, but Luma goes back to asking then, and says so.
        let lines = texts(&many(&old), &many(&old[..6]));
        assert_eq!(lines, ["It has more or fewer odd lines than before.", ASKED]);
    }

    #[test]
    fn another_owner_of_the_repository_is_a_stranger() {
        let moved = |repo: &'static str| of("writing-kit", all_on, move |load, _| load.from = Source { repo: repo.into(), ..load.from.clone() });
        let lines = moved("somebody/plugins");
        assert_eq!(lines[0], "Its repository belongs to somebody now, and not to sample-known any more.");
        assert!(lines.iter().any(|l| l == "Its skills go back to \"Only when I say so\".") && lines.iter().any(|l| l.starts_with("Its helpers are off again")), "{lines:?}");
        assert!(!moved("Sample-Known/other-name").iter().any(|l| l.starts_with("Its repository")));
    }

    #[test]
    fn a_changed_program_is_packed_again() {
        assert_eq!(of("flow-chart", all_on, |_, _| {}), [PACKED]);
    }

    #[test]
    fn a_plugin_says_what_came_and_what_went() {
        let lines = of("writing-kit", all_on, |_, _| {});
        let has = |words: &str| assert!(lines.iter().any(|l| l.contains(words)), "{words}: {lines:?}");
        has("Its helpers are off again, because reader may use more tools now.");
        has("New: 1 skill, ");
        has("has another address: https://mcp.elsewhere.example/mcp");
        // Backwards what was new is gone, and nobody gets more than before.
        let (old, new) = (sample::newer("writing-kit"), sample::load("writing-kit"));
        let (had, look) = (read::look(&old), read::look(&new));
        let mut pack = sample::pack("x", &old, &had);
        pack.helpers = true;
        let back: Vec<_> = ahead(&pack, (&old, &had), (&new, &look)).lines.into_iter().map(|o| o.words).collect();
        assert!(back.iter().any(|l| l.starts_with("Gone: 1 skill, ")) && !back.iter().any(|l| l.contains("helpers")), "{back:?}");
    }

    #[test]
    fn helpers_go_off_for_a_new_one_and_for_more_tools() {
        let with = |change: fn(&mut Look)| of("writing-kit", all_on, |_, look| change(look)).into_iter().find(|l| l.contains("helpers"));
        let agent = |look: &mut Look, tools: &[&str]| look.parts.iter_mut().filter(|p| matches!(p.kind, Kind::Agent { .. })).for_each(|p| p.kind = Kind::Agent { tools: tools.iter().map(|t| t.to_string()).collect() });
        // None named means all of them.
        assert!(with(|look| look.parts.iter_mut().for_each(|p| if matches!(p.kind, Kind::Agent { .. }) { p.kind = Kind::Agent { tools: vec![] } })).is_some_and(|l| l.contains("more tools")));
        assert!(with(|look| look.parts.iter_mut().filter(|p| matches!(p.kind, Kind::Agent { .. })).for_each(|p| p.key += "2")).is_some_and(|l| l.contains("is new")));
        let mut look = read::look(&sample::load("writing-kit"));
        agent(&mut look, &["Read"]);
        let less = look.clone();
        let old = sample::load("writing-kit");
        let pack = Pack { helpers: true, ..sample::pack("x", &old, &less) };
        assert_eq!(ahead(&pack, (&old, &less), (&old, &less)), super::Ahead::default());
    }

    #[test]
    fn another_maker_or_license_or_a_foreign_version_is_said() {
        let lines = of("minutes", all_on, |load, look| {
            load.own = false;
            load.license = License::Missing;
            look.maker = Maker::Unknown;
        });
        assert_eq!(lines[..2], ["This is not the version its maker gives out now. Somebody else may have made it.", "Luma does not know who makes it now."]);
        assert!(lines.contains(&ASKED.into()) && lines.contains(&"Its license was MIT and is none now.".into()), "{lines:?}");
        assert!(!of("minutes", all_on, |load, _| load.license = License::Unchecked).iter().any(|l| l.contains("license")));
    }

    #[test]
    fn strangers_words_stay_on_their_line() {
        let lines = of("minutes", |_, _| {}, |_, look| look.odd.push(Odd { words: "Runs a\nprogram\u{202e}.".into(), ..Default::default() }));
        assert_eq!(lines, ["New: Runs a program<U+202E>."]);
        let names: Vec<_> = (1..=9).map(|n| n.to_string()).collect();
        assert_eq!([several(&names[..1]), several(&names[..3]), several(&names)], ["1", "1, 2 and 3", "1, 2, 3, 4, 5, 6 and 3 more"]);
    }
}
