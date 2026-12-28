//! What was added from others, as Yours, the list behind `/` and a message see it. It never becomes a `Skill`: OMP does not
//! list it, and the record of `market` has it.

use super::list::When;
use crate::market::{Pack, Ready, Via, What, second};
use crate::omp::plain;
use std::path::{self, Path};

/// So much of a stranger's words fits into a line.
const LINE: usize = 200;

/// A line of the group "Added".
#[derive(Debug, PartialEq)]
pub struct Line {
    pub id: String,
    pub title: String,
    pub about: String,
    pub sign: &'static str,
    /// The sign is something the person should know.
    pub waits: bool,
    /// No chat gets anything of it.
    pub rests: bool,
}

/// Words of a stranger as one line, with nothing hidden in it.
pub fn one_line(text: &str) -> String {
    let start: String = text.chars().take(4 * LINE).collect();
    plain(&start).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LINE).collect()
}

fn is_command(key: &str) -> bool {
    key.starts_with("command:")
}

/// When models may use the skills of a thing: as early as any of them. A person starts its commands, whatever is chosen for the
/// rest.
fn when(pack: &Pack) -> When {
    let of = |key: &String| if is_command(key) { When::Asked } else { pack.when.get(key).copied().unwrap_or(When::Asked) };
    pack.names.keys().map(of).min().unwrap_or(When::Off)
}

/// Whether something of it is used without a word of the person. Models start its helpers when they like, whatever is chosen
/// for the rest.
pub fn by_itself(pack: &Pack) -> bool {
    pack.off.is_empty() && (pack.helpers || when(pack) == When::Fits)
}

/// Whether the second name has to stand for it, because `/name` means something else.
pub fn goes_second(ready: &Ready, taken: &dyn Fn(&str) -> bool) -> bool {
    ready.name != ready.second && taken(&ready.name)
}

/// What to type for it, or nothing if the only name it has means something else.
pub fn to_type<'a>(ready: &'a Ready, taken: &dyn Fn(&str) -> bool) -> Option<&'a str> {
    if goes_second(ready, taken) { Some(&ready.second) } else { Some(&*ready.name).filter(|name| !taken(name)) }
}

/// The name after the slash.
pub fn shown(ready: &Ready, second: bool) -> &str {
    if second { &ready.second } else { &ready.name }
}

/// The lines for what was added and fits these words. What Luma switched off stands first. `taken` says whether `/name`
/// means something else.
pub fn lines(packs: &[Pack], ready: &[Ready], words: &str, taken: &dyn Fn(&str) -> bool) -> Vec<Line> {
    let some = |n: usize, one: &str| (n > 0).then(|| format!("Plugin, {}", super::plural(n, one)));
    let one = |pack: &Pack| {
        let parts: Vec<_> = ready.iter().filter(|r| r.pack == pack.id).collect();
        let said = parts.iter().flat_map(|r| [&r.title, &r.line, &r.second]);
        let all = [&pack.title, &pack.name].into_iter().chain(pack.names.values()).chain(said).map(|text| text.to_lowercase()).collect::<Vec<_>>().join("\n");
        if !words.split_whitespace().all(|word| all.contains(word)) {
            return None;
        }
        let commands = pack.names.keys().filter(|key| is_command(key)).count();
        let about = match pack.what {
            What::Skill => match (parts.first(), pack.names.iter().next()) {
                (Some(r), _) => format!("/{}", shown(r, goes_second(r, taken))),
                // One that is off is not ready for anything, and its name can be that of another one all the same.
                (None, Some((key, name))) if taken(name) => format!("/{}", second(pack, key, name)),
                (None, name) => format!("/{}", name.map_or(&pack.name, |(_, name)| name)),
            },
            What::Plugin => some(pack.names.len() - commands, "skill").or_else(|| some(commands, "command")).unwrap_or("Plugin".into()),
        };
        let when = when(pack);
        let (sign, waits) = match when {
            _ if !pack.off.is_empty() => ("Switched off", true),
            _ if !pack.newer.is_empty() => ("Newer version", true),
            When::Asked | When::Off if pack.helpers => ("Helpers on", false),
            When::Off => ("Off", false),
            When::Asked => ("When asked", false),
            When::Fits => ("When it fits", false),
        };
        Some(Line { id: pack.id.clone(), title: one_line(&pack.title), about: one_line(&about), sign, waits, rests: !pack.off.is_empty() || when == When::Off && !pack.helpers })
    };
    let mut all: Vec<_> = packs.iter().filter_map(|pack| Some((pack.off.is_empty(), pack.title.to_lowercase(), one(pack)?))).collect();
    all.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    all.into_iter().map(|(.., line)| line).collect()
}

