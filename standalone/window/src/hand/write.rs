//! Writes places into IDA, some at a time. They are written down before, and what came of each after. Whom it asks is given
//! to it, so that all of this can be tried without IDA.

use super::door::Not;
use crate::omp::plain;
use serde_json::{Value, json};
use std::cell::Cell;
use std::time::{Duration, Instant};

/// So many IDA writes at once, for it stands still meanwhile.
const WRITE: usize = 200;

pub const NO_HISTORY: &str = "Luma writes down first what it changes, and the history that keeps this is not running.";
/// See `REST` in `hand.mjs`.
pub const NOT_WRITTEN: &str = "It was not written.";

/// Why nothing was begun.
#[derive(Debug, PartialEq)]
pub enum Never {
    /// An agent holds a database.
    Held,
    Because(String),
}

/// How it ended, as far as this knows it without the history.
#[derive(Debug, Default, PartialEq)]
pub struct End {
    /// Why not all of it was done, or "".
    pub early: String,
    pub names: usize,
    pub comments: usize,
    /// Declarations and bytes.
    pub others: usize,
    /// So many nobody knows of: IDA took them and did not answer.
    pub open: usize,
    /// It did not come to so many.
    pub rest: usize,
}

/// What came of a place that IDA was told to write: its id, what to keep about it, and what is to be said.
fn mark(id: &Value, place: &Value, came: &Value) -> Value {
    let (what, now, kind) = (came[0].as_str().unwrap_or_default(), came[1].as_str().unwrap_or_default(), place["kind"].as_str().unwrap_or_default());
    let name = kind == "name";
    let shown = plain(now.strip_prefix("auto ").unwrap_or(now));
    let (state, why) = match what {
        "done" | "same" => ("done", String::new()),
        "changed" if name => ("done", format!("IDA made {shown} of it.")),
        "changed" => ("done", "IDA changed the text.".into()),
        "other" if name && !shown.is_empty() => ("no", format!("Something else stands there now: {shown}")),
        "other" => ("no", "Something else stands there now.".into()),
        // The words of the plugin, see `declare` there.
        _ if kind == "type" && now == "type" => ("no", "This declaration needs a type that is not in the database any more.".into()),
        _ if kind == "type" && now == "function" => ("no", "No function begins here any more.".into()),
        _ if kind == "type" => ("no", "IDA does not take this declaration.".into()),
        _ if kind == "bytes" => ("no", "IDA does not take these bytes.".into()),
        _ => ("no", format!("IDA does not take this {}.", if name { "name" } else { "comment" })),
    };
    json!([id, state, now, why])
}

/// What came of a place that nobody knew of, by what stands there now.
pub fn settled(place: &Value, now: &Value) -> Value {
    let (state, why) = match () {
        _ if *now == place["new"] => ("done", ""),
        _ if *now == place["was"] => ("no", NOT_WRITTEN),
        _ => ("no", "Something else stands there now."),
    };
    json!([place["id"], state, now.as_str().unwrap_or_default(), why])
}

