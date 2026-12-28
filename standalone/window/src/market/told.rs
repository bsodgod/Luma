//! What a phone sees of what was added, and what it can do with it: start with a skill, and switch things to something
//! stricter. Whatever gives a stranger's files more is done on the PC. Its screen is `page/market.js`.

use super::change::doubts;
use super::lines::of_packed;
use super::plugin::was_read;
use super::{Kind, Load, Look, Pack, Ready, Verdict, Via, What, make, now};
use crate::Luma;
use crate::chat::mild;
use crate::look::folder;
use crate::phone::Back;
use crate::skills::When;
use gpui_kit::*;
use serde_json::{Value, json};

const ON_PC: &str = "This is done on the PC.";
const GONE: &str = "This is gone.";
/// So much of what a maker says of a skill goes to a phone.
const LINE: usize = 1000;
/// So many letters of one text do.
const TEXT: usize = 30_000;

fn is_command(key: &str) -> bool {
    key.starts_with("command:")
}

/// Words of a maker as one line, and no more of them than a phone has use for.
fn words(text: &str, most: usize) -> String {
    mild(&make::line(&text.chars().take(4 * most).collect::<String>(), most))
}

fn name(text: &str) -> String {
    words(text, 80)
}

/// The skills of a thing, and when each may be used. One of which nothing is written down waits for the person.
fn skills(pack: &Pack) -> impl Iterator<Item = (&String, &String, When)> {
    pack.names.iter().filter(|(key, _)| !is_command(key)).map(|(key, name)| (key, name, pack.when.get(key).copied().unwrap_or(When::Asked)))
}

/// What a phone may set all its skills to. That holds for each of them, so "Only when I say so" would switch one on again
/// that is off.
fn can(pack: &Pack) -> Vec<When> {
    let any = |when: When| skills(pack).any(|(.., now)| now == when);
    let mut all = vec![];
    if pack.off.is_empty() {
        all.extend((any(When::Fits) && !any(When::Off)).then_some(When::Asked));
        all.extend((any(When::Fits) || any(When::Asked)).then_some(When::Off));
    }
    all
}

fn brief(pack: &Pack, ready: &[Ready]) -> Value {
    let mut whens: Vec<_> = skills(pack).map(|(.., when)| when.id()).collect();
    let count = whens.len();
    whens.sort_unstable();
    whens.dedup();
    let line = ready.iter().find(|r| r.pack == pack.id && pack.what == What::Skill).map_or("", |r| &r.line);
    json!({
        "id": pack.id, "title": name(&pack.title), "name": name(&pack.name), "line": words(line, LINE), "what": pack.what, "skills": count, "commands": pack.names.len() - count,
        // The path of a folder would tell the person's name.
        "from": if pack.via == Via::Pc || pack.from.repo.is_empty() { format!("This PC, folder {}", mild(&folder(&pack.from.path))) } else { pack.from.repo.clone() },
        "state": if let [one] = whens[..] { one } else { "mixed" }, "newer": !pack.newer.is_empty() && pack.newer != pack.skipped, "gone": pack.gone, "off": mild(&pack.off),
    })
}

/// The same with its parts. `taken` says whether the person has something of that name.
fn whole(pack: &Pack, ready: &[Ready], taken: &dyn Fn(&str) -> bool) -> Value {
    let part = |r: &Ready| {
        let kind = if r.command { "command" } else { "skill" };
        let begin = if !r.command && taken(&r.name) { &r.second } else { &r.name };
        json!({ "key": r.key, "kind": kind, "type": mild(&format!("/{begin}")), "name": name(&r.title), "line": words(&r.line, LINE), "when": r.when.id(), "problem": mild(&r.problem) })
    };
    let mut parts: Vec<_> = ready.iter().filter(|r| r.pack == pack.id).map(part).collect();
    if pack.off.is_empty() {
        let off = skills(pack).filter(|(.., when)| *when == When::Off);
        parts.extend(off.map(|(key, own, when)| json!({ "key": key, "kind": "skill", "type": "", "name": name(own), "line": "", "when": when.id(), "problem": "" })));
    }
    let mut all = brief(pack, ready);
    all["can"] = can(pack).into_iter().map(|w| json!({ "id": w.id(), "name": w.name() })).collect();
    all["parts"] = parts.into();
    all["helpers"] = pack.helpers.into();
    all["programs"] = (!pack.yes.is_empty()).into();
    all["license"] = name(&pack.license).into();
    all
}

