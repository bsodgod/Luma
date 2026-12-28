//! Swarms with a lead, on the Swarm page: starting one, its board, and running what `squad.rs` decides.

pub mod draft;
pub mod plan;
mod told;
pub mod wait;

use crate::apart::{Apart, State as Copied};
use crate::chat::{Chat, Say};
use crate::features::{ALL, Event};
use crate::history::ago;
use crate::hub::{self, plan as of_plan};
use crate::look::*;
use crate::market::Ready;
use crate::notice::News;
use crate::omp::{Ask, Mode};
use crate::saved::Known;
use crate::squad::{Fault, MARK, Member, Outcome, Phase, SIZES, Squad, State, Way, Why};
use crate::swarm::{Batch, MOST, Run, Step, Tokens, View, newest};
use crate::{Page, Luma};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use futures::future::select;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const WIDTH: Pixels = px(780.);
/// Each agent is a program of its own; more than this at once can choke a PC.
const AT_ONCE: usize = 8;
/// How long a swarm waits for the history to look at an answer. That takes a moment, unless something is wrong with it.
const PATIENCE: Duration = Duration::from_secs(20);
/// The routes that suit a lead, best first.
const LEADS: [&str; 3] = ["architecture", "general", "coding"];
/// Skills that the form of a new swarm takes.
const SKILLS: usize = 3;

pub struct Board {
    /// Of all projects, newest first.
    pub all: Vec<Squad>,
    /// The one on the board; none shows the start of a new one.
    pub shown: Option<String>,
    goal: Entity<TextareaState>,
    size: usize,
    /// The lead's route, if another than the usual was picked.
    lead: String,
    mode: Mode,
    /// The swarm the next one continues.
    from: Option<String>,
    /// The swarms of which the history still looks at an answer, once for each.
    judged: Vec<String>,
    /// The names of the skills that the next one gets.
    with: Vec<String>,
    /// The swarms whose skills are made ready, and what each of those that have some was given since Luma started.
    lending: Vec<String>,
    lent: HashMap<String, Vec<String>>,
    /// The swarms whose folder did not answer when they would have gone on. They do once it is there.
    away: Vec<String>,
    /// The swarms whose copy of the folder is being made.
    making: Vec<String>,
    /// How many earlier swarms the list shows.
    most: usize,
    pub wait: wait::Wait,
    pub plan: plan::Plan,
    _typing: Subscription,
}

fn shelf() -> PathBuf {
    hub::home().join("swarms")
}

/// What the places say that cannot ask.
pub const ELSEWHERE: &str = "Start it on the Swarm page on your PC if you want that.";

/// With the plan shown first, its cards say who is paid by use before an agent runs. The lead runs before that.
fn key_question(lead: &Way, ways: &[Way], plan_first: bool) -> Option<String> {
    let mut names: Vec<_> = lead.fallen.iter().chain(ways.iter().filter(|_| !plan_first).filter_map(|w| w.fallen.as_ref())).cloned().collect();
    names.sort();
    names.dedup();
    (!names.is_empty()).then(|| format!("{} cannot be used now. This swarm could use an API key in its place, which costs extra.", wait::list(&names)))
}

/// The swarms that are kept here, and what to say of those that cannot be read. Their files stay where they are, so that
/// they still count as there (`undo::listed`). A damaged one is told of once: the copy beside it says that it was.
fn read_all(dir: &Path) -> (Vec<Squad>, Vec<String>) {
    let id = |p: &Path| p.extension().is_some_and(|e| e == "json").then(|| p.file_stem()?.to_str().map(String::from)).flatten().filter(|id| id.starts_with(MARK) && !id.contains('.'));
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| id(p).is_some()).collect();
    let (mut all, mut said) = (vec![], vec![]);
    // A scanner or a backup holds a file only for a moment.
    for wait in [0, 100, 300] {
        if !files.is_empty() {
            std::thread::sleep(Duration::from_millis(wait));
        }
        files.retain(|file| match std::fs::read(file) {
            Ok(text) => {
                match serde_json::from_slice::<Squad>(&text) {
                    Ok(squad) => all.push(squad),
                    Err(_) => {
                        let copy = file.with_extension("broken.json");
                        if !copy.exists() && std::fs::write(&copy, &text).is_ok() {
                            said.push(format!("A swarm is missing from the list, because its file is damaged: {}", file.display()));
                        }
                    }
                }
                false
            }
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        });
    }
    match files.len() {
        0 => {}
        1 => said.push("A swarm is missing from the list, because another program holds its file. Quit Luma and start it again.".into()),
        n => said.push(format!("{n} swarms are missing from the list, because another program holds their files. Quit Luma and start it again.")),
    }
    (all, said)
}

/// In milliseconds since 1970.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64)
}

/// The swarm a run or chat of one belongs to, and which member it is.
pub fn place(id: &str) -> Option<(&str, usize)> {
    let (squad, who) = id.split_once('/').filter(|(squad, _)| squad.starts_with(MARK))?;
    Some((squad, who.parse().ok()?))
}

impl Board {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let goal = cx.new(|cx| TextareaState::new(window, cx).placeholder("What should the swarm do?").auto_grow(4, 14).submit_on_enter(true));
        let _typing = cx.subscribe_in(&goal, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { shift: false, .. } if !this.covered() => this.start_squad(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        let (mut all, unread) = read_all(&shelf());
        // The window cannot show a message before it is built.
        cx.defer_in(window, |this, window, cx| unread.into_iter().for_each(|why| this.fail(why, window, cx)));
        // Also when Luma had no time to say so itself.
        all.iter_mut().for_each(|s| s.pause(Why::Closed));
        let wait = wait::Wait::new(&all, window, cx);
        all.sort_by_key(|s| std::cmp::Reverse(s.at));
        Self { all, shown: None, goal, size: 8, lead: String::new(), mode: Mode::Ask, from: None, judged: vec![], with: vec![], lending: vec![], lent: HashMap::new(), away: vec![], making: vec![], most: MOST, wait, plan: plan::Plan::new(window, cx), _typing }
    }

    pub fn find(&self, id: &str) -> Option<&Squad> {
        self.all.iter().find(|s| s.id == id)
    }

    /// Whether the history still looks if the last answer of a swarm was a refusal.
    pub fn judges(&self, id: &str) -> bool {
        self.judged.iter().any(|j| j == id)
    }

    /// Whether a swarm waits for its folder.
    pub fn waits_for_folder(&self, s: &Squad) -> bool {
        s.active() && self.away.contains(&s.id) && !crate::folders::there(s.place())
    }

    /// The swarms that waited for their folder, now that it is there.
    pub fn folder_back(&self) -> Vec<String> {
        let there = |s: &Squad| s.active() && !crate::folders::awaited(s.place()) && crate::folders::there(s.place());
        self.away.iter().filter(|id| self.find(id).is_some_and(there)).cloned().collect()
    }

    /// What is still done before it can go on.
    fn readying(&self, s: &Squad) -> Option<&'static str> {
        if self.making.contains(&s.id) { Some(COPYING) } else { self.lending.contains(&s.id).then_some(READYING) }
    }

    pub fn busy(&self) -> bool {
        self.all.iter().any(Squad::at_work)
    }

    /// Whether a swarm works in this folder, above it or below it.
    pub fn at_work(&self, folder: &str) -> bool {
        self.all.iter().any(|s| s.at_work() && crate::undo::overlap(s.place(), folder))
    }

    /// How many models of this project's swarms are answering.
    pub fn working(&self, project: Option<&String>) -> usize {
        self.all.iter().filter(|s| Some(&s.project) == project).map(Squad::working).sum()
    }
}

fn phase(s: &Squad) -> String {
    match s.phase {
        Phase::Planning if s.plans_again() => "The lead is planning again".into(),
        Phase::Planning => "The lead is planning".into(),
        Phase::Working if s.alone.is_some() => "Working".into(),
        Phase::Working => format!("{} of {} agents finished", s.agents.iter().filter(|a| !matches!(a.state, State::Waiting | State::Running)).count(), s.agents.len()),
        Phase::Finishing => "The lead is joining the parts".into(),
        Phase::Paused if s.shows_plan() => format!("Plan ready, {}", plan::agents(s.agents.len())),
        Phase::Paused => {
            let why = match s.pause.as_ref().map(|p| p.why).unwrap_or_default() {
                Why::Closed => "Interrupted",
                Why::Limit => "Waits for a limit",
                Why::Refused | Why::Plan => "Waits for you",
                Why::Asked => "Paused",
            };
            format!("{why}, {}", wait::far(s))
        }
        Phase::Done => "Done".into(),
        _ if s.stopped() => "Stopped".into(),
        _ => "Failed".into(),
    }
}

/// Under the form, if a swarm is at work in the folder already.
const BESIDE: &str = "Another swarm is at work in this folder now. Both would change the same files.";
/// Under the state of a swarm.
const AWAY: &str = "The folder is gone or does not answer. The swarm goes on once it is there again.";
const READYING: &str = "Getting the skill ready…";
const COPYING: &str = "Copying the folder…";
/// Under the form, for a swarm that will work in a copy.
const APART: &str = "The agents change a copy of this folder. When they are done you look at the changes, and apply or discard them. What Git ignores is not in the copy, such as installed packages.";

/// A title that fits on a button.
fn cut(title: &str) -> String {
    title.char_indices().nth(40).map_or_else(|| title.into(), |(at, _)| format!("{}…", title[..at].trim_end()))
}

/// The picked skills, and the one that the goal named.
fn and_also(mut with: Vec<String>, skill: Option<String>) -> Vec<String> {
    with.extend(skill.filter(|skill| !with.contains(skill)));
    with
}

pub fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().into()
}

