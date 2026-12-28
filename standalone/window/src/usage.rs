//! What was used, and how much of each plan is left.

mod fresh;
mod left;
mod speed;
mod told;
mod took;

pub use left::{Left, account, age, is_about, part_of, roomiest, sign};

use crate::features::{BARE, Event, Feature, Phone};
use crate::hub::Quota;
use crate::keep::Kept;
use crate::look::*;
use crate::menu::Rows;
use crate::notice::Notices;
use crate::{Page, Luma};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use speed::Speed;
use std::collections::{BTreeMap, HashMap, HashSet};
use took::{By, Only, Span, Took};

/// The page itself is one of the window's own.
pub const FEATURE: Feature = Feature {
    id: "usage",
    news: Some(Luma::usage_news),
    beat: Some(Luma::usage_beat),
    phone: Some(Phone { told: |this, _| this.told_usage(), act: Luma::usage_from_phone }),
    pressed: Some(|this, _, _, window, cx| {
        crate::desk::come_back(window, cx);
        this.go(Page::Usage, window, cx);
    }),
    ..BARE
};

const WARN: u32 = 0xe1d22a;
const ACCOUNTS: [Column; 6] = [(1.5, 150.), (0., 68.), (0., 68.), (1., 110.), (0., 74.), (0.9, 95.)];
const RUNS: [Column; 7] = [(0., 102.), (0., 60.), (1.3, 130.), (0.8, 80.), (0.9, 95.), (0., 62.), (0., 58.)];
const SHOWN: usize = 25;
/// How long an account counts as used up after a limit stopped an agent, if nobody tried it again. Most limits start over
/// within that.
const HELD: u64 = 5 * 3600;

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Used {
    pub total_runs: u64,
    success_rate: f64,
    denied_runs: u64,
    total_cost_usd: f64,
    avg_duration_ms: u64,
    total_cache_read_tokens: u64,
    by_account: Vec<ByAccount>,
    by_provider: BTreeMap<String, Spent>,
    by_category: BTreeMap<String, Spent>,
    recent: Vec<Run>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ByAccount {
    provider: String,
    profile: String,
    label: String,
    runs_total: u64,
    runs_today: u64,
    denied_runs: u64,
    input_tokens: u64,
    cache_read_tokens: u64,
    output_tokens: u64,
    cost_usd: f64,
    last_used_at: Option<String>,
    limit_hit_at: Option<String>,
}

impl ByAccount {
    /// How the account stands. A limit it once ran into no longer counts when it was used since, or when that is long ago,
    /// unless the plan still says that it is full.
    fn status(&self, full: bool, now: u64) -> (&'static str, u32) {
        let recent = |at: &String| crate::swarm::moment(at).is_some_and(|at| now.saturating_sub(at) < HELD);
        // Such times compare as text.
        match &self.limit_hit_at {
            Some(hit) if Some(hit) >= self.last_used_at.as_ref() && (full || recent(hit)) => ("Limit hit", BAD),
            _ if self.last_used_at.is_some() => ("Active", GOOD),
            _ => ("Ready", GOOD),
        }
    }
}

/// What one provider or one kind of task took.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Spent {
    runs: u64,
    tokens: u64,
    avg_ms: u64,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Run {
    ts: String,
    status: String,
    category: String,
    provider: String,
    model: String,
    mcps: Vec<String>,
    input_tokens: u64,
    cache_read_tokens: u64,
    output_tokens: u64,
    duration_ms: u64,
    session_id: Option<String>,
}

/// What is still known after a restart.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Remembered {
    span: Span,
    /// The limits a notice was shown for, each with when it starts over.
    told: BTreeMap<String, u64>,
}

/// What this page remembers.
pub struct Usage {
    kept: Kept<Remembered>,
    fresh: fresh::Fresh,
    took: Option<Took>,
    /// Why nothing could be added up.
    failed: Option<String>,
    asked: usize,
    by: By,
    only: Option<Only>,
    /// Which account answers in a chat right now.
    sellers: HashMap<String, String>,
    speed: Speed,
    /// OMP is counting how fast the models are.
    counting: bool,
}

impl Usage {
    pub fn new(_window: &mut Window, _cx: &mut Context<Luma>) -> Self {
        Self { kept: Kept::load("usage"), fresh: Default::default(), took: None, failed: None, asked: 0, by: By::default(), only: None, sellers: HashMap::new(), speed: Speed::default(), counting: false }
    }

