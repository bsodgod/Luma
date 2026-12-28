//! What was used, as a phone gets it.

use super::took::{BYS, By, One, Sum, Took, kinds, share};
use super::{SHOWN, account, dollars, duration, percent, with_resets};
use crate::Luma;
use crate::chat::mild;
use crate::hub::{Quota, Snapshot};
use crate::look::{count, maker};
use crate::phone::{Back, UNKNOWN};
use crate::providers::own_words;
use crate::swarm;
use gpui_kit::{Context, Window};
use serde_json::{Map, Value, json};

fn color(model: &str) -> String {
    format!("#{:06x}", maker(model))
}

/// What a person calls this provider.
pub(super) fn name<'a>(s: &'a Snapshot, provider: &'a str) -> &'a str {
    let mut names = s.omp.quota_providers.iter().filter(|p| p.provider == provider).map(|p| &p.display_name).chain(s.providers.get(provider).map(|p| &p.display_name));
    own_words(provider, names.find(|n| !n.is_empty()).map_or(provider, |n| n), "").0
}

/// Whose limit it is, with the number of the account if the provider has several.
pub(super) fn whose(s: &Snapshot, q: &Quota) -> String {
    let name = name(s, &q.provider);
    account(&s.omp.quotas, q).map_or_else(|| name.into(), |n| format!("{name} (account {n})"))
}

/// Nothing, where the page of the window has a dash.
fn cost(usd: f64) -> String {
    if usd > 0. { dollars(usd) } else { String::new() }
}

fn told(s: &Snapshot) -> Value {
    let used = &s.usage;
    let limits = with_resets(&s.omp.quotas).into_iter().map(|(q, saved)| {
        let who = whose(s, q);
        json!({
            "label": if q.label.is_empty() { &who } else { &q.label },
            "of": super::part_of(&s.omp.quotas, q).map(|(whole, model)| json!([whole.label, model])),
            "who": who,
            "window": q.window_label.as_deref().unwrap_or_default(),
            "used": percent(q.used_pct),
            "resets": if q.resets_in.is_empty() { String::new() } else { format!("in {}", q.resets_in) },
            "age": super::age(q),
            "plan": q.plan.as_deref().unwrap_or_default(),
            "color": color(&q.provider),
            "saved_resets": saved,
        })
    });
    let accounts = used.by_account.iter().map(|a| {
        let label = if a.label.is_empty() { name(s, &a.provider) } else { own_words(&a.provider, &a.label, "").0 };
        json!({ "name": label, "color": color(&a.provider), "runs": a.runs_total, "today": a.runs_today, "tokens": count(a.input_tokens + a.output_tokens), "cost": cost(a.cost_usd) })
    });
    let recent = used.recent.iter().take(SHOWN).map(|r| {
        let route = s.categories.get(&r.category).map(|c| &c.label).filter(|l| !l.is_empty()).unwrap_or(&r.category);
        // The time is written as in a run of a swarm, which can tell it as a number.
        let at = swarm::Run { started_at: r.ts.clone(), ..Default::default() }.start().map(|seconds| seconds * 1000);
        let state = match r.status.as_str() {
            "ok" => "done",
            "error" | "denied" => "failed",
            other => other,
        };
        json!({ "at": at, "name": route, "model": r.model.rsplit('/').next(), "color": color(&format!("{}/{}", r.provider, r.model)), "state": state, "took": duration(r.duration_ms), "tokens": count(r.input_tokens + r.output_tokens) })
    });
    let none: Vec<_> = s.omp.quota_providers.iter().filter(|p| !p.has_quotas).map(|p| name(s, &p.provider)).collect();
    let any = used.total_runs > 0;
    let runs = json!({
        "total": used.total_runs,
        "success": any.then(|| percent(used.success_rate as f32)),
        "cost": cost(used.total_cost_usd),
        "average": if any { duration(used.avg_duration_ms) } else { String::new() },
        "tokens": count(used.by_provider.values().map(|spent| spent.tokens).sum()),
    });
    json!({ "limits": limits.collect::<Vec<_>>(), "none": none, "runs": runs, "accounts": accounts.collect::<Vec<_>>(), "recent": recent.collect::<Vec<_>>() })
}

