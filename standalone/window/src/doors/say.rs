//! What a second Luma does that was started with something to say: it tells the one that is open, or starts it first,
//! and gives its answer back. IDA, Explorer and `serve.mjs` all come by here.

use super::pipe::{self, Miss, no};
use crate::desk;
use crate::hub;
use serde_json::{Map, Value, json};
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::TOKEN_QUERY;
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS, GetCurrentProcess, OpenProcessToken, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, MB_ICONINFORMATION, MessageBoxW};

#[link(name = "userenv")]
unsafe extern "system" {
    fn CreateEnvironmentBlock(block: *mut *mut u16, token: HANDLE, inherit: i32) -> i32;
    fn DestroyEnvironmentBlock(block: *const u16) -> i32;
}

const LUMA: &str = "Luma.exe";
/// How long a Luma that is not open may take until it is ready.
const START: Duration = Duration::from_secs(30);

/// What was asked for on the command line.
#[derive(Debug, PartialEq)]
enum Wish {
    /// A request comes in as JSON, and the answer goes out that way.
    Talk,
    Say { ask: Value, wait: bool, json: bool },
}

/// Does what the command line says, and gives the code to end with. Without anything to say, Luma starts as always.
pub fn said() -> Option<i32> {
    let words: Vec<String> = std::env::args_os().skip(1).map(|w| w.to_string_lossy().into_owned()).collect();
    let here = std::env::current_dir().unwrap_or_default();
    let (ask, wait, json) = match read(&words, &here)? {
        Ok(Wish::Talk) => {
            let answer = serde_json::from_reader::<_, Value>(std::io::stdin().lock().take(pipe::LONGEST as u64 * 2)).ok().filter(Value::is_object).map_or_else(|| no("wrong", "This is not a request in JSON."), |ask| whole(&ask));
            print(&answer.to_string());
            return Some(code(&answer));
        }
        Ok(Wish::Say { ask, wait, json }) => (ask, wait, json),
        Err(why) => {
            complain(&why);
            return Some(2);
        }
    };
    let what = ask["do"].as_str().unwrap_or_default().to_string();
    let mut answer = match typed(ask) {
        Ok(ask) => {
            let answer = whole(&ask);
            // From Explorer there is nothing else that could say it, unless Luma is on screen and has said it.
            if ask["from"] == EXPLORER && answer["ok"] != true && answer["code"] != "person" {
                tell(answer["error"].as_str().unwrap_or_default());
            }
            answer
        }
        Err(why) => no("wrong", why),
    };
    if wait && answer["ok"] == true {
        answer = whole(&json!({ "do": "wait", "id": answer["id"] }));
    }
    if json {
        print(&answer.to_string());
    } else {
        show(&answer, matches!(&*what, "ask" | "swarm") && !wait);
    }
    Some(end(&what, &answer))
}

/// What it ends with, so that a script can go by it.
fn end(what: &str, answer: &Value) -> i32 {
    match what {
        // It did what it was told.
        "stop" if answer["ok"] == true => 0,
        "result" if answer["ok"] == true && answer["state"] == "working" => 5,
        _ => code(answer),
    }
}

pub const EXPLORER: &str = "Explorer";

/// Reads the command line. Nothing for a usual start.
fn read(words: &[String], here: &Path) -> Option<Result<Wish, String>> {
    let first = words.first()?.as_str();
    let what = match first {
        "say" => return Some(Ok(Wish::Talk)),
        "ask" | "swarm" | "open" | "wait" | "result" | "stop" | "routes" | "version" => first,
        // Something was dropped on Luma's icon.
        _ if Path::new(first).is_absolute() && Path::new(first).exists() => "open",
        _ if first.starts_with('-') => return None,
        _ => return Some(Err(format!("Luma does not know \"{first}\"."))),
    };
    let mut wish = wish(what, if what == first { &words[1..] } else { words }, here);
    if let (true, Ok(Wish::Say { ask, .. })) = (what != first, &mut wish) {
        ask["from"] = EXPLORER.into();
    }
    Some(wish)
}