    /// Closes the dialog of this page.
    pub fn close_form(&mut self) {
        self.speed = Speed::Closed;
    }
}

/// What the numbers of the agents are about. Without the log nobody writes the person's own agents down.
fn counted(log: bool) -> &'static str {
    if log { "Counts the agents you start with + Run agent and those that chats start. They are not in the numbers above." } else { "“Keep a usage log” is off in Settings, so agents you start with + Run agent are not counted now. Those that chats start still are." }
}

fn duration(ms: u64) -> String {
    match ms {
        0..1_000 => format!("{ms}ms"),
        1_000..60_000 => format!("{:.1}s", ms as f64 / 1e3),
        _ => format!("{}m {}s", ms / 60_000, ms % 60_000 / 1_000),
    }
}

fn dollars(usd: f64) -> String {
    match usd {
        x if x <= 0. => "—".into(),
        x if x < 0.01 => "<$0.01".into(),
        x => format!("${x:.2}"),
    }
}

fn tokens(input: u64, cache: u64, output: u64) -> String {
    format!("{}/{}/{}", count(input), count(cache), count(output))
}

/// The share of a limit that is used, in whole percent. 1 is one percent, never all of it.
fn percent(used: f32) -> u32 {
    used.clamp(0., 100.).round() as u32
}

/// Each limit with the resets its account has saved up. Only the first one of an account has them, or they would seem to
/// be more.
fn with_resets(quotas: &[Quota]) -> Vec<(&Quota, u64)> {
    let mut told = HashSet::new();
    quotas.iter().map(|q| (q, if q.reset_credits > 0 && told.insert((&q.provider, &q.email)) { q.reset_credits } else { 0 })).collect()
}

/// The place of a plan limit. They share the width, as many in a line as fit.
fn place(card: Div) -> Div {
    if Room::now().stacked() { card.w_full() } else { card.flex_1().flex_basis(px(340.)).min_w(px(340.)) }
}

fn card() -> Div {
    place(panel()).px(px(14.)).py(px(11.)).gap_2()
}

fn top(name: String, more: Div) -> Div {
    row().justify_between().gap_2().text_size(px(12.)).child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(name)).child(more.flex_none())
}

/// A name with how much of it is used, and the bar for that.
fn gauge(name: String, q: &Quota) -> [Div; 2] {
    let pct = percent(q.used_pct);
    let (text, bar) = match pct {
        85.. => (BAD, BAD),
        60.. => (WARN, WARN),
        _ => (DIM, maker(&q.provider)),
    };
    [top(name, small().text_color(rgb(text)).child(format!("{pct}% used"))), meter(pct as f32 / 100., bar)]
}

/// `several` is set if the provider has more than one account. `own` are the limits that single models have in it.
fn limit(q: &Quota, saved: u64, several: bool, own: Vec<(&Quota, &str)>) -> Div {
    let plan = q.plan.clone().filter(|p| !p.is_empty());
    let email = q.email.clone().filter(|_| several || plan.is_none()).unwrap_or_default();
    let resets = if q.resets_in.is_empty() { String::new() } else { format!("resets in {}", q.resets_in) };
    // Only the number: using one up is not done from here.
    let saved = match saved {
        0 => String::new(),
        1 => "1 early reset left".into(),
        n => format!("{n} early resets left"),
    };
    let more = [q.provider.clone(), plan.unwrap_or_default(), email, resets, age(q), saved].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ");
    let name = if q.label.is_empty() { q.provider.clone() } else { q.label.clone() };
    let own = own.into_iter().map(|(o, model)| {
        // Most start over with the plan.
        let resets = Some(format!("resets in {}", o.resets_in)).filter(|_| !o.resets_in.is_empty() && o.resets_in != q.resets_in);
        col().gap_2().pt_1().children(gauge(format!("{model} only"), o)).children(resets.map(|r| small().child(r)))
    });
    card().children(gauge(name, q)).child(small().truncate().child(more)).children(own)
}