/// The thing that has a skill or command of this name, whatever is chosen for it, and the name as it is written there.
pub fn called<'a>(packs: &'a [Pack], ready: &'a [Ready], name: &str) -> Option<(&'a str, &'a Pack)> {
    let is = |one: &str| one.to_lowercase() == name.to_lowercase();
    let first = packs.iter().find_map(|pack| Some((pack.names.values().find(|one| is(one))?.as_str(), pack)));
    first.or_else(|| {
        let ready = ready.iter().find(|r| is(&r.second))?;
        Some((ready.second.as_str(), packs.iter().find(|p| p.id == ready.pack)?))
    })
}

/// Why something of the person's own cannot have this name.
pub fn has_name(packs: &[Pack], ready: &[Ready], name: &str) -> Option<String> {
    let (_, pack) = called(packs, ready, name)?;
    let title = one_line(&pack.title);
    Some(match pack.what {
        What::Plugin => format!("{title} has a skill called so. Pick another name."),
        What::Skill => format!("You added a skill called so, {title}. Pick another name."),
    })
}

/// Whether two paths are the same place for Windows.
pub fn same_place(one: &Path, other: &Path) -> bool {
    let whole = |at: &Path| path::absolute(at).unwrap_or(at.into()).to_string_lossy().trim_end_matches('\\').to_lowercase();
    whole(one) == whole(other)
}

/// The thing that was added out of this place on this PC.
pub fn from_here<'a>(packs: &'a [Pack], at: &Path) -> Option<&'a Pack> {
    packs.iter().find(|pack| pack.via == Via::Pc && same_place(Path::new(&pack.from.path), at))
}

