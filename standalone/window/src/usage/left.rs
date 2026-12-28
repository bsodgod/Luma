//! What is left of a plan, for wherever a model is picked, and which limits the person has to hear of.

use super::{WARN, percent};
use crate::hub::{HERE, Quota, Snapshot, by_use};
use crate::look::*;
use crate::swarm;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// An older number has its age beside it.
const FRESH: u64 = 15 * 60;
/// From this much used on it stands beside the model of a chat, and from this much on there is a notice.
const SHOWN: u32 = 75;
const NEAR: u32 = 85;
/// How long a limit is not told again that does not say when it starts over.
const WEEK: u64 = 7 * 86_400;
/// What is bought on top of a plan. None of these says how much of the plan is left.
const EXTRA: [&str; 9] = ["extra usage", "on-demand", "spend cap", "overage", "balance", "prepaid", "add-on", "bonus", "flex credits"];
/// Words that stand in brackets behind a limit without being the name of a model: "Requests (rolling 5h)".
const NO_MODEL: [&str; 7] = ["rolling", "daily", "weekly", "monthly", "cap", "ceiling", "credit"];
const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The time, in seconds since 1970 and as the clock here shows it.
#[derive(Clone, Copy)]
pub struct Now {
    pub(super) seconds: u64,
    pub(super) here: [u16; 6],
}

impl Now {
    pub fn get() -> Self {
        // SAFETY: it only fills in the time it gives back.
        let t = unsafe {
            let mut t = std::mem::zeroed();
            GetLocalTime(&mut t);
            t
        };
        Self { seconds: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()), here: [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond] }
    }
}

/// The tightest limit of a plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    pub pct: u32,
    /// Which limit it is, such as "7 days".
    pub window: String,
    /// "back at 15:45", or nothing if that is not known.
    back: String,
    /// How long ago that was so, if not just now.
    age: String,
}

impl Left {
    /// "38% left", with when it was so if that is a while ago.
    pub fn short(&self) -> String {
        let left = if self.pct == 0 { "Used up".into() } else { format!("{}% left", self.pct) };
        if self.age.is_empty() { left } else { format!("{left} {}", self.age) }
    }

    /// The same with when it starts over: "38% left, back at 15:45".
    pub fn text(&self) -> String {
        // Nothing is gone yet that could come back.
        if self.back.is_empty() || self.pct == 100 { self.short() } else { format!("{}, {}", self.short(), self.back) }
    }

    pub fn color(&self) -> u32 {
        match self.pct {
            0..10 => BAD,
            10..25 => WARN,
            _ => DIM,
        }
    }

    /// It is nearly used up, so it stands where the model does.
    pub fn is_low(&self) -> bool {
        self.pct <= 100 - SHOWN
    }
}

/// The days since 1970.
fn day([year, month, day, ..]: [u16; 6]) -> u64 {
    swarm::moment(&format!("{year:04}-{month:02}-{day:02}T00:00:00Z")).unwrap_or_default() / 86_400
}

/// When something is back, by the clock here: "back at 15:45", "back on Monday".
fn back(at: [u16; 6], now: [u16; 6]) -> String {
    let [_, month, date, hour, minute, _] = at;
    match day(at).saturating_sub(day(now)) {
        0 => format!("back at {hour:02}:{minute:02}"),
        1 => format!("back tomorrow at {hour:02}:{minute:02}"),
        // 1970 began on a Thursday.
        2..=6 => format!("back on {}", WEEKDAYS[(day(at) as usize + 3) % 7]),
        _ => format!("back on {} {date}", MONTHS[(month as usize).clamp(1, 12) - 1]),
    }
}

/// It started over since it was read, so what it says is no longer so.
pub(super) fn is_over(q: &Quota, now: Now) -> bool {
    until(q, now) == Some(0)
}

/// In how many seconds it starts over.
pub(super) fn until(q: &Quota, now: Now) -> Option<u64> {
    q.resets_at.as_deref().and_then(swarm::moment).map(|at| at.saturating_sub(now.seconds))
}