/// The skill whose name a goal starts with, and what is left of the goal. `own` are the names of the person's skills, which
/// come first, and `why` is what keeps an added one from being used that is not among the ready ones. One that still has a
/// problem is taken: right after the start all of them do, and whoever makes them ready says so if it stays.
fn begins(goal: &str, own: &[&str], ready: &[Ready], why: &dyn Fn(&str) -> Option<String>) -> Result<(String, Option<String>), String> {
    let Some(rest) = goal.strip_prefix('/') else { return Ok((goal.into(), None)) };
    let rest = rest.strip_prefix("skill:").unwrap_or(rest);
    // One of the person's own can have a name with spaces.
    let named = |name: &&&str| rest.get(..name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name)) && !rest[name.len()..].starts_with(|c: char| !c.is_whitespace());
    if let Some(name) = own.iter().filter(named).max_by_key(|name| name.len()) {
        return Ok((rest[name.len()..].trim().into(), Some(name.to_string())));
    }
    let (name, left) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let is = |one: &str| one.eq_ignore_ascii_case(name);
    match ready.iter().find(|r| is(&r.name)).or_else(|| ready.iter().find(|r| is(&r.second))) {
        Some(r) if r.command => Err(format!("/{} only works in a chat.", r.name)),
        Some(r) if own.iter().any(|own| own.eq_ignore_ascii_case(&r.name)) => Err(format!("Your own skill {} has the same name, and a swarm would use that one.", r.name)),
        Some(r) => Ok((left.trim().into(), Some(r.name.clone()))),
        None => why(name).map_or_else(|| Ok((goal.into(), None)), Err),
    }
}

/// Those of the picked skills that the person still has and did not switch off. `late` are those that were added after they
/// were picked: another one, whatever it is called.
fn still(with: &[String], own: &[&str], ready: &[Ready], late: &dyn Fn(&Ready) -> bool) -> Vec<String> {
    let there = |name: &&String| own.contains(&name.as_str()) || ready.iter().any(|r| !r.command && r.name == **name && !late(r));
    with.iter().filter(there).cloned().collect()
}

/// What the skills of a swarm need before it goes on.
#[derive(Debug, PartialEq)]
enum Lend {
    Nothing,
    /// The person's own were not read yet, so nobody knows which ones there are.
    Soon,
    /// They are being made ready. No member starts before that.
    Wait,
    Give,
}

/// `there` are those of its skills that it may have by now. It is given them again whenever they are others than it has, so
/// that no member starts with one that was switched off meanwhile.
fn lend(s: &Squad, there: &[String], read: bool, lending: &[String], lent: &HashMap<String, Vec<String>>) -> Lend {
    match () {
        _ if !s.active() || s.with.is_empty() => Lend::Nothing,
        _ if !read => Lend::Soon,
        _ if lending.contains(&s.id) => Lend::Wait,
        _ if lent.get(&s.id).is_some_and(|has| has == there) => Lend::Nothing,
        _ => Lend::Give,
    }
}

/// What a page says of the skills of a swarm: the titles of those it has, and the names of those that are gone since.
fn with_words(has: &[String], gone: &[String]) -> String {
    let has = (!has.is_empty()).then(|| format!("with {}", wait::list(has)));
    let gone = (!gone.is_empty()).then(|| format!("without {}, which {} off or gone", wait::list(gone), if gone.len() == 1 { "is" } else { "are" }));
    has.into_iter().chain(gone).collect::<Vec<_>>().join(", ")
}

/// A button with a list to pick from.
fn pick(id: &'static str, label: String, choices: Vec<(String, String)>, now: &str, view: &Entity<Luma>, set: fn(&mut Luma, &str)) -> impl IntoElement + use<> {
    let (view, now) = (view.clone(), now.to_string());
    button(id, label).ghost().dropdown_caret(true).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
        choices.iter().fold(menu.scrollable(true).max_h(px(360.)), |menu, (value, name)| {
            let (view, value) = (view.clone(), value.clone());
            menu.item(PopupMenuItem::new(name.clone()).checked(value == now).on_click(move |_, _, cx| view.update(cx, |this, cx| {
                set(this, &value);
                cx.notify();
            })))
        })
    })
}

impl Luma {
    /// The routes that have a model now.
    pub(crate) fn ready_ways(&self) -> Vec<Way> {
        Self::ways_of(&self.state.snapshot)
    }

    fn ways_of(snapshot: &hub::Snapshot) -> Vec<Way> {
        let spare_too = snapshot.settings.auto_fallback;
        let way = |(id, route): (&String, &hub::Route)| {
            let mut models = route.resolved.chain.iter().filter(|s| s.ready && snapshot.has(&s.provider, &s.model));
            let main = models.next()?;
            let model = format!("{}/{}", main.provider, main.model);
            let paid = wait::by_key(snapshot, &main.provider);
            let fallen = route.resolved.chain.first().filter(|f| paid && f.provider != main.provider && of_plan(&f.provider)).map(|f| wait::seller(snapshot, &format!("{}/{}", f.provider, f.model)));
            let other = models.map(|s| (format!("{}/{}", s.provider, s.model), wait::by_key(snapshot, &s.provider), &s.provider)).find(|o| o.0 != model && wait::may_follow(&main.provider, o.2)).map(|o| (o.0, o.1));
            // Unasked, nothing that is paid by use takes over from a plan.
            let spare = other.clone().filter(|o| spare_too && (paid || !o.1)).map(|o| o.0);
            let name = if route.label.is_empty() { id.clone() } else { route.label.clone() };
            Some(Way { id: id.clone(), name, model, paid, fallen, spare, other, hint: route.system_hint.clone().unwrap_or_default(), effort: route.effort.clone().unwrap_or_default() })
        };
        snapshot.categories.iter().filter_map(way).collect()
    }

    /// Why a swarm needs a yes before it starts: a plan it counts on cannot be used, and a key would be paid in its place.
    pub fn key_instead(&self, lead: Option<&str>, plan_first: bool) -> Option<String> {
        let ways = self.ready_ways();
        let lead = lead.map_or_else(|| self.lead_way(&ways), |id| ways.iter().find(|w| w.id == id).cloned())?;
        key_question(&lead, &ways, plan_first)
    }

    fn lead_way(&self, ways: &[Way]) -> Option<Way> {
        let find = |id: &str| ways.iter().find(|w| w.id == id);
        find(&self.board.lead).or_else(|| LEADS.iter().find_map(|id| find(id))).or(ways.first()).cloned()
    }

    /// The model that would lead a swarm started without a pick, and whether it is paid by use.
    pub fn lead_of_next(&self) -> Option<(String, bool)> {
        self.lead_way(&self.ready_ways()).map(|way| (way.model.rsplit('/').next().unwrap_or_default().to_string(), way.paid))
    }

