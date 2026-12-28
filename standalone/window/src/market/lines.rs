//! What the reader says about a thing in single lines, the same on every page.

use super::find::plain_line;
use super::plain::commas;
use super::{Kind, License, Load, Look, Maker, Odd, Stuff, Via, What, names, now, servers};
use crate::Luma;
use crate::look::*;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;

pub const TRUE_LINE: &str = "Models do what this text says. In every chat they can read your files and open web pages without asking you. With Full access they can do anything.";

/// How the files end that somebody can run. Only for the words: what is not a text or a picture stays packed in any case.
const PROGRAMS: [&str; 26] = ["bash", "bat", "cjs", "cmd", "cs", "exe", "go", "java", "js", "jsx", "kt", "lua", "mjs", "php", "pl", "ps1", "psm1", "py", "pyw", "rb", "rs", "sh", "ts", "tsx", "vbs", "zsh"];

/// "1 skill", "3 skills"
pub fn some(n: usize, one: &str) -> String {
    format!("{} {one}{}", commas(n), if n == 1 { "" } else { "s" })
}

fn runs(path: &str) -> bool {
    path.rsplit('/').next().and_then(|name| name.rsplit_once('.')).is_some_and(|(_, end)| PROGRAMS.contains(&end.to_lowercase().as_str()))
}

fn packed(look: &Look) -> Option<String> {
    let n = look.packed.len();
    (n > 0).then(|| format!("{}, packed", some(n, if look.packed.iter().all(|path| runs(path)) { "program" } else { "file" })))
}

fn comes_with(load: &Load, look: &Look) -> String {
    let count = |which: fn(&Kind) -> bool| look.parts.iter().filter(|p| which(&p.kind)).count();
    let parts = match load.what {
        What::Skill => vec![],
        What::Plugin => vec![
            (count(|k| matches!(k, Kind::Skill)), "skill"),
            (count(|k| matches!(k, Kind::Command)), "command"),
            (count(|k| matches!(k, Kind::Agent { .. })), "helper"),
            (count(|k| matches!(k, Kind::Server(_))), "server"),
        ],
    };
    let mut all: Vec<_> = parts.into_iter().filter(|(n, _)| *n > 0).map(|(n, one)| some(n, one)).collect();
    all.extend(packed(look));
    match () {
        _ if !all.is_empty() => all.join(", "),
        _ if load.files.iter().any(|f| names::stuff(&f.path, &f.bytes) == Stuff::Picture) => "Only text and pictures".into(),
        _ => "Only text".into(),
    }
}

/// How old a page is: "12 days old".
fn age(born: u64, now: u64) -> String {
    match now.saturating_sub(born) / 86_400 {
        0 => "from today".into(),
        days @ 1..60 => format!("{} old", some(days as usize, "day")),
        days @ 60..730 => format!("{} months old", days / 30),
        days => format!("{} years old", days / 365),
    }
}

/// What Luma knows of the maker, and whether that is worth a look.
fn maker(load: &Load, look: &Look, now: u64) -> (String, bool) {
    let page = if load.born > 0 { format!(" The page is {}.", age(load.born, now)) } else { String::new() };
    let known = match look.maker {
        Maker::Blocked => "This maker is named in reports about malware.".into(),
        _ if !load.own => "This is not the version its maker gives out now. Somebody else may have made it.".into(),
        Maker::Known => return (format!("{} · Known to Luma", load.from.repo), false),
        Maker::Community => return (format!("{} · written by the community", load.from.repo), false),
        Maker::Unknown => format!("Luma does not know this maker.{page}"),
    };
    (format!("{} · {known}", load.from.repo), true)
}

/// The rows "Comes with", "Needs", "From" and "License": the name, the words, and whether they are amber. "Needs" is there
/// only if there is something, and never amber, because it is no danger.
pub fn facts(load: &Load, look: &Look) -> Vec<(&'static str, String, bool)> {
    let mut all = vec![("Comes with", comes_with(load, look), false)];
    if !look.pc.is_empty() {
        let (sentences, names): (Vec<_>, Vec<_>) = look.pc.iter().map(String::as_str).partition(|p| p.ends_with('.'));
        let names = names.join(", ") + if names.is_empty() || sentences.is_empty() { "" } else { ". " };
        all.push(("Needs", names + &sentences.join(" "), false));
    }
    let (from, odd) = match load.via {
        Via::Pc => (format!("This PC, folder {}", folder(&load.from.path)), false),
        _ => maker(load, look, now()),
    };
    all.push(("From", from, odd));
    let (license, own) = match &load.license {
        License::Named(name) => (name.as_str(), false),
        License::Own(_) => ("Own terms", true),
        License::Missing => ("No license found. Its maker has not said what others may do with it.", false),
        License::Unchecked => ("Could not check", false),
    };
    all.push(("License", license.into(), own));
    all
}