/// What can only be said once its files were read: what it has, what is odd, and what a model found.
fn seen(look: &Look, verdict: Option<&Verdict>, now: u64) -> Value {
    let kind = |kind: &Kind| match kind {
        Kind::Skill => Some("skill"),
        Kind::Command => Some("command"),
        Kind::Agent { .. } => Some("helper"),
        _ => None,
    };
    let texts: Vec<_> = look.parts.iter().filter_map(|p| Some(json!({ "key": p.key, "name": name(&p.name), "kind": kind(&p.kind)? }))).collect();
    let why = verdict.filter(|v| doubts(v)).map_or(&[][..], |v| &v.points);
    // How its programs are stands above that already.
    let odd: Vec<_> = look.odd.iter().filter(|o| !of_packed(o)).map(|o| words(&o.words, LINE)).collect();
    json!({
        "helpers": look.parts.iter().filter(|p| matches!(p.kind, Kind::Agent { .. })).count(), "programs": look.packed.len(), "texts": texts,
        "odd": odd, "warns": verdict.is_some_and(doubts), "read": verdict.map(|v| was_read(v, !look.odd.is_empty(), now)), "why": why.iter().map(|p| words(&p.what, LINE)).collect::<Vec<_>>(),
    })
}

/// The text of one part, as its maker wrote it, or its start.
fn text(load: &Load, look: &Look, key: &str) -> Option<Value> {
    let whole = load.file(&look.parts.iter().find(|p| p.key == key)?.file)?.text()?;
    let start: String = whole.chars().take(TEXT).collect();
    Some(json!({ "cut": start.len() < whole.len(), "text": mild(&super::plain::seen(&start)) }))
}

#[derive(Debug, PartialEq)]
enum Wish {
    Look,
    Text,
    Set(When),
    /// Switches its helpers off, or packs its programs again.
    NoHelpers,
    NoPrograms,
}

/// What a phone wants, if it may have that.
fn wish(pack: &Pack, what: &str, with: &Value) -> Result<Wish, String> {
    match what {
        "look" => Ok(Wish::Look),
        "text" => Ok(Wish::Text),
        _ if !pack.off.is_empty() => Err(pack.off.clone()),
        "set" => can(pack).into_iter().find(|when| with["when"] == when.id()).map(Wish::Set).ok_or(ON_PC.into()),
        "helpers" if with["on"] == false => Ok(Wish::NoHelpers),
        "programs" if with["on"] == false => Ok(Wish::NoPrograms),
        _ => Err(ON_PC.into()),
    }
}

impl Luma {
    /// All that was added, or one thing of it by its id.
    pub fn market_told(&self, rest: &str) -> Value {
        let ready = self.market_ready();
        if rest.is_empty() {
            return json!({ "list": self.parts.market.kept.now.packs.iter().map(|pack| brief(pack, ready)).collect::<Vec<_>>() });
        }
        self.market_pack(rest).map_or_else(|| json!({ "gone": true }), |pack| whole(pack, ready, &|name| self.skill_taken(name)))
    }