fn wish(what: &str, words: &[String], here: &Path) -> Result<Wish, String> {
    // Explorer gives a drive as "C:\", where the last two signs together are one quotation mark.
    let full = |path: &str| std::path::absolute(here.join(path.replace('"', "\\"))).map(|p| p.display().to_string()).map_err(|_| format!("\"{path}\" is no path."));
    let (mut ask, mut texts, mut files) = (Map::from_iter([("do".to_string(), json!(what)), ("from".into(), json!("the command line"))]), vec![], vec![]);
    let (mut wait, mut json, mut plain) = (false, false, false);
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let starts = matches!(what, "ask" | "swarm");
        let mut value = || words.next().cloned().ok_or(format!("{word} needs something after it."));
        match word.as_str() {
            _ if plain || !word.starts_with("--") => texts.push(word.clone()),
            // What follows is text, also if it looks like more of these.
            "--" => plain = true,
            "--json" => json = true,
            "--wait" if starts => wait = true,
            "--folder" if starts => _ = ask.insert("folder".into(), full(&value()?)?.into()),
            "--file" if starts => files.push(full(&value()?)?),
            "--model" if what == "ask" => _ = ask.insert("model".into(), value()?.into()),
            "--access" if starts => _ = ask.insert("access".into(), value()?.into()),
            "--agents" if what == "swarm" => _ = ask.insert("agents".into(), value()?.parse::<u32>().map_err(|_| "--agents needs a number.")?.into()),
            "--text" if what == "open" => _ = ask.insert("text".into(), value()?.into()),
            "--from" if what == "open" => _ = ask.insert("from".into(), value()?.into()),
            _ => return Err(format!("\"{what}\" does not take {word}.")),
        }
    }
    match what {
        "ask" | "swarm" => {
            if texts.is_empty() {
                return Err(format!("Say what to do: {what} \"…\""));
            }
            ask.insert("text".into(), texts.join(" ").into());
            ask.entry("folder").or_insert(here.display().to_string().into());
        }
        "open" => files = texts.iter().map(|path| full(path)).collect::<Result<_, _>>()?,
        "wait" | "result" | "stop" => match &texts[..] {
            [id] => _ = ask.insert("id".into(), id.clone().into()),
            _ => return Err(format!("Say which one: {what} ID")),
        },
        _ if !texts.is_empty() => return Err(format!("\"{what}\" takes nothing more.")),
        _ => {}
    }
    if !files.is_empty() {
        ask.insert("files".into(), files.into());
    }
    Ok(Wish::Say { ask: ask.into(), wait, json })
}

/// Puts what is piped in where the text is "-".
fn typed(mut ask: Value) -> Result<Value, String> {
    if ask["text"] == "-" {
        let mut text = vec![];
        std::io::stdin().lock().take(pipe::LONGEST as u64 + 1).read_to_end(&mut text).map_err(|e| format!("What is piped in cannot be read: {e}"))?;
        // Windows PowerShell puts a mark in front that nobody sees.
        ask["text"] = String::from_utf8_lossy(&text).trim_start_matches('\u{FEFF}').trim().into();
    }
    Ok(ask)
}

/// Says it, and hears how it went. A wait ends here, so that Luma itself never has to.
fn whole(ask: &Value) -> Value {
    if ask["do"] != "version" && ["LUMA_MODE", "LUMA_WORKER"].iter().any(|mark| std::env::var_os(mark).is_some()) {
        return no("refused", super::OWN);
    }
    if ask["do"] != "wait" {
        return tell_luma(ask);
    }
    let until = ask["for"].as_u64().map(|seconds| Instant::now() + Duration::from_secs(seconds));
    let look = json!({ "do": "result", "id": ask["id"], "from": ask["from"] });
    loop {
        let answer = tell_luma(&look);
        if answer["ok"] != true || answer["state"] != "working" || until.is_some_and(|until| Instant::now() >= until) {
            return answer;
        }
        std::thread::sleep(Duration::from_millis(700));
    }
}