/// Whether anything in it can be used in Luma: a skill, a command, a helper, or a server that works. Else why not. The
/// reader has no Add then, and what adds it refuses too.
pub fn usable(look: &Look) -> Result<(), String> {
    let good = look.parts.iter().any(|part| match &part.kind {
        Kind::Skill | Kind::Command | Kind::Agent { .. } => true,
        Kind::Server(server) => servers::ON && servers::barred(server).is_none(),
        Kind::Unused(_) => false,
    });
    let only = |which: fn(&Kind) -> bool| look.parts.iter().any(|p| which(&p.kind)) && look.parts.iter().all(|p| which(&p.kind));
    Err(match () {
        _ if good => return Ok(()),
        _ if !servers::ON && only(|k| matches!(k, Kind::Server(_))) => "It only brings servers, and Luma does not use those yet.",
        _ if only(|k| matches!(k, Kind::Server(server) if matches!(server.reach, super::Reach::Here { .. }))) => "It only brings servers that run on this PC, and Luma does not use those.",
        _ if only(|k| *k == Kind::Unused(BY_ITSELF)) => "Luma cannot use this one. It only brings programs that would run by themselves.",
        _ => "Luma cannot use this one. There is nothing in it that works in a chat.",
    }.into())
}

/// What a hook is called on the page.
pub const BY_ITSELF: &str = "a program that would run by itself";

/// A line on something odd, amber or red, with "Show where" if there is a place to show.
pub fn odd_line(odd: &Odd, show: impl Fn(&mut Luma, &mut Window, &mut Context<Luma>) + 'static, cx: &mut Context<Luma>) -> Div {
    let color = if odd.stop { BAD } else { WAIT };
    let id = SharedString::from(format!("where-{}-{}-{}", odd.file, odd.line, odd.words));
    let show = (!odd.file.is_empty()).then(|| button(id, "Show where").ghost().accessibility_label(format!("Show where: {}", odd.words)).on_click(cx.listener(move |this, _, window, cx| show(this, window, cx))));
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap_2()
        .child(dot(color).mt(px(9.)))
        .child(div().flex_1().min_w_0().flex().flex_wrap().items_center().gap_x_2().child(div().min_w_0().max_w_full().py(px(3.)).text_size(px(12.5)).text_color(rgb(color)).child(odd.words.clone())).children(show))
}

/// Whether it says that programs stay packed. That is not true any more once the person allowed them.
pub fn of_packed(odd: &Odd) -> bool {
    odd.words.contains(" packed until you allow ")
}

/// All that is odd about a thing, a line each, with the way to its place where a text stands. `allowed`: its programs may run.
pub fn odd_lines(load: &Load, look: &Look, allowed: bool, show: impl Fn(&mut Luma, &str, usize, &mut Context<Luma>) + Copy + 'static, cx: &mut Context<Luma>) -> Option<Div> {
    let one = |odd: &Odd| {
        let (file, line) = (odd.file.clone(), odd.line);
        let opens = load.file(&file).is_some_and(|f| f.text().is_some() || names::stuff(&f.path, &f.bytes) == Stuff::Picture);
        let odd = Odd { words: plain_line(&odd.words, 400), file: if opens { file.clone() } else { String::new() }, ..odd.clone() };
        odd_line(&odd, move |this, _, cx| show(this, &file, line, cx), cx)
    };
    let all: Vec<_> = look.odd.iter().filter(|odd| !allowed || !of_packed(odd)).map(one).collect();
    (!all.is_empty()).then(|| col().flex_none().gap_1().children(all))
}

#[cfg(test)]
mod tests {
    use super::{BY_ITSELF, age, facts, usable};
    use crate::market::{Kind, License, Look, Maker, Odd, Part, Reach, Server, Via, sample};

    fn of(name: &str) -> Vec<(&'static str, String, bool)> {
        facts(&sample::load(name), &sample::look(name))
    }