    /// What keeps a lead from being found.
    pub(crate) fn no_lead(&self) -> &'static str {
        if self.state.snapshot.choices().is_empty() { self.apikeys_none() } else { "No route uses a model you have. Pick one for a route on the Routing page." }
    }

    /// Puts a new swarm on the board, and gives its name. `go_on` sets it to work. Without a goal of its own it goes on
    /// with that of the swarm it continues. `with` are the skills that the person picked for it.
    #[allow(clippy::too_many_arguments)]
    fn add_squad(&mut self, project: String, mut goal: String, with: Vec<String>, mode: Mode, size: usize, plan_first: bool, lead: Way, from: Option<&str>) -> Result<String, String> {
        let from = from.and_then(|id| self.board.find(id));
        if goal.is_empty() {
            goal = from.map_or(String::new(), |s| s.goal.clone());
        }
        if goal.is_empty() {
            return Err("Say what the swarm should do.".into());
        }
        let there = self.skills_there(&with, now());
        if let Some(gone) = with.iter().find(|name| !there.contains(name)) {
            return Err(self.skill_gone(gone));
        }
        let earlier = from.map(Squad::story);
        let id = format!("{MARK}{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let lead = Member { title: "Lead".into(), route: lead.id, model: lead.model, ..Default::default() };
        self.board.all.insert(0, Squad { id: id.clone(), project, goal, earlier, with, mode, size, plan_first, at: now(), lead, notes_on: self.parts.swarmwatch.notes(), ..Default::default() });
        Ok(id)
    }

    /// Starts a single agent that works in a copy of the folder. It has no lead, so nobody but it uses tokens.
    pub fn start_alone(&mut self, project: String, title: &str, task: String, route: &str, effort: String, mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let ways = self.ready_ways();
        let of = |id: &str| ways.iter().find(|w| w.id == id).cloned();
        let way = if route == "auto" { of("coding").or_else(|| self.lead_way(&ways)) } else { of(route) }.ok_or_else(|| self.no_lead().to_string())?;
        let id = self.add_squad(project, task.clone(), vec![], mode, 1, false, way.clone(), None)?;
        let Some(s) = self.board.all.iter_mut().find(|s| s.id == id) else { return Ok(()) };
        let title: String = first_line(if title.is_empty() { &task } else { title }).chars().take(60).collect();
        s.agents = vec![Member { title, route: way.id, task, model: way.model, ..Default::default() }];
        (s.phase, s.lead.state, s.alone) = (Phase::Working, State::Done, Some(effort));
        self.put_apart(&id);
        (self.board.from, self.board.shown) = (None, Some(id.clone()));
        self.swarm.view = View::Board;
        self.keep_squad(&id, window, cx);
        self.go_on(&id, window, cx);
        self.mix_squads();
        cx.notify();
        Ok(())
    }

    fn start_squad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let empty = self.board.goal.read(cx).value().trim().is_empty() && self.continued().is_none();
        let ask = self.key_instead(None, self.board.plan.first(self.board.size)).filter(|_| !empty && self.project().is_some());
        match ask {
            // The goal stays in its box until then.
            Some(why) => self.confirm("Start on an API key?", why, "Start on the API key", Self::start_squad_now, cx),
            None => self.start_squad_now(window, cx),
        }
    }

    fn start_squad_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(project), Some(lead)) = (self.project(), self.lead_way(&self.ready_ways())) else { return };
        let (goal, from) = (self.board.goal.read(cx).value().trim().to_string(), self.continued().map(|s| s.id.clone()));
        let (size, plan_first) = (self.board.size, self.board.plan.first(self.board.size));
        // The button says it when there is no goal.
        if goal.is_empty() && from.is_none() {
            return;
        }
        let begun = self.goal_skill(&goal).and_then(|(goal, skill)| {
            let with = and_also(self.board.with.clone(), skill);
            self.add_squad(project.display().to_string(), goal, with, self.board.mode, size, plan_first, lead, from.as_deref())
        });
        let id = match begun {
            Ok(id) => id,
            Err(why) => return self.fail(why, window, cx),
        };
        if self.board.plan.apart() {
            self.put_apart(&id);
        }
        (self.board.from, self.board.shown) = (None, Some(id.clone()));
        self.board.with.clear();
        self.board.goal.update(cx, |goal, cx| goal.set_value("", window, cx));
        self.go_on(&id, window, cx);
    }

    /// The swarm that the next one goes on from. It is one of the open folder, whatever was picked before in another.
    fn continued(&self) -> Option<&Squad> {
        let s = self.board.find(self.board.from.as_ref()?)?;
        (s.can_follow() && self.saved.project.as_ref() == Some(&s.project)).then_some(s)
    }

    /// Shows the start of a swarm that goes on from no other.
    pub fn new_squad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_fresh();
        self.show_squad(None, window, cx);
    }

    /// The next one goes on from no other, and so without the skills of that one.
    fn start_fresh(&mut self) {
        if self.board.from.take().is_some() {
            self.board.with.clear();
        }
    }

    /// Those of the skills that were picked at that time that are still there and on.
    fn skills_there(&self, with: &[String], at: u64) -> Vec<String> {
        let own: Vec<_> = self.skills_on().into_iter().map(|s| s.name.as_str()).collect();
        still(with, &own, self.market_ready(), &|r| self.market_pack(&r.pack).is_none_or(|pack| pack.added.saturating_mul(1000) > at))
    }

    /// Why one of them is not among those.
    fn skill_gone(&self, name: &str) -> String {
        self.market_said(name, "").and_then(Result::err).unwrap_or_else(|| format!("There is no skill called {name} any more."))
    }

    /// What a page says of the skills of a swarm, or nothing if none were picked.
    fn skill_words(&self, s: &Squad) -> Option<String> {
        let there = if s.over() || !self.skills_known() { s.with.clone() } else { self.skills_there(&s.with, s.at) };
        let gone: Vec<_> = s.with.iter().filter(|name| !there.contains(name)).cloned().collect();
        (!s.with.is_empty()).then(|| with_words(&self.skill_titles(&there), &gone))
    }

    /// What a page calls these skills.
    fn skill_titles(&self, with: &[String]) -> Vec<String> {
        with.iter().map(|name| self.market_title(name)).collect()
    }

    /// Takes the name of a skill off the start of a goal that the person wrote. Anything else that starts with `/` stays.
    fn goal_skill(&self, goal: &str) -> Result<(String, Option<String>), String> {
        let own: Vec<_> = self.skills_on().into_iter().map(|s| s.name.as_str()).collect();
        begins(goal, &own, self.market_ready(), &|name| self.market_said(name, "").and_then(Result::err))
    }

    /// Whether it starts with the name of a skill, also of one that cannot be used now.
    pub fn starts_with_skill(&self, goal: &str) -> bool {
        !matches!(self.goal_skill(goal), Ok((_, None)))
    }

    /// Makes these skills ready for the members of a swarm. It goes on once they are.
    fn lend_skills(&mut self, id: &str, there: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.board.find(id) else { return };
        // One that has begun does without those that are gone, or hours of work would be lost.
        if let Some(gone) = s.with.iter().find(|name| s.lead.started == 0 && !there.contains(name)) {
            let why = self.skill_gone(gone);
            self.board.all.iter_mut().filter(|s| s.id == id).for_each(|s| s.fail(why.clone()));
            return self.go_on(id, window, cx);
        }
        let (id, ready) = (id.to_string(), self.market_lend(id, there.clone(), window, cx));
        self.board.lending.push(id.clone());
        cx.spawn_in(window, async move |this, cx| {
            let ready = ready.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.board.lending.retain(|one| *one != id);
                let Some(s) = this.board.all.iter_mut().find(|s| s.id == id && !s.over()) else {
                    // It was stopped before it began.
                    return this.market_lend(&id, vec![], window, cx).detach();
                };
                match ready {
                    Ok(()) => drop(this.board.lent.insert(id.clone(), there)),
                    // One that waits asks for them again when it goes on.
                    Err(_) if !s.active() => {}
                    Err(why) if s.lead.started == 0 => s.fail(why),
                    // What it has done stays, and the person can have it go on.
                    Err(why) => {
                        let goal: String = first_line(&s.goal).chars().take(80).collect();
                        s.hold(format!("{why} Press Go on when it is there. To go on without the skill, switch it off under Skills, plugins."));
                        this.tell_windows(&id, &goal, News::Asks, window.is_window_active(), cx);
                        this.fail(format!("The swarm waits: {why}"), window, cx);
                    }
                }
                this.go_on(&id, window, cx);
            });
        })
        .detach();
    }

    /// Starts a swarm for a goal that the person wrote. Only such a goal may begin with the `/name` of a skill: one that a
    /// model or another program sends must not take up a skill that waits for the person.
    #[allow(clippy::too_many_arguments)]
    pub fn start_swarm_said(&mut self, folder: &str, goal: String, with: Vec<String>, mode: Mode, size: usize, plan_first: bool, lead: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        let (goal, skill) = self.goal_skill(&goal)?;
        self.start_swarm_with(folder, goal, and_also(with, skill), mode, size, plan_first, lead, window, cx)
    }

    /// Starts a swarm for a part of Luma, and gives its id. The page stays as it is. With `plan_first` the person sees
    /// the plan before an agent starts.
    #[allow(clippy::too_many_arguments)]
    pub fn start_swarm(&mut self, folder: &str, goal: String, mode: Mode, size: usize, plan_first: bool, lead: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        self.start_swarm_with(folder, goal, vec![], mode, size, plan_first, lead, window, cx)
    }

    #[allow(clippy::too_many_arguments)]
    fn start_swarm_with(&mut self, folder: &str, goal: String, with: Vec<String>, mode: Mode, size: usize, plan_first: bool, lead: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        if crate::folders::look(folder) != crate::folders::Is::There {
            return Err("This folder is not there any more.".into());
        }
        let ways = self.ready_ways();
        let lead = match lead {
            Some(id) => ways.into_iter().find(|w| w.id == id),
            None => self.lead_way(&ways),
        };
        let id = self.add_squad(folder.into(), goal, with, mode, size, plan_first, lead.ok_or(self.no_lead())?, None)?;
        self.go_on(&id, window, cx);
        match self.board.find(&id) {
            Some(s) if s.phase == Phase::Failed => Err(s.error.clone().unwrap_or_else(|| "The swarm could not start.".into())),
            _ => Ok(id),
        }
    }

    /// How many agents of a swarm work at the same time.
    pub fn at_once(&self) -> usize {
        (self.state.snapshot.settings.default_concurrency as usize).clamp(1, AT_ONCE)
    }

    /// Sends what is due in a swarm, and keeps its state.
    pub fn go_on(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.board.wait.found.retain(|f| f != id);
        let ways = self.ready_ways();
        let Some(s) = self.board.find(id) else { return };
        // The next ones would get a refusal as the result of a part. It goes on once the history has looked.
        if self.board.judged.iter().any(|j| j == id) {
            self.mix_squads();
            return cx.notify();
        }
        if s.active() && s.apart.as_ref().is_some_and(|a| a.state == Copied::Due) {
            self.make_apart(id, window, cx);
            self.keep_squad(id, window, cx);
            self.mix_squads();
            return cx.notify();
        }
        let there = self.skills_there(&s.with, s.at);
        let step = lend(s, &there, self.skills_known(), &self.board.lending, &self.board.lent);
        if step != Lend::Nothing {
            match step {
                Lend::Give => self.lend_skills(id, there, window, cx),
                Lend::Soon => self.go_on_soon(id, Duration::from_millis(300), window, cx),
                _ => {}
            }
            self.keep_squad(id, window, cx);
            self.mix_squads();
            return cx.notify();
        }
        let (waited, kept, spent) = (s.phase == Phase::Paused, self.kept_models(s), crate::spent::of_ways(&ways));
        if let Some(s) = self.board.all.iter_mut().find(|s| s.id == id) {
            s.spare(kept);
            s.usable = there;
            s.forget_back(now());
            s.knows_spent(&spent, &ways);
        }
        self.board.away.retain(|a| a != id);
        'sending: loop {
            let room = self.watch_room(id);
            let Some(s) = self.board.all.iter_mut().find(|s| s.id == id) else { return };
            // To send into a folder that does not answer would look like a failure of the agents.
            if s.active() && (crate::folders::awaited(s.place()) || !crate::folders::there(s.place())) {
                self.board.away.push(id.into());
                break;
            }
            let jobs = s.due_in(&room, &ways);
            if jobs.is_empty() {
                break;
            }
            let mut jobs = jobs.into_iter();
            while let Some(job) = jobs.next() {
                let Some(s) = self.board.all.iter_mut().find(|s| s.id == id) else { return };
                let (project, apart, notes) = (s.project.clone(), s.apart.clone(), s.notes_on && job.who > 0);
                let Some(m) = s.member_mut(job.who) else { continue };
                let begun = !m.chat.is_empty();
                if !begun {
                    m.chat = uuid::Uuid::new_v4().to_string();
                }
                // An agent that begins again may have waited for hours.
                if job.who > 0 || m.started == 0 {
                    m.started = now();
                }
                // It may have ended an earlier round. Until this one ends too, its program is needed.
                m.ended = 0;
                let (model, route) = (m.model.clone(), m.route.clone());
                let known = Known { id: m.chat.clone(), title: m.title.clone(), project, model: model.clone(), mode: job.mode, swarm: format!("{id}/{}", job.who), notes, apart, ..Default::default() };
                let chat = known.id.clone();
                self.keep_member(known, begun);
                if let Some(chat) = self.chat_mut(&chat) {
                    chat.set_mode(job.mode);
                }
                let alone = self.board.find(id).and_then(|s| s.alone.clone());
                let effort = match alone.as_deref().unwrap_or(ways.iter().find(|w| w.id == route).map_or("", |w| w.effort.as_str())) {
                    "fast" | "low" => "low",
                    "deep" | "high" => "high",
                    _ => "medium",
                };
                let text = job.prompt.clone();
                // What is paid by use needs a yes in the job that this swarm belongs to.
                if let Err(why) = self.jobs_let(id, &model).and_then(|()| self.tell(&chat, &model, Say { text, about: job.about.clone(), effort: Some(effort), pictures: vec![] }, window, cx))
                    && let Some(s) = self.board.all.iter_mut().find(|s| s.id == id)
                {
                    if !crate::folders::there(s.place()) {
                        std::iter::once(job).chain(jobs).for_each(|job| s.not_sent(job.who, &job.prompt));
                        self.board.away.push(id.into());
                        break 'sending;
                    }
                    s.unsent(job.who, &job.prompt);
                    s.ended(job.who, Outcome { state: State::Failed, error: Some(why), ..Default::default() }, &ways);
                }
            }
        }
        let Some(s) = self.board.all.iter_mut().find(|s| s.id == id) else { return };
        if s.phase == Phase::Paused {
            if s.by_itself && !s.pause.as_ref().is_some_and(|p| p.next.is_some()) {
                s.wait_by_itself(now());
            }
            // It may wait for hours.
            let chats: Vec<_> = s.members().map(|m| m.chat.clone()).collect();
            self.chats.iter_mut().filter(|c| chats.contains(&c.known.id) && !c.running() && !c.loading()).for_each(Chat::rest);
            if !waited {
                self.tell_wait(id, window, cx);
            }
        }
        let Some(s) = self.board.find(id) else { return };
        let opens = |m: &Member| m.state == State::Waiting && self.chats.iter().any(|c| c.known.id == m.chat && c.loading());
        if s.active() && s.members().any(opens) {
            self.go_on_soon(id, Duration::from_millis(300), window, cx);
        }
        if s.over() {
            let goal: String = first_line(&s.goal).chars().take(80).collect();
            let alone = s.alone.is_some();
            match s.phase {
                Phase::Done => {
                    if !self.ends_later(id) {
                        self.tell_windows(id, &goal, News::Done, window.is_window_active(), cx);
                    }
                    self.say(format!("The {} finished: {goal}", if alone { "agent" } else { "swarm" }), window, cx);
                }
                Phase::Failed if !s.stopped() => {
                    self.tell_windows(id, &goal, News::Failed, window.is_window_active(), cx);
                    self.fail(format!("The {} failed: {goal}", if alone { "agent" } else { "swarm" }), window, cx);
                }
                _ => {}
            }
            // Nobody needs their programs now. Those that still wind down let go of theirs when they are done.
            let chats: Vec<_> = s.members().map(|m| m.chat.clone()).collect();
            self.chats.iter_mut().filter(|c| chats.contains(&c.known.id) && !c.running() && !c.loading()).for_each(Chat::rest);
        }
        let ended = s.over().then(|| matches!(s.phase, Phase::Done));
        if ended.is_some() && !s.with.is_empty() {
            self.board.lent.remove(id);
            self.market_lend(id, vec![], window, cx).detach();
        }
        self.keep_squad(id, window, cx);
        self.happened(Event::Swarm { swarm: id }, window, cx);
        if let Some(well) = ended {
            self.happened(Event::SwarmEnded { swarm: id, well }, window, cx);
        }
        self.mix_squads();
        cx.notify();
    }

    /// Takes back what swarms were lent that ended while Luma could not write that down.
    pub fn end_loans(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lent = &self.parts.market.kept.now.lent;
        let over: Vec<_> = self.board.all.iter().filter(|s| s.over() && lent.contains_key(&s.id)).map(|s| s.id.clone()).collect();
        for id in over {
            self.market_lend(&id, vec![], window, cx).detach();
        }
    }

    /// The same a little later, unless it is over by then.
    fn go_on_soon(&self, id: &str, wait: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.board.find(&id).is_some_and(|s| !s.over()) {
                    this.go_on(&id, window, cx);
                }
            });
        })
        .detach();
    }

    /// Has a swarm that was just added work in a copy of its folder. One that only reads needs none.
    fn put_apart(&mut self, id: &str) {
        if let Some(s) = self.board.all.iter_mut().find(|s| s.id == id && s.mode != Mode::Read) {
            s.apart = Some(Apart::due(id, &s.project));
        }
    }

    /// Makes the copy in which a swarm works, and has it go on after that.
    fn make_apart(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((project, place)) = self.board.find(id).and_then(|s| Some((s.project.clone(), s.apart.as_ref()?.place.clone()))) else { return };
        if self.board.making.iter().any(|m| m == id) {
            return;
        }
        self.board.making.push(id.into());
        let (id, own) = (id.to_string(), project.clone());
        let made = cx.background_spawn(crate::undo::with(&project, move |shelf| crate::apart::make(shelf, &own, Path::new(&place))));
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.board.making.retain(|m| *m != id);
                let Some(s) = this.board.all.iter_mut().find(|s| s.id == id) else { return };
                let Some(apart) = &mut s.apart else { return };
                match made {
                    Ok(lacks) => (apart.state, apart.lacks) = (Copied::There, lacks),
                    Err(why) => s.fail(crate::apart::unmade(&why)),
                }
                this.go_on(&id, window, cx);
            });
        })
        .detach();
    }

    /// Nothing waits in the copy of a swarm any more. From now on its members work in the folder itself, and the copy is
    /// deleted once their programs let go of it.
    pub fn end_apart(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(apart) = self.board.all.iter_mut().find(|s| s.id == id).and_then(|s| s.apart.as_mut()) else { return };
        crate::apart::over(&apart.place);
        apart.state = Copied::Over;
        let apart = apart.clone();
        let own = |k: &Known| place(&k.swarm).is_some_and(|(of, _)| of == id);
        for chat in self.chats.iter_mut().filter(|c| own(&c.known)) {
            chat.known.apart = Some(apart.clone());
            chat.rest();
        }
        self.saved.chats.iter_mut().filter(|k| own(k)).for_each(|k| k.apart = Some(apart.clone()));
        self.save(window, cx);
        self.keep_squad(id, window, cx);
        cx.background_spawn(async { crate::apart::sweep(&hub::home()) }).detach();
    }

    pub fn keep_squad(&self, id: &str, window: &mut Window, cx: &mut App) {
        let Some(s) = self.board.find(id) else { return };
        let kept = std::fs::create_dir_all(shelf()).and_then(|()| hub::put(&shelf().join(format!("{id}.json")), &serde_json::to_vec_pretty(s)?));
        if let Err(error) = kept {
            self.fail(format!("The swarm could not be saved: {error}"), window, cx);
        }
    }

    /// A folder has another place or name. Swarms in folders above or below it stay where they are.
    pub fn squads_moved(&mut self, from: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut moved = vec![];
        for s in self.board.all.iter_mut().filter(|s| s.project == from) {
            s.project = to.into();
            if let Some(apart) = &s.apart {
                crate::apart::moved(&apart.place, to);
            }
            moved.push(s.id.clone());
        }
        moved.iter().for_each(|id| self.keep_squad(id, window, cx));
        self.mix_squads();
        self.changed_moved(from, to, cx);
    }

    /// Runs after anything new in a chat: a swarm goes on when one of its members is done.
    pub fn member_heard(&mut self, chat: &str, turn: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_activity(chat);
        let Some(chat) = self.chat_mut(chat).filter(|c| !c.running()) else { return };
        let Some((id, who)) = place(&chat.known.swarm).map(|(id, who)| (id.to_string(), who)) else { return };
        let Some(mut out) = chat.outcome() else { return };
        // Its program is not needed until the next message.
        let chat = chat.known.id.clone();
        if out.fault == Fault::Limit && out.until.is_none() {
            let model = self.board.find(&id).and_then(|s| s.member(who)).map(|m| m.model.clone()).unwrap_or_default();
            out.until = self.back_at(&model);
        }
        // One from the past would have it tried again at once, over and over.
        out.until = out.until.map(|at| at.max(now()));
        let short = turn.is_some() && out.may_refuse();
        let fell = out.fault == Fault::Ended;
        let ways = self.ready_ways();
        let Some(s) = self.board.all.iter_mut().find(|s| s.id == id) else { return };
        // The swarm sends nothing to a chat that answers the person.
        let due = s.active() && s.member(who).is_some_and(|m| m.state == State::Waiting);
        let Some(m) = s.member_mut(who).filter(|m| m.chat == chat && (m.state == State::Running || m.ended < m.started)) else {
            return if due { self.go_on(&id, window, cx) };
        };
        m.ended = now();
        let late = m.state != State::Running || s.over();
        s.ended(who, Outcome { turn, ..out }, &ways);
        if late {
            if let Some(chat) = self.chat_mut(&chat) {
                chat.rest();
            }
            self.keep_squad(&id, window, cx);
            self.mix_squads();
            return if due { self.go_on(&id, window, cx) };
        }
        // A lead that would not join the parts did not finish them, and nobody is told so before that is known.
        let (shows, judge) = (s.shows_plan(), short && (who > 0 || s.phase == Phase::Done) || s.second_try());
        if fell && s.member(who).is_some_and(|m| m.state == State::Waiting) {
            self.keep_squad(&id, window, cx);
            self.mix_squads();
            // When the computer shuts down the programs of all agents end, and Luma right after them.
            return self.go_on_soon(&id, Duration::from_secs(3), window, cx);
        }
        if s.member(who).is_some_and(|m| m.state != State::Waiting) && !(who == 0 && s.phase == Phase::Planning) {
            if let Some(chat) = self.chat_mut(&chat) {
                chat.rest();
            }
        }
        if judge {
            self.keep_squad(&id, window, cx);
            self.mix_squads();
            return self.go_on_judged(&id, window, cx);
        }
        self.go_on(&id, window, cx);
        if shows {
            self.tell_wait(&id, window, cx);
        }
    }

    /// Goes on once the history has looked at an answer. If it was a refusal, the lead is not asked again, and no other
    /// agent gets it as the result of a part. The history answers in turn, so whatever it is asked now comes after what it
    /// says about that.
    fn go_on_judged(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (id, looked) = (id.to_string(), self.history.ask(serde_json::json!({ "op": "refusal", "refusal": 0 })));
        self.board.judged.push(id.clone());
        let late = cx.background_executor().timer(PATIENCE);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(looked) = looked {
                select(looked, late).await;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                let judged = &mut this.board.judged;
                judged.iter().position(|j| *j == id).map(|at| judged.remove(at));
                this.go_on(&id, window, cx);
            });
        })
        .detach();
    }

    /// Stops a swarm. One whose lead plans again has the plan from before then, so that one click never loses it.
    pub fn stop_squad(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.board.all.iter_mut().find(|s| s.id == id) {
            // It is there once the lead has stopped.
            Some(s) if s.plans_again() && s.lead.state == State::Running => self.stop_member(&format!("{id}/0"), window, cx),
            Some(s) if s.plans_again() => {
                s.keep_plan();
                self.go_on(id, window, cx);
            }
            _ => self.end_squad(id, window, cx),
        }
    }

    /// Ends a swarm for good.
    fn end_squad(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.board.all.iter_mut().find(|s| s.id == id) else { return };
        s.stop();
        let chats: Vec<_> = s.members().filter(|m| !m.chat.is_empty()).map(|m| m.chat.clone()).collect();
        for chat in chats {
            self.stop(chat, window, cx);
        }
        self.go_on(id, window, cx);
    }

    /// Takes away the ones of this project that ended, and says how many those were.
    pub fn forget_squads(&mut self) -> usize {
        let (project, before) = (self.saved.project.clone(), self.board.all.len());
        self.drop_squads(|s| Some(&s.project) == project.as_ref());
        before - self.board.all.len()
    }

    /// Takes away those of them that ended. One whose changes wait in a copy stays, for they are nowhere else.
    fn drop_squads(&mut self, these: impl Fn(&Squad) -> bool) {
        self.board.all.retain(|s| {
            let keep = !s.over() || s.kept_apart() || !these(s);
            if !keep {
                let _ = std::fs::remove_file(shelf().join(format!("{}.json", s.id)));
                let _ = std::fs::remove_file(hub::package().join(format!("apart-{}.md", s.id)));
                if let Some(apart) = s.apart.as_ref().filter(|a| a.there()) {
                    crate::apart::over(&apart.place);
                    std::thread::spawn(|| crate::apart::sweep(&hub::home()));
                }
            }
            keep
        });
        self.mix_squads();
    }

    /// Whether a swarm still needs this chat for itself.
    pub fn in_swarm(&self, chat: &Chat) -> bool {
        place(&chat.known.swarm).and_then(|(id, _)| self.board.find(id)).is_some_and(|s| !s.over())
    }

    /// Whether a model of a swarm waits for an answer.
    pub fn squad_asks(&self) -> bool {
        self.chats.iter().any(|c| !c.known.swarm.is_empty() && Some(&c.known.project) == self.saved.project.as_ref() && c.asking() && !self.later_hides(&c.known))
    }

    /// Puts the members of this project's swarms among Luma's own runs.
    pub fn mix_squads(&mut self) {
        self.agents_cut_off();
        let here: Vec<&Squad> = self.board.all.iter().filter(|s| Some(&s.project) == self.saved.project.as_ref()).collect();
        let runs: Vec<_> = here.iter().flat_map(|s| s.members().enumerate().map(|(who, _)| self.member_run(s, who))).flatten().collect();
        let batch = |s: &&Squad| Batch { id: s.id.clone(), status: if s.active() { "running" } else if s.phase == Phase::Paused { "waiting" } else if s.phase == Phase::Failed && !s.stopped() { "error" } else { "ok" }.into() };
        let batches: Vec<_> = here.iter().map(batch).collect();
        let all = &mut self.state.snapshot.runs_summary;
        all.runs.retain(|r| !r.id.starts_with(MARK));
        all.swarms.retain(|s| !s.id.starts_with(MARK));
        if !runs.is_empty() {
            all.runs.extend(runs);
            all.runs.sort_by_key(|r| std::cmp::Reverse(r.start()));
        }
        all.swarms.splice(0..0, batches);
    }

    /// A member the way the page shows runs.
    fn member_run(&self, s: &Squad, who: usize) -> Option<Run> {
        let m = s.member(who).filter(|_| who > 0 || s.alone.is_none())?;
        let chat = self.chats.iter().find(|c| c.known.id == m.chat && !m.chat.is_empty());
        let live = chat.filter(|c| c.running());
        let out = live.and_then(Chat::outcome).unwrap_or_default();
        let state = s.state(who)?;
        let status = match state {
            State::Waiting => "waiting",
            State::Running => "running",
            State::Done => "ok",
            State::Failed => "error",
            State::Cancelled => "stopped",
            State::Skipped => "skipped",
        };
        let names = || m.after.iter().filter_map(|n| s.agents.get(*n)).filter(|a| a.state != State::Done && !a.left).map(|a| a.title.as_str()).collect::<Vec<_>>().join(", ");
        let doing = match state {
            State::Running => live.map(Chat::activity).unwrap_or_default(),
            State::Waiting if who == 0 && s.stage() == Phase::Working => "Waits for the agents".into(),
            State::Waiting if who > 0 && !names().is_empty() => format!("Waits for {}", names()),
            State::Waiting if live.is_some() && s.active() => "Answers you first".into(),
            State::Waiting => wait::held(s, m).unwrap_or("Waits for a free place").into(),
            State::Failed if m.refused => "The model refused this part".into(),
            State::Skipped if m.left => "The model refused this part, and you left it out".into(),
            _ => m.error.clone().unwrap_or_default(),
        };
        let (provider, model) = m.model.split_once('/').unwrap_or(("", &m.model));
        // When Luma ended meanwhile, nobody noted the end.
        let end = if m.state == State::Running { now() } else { m.ended.max(m.started) };
        Some(Run {
            id: format!("{}/{who}", s.id),
            swarm_id: s.id.clone(),
            task: m.title.clone(),
            status: status.into(),
            category: m.route.clone(),
            provider: provider.into(),
            profile: if m.spare { "fallback".into() } else { "omp".into() },
            model: model.into(),
            since: Some(if m.started > 0 { m.started } else { s.at } / 1000),
            duration_ms: if m.started > 0 { end.saturating_sub(m.started) } else { 0 },
            tokens: Tokens { input: m.tokens.0 + out.tokens.0, cache: m.tokens.1 + out.tokens.1, out: m.tokens.2 + out.tokens.2 },
            session_id: m.chat.clone(),
            current_action: doing,
            prompt_preview: if who == 0 { s.goal.clone() } else { m.task.clone() },
            ..Default::default()
        })
    }

    /// The same with its steps and texts.
    pub fn member_detail(&self, id: &str) -> Option<Run> {
        let (squad, who) = place(id)?;
        let s = self.board.find(squad)?;
        let m = s.member(who)?;
        let live = self.chats.iter().find(|c| c.known.id == m.chat && c.running()).and_then(Chat::outcome).unwrap_or_default();
        let step = |title: &String| {
            let (what, rest) = title.split_once(' ').unwrap_or((title, ""));
            Step { at: String::new(), what: what.into(), summary: rest.into() }
        };
        let run = self.member_run(s, who)?;
        Some(Run { prompt: run.prompt_preview.clone(), output: if live.reply.is_empty() { m.reply.clone() } else { live.reply }, steps: m.steps.iter().chain(&live.steps).map(step).collect(), ..run })
    }

    /// The model of a chat has answered. If it is a member's, it read what the person said to it with its last message.
    pub fn member_read(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, who)) = self.chats.iter().find(|c| c.known.id == chat).and_then(|c| place(&c.known.swarm)).map(|(id, who)| (id.to_string(), who)) else { return };
        if self.board.all.iter_mut().find(|s| s.id == id).is_some_and(|s| s.read(who)) {
            self.keep_squad(&id, window, cx);
            cx.notify();
        }
    }

    /// Shows what a member does now in its run.
    pub fn show_activity(&mut self, chat: &str) {
        let Some(chat) = self.chats.iter().find(|c| c.known.id == chat).filter(|c| c.running()) else { return };
        let (doing, out) = (chat.activity(), chat.outcome().unwrap_or_default());
        let Some((squad, who)) = place(&chat.known.swarm) else { return };
        let before = self.board.find(squad).and_then(|s| s.member(who)).map_or((0, 0, 0), |m| m.tokens);
        if let Some(run) = self.state.snapshot.runs_summary.runs.iter_mut().find(|r| r.id == chat.known.swarm) {
            run.current_action = doing;
            run.tokens = Tokens { input: before.0 + out.tokens.0, cache: before.1 + out.tokens.1, out: before.2 + out.tokens.2 };
        }
    }

    /// The chat of a run that belongs to a swarm, once it began.
    pub fn member_chat(&self, id: &str) -> Option<Known> {
        let (squad, who) = place(id)?;
        let s = self.board.find(squad)?;
        let m = s.member(who).filter(|m| !m.chat.is_empty())?;
        let mode = s.may(who);
        Some(Known { id: m.chat.clone(), title: m.title.clone(), project: s.project.clone(), model: m.model.clone(), mode, swarm: id.into(), notes: s.notes_on && who > 0, apart: s.apart.clone(), ..Default::default() })
    }

    /// Opens it.
    pub fn open_member(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(known) = self.member_chat(id) {
            self.open_chat(known, window, cx);
        }
    }

    /// Remembers what a member's chat may do from now on.
    pub fn keep_member_mode(&mut self, place_of: &str, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, who)) = place(place_of).map(|(id, who)| (id.to_string(), who)) else { return };
        if let Some(m) = self.board.all.iter_mut().find(|s| s.id == id).and_then(|s| s.member_mut(who)) {
            m.mode = Some(mode);
            self.keep_squad(&id, window, cx);
        }
    }

    /// What the person wrote for a swarm and did not send, before Luma closes.
    fn swarm_texts(&self, cx: &App) -> Option<String> {
        let there = |id: &str| self.board.find(id).is_some();
        let read = |text: &Entity<TextareaState>| text.read(cx).value().to_string();
        let (goal, words) = (read(&self.board.goal), self.board.wait.typed(cx, there) || self.board.plan.typed(cx, there) || self.parts.swarmwatch.typed(cx, there));
        let all = [
            (!goal.trim().is_empty()).then_some("The goal you are writing for a swarm is not started. Closing throws it away."),
            words.then_some("What you wrote for a swarm is not sent. Closing throws it away."),
            self.swarm.typed(cx).then_some("The task you are writing for an agent is not started. Closing throws it away."),
        ];
        let all: Vec<_> = all.into_iter().flatten().collect();
        (!all.is_empty()).then(|| all.join(" "))
    }

    /// What closing Luma does to the swarms at work.
    pub fn swarm_loses(&self) -> Option<&'static str> {
        self.board.busy().then_some("A swarm is still at work. It pauses, and you can go on with it next time.")
    }

    /// Has every swarm wait for another time, before the window closes and all chats end. It is written down first, so
    /// that what they say last changes nothing about it.
    pub fn stop_squads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<_> = self.board.all.iter().filter(|s| !s.over()).map(|s| s.id.clone()).collect();
        for id in ids {
            if let Some(s) = self.board.all.iter_mut().find(|s| s.id == id) {
                s.pause(Why::Closed);
            }
            self.keep_squad(&id, window, cx);
        }
        self.mix_squads();
    }

    pub fn stop_member(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let chat = place(id).and_then(|(squad, who)| self.board.find(squad)?.member(who)).map(|m| m.chat.clone());
        if let Some(chat) = chat {
            self.stop(chat, window, cx);
        }
    }

    pub fn show_squad(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        (self.page, self.swarm.view, self.board.shown) = (Page::Swarm, View::Board, id);
        if self.board.shown.is_none() {
            self.board.goal.update(cx, |goal, cx| goal.focus(window, cx));
        }
        cx.notify();
    }

    /// Above a chat that belongs to a swarm: whose it is, and the way back.
    pub fn member_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat()?;
        let (id, who) = place(&chat.known.swarm)?;
        let s = self.board.find(id)?;
        if self.agent_side() {
            // The name stands over it, and the box takes what the agent is told.
            let said = self.watch_tell_here(s, who, cx).0?;
            return Some(small().flex_none().px(px(22.)).py_2().truncate().child(said).into_any_element());
        }
        let (id, title) = (id.to_string(), if who == 0 { "The lead".into() } else { chat.known.title.clone() });
        let back = button("to-swarm", "Back to swarm").outline().on_click(cx.listener(move |this, _, window, cx| this.show_squad(Some(id.clone()), window, cx)));
        let bar = row().flex_none().gap_3().px(px(22.)).py_2().border_b_1().border_color(rgb(LINE)).child(back).child(div().flex_none().font_weight(FontWeight::MEDIUM).child(title));
        let (said, tell) = self.watch_tell_here(s, who, cx);
        Some(bar.child(small().flex_1().min_w_0().truncate().child(said.unwrap_or_else(|| first_line(&s.goal)))).children(tell).into_any_element())
    }

    /// The questions of a swarm's models, with who asks. The oldest comes first, so that a new one
    /// never takes the place of the one being read.
    fn squad_questions(&self, s: &Squad) -> Vec<(String, Ask)> {
        let of = |m: &Member| {
            let chat = self.chats.iter().find(|c| c.known.id == m.chat && !m.chat.is_empty());
            chat.into_iter().flat_map(|c| c.asks()).map(|ask| (m.title.clone(), ask.clone())).collect::<Vec<_>>()
        };
        let mut all: Vec<_> = s.members().flat_map(of).collect();
        all.sort_by_key(|(_, ask)| ask.at);
        all
    }

    /// The questions of one member, for the inspector.
    pub fn member_questions(&self, id: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let asks: Vec<Ask> = self.chats.iter().filter(|c| c.known.swarm == id).flat_map(|c| c.asks()).cloned().collect();
        let room = Room::now();
        let wide = if room.stacked() { room.page } else { room.side(340., 220., 190.).into() };
        self.first_ask(&asks, wide, cx)
    }

    pub fn board_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let here = |s: &&Squad| Some(&s.project) == self.saved.project.as_ref();
        let content = match self.board.shown.as_ref().and_then(|id| self.board.find(id)).filter(here) {
            Some(s) => self.squad_board(s, cx),
            None => self.squad_start(cx),
        };
        div().id("board").size_full().overflow_y_scroll().child(content).into_any_element()
    }

    fn squad_board(&self, s: &Squad, cx: &mut Context<Self>) -> Div {
        let id = s.id.clone();
        let lead = format!("{id}/0");
        let act = match s.phase {
            // Its buttons stand with what it waits for.
            Phase::Paused => None,
            _ if s.active() => {
                let paused = id.clone();
                let pause = button("pause-swarm", "Pause").ghost().tooltip("What runs may finish, but nothing new starts.").on_click(cx.listener(move |this, _, window, cx| {
                    if let Err(why) = this.go_way(&paused, "pause", window, cx) {
                        this.fail(why, window, cx);
                    }
                }));
                let stop = if s.plans_again() { button("keep-plan", "Keep the old plan").outline() } else { button("stop-swarm", "Stop all").danger() };
                Some(row().gap_1().child(pause).child(stop.on_click(cx.listener(move |this, _, window, cx| this.stop_squad(&id, window, cx)))).into_any_element())
            }
            // The changes are listed under what the lead said, which can be long.
            _ if s.kept_apart() => self.apply_button(s, "bring-top", cx),
            _ if !s.can_follow() => None,
            _ => Some(button("harder", "Swarm it harder").primary().on_click(cx.listener(move |this, _, window, cx| {
                this.board.from = Some(id.clone());
                this.board.with = this.board.find(&id).map(|s| this.skills_there(&s.with, s.at)).unwrap_or_default();
                this.show_squad(None, window, cx);
            })).into_any_element()),
        };
        let head = row()
            .gap_2()
            .child(button("all-swarms", "All swarms").ghost().on_click(cx.listener(|this, _, window, cx| this.new_squad(window, cx))))
            .child(div().flex_1())
            .children(act);
        let status = row()
            .gap_2()
            .when(s.at_work(), |d| d.child(Spinner::new().small().color(rgb(LIGHT).into())))
            // What it waits for stands right below, with its buttons.
            .when(s.phase != Phase::Paused, |d| d.child(div().flex_none().font_weight(FontWeight::MEDIUM).child(self.board.readying(s).map_or_else(|| phase(s), Into::into))))
            .child(small().min_w_0().truncate().child(format!("{} · {}", s.mode.name(), ago(s.at))))
            .when(s.alone.is_none(), |d| d.child(button("open-lead", "Open lead").ghost().on_click(cx.listener(move |this, _, window, cx| this.open_member(&lead, window, cx)))))
            .children(self.watch_tell_all(s, cx));
        // One at a time, so that the agents stay in view.
        let asks = self.squad_questions(s);
        let more = asks.len().saturating_sub(1);
        let first = asks.first().map(|(who, ask)| col().max_w(WIDTH).child(small().child(format!("{who} asks"))).child(self.ask_card(ask, Room::now().page.min(WIDTH.into()), cx)).children((more > 0).then(|| small().child(format!("{more} more {} after this one", if more == 1 { "waits" } else { "wait" })))));
        // In a small window its buttons are only in sight at the top.
        let (early, first) = if self.swarm.low || Room::now().stacked() { (first, None) } else { (None, first) };
        let summary = (!s.summary().is_empty()).then(|| {
            let view = cx.weak_entity();
            let open = move |url: &SharedString, _: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |this, cx| this.open_link(url, window, cx));
            };
            let text = TextView::markdown(SharedString::from(format!("summary-{}", s.id)), s.summary().to_string()).selectable(true).on_link_click(open);
            panel().max_w(WIDTH).p(px(14.)).children((s.phase != Phase::Done).then(|| small().pb_2().child("From before the last round"))).child(text)
        });
        let on_swarm: Vec<_> = ALL.iter().filter_map(|f| f.on_swarm).filter_map(|draw| draw(self, s, cx)).collect();
        let agents = if s.shows_plan() {
            self.plan_cards(s, cx)
        } else {
            let cells: Vec<_> = (1..=s.agents.len()).filter_map(|who| self.agent_cell(s, who, cx)).collect();
            // Empty ones keep the width of the last line's cards that of the others.
            let rest = (0..4).map(|_| div().h_0().flex_grow(1.).flex_basis(px(240.)).min_w(px(240.)));
            div().flex().flex_wrap().items_start().gap(px(10.)).children(cells).children(rest)
        };
        col()
            .p(px(14.))
            .gap(px(14.))
            .child(head)
            .children(early)
            .child(div().max_w(WIDTH).line_clamp(4).child(s.goal.clone()))
            .child(status)
            .children(self.board.waits_for_folder(s).then(|| small().text_color(rgb(WAIT)).child(AWAY)))
            .children(self.skill_words(s).map(|words| small().max_w(WIDTH).child(words.replacen('w', "W", 1))))
            .children(self.wait_view(s, cx))
            .children(self.unknown_plans(s))
            .children(s.error.clone().map(|e| col().gap_2().child(div().text_color(rgb(if s.stopped() { SOFT } else { BAD })).child(e)).children(self.part_buttons(s, 0, cx))))
            .children(first)
            .children(summary)
            .children(on_swarm)
            .child(agents)
    }

    /// One agent on the board. A click opens its chat.
    fn agent_cell(&self, s: &Squad, who: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (run, m) = (self.member_run(s, who)?, s.member(who)?);
        let asks = self.chats.iter().any(|c| c.known.id == m.chat && c.asking());
        let color = match m.state {
            State::Running if asks || self.watch_sign(s, who).is_some() => WAIT,
            State::Running => GOOD,
            State::Failed if m.undecided() && !s.over() => WAIT,
            State::Skipped if m.left => EDGE,
            State::Failed | State::Skipped => BAD,
            State::Done => GOOD,
            State::Waiting | State::Cancelled => EDGE,
        };
        let mark = if m.state == State::Running && !asks { Spinner::new().xsmall().color(rgb(LIGHT).into()).into_any_element() } else { dot(color).into_any_element() };
        let line = match m.state {
            State::Done if m.own => "Done, by you".into(),
            State::Done if m.declined => m.in_part().into(),
            State::Done => format!("Done, {} in, {} out", count(run.tokens.input + run.tokens.cache), count(run.tokens.out)),
            State::Cancelled => "Stopped".into(),
            _ => run.current_action.clone(),
        };
        let (id, started) = (run.id.clone(), !m.chat.is_empty());
        let paid = wait::by_key(&self.state.snapshot, &run.provider).then(|| small().flex_none().child("API key"));
        let card = col()
            .id(SharedString::from(format!("agent-{}", run.id)))
            .test_support()
            .aria_label(m.title.clone())
            .flex_grow(1.)
            .flex_basis(px(240.))
            .min_w(px(240.))
            .p_3()
            .gap(px(5.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(if color == WAIT { WAIT } else { LINE }))
            .bg(rgb(RAISED))
            .child(row().gap_2().child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(m.title.clone())).child(mark))
            .child(row().min_w_0().gap(px(6.)).child(mono().min_w_0().truncate().child(format!("{} · {}{}", run.category, run.model, if m.spare { " (fallback)" } else { "" }))).children(paid))
            .child(small().line_clamp(2).when(color == BAD, |d| d.text_color(rgb(BAD))).child(if line.is_empty() { "Failed".to_string() } else { line }))
            .children(Some(s.held_up(who)).filter(|n| *n > 0).map(|n| small().child(if n == 1 { "1 part waits for it".to_string() } else { format!("{n} parts wait for it") })))
            .children(self.part_buttons(s, who, cx))
            .children(ALL.iter().filter_map(|f| f.on_agent).filter_map(|draw| draw(self, s, who, cx)).collect::<Vec<_>>());
        let card = if started { card.cursor_pointer().hover(move |d| d.bg(rgb(HOVER)).border_color(rgb(if color == WAIT { WAIT } else { EDGE }))).on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
            // The second click of two on "Go on" lands here.
            if click.click_count() < 2 {
                this.open_member(&id, window, cx);
            }
        })) } else { card };
        Some(card.into_any_element())
    }

    fn squad_start(&self, cx: &mut Context<Self>) -> Div {
        let b = &self.board;
        let (view, ways) = (cx.entity(), self.ready_ways());
        let lead = self.lead_way(&ways);
        let from = self.continued().map(|s| first_line(&s.goal));
        let ready = lead.is_some() && self.project().is_some() && (from.is_some() || !b.goal.read(cx).value().trim().is_empty());
        let routes = ways.iter().map(|w| (w.id.clone(), w.words())).collect();
        let sizes = SIZES.map(|n| (n.to_string(), format!("Up to {n} agents"))).into();
        let modes = Mode::ALL.map(|m| (m.name().to_string(), m.name().to_string())).into();
        let skills = self.market_usable();
        let picked = b.with.iter().zip(self.skill_titles(&b.with)).map(|(name, title)| {
            let gone = name.clone();
            button(SharedString::from(format!("swarm-with-{name}")), format!("With {} ×", cut(&title))).ghost().tooltip("Take it out").accessibility_label(format!("Take {title} out")).on_click(cx.listener(move |this, _, _, cx| {
                this.board.with.retain(|one| *one != gone);
                cx.notify();
            }))
        });
        let picked: Vec<_> = picked.collect();
        let more: Vec<_> = skills.into_iter().filter(|(name, _)| !b.with.contains(name)).map(|(name, title)| (name, cut(&title))).collect();
        let more = (!more.is_empty() && b.with.len() < SKILLS).then(|| pick("swarm-skill", "With a skill…".into(), more, "", &view, |this, value| this.board.with.push(value.into())));
        let tools = row()
            .flex_wrap()
            .gap_1()
            .pt_1()
            .child(pick("swarm-size", format!("Up to {} agents", b.size), sizes, &b.size.to_string(), &view, |this, value| this.board.size = value.parse().unwrap_or(8)))
            .child(pick("swarm-lead", lead.as_ref().map_or("No lead".into(), |w| format!("Lead: {}{}", w.name, if w.paid { " (API key)" } else { "" })), routes, lead.as_ref().map_or("", |w| &w.id), &view, |this, value| this.board.lead = value.into()))
            .child(pick("swarm-mode", b.mode.name().into(), modes, b.mode.name(), &view, |this, value| this.board.mode = Mode::ALL.into_iter().find(|m| m.name() == value).unwrap_or_default()))
            .children(picked)
            .children(more)
            .child(row().flex_grow(1.).justify_end().gap_3().children((b.mode != Mode::Read).then(|| self.apart_switch(cx))).child(self.plan_switch(cx)).child(button("swarm-it", "Swarm it").primary().disabled(!ready).on_click(cx.listener(|this, _, window, cx| this.start_squad(window, cx)))));
        let form = panel().p_2().child(Textarea::new(&b.goal).appearance(false)).child(tools);
        let apart = b.mode != Mode::Read && b.plan.apart();
        let beside = b.mode != Mode::Read && !apart && self.saved.project.as_deref().is_some_and(|folder| b.at_work(folder));
        let beside = beside.then(|| small().text_color(rgb(WAIT)).child(BESIDE));
        let continues = from.map(|goal| {
            row()
                .gap_2()
                .child(div().min_w_0().truncate().child(format!("Continues: {goal}")))
                .child(small().flex_none().child("Say what is next, or leave it empty to push further."))
                .child(button("start-fresh", "Start fresh").ghost().on_click(cx.listener(|this, _, _, cx| {
                    this.start_fresh();
                    cx.notify();
                })))
        });
        let here: Vec<&Squad> = b.all.iter().filter(|s| Some(&s.project) == self.saved.project.as_ref()).collect();
        let (here, left) = newest(here, b.most, |s| !s.over());
        let more = (left > 0).then(|| button("more-swarms", format!("Show {} more", left.min(MOST))).ghost().on_click(cx.listener(|this, _, _, cx| {
            this.board.most += MOST;
            cx.notify();
        })));
        let past: Vec<_> = here.into_iter().map(|s| {
            let id = s.id.clone();
            line(SharedString::from(format!("squad-{id}")))
                .test_support()
                .aria_label(first_line(&s.goal))
                .cursor_pointer()
                .child(cell((1., 200.)).child(div().truncate().child(first_line(&s.goal))))
                .child(cell((0., 165.)).child(small().when(wait::needs_you(s), |d| d.text_color(rgb(WAIT))).child(phase(s))))
                .child(cell((0., 110.)).child(small().child(ago(s.at))))
                .on_click(cx.listener(move |this, _, window, cx| this.show_squad(Some(id.clone()), window, cx)))
                .into_any_element()
        }).collect();
        col()
            .max_w(WIDTH)
            .p(px(14.))
            .gap(px(12.))
            .child(small().child("A lead model splits one goal between agents. They work at the same time, each on the model its route names, and the lead checks and joins the parts."))
            .children(continues)
            .child(form)
            .children(beside)
            .children(apart.then(|| small().child(APART)))
            .children(lead.is_none().then(|| small().text_color(rgb(WAIT)).child(self.no_lead())))
            .child(small().child(format!("{} Every agent uses its own tokens, so a big swarm spends them fast. {}", b.mode.about(), self.watch_many())))
            .children((!past.is_empty()).then(|| col().pt_2().gap_2().child(div().font_weight(FontWeight::MEDIUM).child("Earlier swarms")).child(panel().children(past)).children(more.map(|more| row().justify_center().child(more)))))
    }
}

