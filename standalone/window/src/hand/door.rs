//! Talks to the plugin in IDA (`ida_hand.py`) by three small files for each IDA: `.hand`, which it holds as long as it runs
//! and which says what is open there, `.do` with what it shall do, and `.did` with what came of that.

use crate::goto::{Files, Here, read_of, same_file};
use crate::keep;
use futures::lock::Mutex;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FILES: Files = Files { held: "hand", others: &["do", "do.part", "did", "did.part"] };
/// An answer has the comments in it that stand in IDA.
const LONGEST: u64 = 32 << 20;
/// So long somebody may hold the file with a request that is out of date, so that it cannot be taken back.
const HELD: Duration = Duration::from_secs(1);
const PAUSE: Duration = Duration::from_millis(30);

/// How long IDA may take to begin, and then to answer.
struct Patience {
    take: Duration,
    answer: Duration,
}

const PATIENCE: Patience = Patience { take: Duration::from_secs(5), answer: Duration::from_secs(60) };

/// Why IDA did not do it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Not {
    /// It is not open any more. Nothing was done.
    Gone,
    /// It works on something, or shows a question. Nothing was done, and nothing will come of it later.
    Busy,
    /// Another database is open there. Nothing was done.
    Other,
    /// It took the request and did not answer, so some of it may be in IDA.
    Unknown,
    /// The request could not be written. Nothing was done.
    Unwritten,
}

impl Not {
    pub fn words(self) -> &'static str {
        match self {
            Not::Gone => "IDA was closed.",
            Not::Other => "Another database is open in that window now.",
            Not::Busy | Not::Unknown => "IDA does not answer now. It may be working, or showing a question. Go to IDA, answer the question or click into its window, then try again.",
            Not::Unwritten => "Luma cannot write into its folder ida-windows, so IDA does not hear of it. Look whether the disk is full.",
        }
    }
}

/// The databases that are open in an IDA with this plugin, the one that was used last first.
pub fn here(dir: &Path, before: &[Here]) -> Vec<Here> {
    read_of(dir, &FILES, before)
}

/// Whether what is open there now is still the same.
pub fn same(a: &Here, b: &Here) -> bool {
    (a.pid, &a.database, &a.sum, a.base) == (b.pid, &b.database, &b.sum, b.base)
}

/// Whether both are the same database, in whatever window it is open.
pub fn alike(a: &Here, b: &Here) -> bool {
    same_file(&a.database, &b.database) && (&a.sum, a.base) == (&b.sum, b.base)
}

/// What an ended Luma asked for must never be done.
pub fn forget(dir: &Path) {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path());
    for file in files.filter(|f| f.extension().is_some_and(|e| e == "do")) {
        let _ = std::fs::remove_file(file);
    }
}

/// Only one is asked at a time, whoever asks.
static ONE: Mutex<()> = Mutex::new(());

/// Has IDA `look` at places, `read` them, or `put` something there. `first` is the point that IDA's own Undo goes back to.
/// This waits, so it belongs in the background.
pub async fn ask(dir: PathBuf, to: Here, what: &'static str, first: bool, places: Vec<Value>) -> Result<Vec<Value>, Not> {
    let _one = ONE.lock().await;
    asked(&dir, &to, what, first, &places, &PATIENCE)
}

/// What changed in that window from one moment to another, with what stood there before. It comes in parts.
pub async fn past(dir: PathBuf, to: Here, from: u64, end: u64) -> Result<Value, Not> {
    let mut all: Option<Value> = None;
    loop {
        let skip = all.as_ref().and_then(|all| all["changes"].as_array()).map_or(0, Vec::len);
        let mut said = {
            let _one = ONE.lock().await;
            told(&dir, &to, json!({ "do": "past", "from": from, "to": end, "skip": skip }), &PATIENCE)?
        };
        let (more, Value::Array(new)) = (said["more"].as_u64().unwrap_or(0), said["changes"].take()) else { return Err(Not::Unknown) };
        let empty = new.is_empty();
        match all.as_mut().and_then(|all| all["changes"].as_array_mut()) {
            Some(old) => old.extend(new),
            None => {
                said["changes"] = Value::Array(new);
                all = Some(said);
            }
        }
        if more == 0 || empty {
            return all.ok_or(Not::Unknown);
        }
    }
}

fn asked(dir: &Path, to: &Here, what: &str, first: bool, places: &[Value], patience: &Patience) -> Result<Vec<Value>, Not> {
    match told(dir, to, json!({ "do": what, "first": first, "places": places }), patience)?["places"].take() {
        Value::Array(all) if all.len() == places.len() => Ok(all),
        _ => Err(Not::Unknown),
    }
}