/// What the chats and swarms took, with names that hold no path of the person's own folder.
fn told_took(took: &Took, name: impl Fn(By, &One) -> String) -> Value {
    let bar = |sum: &Sum, most: u64, colors: Vec<(u32, u64)>| {
        let parts: Vec<_> = colors.into_iter().filter(|(_, n)| *n > 0).map(|(color, n)| json!([format!("#{color:06x}"), n])).collect();
        json!({ "words": sum.words(), "part": sum.weight() as f64 * 100. / most.max(1) as f64, "parts": parts })
    };
    let with = |mut told: Value, more: Value| {
        if let (Some(told), Value::Object(more)) = (told.as_object_mut(), more) {
            told.extend(more);
        }
        told
    };
    let highest = took.bars.iter().map(|b| b.sum.weight()).max().unwrap_or_default();
    let groups: Map<String, Value> = BYS
        .iter()
        .map(|(by, title)| {
            let group = took.group(*by);
            let most = group.list.first().map_or(0, |one| one.sum.weight()).max(group.rest.weight());
            let line = |name: String, sum: &Sum| with(bar(sum, most, sum.colors()), json!({ "name": mild(&name), "amount": format!("{} · {}", count(sum.weight()), share(sum.weight(), took.total.weight())) }));
            let list: Vec<_> = group.list.iter().map(|one| line(name(*by, one), &one.sum)).collect();
            (title.to_lowercase(), json!({ "list": list, "rest": (group.more > 0).then(|| line(kinds(*by, group.more), &group.rest)) }))
        })
        .collect();
    let bars: Vec<_> = took.bars.iter().map(|b| with(bar(&b.sum, highest, b.sum.upward(&took.total)), json!({ "name": b.name, "short": b.short }))).collect();
    let sum = &took.total;
    json!({ "answers": sum.answers, "input": count(sum.input), "cached": count(sum.cached), "output": count(sum.output), "refused": took.refused, "deleted": took.deleted, "bars": bars, "groups": groups })
}

impl Luma {
    pub fn told_usage(&self) -> Value {
        told(&self.state.snapshot)
    }