#[cfg(test)]
mod tests {
    use super::{HashMap, Lend, Luma, Ready, and_also, begins, cut, lend, place, still, with_words};
    use crate::skills::When;
    use crate::squad::{Pause, Phase, Squad, Why};
    use serde_json::json;

    fn ready() -> [Ready; 4] {
        let one = |name: &str, second: &str, command, problem: &str| {
            let (name, second, problem) = (name.into(), second.into(), problem.into());
            Ready { pack: String::new(), key: String::new(), command, name, second, title: String::new(), line: String::new(), when: When::Asked, size: (0, 0), file: Default::default(), needs_helpers: false, problem }
        };
        [one("minutes", "minutes:minutes", false, ""), one("writing-kit:review", "writing-kit:review", true, ""), one("fresh", "x:fresh", false, "Try again in a moment."), one("pdf", "kit:pdf", false, "")]
    }

    /// What a goal becomes with these, and some of the person's own.
    fn goal(text: &str) -> Result<(String, Option<String>), String> {
        begins(text, &["pdf", "odd name", "odd"], &ready(), &|name| (name == "board-minutes").then(|| "Board minutes is off.".into()))
    }

    #[test]
    fn a_goal_can_start_with_a_skill() {
        let is = |text: &str, left: &str, name: &str| assert_eq!(goal(text), Ok((left.into(), Some(name.into()))), "{text}");
        is("/minutes sum up the call", "sum up the call", "minutes");
        is("/skill:Minutes\nsum up the call", "sum up the call", "minutes");
        is("/pdf join them", "join them", "pdf");
        is("/skill:PDF join them", "join them", "pdf");
        is("/odd name do it", "do it", "odd name");
        is("/odd names do it", "names do it", "odd");
        // Without more, whoever starts it says that a goal is missing.
        is("/minutes", "", "minutes");
        is("/minutes:minutes do it", "do it", "minutes");
        for text in ["sum up /minutes", "/usr/bin is full, tidy it", "/unknown do it", "/minutes-more do it", "/", "", "/odder do it", "/skill:"] {
            assert_eq!(goal(text), Ok((text.into(), None)));
        }
        assert_eq!(goal("/writing-kit:review the text"), Err("/writing-kit:review only works in a chat.".into()));
        // Right after the start every copy is still looked at. What begins then waits for that.
        is("/fresh do it", "do it", "fresh");
        assert_eq!(goal("/board-minutes do it"), Err("Board minutes is off.".into()));
        assert!(goal("/kit:pdf do it").is_err_and(|why| why.contains("same name")));
    }