/// Writes down what IDA shall do, and waits for what it says.
fn told(dir: &Path, to: &Here, mut ask: Value, patience: &Patience) -> Result<Value, Not> {
    let (number, file) = (uuid::Uuid::new_v4().simple().to_string(), |end: &str| dir.join(format!("{}.{end}", to.pid)));
    let (request, answer, held) = (file("do"), file("did"), file(FILES.held));
    // As long as IDA runs, nobody can remove this one.
    let ended = || std::fs::remove_file(&held).is_ok() || !held.exists();
    let until = (SystemTime::now() + patience.take).duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    // The addresses go as text, and all that tells which database this is about as the plugin gave it.
    (ask["n"], ask["until"], ask["sum"], ask["base"], ask["database"]) = (json!(number), json!(until), json!(to.sum), json!(format!("0x{:x}", to.base)), json!(to.database));
    if keep::write(&request, ask.to_string().as_bytes()).is_err() {
        return Err(if ended() { Not::Gone } else { Not::Unwritten });
    }
    let began = Instant::now();
    while request.exists() {
        if ended() && std::fs::remove_file(&request).is_ok() {
            return Err(Not::Gone);
        }
        // If it cannot be taken back, the plugin reads it at this moment. After that time it does nothing any more, only says so.
        if began.elapsed() >= patience.take && (std::fs::remove_file(&request).is_ok() || began.elapsed() >= patience.take + HELD) {
            return Err(Not::Busy);
        }
        std::thread::sleep(PAUSE);
    }
    let began = Instant::now();
    while began.elapsed() < patience.answer {
        // Asked before the answer is looked for, for IDA may give one and end then.
        let ended = ended();
        if let Some(told) = std::fs::read(&answer).ok().filter(|text| text.len() as u64 <= LONGEST).and_then(|text| serde_json::from_slice::<Value>(&text).ok()) {
            let _ = std::fs::remove_file(&answer);
            // One that nobody waited for any more.
            if told["n"] == *number {
                return match told["why"].as_str() {
                    Some("other") => Err(Not::Other),
                    Some("busy" | "late") => Err(Not::Busy),
                    _ => Ok(told),
                };
            }
        }
        if ended {
            break;
        }
        std::thread::sleep(PAUSE);
    }
    Err(Not::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::thread::JoinHandle;

    /// No program has this number.
    const PID: u32 = u32::MAX - 8;
    const SHORT: Patience = Patience { take: Duration::from_millis(300), answer: Duration::from_millis(300) };

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("luma-hand-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, end: &str) -> PathBuf {
            self.0.join(format!("{PID}.{end}"))
        }

        /// A file as Python opens it: others may read and write, but not remove it.
        fn held(&self) -> File {
            let state = json!({ "v": 1, "program": "game.exe", "database": "D:\\work\\game.exe.i64", "sum": "3f2a9c01b7de", "base": "0x140000000", "min": "0x140001000", "end": "0x140100000", "saved": 1234 });
            std::fs::write(self.file("hand"), format!("{state}      ")).unwrap();
            File::options().write(true).share_mode(3).open(self.file("hand")).unwrap()
        }

        /// Plays the plugin: takes the request and says this about it, one after the other.
        fn plugin(&self, says: Vec<Value>) -> JoinHandle<Value> {
            let (request, answer) = (self.file("do"), self.file("did"));
            std::thread::spawn(move || loop {
                if let Ok(text) = std::fs::read(&request) {
                    std::fs::remove_file(&request).unwrap();
                    let ask: Value = serde_json::from_slice(&text).unwrap();
                    for mut said in says {
                        if said["n"].is_null() {
                            said["n"] = ask["n"].clone();
                        }
                        keep::write(&answer, said.to_string().as_bytes()).unwrap();
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    return ask;
                }
                std::thread::sleep(Duration::from_millis(5));
            })
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn to() -> Here {
        Here { pid: PID, database: "D:\\work\\game.exe.i64".into(), sum: "3f2a9c01b7de".into(), base: 0x140000000, ..Default::default() }
    }

    fn said(says: Vec<Value>) -> (Result<Vec<Value>, Not>, Value) {
        let dir = Dir::new();
        let _held = dir.held();
        let ida = dir.plugin(says);
        let got = asked(&dir.0, &to(), "put", true, &[json!({ "ea": "0x140001000" })], &SHORT);
        (got, ida.join().unwrap())
    }

    #[test]
    fn it_is_taken_and_answered() {
        let (got, asked) = said(vec![json!({ "n": "older", "places": [["no", ""]] }), json!({ "places": [["done", "A"]] })]);
        assert_eq!(got, Ok(vec![json!(["done", "A"])]));
        assert_eq!([&asked["do"], &asked["sum"], &asked["base"], &asked["database"], &asked["first"]], [&json!("put"), &json!("3f2a9c01b7de"), &json!("0x140000000"), &json!("D:\\work\\game.exe.i64"), &json!(true)]);
        let left = asked["until"].as_u64().unwrap() as i128 - SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i128;
        assert!((-2000..=300).contains(&left), "{left}");
    }

    #[test]
    fn what_the_plugin_says_in_place_of_an_answer() {
        assert_eq!([said(vec![json!({ "why": "other" })]).0, said(vec![json!({ "why": "late" })]).0, said(vec![json!({ "why": "busy" })]).0], [Err(Not::Other), Err(Not::Busy), Err(Not::Busy)]);
        // Nothing, or too little, says nothing about what is in IDA.
        assert_eq!([said(vec![]).0, said(vec![json!({ "places": [] })]).0], [Err(Not::Unknown), Err(Not::Unknown)]);
    }

    #[test]
    fn the_past_is_asked_for_until_all_of_it_is_there() {
        let dir = Dir::new();
        let _held = dir.held();
        let says = |changes: Value, more: u64| vec![json!({ "since": 5, "lost": false, "more": more, "changes": changes })];
        let (root, first) = (dir.0.clone(), dir.plugin(says(json!([{ "at": "0x1" }, { "at": "0x2" }]), 1)));
        let asks = std::thread::spawn(move || futures::executor::block_on(past(root, to(), 10, 20)));
        assert_eq!((&first.join().unwrap()["from"], dir.plugin(says(json!([{ "at": "0x3" }]), 0)).join().unwrap()["skip"].as_u64()), (&json!(10), Some(2)));
        let all = asks.join().unwrap().unwrap();
        assert_eq!((all["since"].as_u64(), all["changes"].as_array().unwrap().len()), (Some(5), 3));
    }

    #[test]
    fn one_that_is_not_taken_is_taken_back() {
        let dir = Dir::new();
        let _held = dir.held();
        assert_eq!(asked(&dir.0, &to(), "look", false, &[], &SHORT), Err(Not::Busy));
        assert!(!dir.file("do").exists());
        // Something else has the name of the request.
        std::fs::create_dir(dir.file("do")).unwrap();
        assert_eq!(asked(&dir.0, &to(), "put", false, &[], &SHORT), Err(Not::Unwritten));
    }

    #[test]
    fn an_ida_that_was_closed_is_not_waited_for() {
        let (dir, long) = (Dir::new(), Patience { take: Duration::from_secs(9), answer: Duration::from_secs(9) });
        let began = Instant::now();
        // Nobody took it, so nothing was done.
        drop(dir.held());
        assert_eq!(asked(&dir.0, &to(), "put", false, &[], &long), Err(Not::Gone));
        assert!(!dir.file("do").exists());
        assert_eq!(asked(&dir.0.join("none"), &to(), "look", false, &[], &long), Err(Not::Gone));
        // This one was closed after it took the request.
        let held = dir.held();
        let ida = dir.plugin(vec![]);
        let closes = std::thread::spawn(move || (ida.join().unwrap(), drop(held)));
        assert_eq!(asked(&dir.0, &to(), "put", false, &[], &long), Err(Not::Unknown));
        assert!(began.elapsed() < Duration::from_secs(5));
        closes.join().unwrap();
    }

    #[test]
    fn what_is_held_open_lives_and_old_requests_go() {
        let dir = Dir::new();
        let held = dir.held();
        for name in ["12.hand", "12.do", "12.did", "13.do", "14.json"] {
            std::fs::write(dir.0.join(name), "{}").unwrap();
        }
        let all = crate::goto::alive(&dir.0, &FILES, &[]);
        assert_eq!((all.len(), all[0].pid, all[0].saved, all[0].end), (1, PID, 1234, 0x140100000));
        assert!(alike(&all[0], &Here { pid: 1, database: "d:/WORK/game.exe.idb".into(), ..to() }) && !alike(&all[0], &Here { base: 0, ..to() }));
        assert!(same(&all[0], &to()) && !same(&all[0], &Here { base: 0, ..to() }) && !same(&all[0], &Here { sum: String::new(), ..to() }));
        assert!(!dir.0.join("12.do").exists() && !dir.0.join("12.did").exists() && dir.0.join("14.json").exists());
        forget(&dir.0);
        assert!(!dir.0.join("13.do").exists() && dir.0.join("14.json").exists());
        drop(held);
        assert_eq!(crate::goto::alive(&dir.0, &FILES, &[]), []);
        assert!(!dir.file("hand").exists());
    }
}