/// When it was read, in seconds since 1970, if that is a while ago.
fn read_at(q: &Quota, now: Now) -> Option<u64> {
    q.recorded_at.as_deref().and_then(swarm::moment).filter(|at| now.seconds.saturating_sub(*at) > FRESH)
}

/// "as of 3h ago", or nothing for a number that is new.
pub fn age(q: &Quota) -> String {
    read_at(q, Now::get()).map(|at| format!("as of {}", crate::history::ago(at * 1000))).unwrap_or_default()
}

fn plain(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether a limit counts for a model, or without one for the whole plan. "Claude 7 Day (Opus)" is only about Opus.
pub fn is_about(q: &Quota, model: Option<&str>) -> bool {
    let label = q.label.to_lowercase();
    let window = q.window_label.as_deref().unwrap_or_default().to_lowercase();
    if EXTRA.iter().any(|word| label.contains(word) || window.contains(word)) || label.starts_with("model ") {
        return false;
    }
    let brackets = label.strip_suffix(')').and_then(|l| l.rsplit_once('(')).map(|(_, name)| name);
    let only = brackets.filter(|name| !name.split(' ').any(|word| NO_MODEL.contains(&word))).map(plain).filter(|name| !name.is_empty());
    only.is_none_or(|name| model.is_some_and(|model| plain(model).contains(&name)))
}

/// The limit of the whole plan that this one of a model belongs to, and the model's name: "Claude 7 Day" and "Fable" for
/// "Claude 7 Day (Fable)". Nothing if it stands for itself.
pub fn part_of<'a>(quotas: &'a [Quota], q: &'a Quota) -> Option<(&'a Quota, &'a str)> {
    let (whole, model) = q.label.strip_suffix(')')?.rsplit_once(" (")?;
    let mut all = quotas.iter().filter(|o| o.provider == q.provider && o.email == q.email && !is_about(q, None));
    all.find(|o| o.label == whole).map(|o| (o, model))
}

/// What is left of the tightest of these limits.
fn tightest<'a>(quotas: impl Iterator<Item = &'a Quota>, now: Now) -> Option<Left> {
    // Of two that are as full, the one that lasts longer decides.
    let q = quotas.filter(|q| !is_over(q, now)).max_by(|a, b| percent(a.used_pct).cmp(&percent(b.used_pct)).then_with(|| a.resets_at.cmp(&b.resets_at)))?;
    Some(Left {
        pct: 100 - percent(q.used_pct),
        window: q.window_label.clone().filter(|w| !w.is_empty()).unwrap_or_else(|| q.label.clone()),
        back: q.resets_at.as_deref().and_then(swarm::here).map(|at| back(at, now.here)).unwrap_or_default(),
        age: read_at(q, now).map(|at| crate::history::ago(at * 1000)).unwrap_or_default(),
    })
}

/// The limits of one provider by account. Only the email tells the accounts apart, so without two of them there is one.
fn accounts<'a>(quotas: impl Iterator<Item = &'a Quota>) -> Vec<Vec<&'a Quota>> {
    let all: Vec<_> = quotas.collect();
    let mut emails: Vec<_> = all.iter().map(|q| q.email.as_deref()).collect();
    emails.sort();
    emails.dedup();
    if emails.iter().flatten().count() < 2 {
        return vec![all];
    }
    emails.into_iter().map(|email| all.iter().copied().filter(|q| q.email.as_deref() == email).collect()).collect()
}

/// The limits of the account that has the most left. OMP goes on with it when another one is used up.
pub fn roomiest<'a>(quotas: impl Iterator<Item = &'a Quota>) -> Vec<&'a Quota> {
    let most = |all: &Vec<&Quota>| all.iter().map(|q| q.used_pct).fold(0., f32::max);
    accounts(quotas).into_iter().min_by(|a, b| most(a).total_cmp(&most(b))).unwrap_or_default()
}