    #[test]
    fn a_skill_is_there_once() {
        let with = |all: &[&str], skill: Option<&str>| and_also(all.iter().map(|s| s.to_string()).collect(), skill.map(Into::into));
        assert_eq!((with(&["a"], Some("a")), with(&["a"], Some("b")), with(&["a"], None)), (vec!["a".into()], vec!["a".into(), "b".into()], vec!["a".into()]));
        assert_eq!((cut("Minutes from notes"), cut(&"a".repeat(50))), ("Minutes from notes".into(), "a".repeat(40) + "…"));
    }

    #[test]
    fn no_member_starts_before_the_skills_are_there() {
        let (id, with) = ("team-1a2b".to_string(), vec!["minutes".to_string(), "pdf".into()]);
        let mut s = Squad { id: id.clone(), with: with.clone(), ..Default::default() };
        let (none, busy) = (vec![], vec![id.clone()]);
        let has = |names: &[String]| HashMap::from([(id.clone(), names.to_vec())]);
        // It asks for them once, waits, and then goes on without asking again.
        let all = |s: &Squad| [lend(s, &with, true, &none, &HashMap::new()), lend(s, &with, true, &busy, &HashMap::new()), lend(s, &with, true, &none, &has(&with)), lend(s, &with, false, &none, &HashMap::new())];
        assert_eq!(all(&s), [Lend::Give, Lend::Wait, Lend::Nothing, Lend::Soon]);
        // One was switched off while it works. Nobody starts before it is taken back, also if none is left.
        for left in [&with[1..], &[]] {
            assert_eq!([lend(&s, left, true, &none, &has(&with)), lend(&s, left, true, &none, &has(left))], [Lend::Give, Lend::Nothing]);
        }
        s.pause = Some(Pause { why: Why::Closed, ..Default::default() });
        for phase in [Phase::Paused, Phase::Done, Phase::Failed, Phase::Cancelled] {
            s.phase = phase;
            assert!(all(&s).iter().all(|step| *step == Lend::Nothing));
        }
        assert_eq!(lend(&Squad::default(), &[], false, &none, &HashMap::new()), Lend::Nothing);
    }