/// One request to the Luma of this home. It is started if it is not open and the request has a use for it.
fn tell_luma(ask: &Value) -> Value {
    let Some(name) = pipe::name(&hub::home()) else { return no("failed", "Windows cannot make the name by which Luma is found.") };
    let starts = matches!(ask["do"].as_str(), Some("ask" | "swarm" | "open" | "routes"));
    let (until, mut started) = (Instant::now() + START, false);
    loop {
        let answer = pipe::reach(&name, LUMA).and_then(|(pipe, process)| {
            if ask["do"] == "open" {
                // Windows lets only the program in front bring another one there.
                // SAFETY: a plain call.
                unsafe { AllowSetForegroundWindow(process) };
            }
            pipe::say(&pipe, ask)
        });
        match answer {
            // It is open, but does not know its models yet.
            Ok(answer) if answer["code"] == "soon" && Instant::now() < until => {}
            Ok(answer) => return answer,
            Err(Miss::Broken(why)) => return no("failed", why),
            Err(Miss::Nobody) if !starts => return no("failed", "Luma is not open."),
            Err(Miss::Nobody) if !started => {
                if let Err(error) = start() {
                    return no("failed", format!("Luma could not start: {error}"));
                }
                started = true;
            }
            Err(Miss::Nobody) if Instant::now() < until => {}
            Err(Miss::Nobody) => return no("failed", "Luma did not answer within 30 seconds. If it is open, quit it and start it again."),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Starts Luma next to the clock, as Windows does.
fn start() -> std::io::Result<()> {
    let fresh = Surroundings::fresh().filter(|fresh| usual(&fresh.all(), |name| std::env::var(name).ok()));
    launch(&std::env::current_exe()?, desk::QUIET, &hub::home(), fresh.as_ref())
}

/// Starts the new version of Luma, with its window in front.
pub fn renewed(own: &Path) -> std::io::Result<()> {
    launch(own, "", &hub::home(), None)
}

/// Starts a program on its own: it does not end with this one, and holds nothing of it.
fn launch(own: &Path, words: &str, folder: &Path, fresh: Option<&Surroundings>) -> std::io::Result<()> {
    let (program, folder) = (wide(&own.display().to_string()), wide(&folder.display().to_string()));
    let how = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let begin = |more: u32| {
        let (mut line, mut made) = (wide(&format!("\"{}\" {words}", own.display())), PROCESS_INFORMATION::default());
        let around = fresh.map_or(std::ptr::null(), |f| f.0);
        // SAFETY: all texts end with a zero and outlive the call, and both handles are given back.
        unsafe {
            if CreateProcessW(program.as_ptr(), line.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, DETACHED_PROCESS | CREATE_UNICODE_ENVIRONMENT | more, around.cast(), folder.as_ptr(), &how, &mut made) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            CloseHandle(made.hThread);
            CloseHandle(made.hProcess);
        }
        Ok(())
    };
    // Some programs do not let what they start get away from them. Then Luma ends when they do.
    begin(CREATE_BREAKAWAY_FROM_JOB).or_else(|_| begin(0))
}

/// The variables that Windows gives a program somebody starts by hand. Those of the program that called may hold keys for
/// itself, by which OMP would find accounts that cost money and that the person never gave to Luma.
struct Surroundings(*mut u16);

impl Drop for Surroundings {
    fn drop(&mut self) {
        // SAFETY: Windows made it, and it is given back once.
        unsafe { DestroyEnvironmentBlock(self.0) };
    }
}

impl Surroundings {
    fn fresh() -> Option<Self> {
        let (mut token, mut block) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: the block is taken over by the caller, and the token given back.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return None;
            }
            let made = CreateEnvironmentBlock(&mut block, token, 0) != 0;
            CloseHandle(token);
            made.then_some(Self(block))
        }
    }

    fn all(&self) -> Vec<String> {
        let (mut all, mut at) = (vec![], self.0);
        // SAFETY: the texts stand one after the other, each with a zero, and an empty one is the last.
        unsafe {
            while *at != 0 {
                let length = (0..).take_while(|i| *at.add(*i) != 0).count();
                all.push(String::from_utf16_lossy(std::slice::from_raw_parts(at, length)));
                at = at.add(length + 1);
            }
        }
        all
    }
}

/// Whether this program's own variables name the person's usual home. If somebody chose another one, Luma has to get them as they are.
fn usual(fresh: &[String], own: impl Fn(&str) -> Option<String>) -> bool {
    let home = fresh.iter().find_map(|line| line.split_once('=').filter(|(name, _)| name.eq_ignore_ascii_case("USERPROFILE"))).map(|(_, home)| home);
    own("LUMA_WINDOW_HOME").is_none() && home.is_some() && own("USERPROFILE").as_deref().zip(home).is_some_and(|(own, home)| own.eq_ignore_ascii_case(home))
}

fn print(text: &str) {
    // Whoever reads it may be gone.
    let _ = writeln!(std::io::stdout(), "{text}");
}

fn complain(text: &str) {
    // In one piece, because it is written as it comes.
    let _ = std::io::stderr().write_all(format!("{text}\n").as_bytes());
}

/// Says why Luma cannot start: to a person in a box, and to a script, which a box would hold up, as an error.
pub fn cannot(why: &str) {
    let words: Vec<String> = std::env::args_os().skip(1).map(|w| w.to_string_lossy().into_owned()).collect();
    if by_hand(&words) { tell(why) } else { complain(why) }
}

/// Whether the person started it, or Windows for them. A path is a file that was dropped on the icon.
fn by_hand(words: &[String]) -> bool {
    words.iter().all(|w| w == desk::QUIET || Path::new(w).is_absolute())
}

pub fn tell(text: &str) {
    let (text, title) = (wide(text), wide("Luma"));
    // SAFETY: both texts end with a zero.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONINFORMATION) };
}

/// The code to end with.
fn code(answer: &Value) -> i32 {
    match (answer["ok"] == true, answer["code"].as_str(), answer["state"].as_str()) {
        (false, Some("wrong"), _) => 2,
        (false, Some("person"), _) | (true, _, Some("asks")) => 3,
        (false, Some("refused"), _) | (true, _, Some("refused")) => 4,
        (false, ..) | (true, _, Some("failed" | "stopped")) => 1,
        _ => 0,
    }
}

/// An answer for people. What programs may go on with is all that goes to the usual output: the answer, or the ID of what just `began`.
fn show(answer: &Value, began: bool) {
    let text = |key: &str| answer[key].as_str().unwrap_or_default();
    if answer["ok"] != true {
        return complain(text("error"));
    }
    if let Some(models) = answer["models"].as_array() {
        for m in models {
            print(&format!("{}{}", m["id"].as_str().unwrap_or_default(), if m["paid"] == true { " (API key)" } else { "" }));
        }
        for r in answer["routes"].as_array().into_iter().flatten() {
            print(&format!("{}: {}", r["name"].as_str().unwrap_or_default(), r["model"].as_str().unwrap_or("no model")));
        }
        return;
    }
    if !text("version").is_empty() {
        return print(text("version"));
    }
    if began {
        return print(text("id"));
    }
    if !text("answer").is_empty() {
        print(text("answer").trim_end());
    }
    match text("state") {
        "working" => complain("It is at work."),
        "asks" => complain("It needs your answer. Open it in Luma."),
        "refused" if !text("error").is_empty() => complain(&format!("The model refused: {}", text("error"))),
        "refused" => complain("The model refused."),
        "done" if answer["partly"] == true => complain("The model may have refused a part of it."),
        "stopped" => complain("It was stopped."),
        "failed" => complain(if text("error").is_empty() { "It failed." } else { text("error") }),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(words: &[&str]) -> Option<Result<Wish, String>> {
        read(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>(), Path::new("C:\\work"))
    }

    fn said(words: &[&str]) -> (Value, bool, bool) {
        match line(words) {
            Some(Ok(Wish::Say { ask, wait, json })) => (ask, wait, json),
            other => panic!("{words:?}: {other:?}"),
        }
    }

    #[test]
    fn the_command_line_is_read() {
        let from = "the command line";
        let (ask, wait, json) = said(&["ask", "What is this?", "--file", "a.rs", "--folder", "..\\other", "--model", "m/x", "--access", "ask", "--wait", "--file", "D:\\b.txt"]);
        assert_eq!(ask, json!({ "do": "ask", "from": from, "text": "What is this?", "folder": "C:\\other", "model": "m/x", "access": "ask", "files": ["C:\\work\\a.rs", "D:\\b.txt"] }));
        assert!(wait && !json);
        assert_eq!(said(&["ask", "fix", "the", "test"]).0, json!({ "do": "ask", "from": from, "text": "fix the test", "folder": "C:\\work" }));
        assert_eq!(said(&["ask", "--json", "--", "--wait", "for", "it"]), (json!({ "do": "ask", "from": from, "text": "--wait for it", "folder": "C:\\work" }), false, true));
        assert_eq!(said(&["swarm", "look", "--agents", "8"]).0["agents"], 8);
        assert_eq!(said(&["open", "a.rs", "b c.rs", "--text", "hello"]).0, json!({ "do": "open", "from": from, "text": "hello", "files": ["C:\\work\\a.rs", "C:\\work\\b c.rs"] }));
        assert_eq!(said(&["open", "--from", "Explorer", "C:\\a"]).0["from"], EXPLORER);
        assert_eq!(said(&["open", "--", "D:\""]).0["files"], json!(["D:\\"]));
        assert_eq!(said(&["stop", "abc"]).0, json!({ "do": "stop", "from": from, "id": "abc" }));
        assert_eq!(said(&["routes"]).0["do"], "routes");
        assert_eq!(line(&["say"]), Some(Ok(Wish::Talk)));
    }

    #[test]
    fn a_box_is_only_for_a_person() {
        let by_hand = |words: &[&str]| super::by_hand(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
        assert!(by_hand(&[]) && by_hand(&[desk::QUIET]) && by_hand(&["C:\\work\\a.txt", "C:\\work\\b.txt"]));
        assert!(!by_hand(&["ask", "What is this?"]) && !by_hand(&["open", "C:\\work\\a.txt"]) && !by_hand(&["say"]));
    }

    #[test]
    fn a_usual_start_says_nothing() {
        assert!(line(&[]).is_none() && line(&[desk::QUIET]).is_none());
        let own = std::env::current_exe().unwrap().display().to_string();
        assert_eq!(said(&[&own]).0["files"], json!([own]));
        // Nobody sees a command line there, so what goes wrong is said in a box.
        assert_eq!([said(&[&own]).0["from"].clone(), said(&["open", &own]).0["from"].clone()], [EXPLORER, "the command line"]);
    }

    #[test]
    fn a_script_can_go_by_what_it_ends_with() {
        let working = json!({ "ok": true, "state": "working" });
        assert_eq!(["ask", "swarm", "result", "stop"].map(|what| end(what, &working)), [0, 0, 5, 0]);
        assert_eq!(["result", "stop"].map(|what| end(what, &json!({ "ok": true, "state": "done" }))), [0, 0]);
        assert_eq!(["result", "stop"].map(|what| end(what, &json!({ "ok": true, "state": "stopped" }))), [1, 0]);
        assert_eq!(["result", "stop"].map(|what| end(what, &no("wrong", "Gone."))), [2, 2]);
    }

    #[test]
    fn a_wrong_call_says_what_is_wrong() {
        for (words, why) in [
            (&["sing"][..], "does not know"),
            (&["ask"], "Say what to do"),
            (&["ask", "x", "--model"], "needs something after it"),
            (&["ask", "x", "--agents", "4"], "does not take --agents"),
            (&["swarm", "x", "--agents", "many"], "needs a number"),
            (&["wait"], "Say which one"),
            (&["stop", "a", "b"], "Say which one"),
            (&["routes", "x"], "takes nothing more"),
            (&["result", "a", "--wait"], "does not take --wait"),
        ] {
            assert!(matches!(line(words), Some(Err(said)) if said.contains(why)), "{words:?}");
        }
    }

    #[test]
    fn the_code_says_how_it_went() {
        let ended = |state: &str| code(&json!({ "ok": true, "state": state }));
        assert_eq!(["done", "working", "failed", "stopped", "asks", "refused"].map(ended), [0, 0, 1, 1, 3, 4]);
        assert_eq!(["wrong", "person", "refused", "failed", "soon"].map(|c| code(&no(c, ""))), [2, 3, 4, 1, 1]);
        assert_eq!(code(&json!({ "ok": true, "version": "1" })), 0);
    }

    #[test]
    fn luma_gets_the_usual_variables_only_for_the_usual_home() {
        let fresh = ["Path=x".to_string(), "UserProfile=C:\\People\\x".into()];
        let own = |profile: &'static str, home: Option<&'static str>| move |name: &str| match name {
            "USERPROFILE" => Some(profile.to_string()),
            "LUMA_WINDOW_HOME" => home.map(Into::into),
            _ => None,
        };
        assert!(usual(&fresh, own("c:\\people\\X", None)));
        assert!(!usual(&fresh, own("D:\\test", None)) && !usual(&fresh, own("C:\\People\\x", Some("D:\\test"))) && !usual(&[], own("C:\\People\\x", None)));
        assert!(Surroundings::fresh().is_some_and(|f| f.all().iter().any(|line| line.to_lowercase().starts_with("userprofile="))));
    }

    #[test]
    fn what_it_starts_does_not_get_the_callers_variables() {
        // Cargo gives this one to the tests.
        assert!(std::env::var("CARGO_MANIFEST_DIR").is_ok());
        let told = std::env::temp_dir().join(format!("luma-{}.txt", uuid::Uuid::new_v4()));
        let cmd = Path::new(&std::env::var("ComSpec").unwrap()).to_path_buf();
        launch(&cmd, &format!("/d /c \"set > \"{0}.part\" & move \"{0}.part\" \"{0}\"\"", told.display()), &std::env::temp_dir(), Surroundings::fresh().as_ref()).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while !told.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(30));
        }
        let all = std::fs::read_to_string(&told).unwrap().to_lowercase();
        std::fs::remove_file(&told).unwrap();
        assert!(all.contains("userprofile=") && !all.contains("cargo_manifest_dir="));
    }
}