/// What is left of the account that has the most. One whose limits started over since is not known, but it is not used up.
fn most_left<'a>(quotas: impl Iterator<Item = &'a Quota>, now: Now) -> Option<Left> {
    accounts(quotas).into_iter().map(|all| tightest(all.into_iter(), now)).max_by_key(|left| left.as_ref().map_or((0, true), |l| (l.pct, false))).flatten()
}

/// Which account of its provider a limit is of, from 1 on. Nothing if there is only one. A phone and a notice get this
/// number, for the email is nobody else's business.
pub fn account(quotas: &[Quota], q: &Quota) -> Option<usize> {
    let mut emails: Vec<_> = quotas.iter().filter(|o| o.provider == q.provider).filter_map(|o| o.email.as_deref()).collect();
    emails.sort();
    emails.dedup();
    emails.iter().position(|email| q.email.as_deref() == Some(*email)).filter(|_| emails.len() > 1).map(|at| at + 1)
}

impl Snapshot {
    /// What is left of this provider's plan. Nothing means that it is not known.
    pub fn left(&self, provider: &str) -> Option<Left> {
        most_left(self.omp.quotas.iter().filter(|q| q.provider == provider && is_about(q, None)), Now::get())
    }

    /// The same for one model, as "provider/model": some plans have a limit of its own for it.
    pub fn left_for(&self, model: &str) -> Option<Left> {
        let (provider, id) = model.split_once('/')?;
        most_left(self.omp.quotas.iter().filter(|q| q.provider == provider && is_about(q, Some(id))), Now::get())
    }

    /// How an account is paid: "in your plan", "API key" if it may cost money each time, or nothing if it runs on this PC
    /// or is not there.
    pub fn paid(&self, provider: &str) -> &'static str {
        match self.signed_in(provider) {
            _ if by_use(provider) => "API key",
            _ if HERE.contains(&provider) => "",
            Some(_) if self.may_cost(provider) => "API key",
            Some(f) if f.account_count > 0 => "in your plan",
            _ => "",
        }
    }
}

/// What is left of a model's or an account's plan, as small words for the end of a line. It says so if it is not known.
pub fn sign(left: Option<&Left>, paid: &'static str) -> Div {
    let small = small().flex_none().whitespace_nowrap();
    match left {
        Some(left) => small.text_color(rgb(left.color())).child(left.text()),
        None => small.child(if paid == "API key" { paid } else { "limits not known" }),
    }
}

/// The limits that are nearly used up and were not told yet. `told` has each that was, with when it starts over.
pub fn due<'a>(quotas: &'a [Quota], told: &mut BTreeMap<String, u64>, now: Now) -> Vec<&'a Quota> {
    told.retain(|_, until| *until > now.seconds);
    // Credit that was never bought looks used up too.
    let counts = |q: &&Quota| !q.label.starts_with("Model ") && !q.label.to_lowercase().contains("prepaid");
    let near = quotas.iter().filter(|q| percent(q.used_pct) >= NEAR && !is_over(q, now)).filter(counts);
    near.filter(|q| {
        let which = account(quotas, q).map(|n| format!(" ({n})")).unwrap_or_default();
        let (name, until) = (format!("{}{which} {}", q.provider, q.label), q.resets_at.as_deref().and_then(swarm::moment));
        let new = !told.contains_key(&name);
        // The time a service gives moves by some seconds, so the last one counts.
        if new || until.is_some() {
            told.insert(name, until.unwrap_or(now.seconds + WEEK));
        }
        new
    })
    .collect()
}