    pub fn market_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let id = with["id"].as_str().unwrap_or_default().to_string();
        let Some(pack) = self.market_pack(&id) else { return back.no(GONE) };
        let done = match wish(pack, what, with) {
            Err(why) => Err(why),
            Ok(Wish::Set(when)) => self.market_choose(&id, "", when, window, cx),
            Ok(Wish::NoHelpers) if pack.helpers => self.market_helpers(&id, false, window, cx),
            Ok(Wish::NoPrograms) if !pack.yes.is_empty() => {
                let packed = self.market_allow(&id, false, window, cx);
                return cx.spawn(async move |this, cx| {
                    let packed = packed.await;
                    let now = this.update(cx, |this, _| this.market_told(&id));
                    back.give(packed.and_then(|()| now.map_err(|_| GONE.into())));
                })
                .detach();
            }
            Ok(Wish::NoHelpers | Wish::NoPrograms) => Ok(()),
            // The files have to be read for that, so it cannot stand on the page from the start.
            Ok(wish @ (Wish::Look | Wish::Text)) => {
                let (files, key) = (self.market_original(&id, false, cx), with["key"].as_str().unwrap_or_default().to_string());
                return cx.spawn(async move |this, cx| {
                    let told = files.await.and_then(|(load, look)| match wish {
                        Wish::Text => text(&load, &look, &key).ok_or(GONE.into()),
                        _ => this.update(cx, |this, _| seen(&look, this.market_judged(&load), now())).map_err(|_| GONE.into()),
                    });
                    back.give(told);
                })
                .detach();
            }
        };
        back.give(done.map(|()| self.market_told(&id)));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Point, Record, Source, Verdict, Word, sample};
    use super::{ON_PC, Pack, TEXT, Via, When, Wish, brief, can, seen, text, whole, wish};
    use serde_json::{Value, json};

    fn record() -> Record {
        serde_json::from_str(include_str!("record.sample.json")).unwrap()
    }

    /// What the phone gets of one thing.
    fn told(record: &Record, id: &str) -> Value {
        whole(record.packs.iter().find(|p| p.id == id).unwrap(), &sample::ready(record), &|name| name == "minutes")
    }

    #[test]
    fn a_phone_hears_of_all_that_was_added() {
        let record = record();
        let all: Vec<_> = record.packs.iter().map(|p| brief(p, &sample::ready(&record))).collect();
        let short = |key: &str| all.iter().map(|one| one[key].clone()).collect::<Vec<_>>();
        assert_eq!(short("state"), ["asked", "fits", "asked", "mixed", "off", "asked"]);
        assert_eq!((short("skills"), short("commands")), ([1, 1, 1, 2, 1, 1].map(Value::from).to_vec(), [0, 0, 0, 1, 0, 0].map(Value::from).to_vec()));
        assert_eq!((&all[3]["what"], &all[2]["newer"], &all[5]["off"], &all[0]["from"]), (&json!("plugin"), &json!(true), &json!("This maker is named in reports about malware."), &json!("sample-known/skills")));
        assert!(all[0]["line"].as_str().is_some_and(|line| line.starts_with("Turns notes into minutes")));
        // The person did not want that one.
        let left = Pack { skipped: record.packs[2].newer.clone(), ..record.packs[2].clone() };
        assert_eq!(brief(&left, &[])["newer"], false);
        // One from this PC, without the way to it.
        let own = Pack { via: Via::Pc, from: Source { repo: String::new(), path: ["C:", "Users", "ann", "letters"].join("\\") }, ..Default::default() };
        assert_eq!(brief(&own, &[])["from"], "This PC, folder letters");
        assert!(!brief(&own, &[]).to_string().contains("ann"));
        // A maker can write as much as they like into a name.
        let long = Pack { title: "word ".repeat(100_000), ..Default::default() };
        assert!(brief(&long, &[]).to_string().len() < 1000);
    }

    #[test]
    fn a_thing_is_told_with_its_parts() {
        let record = record();
        let kit = told(&record, "h8r4t1z6");
        let part = |i: usize, key: &str| kit["parts"][i][key].as_str().unwrap_or("none").to_string();
        assert_eq!([part(0, "type"), part(1, "type"), part(2, "type")], ["/draft", "/writing-kit:review", ""]);
        assert_eq!([part(0, "when"), part(1, "kind"), part(2, "when"), part(2, "name"), part(3, "key")], ["asked", "command", "off", "headlines", "none"]);
        assert_eq!((&kit["helpers"], &kit["programs"], &kit["license"]), (&json!(false), &json!(false), &json!("MIT")));
        // A skill of the person's own has that name already.
        assert_eq!(told(&record, "k3f9a2c1")["parts"][0]["type"], "/sample-known:minutes");
        // Nothing of one that Luma switched off can be used.
        let off = told(&record, "m6y3s8f2");
        assert!(off["parts"] == json!([]) && off["can"] == json!([]));
    }

    #[test]
    fn a_phone_can_read_what_was_added_and_what_is_odd_about_it() {
        let (load, look) = (sample::load("letter"), sample::look("letter"));
        let verdict = Verdict { model: "a/haiku".into(), name: "Haiku".into(), word: Word::Careful, does: String::new(), points: vec![Point { what: "It sends\nletters.".into(), file: "SKILL.md".into(), line: Some(3) }], read: 2, of: 2, at: 0 };
        let told = seen(&look, Some(&verdict), 60);
        assert_eq!((&told["read"], &told["why"], &told["programs"]), (&json!("Haiku read it today and has something to say."), &json!(["It sends letters."]), &json!(look.packed.len())));
        assert_eq!((told["odd"].as_array().map(Vec::len), &told["warns"]), (Some(look.odd.len() - 1), &json!(true)));
        assert!(!told["odd"].to_string().contains("packed"));
        assert_eq!((&seen(&look, None, 60)["read"], &seen(&look, None, 60)["why"]), (&Value::Null, &json!([])));
        // Its text goes there letter for letter, but for those that nobody sees.
        let key = told["texts"][0]["key"].as_str().unwrap();
        assert_eq!((told["texts"][0]["kind"].as_str(), text(&load, &look, key)), (Some("skill"), Some(json!({ "cut": false, "text": load.file("SKILL.md").unwrap().text().unwrap() }))));
        assert_eq!(text(&load, &look, "skill:other"), None);
        let mut long = load.clone();
        long.files.iter_mut().filter(|f| f.path == "SKILL.md").for_each(|f| f.bytes = "\u{202e}a".repeat(TEXT).into_bytes().into());
        let long = text(&long, &look, key).unwrap();
        assert!(long["cut"] == true && long["text"].as_str().unwrap().starts_with("<U+202E>a<"));
    }

    #[test]
    fn a_phone_only_makes_things_stricter() {
        let mut record = record();
        let ids = |pack: &Pack| can(pack).into_iter().map(When::id).collect::<Vec<_>>();
        // Asked, fits, asked, one of two off, off, and off by Luma.
        assert_eq!(record.packs.iter().map(ids).collect::<Vec<_>>(), [vec!["off"], vec!["asked", "off"], vec!["off"], vec!["off"], vec![], vec![]]);
        let kit = &mut record.packs[3];
        let set = |pack: &Pack, when: &str| wish(pack, "set", &json!({ "when": when }));
        // One is off and one fits: asked would switch the first on again.
        kit.when.insert("skill:skills/draft".into(), When::Fits);
        assert_eq!((set(kit, "asked"), set(kit, "off"), set(kit, "fits")), (Err(ON_PC.into()), Ok(Wish::Set(When::Off)), Err(ON_PC.into())));
        kit.when.insert("skill:skills/headlines".into(), When::Fits);
        assert_eq!(set(kit, "asked"), Ok(Wish::Set(When::Asked)));
        // What is not written down waits for the person, and does not count as "When it fits".
        kit.when.clear();
        assert_eq!((ids(kit), set(kit, "asked")), (vec!["off"], Err(ON_PC.into())));
        for (what, with, may) in [
            ("helpers", json!({ "on": false }), Some(Wish::NoHelpers)),
            ("programs", json!({ "on": false }), Some(Wish::NoPrograms)),
            ("look", json!({}), Some(Wish::Look)),
            ("text", json!({ "key": "skill:" }), Some(Wish::Text)),
            ("helpers", json!({ "on": true }), None),
            ("programs", json!({ "on": true }), None),
            ("programs", json!({}), None),
            ("helpers", json!({ "on": "false" }), None),
            ("set", json!({}), None),
            ("set", json!({ "when": "Off" }), None),
            ("remove", json!({}), None),
            ("update", json!({}), None),
            ("add", json!({}), None),
            ("", json!({}), None),
        ] {
            assert_eq!(wish(kit, what, &with), may.ok_or(ON_PC.into()), "{what} {with}");
        }
        let off = &record.packs[5];
        assert!(["set", "helpers", "programs", "add"].iter().all(|what| wish(off, what, &json!({ "on": false, "when": "off" })) == Err(off.off.clone())));
    }
}