    pub(super) fn usage_from_phone(&mut self, what: &str, with: &Value, back: Back, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(span) = with["span"].as_str().filter(|span| what == "took" && ["today", "week", "month", "all"].contains(span)) else { return back.no(UNKNOWN) };
        if self.history.stopped.is_some() {
            return back.no("Luma cannot save messages on the PC, so there is nothing to add up.");
        }
        let all = span == "all";
        self.ask_usage(json!({ "op": "usage", "span": span }), cx, move |this, said, _| {
            back.give(said.and_then(|v| serde_json::from_value::<Took>(v).map_err(|e| e.to_string())).map(|mut took| {
                took.deleted &= all;
                told_took(&took, |by, one| this.took_name(by, one))
            }));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{told, told_took};
    use crate::hub::{Snapshot, user};
    use serde_json::{from_value, json};

    #[test]
    fn a_phone_sees_limits_and_runs_but_no_address() {
        let limit = |label: &str| json!({ "provider": "anthropic", "label": label, "windowLabel": "5 hours", "usedPct": 41.6, "email": "me@home.net", "plan": "Max", "resetsIn": "3h 5m", "resetCredits": 2 });
        let run = |status: &str| json!({ "ts": "2026-12-23T20:19:40.248Z", "status": status, "category": "coding", "provider": "anthropic", "model": "claude-x", "inputTokens": 900, "cacheReadTokens": 5000, "outputTokens": 300, "durationMs": 12_340 });
        let mut runs = vec![run("ok"); 30];
        runs[1] = run("denied");
        let s: Snapshot = from_value(json!({
            "omp": { "quotas": [limit("Session"), limit("")], "quotaProviders": [{ "provider": "anthropic", "displayName": "Claude", "email": "me@home.net", "hasQuotas": true }, { "provider": "groq", "displayName": "Groq", "statusDetail": "me@home.net" }] },
            "categories": { "coding": { "label": "Coding" } },
            "usage": { "totalRuns": 2, "successRate": 50.0, "totalCostUsd": 0.12, "avgDurationMs": 12_340, "byProvider": { "anthropic": { "runs": 2, "tokens": 12_300 } }, "byAccount": [{ "provider": "anthropic", "label": "Claude", "runsTotal": 2, "runsToday": 1, "inputTokens": 900, "outputTokens": 300, "costUsd": 0.0 }], "recent": runs },
        }))
        .unwrap();
        let seen = told(&s);
        assert!(!seen.to_string().contains('@'));
        let (first, second) = (&seen["limits"][0], &seen["limits"][1]);
        assert_eq!(["who", "label", "window", "resets", "plan"].map(|key| first[key].as_str().unwrap()), ["Claude", "Session", "5 hours", "in 3h 5m", "Max"]);
        assert!(first["used"] == 42 && first["color"].as_str().is_some_and(|c| c.len() == 7 && c.starts_with('#')));
        // Two accounts are told apart without their addresses.
        let mut two = s.clone();
        two.omp.quotas[1].email = Some("other@home.net".into());
        let seen_two = told(&two);
        assert!(!seen_two.to_string().contains('@'));
        assert_eq!([&seen_two["limits"][0]["who"], &seen_two["limits"][1]["who"]], ["Claude (account 1)", "Claude (account 2)"]);
        assert_eq!([&seen_two["limits"][0]["saved_resets"], &seen_two["limits"][1]["saved_resets"]], [2, 2]);
        // The same saved resets are not told twice.
        assert!(first["saved_resets"] == 2 && second["saved_resets"] == 0 && second["label"] == "Claude");
        assert_eq!(seen["none"], json!(["Groq"]));
        assert_eq!(seen["runs"], json!({ "total": 2, "success": 50, "cost": "$0.12", "average": "12.3s", "tokens": "12.3k" }));
        assert!(seen["accounts"][0]["cost"] == "" && seen["accounts"][0]["tokens"] == "1.2k");
        assert_eq!(seen["recent"].as_array().map(Vec::len), Some(25));
        let last = &seen["recent"][0];
        assert!(last["at"] == 1_798_057_180_000u64 && last["name"] == "Coding" && last["model"] == "claude-x" && last["took"] == "12.3s" && last["state"] == "done" && seen["recent"][1]["state"] == "failed");
    }

    #[test]
    fn a_phone_sees_what_was_used_but_no_path() {
        let sum = |n: u64| json!({ "answers": 2, "input": n, "cached": 9000, "output": 0, "by": { "claude-x": n } });
        let one = |key: &str, n: u64| {
            let mut one = sum(n);
            (one["key"], one["name"], one["project"]) = (key.into(), format!("Look at {}\\a.txt", user().display()).into(), format!("{}\\work", user().display()).into());
            one
        };
        let took = from_value(json!({ "bars": [{ "name": "Fri, Dec 25", "short": "Fri", "answers": 2, "input": 1500, "by": { "claude-x": 1500 } }, { "name": "Sat, Dec 26" }], "total": sum(2000), "refused": 1, "groups": { "chat": { "list": [one("a", 1500)], "more": 2, "rest": sum(500) } } })).unwrap();
        let seen = told_took(&took, |_, one| one.name.clone());
        let home = user().display().to_string();
        assert!(home.is_empty() || !seen.to_string().contains(&home.replace('\\', "\\\\")));
        let chats = &seen["groups"]["chat"];
        assert!(chats["list"][0]["amount"] == "1.5k · 75%" && chats["list"][0]["part"] == 100. && chats["rest"]["name"] == "2 more chats");
        assert!(seen["bars"][0]["part"] == 100. && seen["bars"][0]["short"] == "Fri" && seen["bars"][1]["parts"] == json!([]) && seen["cached"] == "9.0k");
        assert_eq!(seen["groups"]["swarm"], json!({ "list": [], "rest": null }));
    }

    #[test]
    fn nothing_was_used_yet() {
        let seen = told(&Snapshot::default());
        assert_eq!(seen["runs"], json!({ "total": 0, "success": null, "cost": "", "average": "", "tokens": "0" }));
        assert!(["limits", "none", "accounts", "recent"].iter().all(|key| seen[*key] == json!([])));
    }
}