/// Bars for who or what took the most runs.
fn breakdown(title: &'static str, most: usize, spent: &BTreeMap<String, Spent>, more: impl Fn(&Spent) -> String) -> Div {
    let mut list: Vec<_> = spent.iter().collect();
    list.sort_by_key(|(_, s)| std::cmp::Reverse(s.runs));
    let top_runs = list.first().map_or(1, |(_, s)| s.runs.max(1));
    let bars = list.iter().take(most).map(|(name, s)| {
        col().gap(px(5.)).child(top((*name).clone(), small().child(format!("{} · {}", s.runs, more(s))))).child(meter((s.runs as f32 / top_runs as f32).max(0.04), maker(name)))
    });
    panel().min_w_0().px(px(14.)).py(px(12.)).gap_2().child(small().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).child(title)).child(col().gap(px(10.)).children(bars))
}

impl Luma {
    /// Runs after the state was read again.
    pub fn sync_usage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The backend read what OMP wrote down some time.
        self.usage.fresh.put(&mut self.state.snapshot.omp);
        // Once also before the page is opened, so that it does not come up empty.
        if self.page == Page::Usage || self.usage.took.is_none() {
            self.add_up(cx);
        }
        self.tell_limits(window, cx);
    }

    /// Notes which account an answer came from, for the history only keeps the model's name.
    fn usage_news(&mut self, event: &Event, _window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Frame { chat, raw } if raw["type"] == "message_end" => {
                if let Some(seller) = raw["message"]["provider"].as_str() {
                    self.usage.sellers.insert(chat.to_string(), seller.into());
                }
            }
            Event::Ended { chat, turn, .. } => {
                self.usage.fresh.used();
                if let Some(seller) = self.usage.sellers.remove(*chat).filter(|_| *turn > 0) {
                    self.ask_usage(json!({ "op": "usage_sold", "turn": turn, "seller": seller }), cx, |_, _, _| {});
                }
                if self.page == Page::Usage {
                    self.add_up(cx);
                } else {
                    // The sums are old now, and are only needed again when the page is opened.
                    self.usage.took = None;
                }
            }
            _ => {}
        }
    }

    /// One notice for each limit that is nearly used up, until it starts over.
    fn tell_limits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saved.notices != Notices::All {
            return;
        }
        let (now, old) = (left::Now::get(), self.usage.kept.now.told.clone());
        let due = left::due(&self.state.snapshot.omp.quotas, &mut self.usage.kept.now.told, now);
        // Who looks at the limits right now sees it there.
        if !due.is_empty() && !(self.page == Page::Usage && window.is_window_active()) {
            let (title, text) = left::words(&due, |q| told::whose(&self.state.snapshot, q), now);
            self.notice("usage", &title, &text, vec![("usage:open".into(), "Show limits")], cx);
        }
        if self.usage.kept.now.told != old && let Err(why) = self.usage.kept.save() {
            self.fail(why, window, cx);
        }
    }

    /// The buttons at the right of the page's title.
    pub fn usage_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(button("speed", "Speed and errors").outline().on_click(cx.listener(|this, _, window, cx| this.ask_speed(window, cx))).into_any_element())
    }

    fn clear_usage(&mut self, cx: &mut Context<Self>) {
        let text = "This forgets the runs of agents: the numbers under \"Agents so far\", those of the accounts, and the recent runs. It cannot be undone. What chats and swarms used stays, and so do agents that OMP started itself.";
        self.confirm("Clear usage log?", text, "Clear log", |this, window, cx| this.change("ai_hub_clear_usage", json!({}), window, cx, |_, _, _| {}), cx);
    }

    pub fn usage_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let (used, omp) = (&self.state.snapshot.usage, &self.state.snapshot.omp);
        if !self.loaded {
            return scrolled("usage", empty(self.waiting("Loading…")));
        }
        let clear = button("clear-usage", "Clear log").danger().on_click(cx.listener(|this, _, _, cx| this.clear_usage(cx)));
        // Without a run nothing went well or badly.
        let known = |text: String| if used.total_runs == 0 { "–".into() } else { text };
        let last = if used.total_cost_usd > 0. { (dollars(used.total_cost_usd), "Estimated cost".into(), TEXT) } else { (known(duration(used.avg_duration_ms)), "Usual time".into(), TEXT) };
        let stats = figures(vec![
            (used.total_runs.to_string(), "Runs".into(), TEXT),
            (known(format!("{}%", percent(used.success_rate as f32))), "Went well".into(), TEXT),
            (count(used.total_cache_read_tokens), "Cached tokens".into(), TEXT),
            (used.denied_runs.to_string(), "Failed".into(), if used.denied_runs > 0 { BAD } else { TEXT }),
            last,
        ]);
        let room = Room::now();
        let mut page = col().child(self.took(cx)).child(section("Agents so far", clear)).child(small().mb(px(10.)).child(counted(self.state.snapshot.settings.log_usage))).child(stats);

        let silent: Vec<_> = omp.quota_providers.iter().filter(|p| !p.has_quotas).collect();
        if !omp.quotas.is_empty() || !silent.is_empty() {
            let from = if omp.agy_cli_installed { "Synced from OMP · agy CLI" } else { "Synced from OMP" };
            let all = &omp.quotas;
            let own = |q: &Quota| all.iter().filter_map(|o| part_of(all, o).filter(|(whole, _)| std::ptr::eq(*whole, q)).map(|(_, model)| (o, model))).collect();
            let cards = with_resets(all).into_iter().filter(|(q, _)| part_of(all, q).is_none()).map(|(q, saved)| limit(q, saved, account(all, q).is_some(), own(q)));
            // Empty places, so that the cards of the last line keep the width of the others.
            let fill = (0..4).map(|_| place(div()).h_0());
            page = page.child(section("What is left of your plans", small().child(from))).child(div().flex().flex_wrap().gap_x(px(10.)).children(cards.map(|c| c.mb(px(10.)))).children(fill));
            let names: Vec<_> = silent.iter().map(|p| if p.display_name.is_empty() { p.provider.as_str() } else { p.display_name.as_str() }).collect();
            page = page.children((!names.is_empty()).then(|| small().child(format!("No limits are reported for {}.", names.join(", ")))));
        }

        let now = crate::board::now() / 1000;
        let accounts = used.by_account.iter().map(|a| {
            let (status, color) = a.status(self.state.snapshot.left(&a.provider).is_some_and(|l| l.pct == 0), now);
            let failed = (a.denied_runs > 0).then(|| small().child(format!("{} failed", a.denied_runs)));
            let name = if a.label.is_empty() { format!("{}/{}", a.provider, a.profile) } else { a.label.clone() };
            let number = |i: usize, text: String| cell(ACCOUNTS[i]).child(small().truncate().child(text));
            line(SharedString::from(format!("used-{}-{}", a.provider, a.profile)))
                .child(cell(ACCOUNTS[0]).child(pair(name, format!("{}/{}", a.provider, if a.profile.is_empty() { "default" } else { &a.profile }))))
                .child(number(1, a.runs_today.to_string()))
                .child(number(2, a.runs_total.to_string()))
                .child(number(3, tokens(a.input_tokens, a.cache_read_tokens, a.output_tokens)).text_right())
                .child(number(4, dollars(a.cost_usd)).text_right())
                .child(cell(ACCOUNTS[5]).text_right().child(div().text_color(rgb(color)).child(status)).children(failed))
                .into_any_element()
        });
        let heads = ["Account", "Today", "Total", "Tokens", "Cost", "Status"];
        page = page.child(section("Accounts", small().child("tokens read / read again / written"))).child(numbers(&ACCOUNTS, &heads, &[3, 4, 5], accounts.collect(), "No signed-in accounts yet."));

        if used.total_runs > 0 {
            let providers = breakdown("By provider", usize::MAX, &used.by_provider, |s| format!("{} tokens", count(s.tokens)));
            let categories = breakdown("Top categories", 6, &used.by_category, |s| duration(s.avg_ms));
            page = page.child(div().grid().grid_cols(if room.page <= 780. { 1 } else { 2 }).items_start().gap(px(14.)).my(px(14.)).child(providers).child(categories));
        }

        if !used.recent.is_empty() {
            let shown = used.recent.len().min(SHOWN);
            let title = if shown < used.recent.len() { format!("Recent runs ({shown} of {})", used.recent.len()) } else { format!("Recent runs ({shown})") };
            let rows = used.recent.iter().take(SHOWN).enumerate().map(|(i, r)| self.run_line(i, r, cx)).collect();
            let heads = ["Time", "State", "Category / Model", "MCPs", "Tokens", "Took", "ID"];
            page = page.child(section(title, small().child("read / read again / written"))).child(numbers(&RUNS, &heads, &[4, 5, 6], rows, ""));
        }
        scrolled("usage", page)
    }

    fn run_line(&self, i: usize, r: &Run, cx: &mut Context<Self>) -> AnyElement {
        let time = crate::swarm::here(&r.ts).map_or(r.ts.clone(), |[_, month, day, hour, minute, _]| format!("{month:02}-{day:02} {hour:02}:{minute:02}"));
        let color = match r.status.as_str() {
            "ok" => GOOD,
            "error" | "denied" => BAD,
            _ => DIM,
        };
        // Most of them ran out of time or into an error, and nobody denied them anything.
        let state = if r.status == "denied" { "failed".into() } else { r.status.clone() };
        let mcps = if r.mcps.is_empty() { "—".to_string() } else { r.mcps.join(", ") };
        let id = match r.session_id.clone().filter(|id| !id.is_empty()) {
            Some(id) => button(("copy-run", i), "Copy").ghost().px(px(7.)).on_click(cx.listener(move |this, _, window, cx| this.copy(id.clone(), window, cx))).into_any_element(),
            None => small().child("—").into_any_element(),
        };
        let number = |i: usize, text: String| cell(RUNS[i]).text_right().child(small().truncate().child(text));
        line(("run", i))
            .child(cell(RUNS[0]).child(small().truncate().child(time)))
            .child(cell(RUNS[1]).child(small().truncate().text_color(rgb(color)).child(state)))
            .child(cell(RUNS[2]).child(small().truncate().text_color(rgb(TEXT)).child(r.category.clone())).child(small().truncate().child(format!("{}/{}", r.provider, r.model))))
            .child(cell(RUNS[3]).child(small().truncate().child(mcps)))
            .child(number(4, tokens(r.input_tokens, r.cache_read_tokens, r.output_tokens)))
            .child(number(5, duration(r.duration_ms)))
            .child(cell(RUNS[6]).child(row().justify_end().child(id)))
            .into_any_element()
    }

    /// What a right click anywhere on the page offers.
    pub fn usage_menu(&self, rows: Rows) -> Rows {
        rows.danger("Clear usage log", |this, _, cx| this.clear_usage(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{ByAccount, counted, dollars, duration, percent};

    #[test]
    fn it_says_when_nothing_is_written_down() {
        assert!(counted(true).starts_with("Counts") && counted(false).contains("off in Settings"));
    }

    #[test]
    fn a_limit_that_was_hit_once_does_not_stay_forever() {
        let now = crate::swarm::moment("2026-12-25T14:30:00Z").unwrap();
        let status = |hit: Option<&str>, used: Option<&str>, full: bool| {
            let account = ByAccount { limit_hit_at: hit.map(Into::into), last_used_at: used.map(Into::into), denied_runs: 1, ..Default::default() };
            account.status(full, now).0
        };
        let (days_ago, hours_ago, just_now) = (Some("2026-12-21T09:00:00.000Z"), Some("2026-12-25T11:00:00.000Z"), Some("2026-12-25T14:29:00.000Z"));
        assert_eq!([status(just_now, just_now, false), status(hours_ago, None, false), status(just_now, hours_ago, false)], ["Limit hit"; 3]);
        // It was used since, or that is long ago.
        assert_eq!([status(hours_ago, just_now, false), status(days_ago, just_now, true), status(days_ago, days_ago, false)], ["Active"; 3]);
        assert_eq!([status(days_ago, days_ago, true), status(days_ago, None, true)], ["Limit hit"; 2]);
        assert_eq!([status(None, just_now, true), status(None, None, false), status(days_ago, None, false)], ["Active", "Ready", "Ready"]);
    }

    #[test]
    fn one_percent_is_not_all() {
        assert_eq!(percent(1.), 1);
        assert_eq!(percent(0.4), 0);
        assert_eq!(percent(140.), 100);
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(duration(850), "850ms");
        assert_eq!(duration(12_340), "12.3s");
        assert_eq!(duration(125_000), "2m 5s");
        assert_eq!(dollars(0.), "—");
        assert_eq!(dollars(0.004), "<$0.01");
        assert_eq!(dollars(1.234), "$1.23");
    }
}
