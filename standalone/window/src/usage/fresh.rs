//! The limits as the providers tell them now. The backend only reads what OMP wrote down last, which can be days old, and
//! nothing makes OMP look again while nobody uses it. So the window asks it.

use super::left::{self, Now};
use crate::board::wait::written;
use crate::hub::{self, Omp, Quota};
use crate::{Page, Luma};
use gpui_kit::{AppContext as _, Context, Window};
use serde::Deserialize;
use std::collections::HashMap;
use std::os::windows::process::CommandExt as _;
use std::process::Command;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const MOST: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_secs(5 * 60);
/// While somebody looks at the limits, or right after a chat used them. OMP itself asks a provider less often than that.
const SOON: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Fresh {
    /// By provider. One that did not answer is not in it, and keeps what the backend knows of it.
    told: HashMap<String, Vec<Quota>>,
    asked: Option<Instant>,
    asking: bool,
    /// A chat ended since.
    used: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Said {
    reports: Vec<Report>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Report {
    provider: String,
    fetched_at: Option<f64>,
    limits: Vec<Limit>,
    metadata: Option<About>,
    reset_credits: Option<Credits>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct About {
    email: Option<String>,
    subscription_plan: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Credits {
    available_count: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Limit {
    id: String,
    label: String,
    window: Option<Span>,
    amount: Option<Amount>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Span {
    label: Option<String>,
    resets_at: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Amount {
    used: Option<f64>,
    limit: Option<f64>,
    used_fraction: Option<f64>,
    remaining_fraction: Option<f64>,
}

impl Amount {
    fn share(&self) -> Option<f64> {
        let counted = self.used.zip(self.limit).filter(|(_, limit)| *limit > 0.).map(|(used, limit)| used / limit);
        self.used_fraction.or(self.remaining_fraction.map(|left| 1. - left)).or(counted).filter(|share| share.is_finite())
    }
}

/// What `omp usage --json` said.
fn read(said: &[u8]) -> Option<HashMap<String, Vec<Quota>>> {
    let said: Said = serde_json::from_slice(said).ok()?;
    let mut all: HashMap<String, Vec<Quota>> = HashMap::new();
    for r in said.reports.into_iter().filter(|r| !r.provider.is_empty()) {
        let time = |ms: Option<f64>| ms.filter(|ms| *ms > 0.).map(|ms| written(ms as u64));
        let (about, saved) = (r.metadata.unwrap_or_default(), r.reset_credits.and_then(|c| c.available_count).unwrap_or_default());
        let of = all.entry(r.provider.clone()).or_default();
        for l in r.limits {
            // One that says no share would look as if nothing were used.
            let Some(share) = l.amount.and_then(|a| a.share()) else { continue };
            let span = l.window.unwrap_or_default();
            of.push(Quota {
                provider: r.provider.clone(),
                label: if l.label.is_empty() { l.id } else { l.label },
                window_label: span.label,
                used_pct: (share * 100.).clamp(0., 100.).round() as f32,
                email: about.email.clone(),
                resets_at: time(span.resets_at),
                plan: about.subscription_plan.clone(),
                reset_credits: saved as u64,
                recorded_at: time(r.fetched_at),
                ..Quota::default()
            });
        }
    }
    Some(all)
}

fn ask() -> Option<HashMap<String, Vec<Quota>>> {
    let mut command = Command::new(hub::omp()?);
    command.args(["usage", "--json"]).current_dir(hub::home()).creation_flags(CREATE_NO_WINDOW);
    let said = hub::finish(command, MOST).ok()?;
    said.status.success().then(|| read(&said.stdout)).flatten()
}

/// "4d 3h", as the backend says it.
fn wait(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => "<1m".into(),
        (0, 0, m) => format!("{m}m"),
        (0, h, 0) => format!("{h}h"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, 0, _) => format!("{d}d"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

/// Puts what was told in the place of what the backend read, and takes out every limit that started over since it was read.
fn put(omp: &mut Omp, told: &HashMap<String, Vec<Quota>>, now: Now) {
    omp.quotas.retain(|q| !told.contains_key(&q.provider));
    let mut names: Vec<_> = told.keys().collect();
    names.sort();
    omp.quotas.extend(names.into_iter().flat_map(|name| told[name].iter().cloned()));
    omp.quotas.retain(|q| !left::is_over(q, now));
    for q in &mut omp.quotas {
        if let Some(seconds) = left::until(q, now) {
            q.resets_in = wait(seconds);
        }
    }
    for p in &mut omp.quota_providers {
        p.has_quotas = omp.quotas.iter().any(|q| q.provider == p.provider);
    }
}

impl Fresh {
    pub fn used(&mut self) {
        self.used = true;
    }

    /// Whether it is time to ask again.
    fn due(&self, seen: bool) -> bool {
        let since = self.asked.map(|at| at.elapsed());
        !self.asking && since.is_none_or(|since| since >= if seen || self.used { SOON } else { EVERY })
    }

    pub fn put(&self, omp: &mut Omp) {
        put(omp, &self.told, Now::get());
    }
}

impl Luma {
    /// Runs every two seconds.
    pub(super) fn usage_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.loaded || !self.usage.fresh.due(self.page == Page::Usage && window.is_window_active()) {
            return;
        }
        let fresh = &mut self.usage.fresh;
        (fresh.asking, fresh.asked, fresh.used) = (true, Some(Instant::now()), false);
        let said = cx.background_spawn(async { ask() });
        cx.spawn_in(window, async move |this, cx| {
            let said = said.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.usage.fresh.asking = false;
                // Without an answer the last one stays, and has its age beside it.
                if let Some(said) = said {
                    this.usage.fresh.told = said;
                    this.usage.fresh.put(&mut this.state.snapshot.omp);
                    this.tell_limits(window, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    /// 24 December 2026, 06:00, and the evening of the 27th.
    const OLD: u64 = 1_798_092_000;
    const TODAY: u64 = 1_798_419_472;

    fn omp() -> Omp {
        let one = |provider: &str, label: &str, used: u32, resets: &str| json!({ "provider": provider, "label": label, "usedPct": used, "resetsAt": resets, "resetsIn": "1d", "recordedAt": written(OLD * 1000) });
        from_value(json!({
            "quotas": [one("anthropic", "Claude 7 Day", 61, "2026-12-26T04:00:00Z"), one("anthropic", "Claude 7 Day (Fable)", 97, "2026-12-26T04:00:00Z"), one("google", "Week", 40, "2026-12-30T04:00:00Z")],
            "quotaProviders": [{ "provider": "anthropic", "hasQuotas": true }, { "provider": "xai", "hasQuotas": false }],
        })).unwrap()
    }

    fn at(seconds: u64) -> Now {
        Now { seconds, here: [2026, 12, 27, 20, 0, 0] }
    }

    #[test]
    fn a_week_that_is_over_is_not_shown() {
        let mut omp = omp();
        put(&mut omp, &HashMap::new(), at(TODAY));
        assert_eq!(omp.quotas.iter().map(|q| q.label.as_str()).collect::<Vec<_>>(), ["Week"]);
        assert_eq!(omp.quotas[0].resets_in, "2d 3h");
        assert!(!omp.quota_providers[0].has_quotas);
    }

    #[test]
    fn what_omp_says_now_counts() {
        let limit = |id: &str, label: &str, amount: serde_json::Value| json!({ "id": id, "label": label, "window": { "label": "7 Day", "resetsAt": 1_798_862_400_000u64 }, "amount": amount });
        let said = json!({ "generatedAt": 1, "reports": [
            { "provider": "anthropic", "fetchedAt": TODAY * 1000, "metadata": { "email": "a@b.c", "subscriptionPlan": "Max 20x" }, "resetCredits": { "availableCount": 2 }, "limits": [
                limit("anthropic:7d", "Claude 7 Day", json!({ "used": 4, "limit": 100, "usedFraction": 0.04 })), limit("x", "", json!({ "used": 30, "limit": 120 })), limit("y", "Left", json!({ "remainingFraction": 0.9 })), limit("z", "Spent", json!({ "used": 12, "unit": "usd" })),
            ] },
            { "provider": "anthropic", "metadata": { "email": "d@e.f" }, "limits": [limit("anthropic:7d", "Claude 7 Day", json!({ "usedFraction": 1.2 }))] },
            { "provider": "xai", "limits": [limit("w", "Week", json!({ "usedFraction": 0 }))], "metadata": null },
        ] });
        let told = read(said.to_string().as_bytes()).unwrap();
        let mut omp = omp();
        put(&mut omp, &told, at(TODAY));
        let seen: Vec<_> = omp.quotas.iter().map(|q| (q.provider.as_str(), q.label.as_str(), q.used_pct, q.email.as_deref().unwrap_or_default())).collect();
        // Both accounts are there, and what the backend knew of the others stays.
        assert_eq!(seen, [("google", "Week", 40., ""), ("anthropic", "Claude 7 Day", 4., "a@b.c"), ("anthropic", "x", 25., "a@b.c"), ("anthropic", "Left", 10., "a@b.c"), ("anthropic", "Claude 7 Day", 100., "d@e.f"), ("xai", "Week", 0., "")]);
        let first = &omp.quotas[1];
        assert_eq!((first.plan.as_deref(), first.reset_credits, first.resets_in.as_str(), first.resets_at.as_deref()), (Some("Max 20x"), 2, "5d 3h", Some("2027-01-02T04:00:00Z")));
        assert!(omp.quota_providers.iter().all(|p| p.has_quotas));
        // Again with the same, as after each reading of the state.
        put(&mut omp, &told, at(TODAY));
        assert_eq!(omp.quotas.len(), 6);
        assert!(read(b"OMP is not well").is_none());
    }

    #[test]
    fn it_asks_seldom() {
        let ago = |seconds: u64| Instant::now().checked_sub(Duration::from_secs(seconds));
        let one = |seconds: u64, used: bool, asking: bool| Fresh { asked: ago(seconds), used, asking, ..Fresh::default() };
        assert!(Fresh::default().due(false) && one(301, false, false).due(false) && one(61, true, false).due(false) && one(61, false, false).due(true));
        assert!(!one(61, false, false).due(false) && !one(30, true, false).due(true) && !one(900, true, true).due(true));
        assert_eq!([20, 300, 7200, 7500, 172_800, 180_000].map(wait), ["<1m", "5m", "2h", "2h 5m", "2d", "2d 2h"]);
    }
}