/// The words of the notice about them, its title first. `name` says whose a limit is, for many are only called "5 hours".
pub fn words(due: &[&Quota], name: impl Fn(&Quota) -> String, now: Now) -> (String, String) {
    let mut names: Vec<_> = due.iter().map(|q| name(q)).collect();
    names.sort();
    names.dedup();
    let line = |q: &&Quota| {
        let whose = if names.len() > 1 { format!("{}, ", name(q)) } else { String::new() };
        let limit = if q.label.is_empty() { "limit" } else { &q.label };
        Some(format!("{whose}{limit}: {}.", tightest([*q].into_iter(), now)?.text()))
    };
    let lines: Vec<_> = due.iter().filter_map(line).collect();
    let gone = if due.iter().all(|q| percent(q.used_pct) == 100) { "used up" } else { "nearly used up" };
    let title = if due.len() == 1 { format!("A limit of {} is {gone}", names[0]) } else { format!("Limits of {} are {gone}", names.join(" and ")) };
    (title, lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::{Left, Now, account, back, due, is_about, most_left, part_of, roomiest, tightest, words};
    use crate::hub::{Quota, Snapshot};
    use crate::look::{BAD, DIM};
    use serde_json::{Value, from_value, json};
    use std::collections::BTreeMap;

    /// 14:30 on Friday, December 25, 2026, on a clock that shows UTC.
    const NOW: Now = Now { seconds: 1_798_209_000, here: [2026, 12, 25, 14, 30, 0] };

    fn limit(label: &str, used: f32, resets: &str) -> Value {
        json!({ "provider": "anthropic", "label": label, "windowLabel": "", "usedPct": used, "resetsAt": resets })
    }

    fn all(limits: Vec<Value>) -> Vec<Quota> {
        from_value(limits.into()).unwrap()
    }

    fn left(quotas: &[Quota], model: Option<&str>) -> Option<Left> {
        tightest(quotas.iter().filter(|q| is_about(q, model)), NOW)
    }

    #[test]
    fn the_tightest_limit_counts() {
        let day = "2026-12-25T18:00:00.000Z";
        let quotas = all(vec![limit("Claude 5 Hour", 12., day), limit("Claude 7 Day", 62., "2026-12-28T09:00:00.000Z"), limit("Claude 7 Day (Fable)", 97., day), limit("Claude Extra Usage", 100., day), limit("Flex Credits", 100., day)]);
        let whole = left(&quotas, None).unwrap();
        assert_eq!((whole.pct, whole.window.as_str(), whole.color(), whole.is_low()), (38, "Claude 7 Day", DIM, false));
        // A model with a limit of its own.
        let fable = left(&quotas, Some("claude-fable-5")).unwrap();
        assert_eq!((fable.pct, fable.color(), fable.is_low()), (3, BAD, true));
        assert_eq!(left(&quotas, Some("claude-opus-4-8")).unwrap().pct, 38);
        // As full as each other: the one that is back later.
        let both = all(vec![limit("Week", 100., "2026-12-30T09:00:00.000Z"), limit("Day", 100., day)]);
        assert_eq!(left(&both, None).unwrap().window, "Week");
        assert_eq!(left(&both, None).unwrap().short(), "Used up");
    }

    #[test]
    fn brackets_do_not_always_name_a_model() {
        let soon = "2026-12-25T18:00:00.000Z";
        for label in ["Requests (rolling 5h)", "Requests (soft cap)", "Grok Build (Weekly)"] {
            assert_eq!(left(&all(vec![limit(label, 60., soon)]), None).unwrap().pct, 40, "{label}");
        }
        for label in ["7 days (Spark)", "Claude 7 Day (Fable)"] {
            assert_eq!(left(&all(vec![limit(label, 60., soon)]), None), None, "{label}");
        }
    }

    #[test]
    fn what_is_not_known_is_not_made_up() {
        assert_eq!(left(&[], None), None);
        // It started over since it was read, and only something bought on top is left.
        assert_eq!(left(&all(vec![limit("Claude 5 Hour", 90., "2026-12-25T14:00:00.000Z"), limit("On-Demand Usage", 50., "2026-12-28T09:00:00.000Z")]), None), None);
        assert_eq!(Snapshot::default().left("anthropic"), None);
        let account = |kind: &str, count: u64| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": kind, "accountCount": count }] });
        let s: Snapshot = from_value(json!({ "providers": { "anthropic": account("oauth", 1), "groq": account("api_key", 1), "openai": account("oauth", 1), "found": account("oauth", 0), "ollama": account("oauth", 1) } })).unwrap();
        // What runs on this PC is in no plan, also if one signs in to it.
        assert_eq!(["anthropic", "groq", "openai", "found", "ollama", "gone"].map(|id| s.paid(id)), ["in your plan", "API key", "API key", "API key", "", ""]);
    }

    #[test]
    fn the_limit_of_a_model_belongs_to_its_plan() {
        let day = "2026-12-28T18:00:00.000Z";
        let mut quotas = all(vec![limit("Claude 7 Day", 4., day), limit("Claude 7 Day (Fable)", 1., day), limit("Claude 5 Hour (Opus)", 1., day), limit("Claude 7 Day (rolling 5h)", 1., day), limit("Claude 7 Day (Fable)", 9., day)]);
        quotas[4].email = Some("a@b.c".into());
        let of = |i: usize| part_of(&quotas, &quotas[i]).map(|(whole, model)| (whole.label.as_str(), model));
        // Neither a plan that is not there, nor another kind of limit, nor another account.
        assert_eq!([of(0), of(1), of(2), of(3), of(4)], [None, Some(("Claude 7 Day", "Fable")), None, None, None]);
    }

    #[test]
    fn an_old_number_has_its_age() {
        let mut quotas = all(vec![limit("Claude 7 Day", 62., "2036-12-28T09:00:00.000Z")]);
        let mut at = |read: Option<&str>| {
            quotas[0].recorded_at = read.map(Into::into);
            left(&quotas, None).unwrap().short()
        };
        assert_eq!([at(None), at(Some("2026-12-25T14:29:00.000Z"))], ["38% left", "38% left"]);
        assert!(at(Some("2026-12-25T11:29:00.000Z")).starts_with("38% left "));
    }

    #[test]
    fn the_way_back_reads_well() {
        let from = |at| back(at, NOW.here);
        assert_eq!(from([2026, 12, 25, 15, 45, 0]), "back at 15:45");
        assert_eq!(from([2026, 12, 26, 9, 5, 0]), "back tomorrow at 09:05");
        assert_eq!(from([2026, 12, 28, 9, 0, 0]), "back on Monday");
        assert_eq!(from([2027, 1, 14, 9, 0, 0]), "back on Jan 14");
        let left = |pct, back: &str| Left { pct, window: String::new(), back: back.into(), age: String::new() }.text();
        assert_eq!([left(38, "back at 15:45"), left(100, "back at 15:45"), left(0, "back on Monday"), left(5, "")], ["38% left, back at 15:45", "100% left", "Used up, back on Monday", "5% left"]);
    }

    #[test]
    fn a_limit_is_told_once_until_it_starts_over() {
        let (mut told, soon) = (BTreeMap::new(), "2026-12-25T18:00:00.000Z");
        let quotas = all(vec![limit("Claude 5 Hour", 84.4, soon), limit("Claude 7 Day", 85., soon), limit("Claude 7 Day (Fable)", 100., soon), limit("Gone", 99., "2026-12-25T14:00:00.000Z")]);
        let first = due(&quotas, &mut told, NOW);
        assert_eq!(first.iter().map(|q| q.label.as_str()).collect::<Vec<_>>(), ["Claude 7 Day", "Claude 7 Day (Fable)"]);
        // The service says it a few seconds later.
        let again = all(vec![limit("Claude 7 Day", 91., "2026-12-25T18:00:07.000Z")]);
        assert!(due(&again, &mut told, NOW).is_empty());
        let later = Now { seconds: NOW.seconds + 6 * 3600, ..NOW };
        let next = all(vec![limit("Claude 7 Day", 88., "2026-12-26T18:00:00.000Z")]);
        assert_eq!(due(&next, &mut told, later).len(), 1);
    }

    #[test]
    fn a_limit_without_a_time_is_told_once_a_week() {
        let mut told = BTreeMap::new();
        let quotas = all(vec![limit("Plan", 90., ""), limit("Other Models (prepaid credit)", 100., "")]);
        let mut at = |days: u64| due(&quotas, &mut told, Now { seconds: NOW.seconds + days * 86_400, ..NOW }).iter().map(|q| q.label.as_str()).collect::<Vec<_>>();
        assert_eq!([at(0), at(3), at(6), at(8), at(9)], [vec!["Plan"], vec![], vec![], vec!["Plan"], vec![]]);
    }

    #[test]
    fn two_accounts_of_one_plan_are_two() {
        let day = "2026-12-25T18:00:00.000Z";
        let of = |email: Option<&str>, label: &str, used: f32| {
            let mut one = limit(label, used, day);
            one["email"] = json!(email);
            one
        };
        let (a, b) = (Some("a@home.net"), Some("b@home.net"));
        let two = all(vec![of(b, "Claude 5 Hour", 5.), of(a, "Claude 5 Hour", 100.), of(b, "Claude 7 Day", 40.), of(a, "Claude 7 Day", 20.)]);
        assert_eq!(most_left(two.iter(), NOW).unwrap().pct, 60);
        assert_eq!(roomiest(two.iter()).iter().map(|q| q.used_pct).collect::<Vec<_>>(), [5., 40.]);
        assert_eq!(two.iter().map(|q| account(&two, q)).collect::<Vec<_>>(), [Some(2), Some(1), Some(2), Some(1)]);
        // Each of them is told once.
        let (mut told, full) = (BTreeMap::new(), all(vec![of(a, "Claude 5 Hour", 100.), of(b, "Claude 5 Hour", 95.)]));
        assert_eq!([due(&full, &mut told, NOW).len(), due(&full, &mut told, NOW).len()], [2, 0]);
        // A limit without an email is no second account.
        let one = all(vec![of(None, "Claude 5 Hour", 5.), of(a, "Claude 7 Day", 90.)]);
        assert_eq!((most_left(one.iter(), NOW).unwrap().pct, account(&one, &one[1]), roomiest(one.iter()).len()), (10, None, 2));
        assert!(most_left([].iter(), NOW).is_none() && roomiest([].iter()).is_empty());
        // The limit of the first started over, and nobody asked again since.
        let mut over = of(a, "Claude 5 Hour", 100.);
        over["resetsAt"] = json!("2026-12-24T18:00:00.000Z");
        let left = |other: f32| most_left(all(vec![over.clone(), of(b, "Claude 5 Hour", other)]).iter(), NOW).map(|left| left.pct);
        assert_eq!([left(100.), left(70.)], [None, Some(30)]);
    }

    #[test]
    fn a_notice_says_whose_limit_it_is() {
        let quotas = all(vec![limit("5 hours", 85., ""), limit("7 days", 100., ""), limit("Week", 100., "")]);
        let say = |due: &[&Quota]| words(due, |q| if q.label == "Week" { "Kimi" } else { "ChatGPT" }.into(), NOW);
        assert_eq!(say(&[&quotas[0]]), ("A limit of ChatGPT is nearly used up".into(), "5 hours: 15% left.".into()));
        assert_eq!(say(&[&quotas[1]]), ("A limit of ChatGPT is used up".into(), "7 days: Used up.".into()));
        assert_eq!(say(&[&quotas[0], &quotas[1]]), ("Limits of ChatGPT are nearly used up".into(), "5 hours: 15% left.\n7 days: Used up.".into()));
        assert_eq!(say(&[&quotas[1], &quotas[2]]), ("Limits of ChatGPT and Kimi are used up".into(), "ChatGPT, 7 days: Used up.\nKimi, Week: Used up.".into()));
    }
}