/// Does it. `ask` is the history, and `put` IDA, which gets a point for its own Undo with the first part. A busy IDA is asked
/// again after `wait`, as long as `patience` lasts. A name that it does not take is tried once more at the end, for it may be
/// free then. `tell` hears how far it is, and whether IDA is busy.
pub async fn write(plan: Value, stop: &Cell<bool>, patience: Duration, ask: impl AsyncFn(Value) -> Result<Value, String>, put: impl AsyncFn(bool, Vec<Value>) -> Result<Vec<Value>, Not>, wait: impl AsyncFn(), tell: impl Fn(usize, bool)) -> Result<End, Never> {
    let places = plan["places"].clone();
    let planned = ask(plan).await.map_err(Never::Because)?;
    if planned["held"] == true {
        return Err(Never::Held);
    }
    // What has no id was left out.
    let ids = planned["ids"].as_array().into_iter().flatten();
    let mut all: Vec<_> = ids.zip(places.as_array().into_iter().flatten()).filter(|(id, _)| !id.is_null()).collect();
    let (once, mut at, mut end, mut over) = (all.len(), 0, End::default(), false);
    while at < all.len() && !over {
        let part = all[at..all.len().min(at + WRITE)].to_vec();
        let began = Instant::now();
        let came = loop {
            if stop.get() {
                break None;
            }
            let came = put(at == 0, part.iter().map(|(_, place)| (*place).clone()).collect()).await;
            if came != Err(Not::Busy) || began.elapsed() >= patience {
                break Some(came);
            }
            tell(at.min(once), true);
            wait().await;
        };
        over = !matches!(came, Some(Ok(_)));
        match came {
            None => end.early = "You stopped it.".into(),
            Some(Err(Not::Busy)) => end.early = "IDA did not go on for a minute.".into(),
            Some(Err(Not::Unknown)) => (at, end.open) = (at + part.len(), part.len()),
            Some(Err(why)) => end.early = why.words().into(),
            Some(Ok(came)) => {
                let (again, came): (Vec<_>, Vec<_>) = part.iter().zip(&came).enumerate().partition(|(i, ((_, place), came))| at + i < once && place["kind"] == "name" && came[0] == "no");
                at += part.len();
                all.extend(again.into_iter().map(|(_, (it, _))| *it));
                let marks: Vec<_> = came.iter().map(|(_, ((id, place), came))| mark(id, place, came)).collect();
                for ((_, ((_, place), _)), _) in came.iter().zip(&marks).filter(|(_, mark)| mark[1] == "done") {
                    *match place["kind"].as_str() {
                        Some("name") => &mut end.names,
                        Some("type" | "bytes") => &mut end.others,
                        _ => &mut end.comments,
                    } += 1;
                }
                // What cannot be written down cannot be put back, so nothing more goes in. These are looked at again later.
                if let Err(why) = ask(json!({ "op": "hand_done", "marks": marks })).await {
                    (end.early, over) = (format!("Luma could not write down what it did, so it stopped. {why}"), true);
                }
            }
        }
        tell(at.min(once), false);
    }
    end.rest = all.len() - at;
    let rest: Vec<_> = all[at..].iter().map(|(id, _)| json!([id, "no", "", NOT_WRITTEN])).collect();
    // This also lets the agents go on.
    let _ = ask(json!({ "op": "hand_done", "marks": rest, "end": true })).await;
    Ok(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;
    use std::cell::RefCell;

    /// What the history was asked, how often IDA was, and how it ended.
    struct Came {
        asked: Vec<Value>,
        puts: usize,
        end: Result<End, Never>,
    }

    /// Writes `n` names. IDA says to each part what is next in `says`, and then that it is done. `stop` is pressed before that
    /// part, and from the word with that number on the history has ended.
    fn wrote(n: usize, says: Vec<Not>, stop: usize, broken: usize) -> Came {
        wrote_in(Duration::from_secs(5), n, says, stop, broken)
    }

    fn wrote_in(patience: Duration, n: usize, says: Vec<Not>, stop: usize, broken: usize) -> Came {
        let places: Vec<_> = (0..n).map(|i| json!({ "kind": if i % 2 == 0 { "name" } else { "rfcmt" }, "ea": format!("0x{i:x}"), "was": "", "new": "A" })).collect();
        let (asked, puts, says, stopped) = (RefCell::new(vec![]), Cell::new(0), RefCell::new(says.into_iter()), Cell::new(stop == 0));
        let ask = async |it: Value| {
            asked.borrow_mut().push(it);
            if asked.borrow().len() > broken { Err("It ended.".into()) } else { Ok(json!({ "ids": (0..n).collect::<Vec<_>>() })) }
        };
        let put = async |first: bool, part: Vec<Value>| {
            assert_eq!(first, part[0]["ea"] == "0x0");
            puts.set(puts.get() + 1);
            stopped.set(puts.get() >= stop);
            says.borrow_mut().next().map_or_else(|| Ok(vec![json!(["done", "A"]); part.len()]), Err)
        };
        let end = block_on(write(json!({ "op": "hand_plan", "places": places }), &stopped, patience, ask, put, async || {}, |_, _| {}));
        Came { asked: asked.into_inner(), puts: puts.get(), end }
    }

    /// The states of the marks, one for each time the history was told.
    fn marks(came: &Came) -> Vec<(usize, usize, bool)> {
        let of = |ask: &Value, state: &str| ask["marks"].as_array().unwrap().iter().filter(|m| m[1] == state).count();
        came.asked[1..].iter().map(|a| (of(a, "done"), of(a, "no"), a["end"] == true)).collect()
    }

    fn end(early: &str, names: usize, comments: usize, open: usize, rest: usize) -> Result<End, Never> {
        Ok(End { early: early.into(), names, comments, open, rest, ..Default::default() })
    }

    const NEVER: usize = usize::MAX;

    #[test]
    fn all_of_it_goes_in_by_parts() {
        let came = wrote(500, vec![], NEVER, NEVER);
        assert_eq!((came.puts, marks(&came)), (3, vec![(200, 0, false), (200, 0, false), (100, 0, false), (0, 0, true)]));
        assert_eq!((&came.asked[0]["op"], came.end), (&json!("hand_plan"), end("", 250, 250, 0, 0)));
    }

    #[test]
    fn a_name_that_is_not_free_yet_is_tried_once_more() {
        let places = json!([{ "kind": "name", "ea": "0x1", "was": "B", "new": "A" }, { "kind": "cmt", "ea": "0x2", "was": "", "new": "x" }, { "kind": "name", "ea": "0x3", "was": "A", "new": "" }, { "kind": "bytes", "ea": "0x4", "was": "cc", "new": "90" }, { "kind": "name", "ea": "0x5", "was": "C", "new": "a b" }]);
        let (puts, asked) = (RefCell::new(vec![]), RefCell::new(vec![]));
        let put = async |_: bool, part: Vec<Value>| {
            let at: Vec<_> = part.iter().map(|p| p["ea"].as_str().unwrap().to_string()).collect();
            puts.borrow_mut().push(at.clone());
            Ok(at.iter().map(|ea| if ea == "0x5" || ea == "0x1" && puts.borrow().len() == 1 { json!(["no", "B"]) } else { json!(["done", "A"]) }).collect())
        };
        let ask = async |it: Value| {
            asked.borrow_mut().push(it);
            Ok(json!({ "ids": [1, 2, 3, 4, 5] }))
        };
        let came = block_on(write(json!({ "places": places }), &Cell::new(false), Duration::ZERO, ask, put, async || {}, |done, _| assert!(done <= 5)));
        assert_eq!((puts.into_inner(), came), (vec![["0x1", "0x2", "0x3", "0x4", "0x5"].map(String::from).to_vec(), vec!["0x1".into(), "0x5".into()]], Ok(End { names: 2, comments: 1, others: 1, ..Default::default() })));
        // The history hears of each only once, for its first word counts.
        assert_eq!(asked.borrow()[1..].iter().map(|a| a["marks"].as_array().unwrap().iter().map(|m| (m[0].as_u64().unwrap(), m[1] == "done")).collect::<Vec<_>>()).collect::<Vec<_>>(), [vec![(2, true), (3, true), (4, true)], vec![(1, true), (5, false)], vec![]]);
    }

    #[test]
    fn a_stop_leaves_the_rest_and_says_so() {
        // In the middle, before the first one, and while the last one is on its way: then nothing is left.
        let came = wrote(500, vec![], 1, NEVER);
        assert_eq!((marks(&came), came.end), (vec![(200, 0, false), (0, 300, true)], end("You stopped it.", 100, 100, 0, 300)));
        assert_eq!(wrote(500, vec![], 0, NEVER).end, end("You stopped it.", 0, 0, 0, 500));
        assert_eq!(wrote(300, vec![], 2, NEVER).end, end("", 150, 150, 0, 0));
    }

    #[test]
    fn a_busy_ida_is_asked_again_and_not_for_ever() {
        let came = wrote(100, vec![Not::Busy, Not::Busy], NEVER, NEVER);
        assert_eq!((came.puts, came.end), (3, end("", 50, 50, 0, 0)));
        let came = wrote_in(Duration::ZERO, 100, vec![Not::Busy], NEVER, NEVER);
        assert_eq!((came.puts, marks(&came), came.end), (1, vec![(0, 100, true)], end("IDA did not go on for a minute.", 0, 0, 0, 100)));
    }

    #[test]
    fn nothing_more_is_written_where_it_is_not_certain() {
        for why in [Not::Gone, Not::Other, Not::Unwritten] {
            let came = wrote(300, vec![why], NEVER, NEVER);
            assert_eq!((came.puts, marks(&came), came.end), (1, vec![(0, 300, true)], end(why.words(), 0, 0, 0, 300)));
        }
        // Some of the first part may be in, so nothing is said about it. The others are not.
        let came = wrote(300, vec![Not::Unknown], NEVER, NEVER);
        assert_eq!((came.puts, marks(&came), came.end), (1, vec![(0, 100, true)], end("", 0, 0, 200, 100)));
    }

    #[test]
    fn what_is_in_is_counted_also_when_the_history_ends() {
        let came = wrote(500, vec![], NEVER, 2);
        assert_eq!((came.puts, came.asked.last().unwrap()["end"] == true), (2, true));
        assert_eq!(came.end, end("Luma could not write down what it did, so it stopped. It ended.", 200, 200, 0, 100));
        // The last part, too.
        assert!(wrote(100, vec![], NEVER, 1).end.unwrap().early.starts_with("Luma could not write down"));
        // It was never begun.
        let came = wrote(100, vec![], NEVER, 0);
        assert_eq!((came.puts, came.end), (0, Err(Never::Because("It ended.".into()))));
    }

    #[test]
    fn what_ida_says_is_told_in_words() {
        let said = |kind: &str, came: Value| {
            let it = mark(&json!(7), &json!({ "kind": kind }), &came);
            (it[1].as_str().unwrap().to_string(), it[3].as_str().unwrap().to_string())
        };
        let is = |state: &str, why: &str| (state.to_string(), why.to_string());
        assert_eq!(said("name", json!(["done", "Update"])), is("done", ""));
        assert_eq!(said("name", json!(["same", "Update"])), is("done", ""));
        assert_eq!(said("name", json!(["changed", "Update_0"])), is("done", "IDA made Update_0 of it."));
        assert_eq!(said("name", json!(["other", "auto aHello"])), is("no", "Something else stands there now: aHello"));
        assert_eq!(said("rfcmt", json!(["other", "Mine."])), is("no", "Something else stands there now."));
        assert_eq!([said("name", json!(["no", ""])), said("cmt", json!(["no", "It broke"]))], [is("no", "IDA does not take this name."), is("no", "IDA does not take this comment.")]);
        assert_eq!([said("type", json!(["no", "type"])).1, said("type", json!(["no", "function"])).1, said("bytes", json!(["no", "cc"])).1], ["This declaration needs a type that is not in the database any more.", "No function begins here any more.", "IDA does not take these bytes."]);
        // An answer that makes no sense is no success.
        assert_eq!(said("name", Value::Null).0, "no");
    }

    #[test]
    fn what_nobody_knew_is_told_by_what_stands_there() {
        let place = json!({ "id": 3, "was": "", "new": "Update" });
        assert_eq!([settled(&place, &json!("Update")), settled(&place, &json!("")), settled(&place, &json!("Mine")), settled(&place, &Value::Null)].map(|m| m[1].as_str().unwrap().to_string()), ["done", "no", "no", "no"]);
        assert_eq!(settled(&place, &json!(""))[3], NOT_WRITTEN);
    }
}