/// What the lines of all that models may use by themselves take in every chat.
pub fn cost(ready: &[Ready]) -> u64 {
    ready.iter().filter(|r| r.when == When::Fits).map(|r| r.size.0).sum()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::market::{Record, Source};

    /// The record of the samples: minutes, flow-chart, letter-kit with a newer version, writing-kit, summary and one that Luma
    /// switched off.
    pub fn packs() -> Vec<Pack> {
        serde_json::from_str::<Record>(include_str!("../market/record.sample.json")).unwrap().packs
    }

    /// What `/name` can start of these, as `market` makes it.
    pub fn ready(packs: &[Pack]) -> Vec<Ready> {
        let of = |pack: &Pack| {
            let word = if pack.what == What::Plugin { pack.name.clone() } else { pack.from.repo.split('/').next().unwrap_or_default().into() };
            let one = |(key, name): (&String, &String)| {
                let command = is_command(key);
                let when = if command { When::Asked } else { pack.when.get(key).copied().unwrap_or(When::Asked) };
                let second = if command { name.clone() } else { format!("{word}:{name}") };
                (when != When::Off).then(|| Ready { pack: pack.id.clone(), key: key.clone(), command, name: name.clone(), second, title: name.clone(), line: format!("Use it for {name}"), when, size: (10, 300), file: Default::default(), needs_helpers: false, problem: String::new() })
            };
            pack.names.iter().filter_map(one).collect::<Vec<_>>()
        };
        packs.iter().filter(|p| p.off.is_empty()).flat_map(of).collect()
    }

    fn said(lines: Vec<Line>) -> Vec<(String, String, &'static str)> {
        lines.into_iter().map(|l| (l.title, l.about, l.sign)).collect()
    }

    #[test]
    fn a_line_for_each_thing_that_was_added() {
        let packs = packs();
        let ready = ready(&packs);
        let all = lines(&packs, &ready, "", &|_| false);
        // What Luma switched off comes first, the rest by its title.
        assert_eq!(all.iter().map(|l| l.sign).collect::<Vec<_>>(), ["Switched off", "When it fits", "Newer version", "When asked", "Off", "When asked"]);
        assert!(all[0].waits && all[0].rests && all[2].waits && !all[2].rests && all[4].rests && !all[4].waits);
        let all = said(all);
        assert!(all.contains(&("Minutes from notes".into(), "/minutes".into(), "When asked")));
        assert!(all.contains(&("Writing kit".into(), "Plugin, 2 skills".into(), "When asked")));
        // One of the person's own has the name, so the other one stands there.
        assert_eq!(said(lines(&packs, &ready, "minutes from", &|name| name == "minutes")), [("Minutes from notes".into(), "/sample-known:minutes".into(), "When asked")]);
        // That holds for one that is off as well, although nothing starts it.
        let off: Vec<_> = ready.iter().filter(|r| r.name != "minutes").cloned().collect();
        assert_eq!([lines(&packs, &off, "minutes from", &|name| name == "minutes"), lines(&packs, &off, "minutes from", &|_| false)].map(|mut all| all.remove(0).about), ["/sample-known:minutes", "/minutes"]);
    }

    #[test]
    fn what_is_to_be_typed_leads_to_it() {
        let ready = ready(&packs());
        let of = |name: &str| ready.iter().find(|r| r.name == name).unwrap();
        let (skill, command) = (of("minutes"), ready.iter().find(|r| r.command).unwrap());
        assert_eq!([to_type(skill, &|_| false), to_type(skill, &|name| name == "minutes")], [Some("minutes"), Some("sample-known:minutes")]);
        // A command has only one name.
        assert_eq!([to_type(command, &|_| false), to_type(command, &|name| name == command.name)], [Some(&*command.name), None]);
    }

    #[test]
    fn a_plugin_goes_as_far_as_its_best_part() {
        let kit = packs().into_iter().find(|p| p.what == What::Plugin).unwrap();
        let of = |change: &dyn Fn(&mut Pack)| {
            let mut pack = kit.clone();
            change(&mut pack);
            let line = lines(std::slice::from_ref(&pack), &[], "", &|_| false).remove(0);
            (line.about, line.sign)
        };
        let skills = |p: &mut Pack, when: When| p.when.values_mut().for_each(|w| *w = when);
        assert_eq!(of(&|p| { p.when.insert("skill:skills/draft".into(), When::Fits); }), ("Plugin, 2 skills".into(), "When it fits"));
        // Its command still works.
        assert_eq!(of(&|p| skills(p, When::Off)).1, "When asked");
        assert_eq!(of(&|p| { skills(p, When::Off); p.names.retain(|key, _| !is_command(key)); }).1, "Off");
        // What has no choice yet waits for the person.
        assert_eq!(of(&|p| p.when.clear()).1, "When asked");
        assert_eq!(of(&|p| p.names.retain(|key, _| is_command(key))), ("Plugin, 1 command".into(), "When asked"));
        assert_eq!([of(&|p| p.names.clear()), of(&|p| { p.names.clear(); p.helpers = true; })], [("Plugin".into(), "Off"), ("Plugin".into(), "Helpers on")]);
        // Helpers that are on reach every chat, whatever is chosen for its skills.
        assert_eq!([When::Asked, When::Off].map(|when| of(&|p| { skills(p, when); p.helpers = true; }).1), ["Helpers on"; 2]);
        assert_eq!(of(&|p| { skills(p, When::Fits); p.helpers = true; }).1, "When it fits");
        assert!(by_itself(&Pack { helpers: true, ..kit.clone() }) && !by_itself(&kit) && !by_itself(&Pack { helpers: true, off: "Named in a report.".into(), ..kit.clone() }));
    }

    #[test]
    fn the_field_looks_through_titles_names_and_lines() {
        let packs = packs();
        let ready = ready(&packs);
        let find = |words: &str| lines(&packs, &ready, words, &|_| false).into_iter().map(|l| l.title).collect::<Vec<_>>();
        assert_eq!(find("headlines"), ["Writing kit"]);
        assert_eq!(find("use draft"), ["Writing kit"]);
        assert_eq!(find("from notes"), ["Minutes from notes"]);
        assert!(find("nothing like it").is_empty());
    }

    #[test]
    fn a_strangers_words_hide_nothing() {
        let mut pack = packs().remove(0);
        pack.title = "Nice\n\nskill\u{202E}txt".into();
        assert_eq!(lines(&[pack], &[], "", &|_| false)[0].title, "Nice skill<U+202E>txt");
        assert_eq!(one_line(&"a".repeat(9000)).len(), LINE);
    }

    #[test]
    fn a_name_leads_to_its_thing() {
        let packs = packs();
        let ready = ready(&packs);
        let of = |name: &str| called(&packs, &ready, name).map(|(name, pack)| (name, pack.title.as_str()));
        assert_eq!([of("Minutes"), of("writing-kit:REVIEW"), of("writing-kit:draft")], [Some(("minutes", "Minutes from notes")), Some(("writing-kit:review", "Writing kit")), Some(("writing-kit:draft", "Writing kit"))]);
        // Off, but it still has its name.
        assert_eq!([of("headlines"), of("other"), of("")], [Some(("headlines", "Writing kit")), None, None]);
        assert!(has_name(&packs, &ready, "Draft").unwrap().starts_with("Writing kit has a skill called so."));
        assert!(has_name(&packs, &ready, "minutes").unwrap().contains("Minutes from notes") && has_name(&packs, &ready, "mine").is_none());
    }

    #[test]
    fn a_folder_knows_what_came_out_of_it() {
        let mut pack = packs().remove(0);
        (pack.via, pack.from) = (Via::Pc, Source { repo: String::new(), path: "D:\\Work\\Größe\\Minutes".into() });
        let packs = [pack];
        let there = |at: &str| from_here(&packs, Path::new(at)).is_some();
        assert!(!there("d:\\work\\GRÖSSE\\minutes") && there("d:\\work\\GRÖßE\\minutes\\") && !there("D:\\work"));
        // The same words can be a path at GitHub.
        let other = [Pack { via: Via::Search, ..packs[0].clone() }];
        assert!(from_here(&other, Path::new("D:\\Work\\Größe\\Minutes")).is_none());
    }

    #[test]
    fn only_what_goes_by_itself_costs_something_in_each_chat() {
        let packs = packs();
        assert_eq!(cost(&ready(&packs)), 10);
    }
}