    #[test]
    fn a_swarm_keeps_what_the_person_still_has() {
        let with = ["minutes", "fresh", "mine", "gone", "writing-kit:review"].map(String::from);
        let there = |late: &str| still(&with, &["mine"], &ready(), &|r| r.name == late);
        // One whose copy is still looked at is there.
        assert_eq!(there(""), ["minutes", "fresh", "mine"]);
        // Another one that was added later and got the name of the first.
        assert_eq!(there("minutes"), ["fresh", "mine"]);
        let words = |has: &[&str], gone: &[&str]| with_words(&has.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &gone.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!((words(&["A"], &[]), words(&["A", "B"], &["c"])), ("with A".into(), "with A and B, without c, which is off or gone".into()));
        assert_eq!(words(&[], &["a", "b"]), "without a and b, which are off or gone");
    }

    #[test]
    fn a_model_or_another_program_names_no_skill() {
        // Their goals go through `start_swarm`, which never looks for a name.
        for text in [include_str!("chief/mod.rs"), include_str!("doors.rs")] {
            assert!(text.contains(".start_swarm(") && !text.contains("start_swarm_said"));
        }
        let own = include_str!("board.rs").split_once("pub fn start_swarm(").and_then(|(_, rest)| rest.split_once("\n    }")).unwrap().0;
        assert!(own.contains("goal, vec![],") && !own.contains("goal_skill"));
    }

    #[test]
    fn a_swarm_asks_before_a_key_steps_in_for_a_plan() {
        use crate::squad::Way;
        let way = |id: &str, fallen: Option<&str>| Way { id: id.into(), paid: fallen.is_some(), fallen: fallen.map(String::from), ..Default::default() };
        let (good, chosen, fell) = (way("a", None), Way { paid: true, ..way("b", None) }, way("c", Some("ChatGPT")));
        let ask = |lead: &Way, ways: &[&Way], first| super::key_question(lead, &ways.iter().map(|w| (*w).clone()).collect::<Vec<_>>(), first);
        assert!(ask(&fell, &[&good], true).is_some_and(|why| why.starts_with("ChatGPT cannot")));
        assert!(ask(&good, &[&good, &fell], false).is_some() && ask(&good, &[&good, &fell], true).is_none());
        // A key that the person chose for the route is no surprise.
        assert!(ask(&chosen, &[&good, &chosen], false).is_none());
    }

    #[test]
    fn a_route_whose_plan_is_signed_out_says_so() {
        let step = |provider: &str, ready: bool| json!({ "role": "x", "provider": provider, "model": "m", "ready": ready });
        let ways = |first: &str| {
            let state = json!({
                "providers": { "openai": { "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": "api_key", "accountCount": 1, "models": [{ "id": "m" }] }] } },
                "categories": { "coding": { "resolved": { "chain": [step(first, false), step("openai", true)] } } },
            });
            Luma::ways_of(&serde_json::from_value(state).unwrap()).into_iter().map(|w| (w.paid, w.fallen.is_some())).collect::<Vec<_>>()
        };
        // Another key that is gone is no plan.
        assert_eq!((ways("openai-codex"), ways("groq")), (vec![(true, true)], vec![(true, false)]));
    }

    #[test]
    fn a_swarm_that_cannot_be_read_is_told_of_and_stays() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let dir = std::env::temp_dir().join(format!("luma-swarms-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let put = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        put("team-1.json", r#"{"id":"team-1"}"#);
        put("team-2.json", "{");
        put("team-3.json", r#"{"id":"team-3"}"#);
        put("other.json", "{");
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join("team-3.json")).unwrap();
        let (all, said) = super::read_all(&dir);
        assert_eq!(all.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["team-1"]);
        assert!(said.len() == 2 && said[0].contains("team-2.json") && said[1].contains("another program"), "{said:?}");
        assert!(dir.join("team-2.json").exists() && dir.join("team-2.broken.json").exists());
        drop(held);
        // The damaged one was told of, and the other one is back.
        let (all, said) = super::read_all(&dir);
        assert_eq!((all.len(), said.len()), (2, 0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_members_of_these_swarms_have_a_place() {
        assert_eq!(place("team-1a2b/3"), Some(("team-1a2b", 3)));
        assert_eq!([place(""), place("run-1/2"), place("team-1a2b"), place("team-1a2b/x")], [None; 4]);
    }

    #[test]
    fn no_swarm_goes_by_itself_from_a_plan_to_a_key() {
        let account = |how: &str, count: usize, model: &str| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": how, "accountCount": count, "models": [{ "id": model }] }] });
        let step = |provider: &str, model: &str| json!({ "role": "x", "provider": provider, "model": model, "ready": true });
        let ways = |how: &str, count: usize| {
            let state = json!({
                "settings": { "autoFallback": true },
                "providers": { "openai-codex": account("oauth", 1, "gpt"), "anthropic": account(how, count, "claude") },
                "categories": { "coding": { "resolved": { "chain": [step("openai-codex", "gpt"), step("anthropic", "claude")] } } },
            });
            Luma::ways_of(&serde_json::from_value(state).unwrap()).into_iter().map(|w| (w.model, w.spare, w.other)).collect::<Vec<_>>()
        };
        let (main, claude) = ("openai-codex/gpt".to_string(), "anthropic/claude".to_string());
        // A key that OMP found in the environment is called "oauth" by the backend, with no account behind it.
        for (how, count) in [("oauth", 0), ("api_key", 1)] {
            assert_eq!(ways(how, count), [(main.clone(), None, Some((claude.clone(), true)))], "{how}");
        }
        assert_eq!(ways("oauth", 1), [(main, Some(claude.clone()), Some((claude, false)))]);
    }
}