    #[test]
    fn the_facts_say_what_it_is() {
        assert_eq!(of("minutes"), [("Comes with", "Only text".to_string(), false), ("From", "sample-known/skills · Known to Luma".into(), false), ("License", "MIT".into(), false)]);
        assert_eq!(of("flow-chart")[..2], [("Comes with", "1 program, packed".to_string(), false), ("Needs", "Python".into(), false)]);
        let letter = of("letter");
        assert_eq!(letter[0].1, "3 programs, packed");
        assert_eq!(letter[letter.len() - 2..], [("From", "sample-new/letters · Luma does not know this maker. The page is 12 days old.".to_string(), true), ("License", "No license found. Its maker has not said what others may do with it.".into(), false)]);
        assert_eq!(of("writing-kit")[0].1, "2 skills, 1 command, 1 helper, 3 servers, 2 programs, packed");
    }

    #[test]
    fn who_made_it_is_said_plainly() {
        let (mut load, mut look) = (sample::load("minutes"), sample::look("minutes"));
        look.packed = vec!["form.docx".into(), "a.py".into()];
        look.pc = vec!["Python".into(), "Has commands of a Mac or Linux (brew). They do not work here.".into(), "Ruby".into()];
        load.license = License::Own("LICENSE".into());
        (load.own, look.maker) = (false, Maker::Unknown);
        assert_eq!(facts(&load, &look), [
            ("Comes with", "2 files, packed".to_string(), false),
            ("Needs", "Python, Ruby. Has commands of a Mac or Linux (brew). They do not work here.".into(), false),
            ("From", "sample-known/skills · This is not the version its maker gives out now. Somebody else may have made it.".into(), true),
            ("License", "Own terms".into(), true),
        ]);
        (load.via, load.from.repo, load.from.path) = (Via::Pc, String::new(), "D:\\work\\letters".into());
        assert_eq!(facts(&load, &look)[2], ("From", "This PC, folder letters".to_string(), false));
        let day = 86_400;
        assert_eq!([age(0, 1), age(0, day), age(0, 12 * day), age(0, 90 * day), age(0, 800 * day), age(9, 0)], ["from today", "1 day old", "12 days old", "3 months old", "2 years old", "from today"]);
    }

    #[test]
    fn what_nothing_can_use_is_not_added() {
        let part = |kind| Part { key: String::new(), kind, name: String::new(), line: String::new(), file: String::new(), needs: vec![], size: (0, 0), quiet: false, dropped: vec![] };
        let look = |kinds: Vec<Kind>| Look { parts: kinds.into_iter().map(part).collect(), ..Default::default() };
        let server = |wrong: Option<&str>| Kind::Server(Box::new(Server { id: "a".into(), reach: Reach::Web { url: "https://a.example/mcp".into(), headers: Default::default(), sse: false }, wants: vec![], wrong: wrong.map(String::from) }));
        assert!(["minutes", "flow-chart", "letter", "hidden", "writing-kit", "long"].iter().all(|name| usable(&sample::look(name)).is_ok()));
        assert_eq!(usable(&look(vec![Kind::Unused(BY_ITSELF)])).unwrap_err(), "Luma cannot use this one. It only brings programs that would run by themselves.");
        assert_eq!(usable(&look(vec![Kind::Unused("a language server"), Kind::Unused(BY_ITSELF)])).unwrap_err(), "Luma cannot use this one. There is nothing in it that works in a chat.");
        assert!(usable(&look(vec![])).is_err());
        let of_servers = usable(&look(vec![server(None), server(Some("Its address is missing."))]));
        assert_eq!(of_servers, if super::servers::ON { Ok(()) } else { Err("It only brings servers, and Luma does not use those yet.".into()) });
        assert!(usable(&look(vec![Kind::Agent { tools: vec![] }])).is_ok());
    }

    #[test]
    fn the_samples_have_what_they_are_for() {
        let odd = |name: &str| sample::look(name).odd.into_iter().map(|o: Odd| (o.stop, o.line > 0)).collect::<Vec<_>>();
        assert!(odd("minutes").is_empty() && odd("writing-kit").iter().all(|o| !o.0));
        assert_eq!((odd("letter").len(), odd("letter").iter().any(|o| o.0)), (6, false));
        assert_eq!(odd("hidden"), [(true, true)]);
    }
}
