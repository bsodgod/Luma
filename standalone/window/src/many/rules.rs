//! A long list and what happens next in it: who gets which items, when it waits, and what is never sent again. `mod.rs`
//! starts the agents and shows it all. Nothing here knows of either, so all of it is tested.

use super::items::{label, natural};
use super::words::{self, Given, number};
use crate::omp::Mode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const COLUMNS: usize = 8;
/// So many are done first, to see what the list will take.
pub const TRIAL: usize = 3;
pub const AT_ONCE: usize = 16;
/// The note of the items of an answer that was a refusal.
pub const REFUSED: &str = "The model refused.";
/// Answers in a row that came to nothing before the list waits.
const IN_A_ROW: u32 = 5;
/// An agent takes more items until so much of what its model can take in is used.
const FULL: f32 = 0.4;
/// Megabytes that an agent's program takes.
const PROGRAM: u64 = 400;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Text,
    Number,
    YesNo,
    Choice,
}

/// One answer that every item gets.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Column {
    pub name: String,
    pub kind: Kind,
    pub choices: Vec<String>,
}

/// What the person asked for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spec {
    pub text: String,
    /// What the fields of an item are called.
    pub names: Vec<String>,
    /// The items are files, found by this pattern.
    pub files: bool,
    pub pattern: String,
    pub columns: Vec<Column>,
    /// The route it goes by, or "" for a model of its own.
    pub route: String,
    /// As "provider/model".
    pub model: String,
    pub mode: Mode,
    /// Items for one agent, and agents at the same time.
    pub each: usize,
    pub at_once: usize,
    /// How much of a plan it may use, in percent.
    pub most: u8,
}

impl Default for Spec {
    fn default() -> Self {
        Self { text: String::new(), names: vec![], files: false, pattern: String::new(), columns: vec![Column { name: "Answer".into(), ..Default::default() }], route: String::new(), model: String::new(), mode: Mode::Read, each: 5, at_once: 6, most: 80 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Waits,
    Works,
    Done,
    /// The agent says that it could not find it out, or its answer broke off.
    Failed,
    /// The model said no. Nobody is asked again.
    Refused,
    /// The agent gave no row for it, also when it was asked once more.
    Missing,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Row {
    pub given: Vec<String>,
    pub state: State,
    pub cells: Vec<String>,
    /// Which cells the person put right, one bit for each.
    pub hand: u32,
    pub note: String,
    /// The chat it was done in.
    pub chat: String,
    /// The model that did it, or that shall do it, if it is not the list's own.
    pub by: String,
    pub tokens: u64,
}

impl Row {
    pub fn label(&self) -> &str {
        label(&self.given)
    }

    /// The same item may be tried again. One whose answers are all the person's has nothing left to find out.
    pub fn can_again(&self) -> bool {
        matches!(self.state, State::Done | State::Failed | State::Missing) && !self.all_by_hand()
    }

    fn all_by_hand(&self) -> bool {
        !self.cells.is_empty() && (0..self.cells.len()).all(|i| self.by_hand(i))
    }

    /// The person put this answer right.
    pub fn by_hand(&self, cell: usize) -> bool {
        self.hand & 1 << cell != 0
    }

    /// Takes over what became of it. What the person put right stays, whoever else says something about it.
    fn fill(&mut self, state: State, mut cells: Vec<String>, note: String) {
        if self.hand != 0 {
            cells.resize(self.cells.len().max(cells.len()), String::new());
            for (i, own) in std::mem::take(&mut self.cells).into_iter().enumerate().filter(|(i, _)| self.hand & 1 << i != 0) {
                cells[i] = own;
            }
        }
        (self.cells, self.note) = (cells, note);
        self.state = if matches!(state, State::Failed | State::Missing) && self.all_by_hand() { State::Done } else { state };
    }
}

/// Why a list waits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// Luma was closed.
    #[default]
    Closed,
    Asked,
    /// The plan is used up.
    Limit,
    /// So much of the plan is used as the list may use.
    Share,
    Fails,
    Refused,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pause {
    pub why: Why,
    /// When the plan is back, in milliseconds since 1970.
    pub until: Option<u64>,
    /// It goes on by itself then. That is not kept: after a start nothing works by itself.
    #[serde(skip)]
    pub alone: bool,
    /// What the last failure said.
    pub said: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Works,
    /// The trial is over, and the person decides.
    Tried,
    Paused,
    Done,
}

/// What a trial took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Trial {
    pub agents: usize,
    pub items: usize,
    pub ms: u64,
    pub tokens: u64,
}

/// What is kept of how far it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stand {
    pub phase: Phase,
    pub pause: Option<Pause>,
    /// So many items, from the first on, may be worked on.
    pub upto: usize,
    pub trials: Vec<Trial>,
    /// Agents of the trial that is under way.
    pub trying: usize,
}

impl Stand {
    /// It waits until the person says how it goes on. One that they paused themselves does not, nor one that goes on by
    /// itself.
    pub fn needs_person(&self) -> bool {
        self.phase == Phase::Tried || self.phase == Phase::Paused && self.pause.as_ref().is_none_or(|p| p.why != Why::Asked && !p.alone)
    }
}

/// An agent at work.
#[derive(Clone, Debug, Default)]
pub struct Agent {
    pub chat: String,
    pub model: String,
    pub items: Vec<usize>,
    /// It was asked once more for what it left out.
    pub asked: bool,
    /// Its answer ended, and the history looks at how.
    pub judged: bool,
    pub began: u64,
    /// When something came from it last.
    pub heard: u64,
    /// Tokens that its model has before it.
    pub mind: u64,
    /// How often its rows were turned down since it got these items.
    pub wrong: u8,
    /// Its model did not answer, so OMP asks once more at this time, and why.
    pub waits: Option<(u64, String)>,
}

impl Agent {
    /// Takes down whether OMP waits to ask its model once more. It does so by itself for limits that end in minutes.
    pub fn retries(&mut self, raw: &Value, now: u64) {
        match raw["type"].as_str() {
            Some("auto_retry_start") => {
                // Behind the first line OMP says where on this PC it wrote more about it.
                let why = raw["errorMessage"].as_str().and_then(|why| why.lines().next()).unwrap_or_default();
                self.waits = Some((now + raw["delayMs"].as_u64().unwrap_or(0), why.chars().take(300).collect()));
            }
            Some("auto_retry_end" | "message_update" | "tool_execution_start" | "session_settled") => self.waits = None,
            _ => {}
        }
    }

    /// For how long it said nothing, in milliseconds. That begins anew after a time in which it could not: it `asked` the
    /// person, or the PC slept.
    pub fn quiet(&mut self, asks: bool, slept: bool, now: u64) -> u64 {
        if asks || slept {
            self.heard = now;
        }
        now.saturating_sub(self.heard)
    }
}

/// Whether the PC slept between two beats, which are seconds apart.
pub fn slept(before: u64, now: u64) -> bool {
    now.saturating_sub(before) > 60_000
}

/// What a new agent shall do.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub model: String,
    pub items: Vec<usize>,
}

/// How an answer ended.
#[derive(Clone, Debug, PartialEq)]
pub enum How {
    Done,
    Refused,
    Limit(Option<u64>, String),
    /// The person stopped it.
    Stopped,
    Failed(String),
}

/// What becomes of an agent whose answer ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// More items for the same chat.
    Go(Vec<usize>),
    /// These are missing, and it is asked for them once.
    Ask(Vec<usize>),
    Rest,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub all: usize,
    pub waits: usize,
    pub works: usize,
    pub done: usize,
    pub failed: usize,
    pub refused: usize,
    pub missing: usize,
}

impl Counts {
    /// Those that nobody works on any more.
    pub fn over(self) -> usize {
        self.all - self.waits - self.works
    }

    pub fn of(self, which: Which) -> usize {
        match which {
            Which::All => self.all,
            Which::Is(State::Waits) => self.waits,
            Which::Is(State::Works) => self.works,
            Which::Is(State::Done) => self.done,
            Which::Is(State::Failed) => self.failed,
            Which::Is(State::Refused) => self.refused,
            Which::Is(State::Missing) => self.missing,
        }
    }
}

/// Which rows the table shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Which {
    #[default]
    All,
    Is(State),
}

/// What the table is sorted by: the item, or one of the answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum By {
    Item,
    Cell(usize),
}

pub struct List {
    pub id: u64,
    pub folder: String,
    pub title: String,
    pub spec: Spec,
    pub rows: Vec<Row>,
    pub stand: Stand,
    pub agents: Vec<Agent>,
    /// Rows that could not be written down yet.
    pub unsaved: Vec<usize>,
    /// How it stands or what it goes by could not be written down yet.
    pub loose: bool,
    /// How many times something of it is on its way to the disk, and when that was sent there last.
    pub saving: usize,
    pub tried: u64,
    /// Answers in a row that came to nothing, and whether each was a refusal.
    fails: Vec<bool>,
    /// Since when it works, with the rows that were over then and what they had taken.
    since: (u64, usize, u64),
    /// Counts the changes, for what is drawn from it.
    pub version: u64,
}

impl List {
    /// Since when it works, or did.
    pub fn began(&self, now: u64) -> u64 {
        if self.since.0 == 0 { now } else { self.since.0 }
    }

    pub fn new(id: u64, folder: String, title: String, mut spec: Spec, rows: Vec<Row>, stand: Stand) -> Self {
        // Nobody can pick more for a list.
        if spec.mode == Mode::Full {
            spec.mode = Mode::Ask;
        }
        let mut list = Self { id, folder, title, spec, rows, stand, agents: vec![], unsaved: vec![], loose: false, saving: 0, tried: 0, fails: vec![], since: (0, 0, 0), version: 0 };
        if list.stand.phase == Phase::Works && list.stand.upto > 0 {
            list.pause(Why::Closed);
        }
        list
    }

    /// Whether something of it could not be written down.
    pub fn unwritten(&self) -> bool {
        self.loose || !self.unsaved.is_empty()
    }

    /// Whether letting go of it would cost something that is not on the disk.
    pub fn owes(&self) -> bool {
        self.saving > 0 || self.unwritten()
    }

    pub fn counts(&self) -> Counts {
        let mut n = Counts { all: self.rows.len(), ..Default::default() };
        for row in &self.rows {
            *match row.state {
                State::Waits => &mut n.waits,
                State::Works => &mut n.works,
                State::Done => &mut n.done,
                State::Failed => &mut n.failed,
                State::Refused => &mut n.refused,
                State::Missing => &mut n.missing,
            } += 1;
        }
        n
    }

    pub fn tokens(&self) -> u64 {
        self.rows.iter().map(|r| r.tokens).sum()
    }

    pub fn works(&self) -> bool {
        self.stand.phase == Phase::Works || !self.agents.is_empty()
    }

    /// It goes on by itself later.
    pub fn waits_alone(&self) -> bool {
        self.stand.pause.as_ref().is_some_and(|p| p.alone)
    }

    /// Nothing was done but the first few, and the person wrote nothing into them.
    pub fn only_tried(&self) -> bool {
        self.stand.upto < self.rows.len() && self.rows.iter().all(|r| r.hand == 0)
    }

    /// Whether an agent still has this item. One that is done again meanwhile is not its own any more.
    fn holds(&self, agent: &Agent, at: usize) -> bool {
        self.rows.get(at).is_some_and(|r| r.chat == agent.chat && r.state != State::Waits)
    }

    /// Some items as an agent gets them.
    pub fn given(&self, items: &[usize]) -> Vec<(usize, &[String])> {
        items.iter().filter_map(|at| Some((*at, self.rows.get(*at)?.given.as_slice()))).collect()
    }

    fn left(&self) -> usize {
        self.rows.iter().filter(|r| r.state == State::Waits).count()
    }

    fn note_start(&mut self, now: u64) {
        self.since = (now, self.counts().over(), self.tokens());
        self.version += 1;
    }

    /// Does a few items first, with one agent or with several.
    pub fn try_some(&mut self, agents: usize, now: u64) {
        let share = self.spec.each.clamp(1, TRIAL);
        let first = if self.stand.trials.is_empty() { TRIAL } else { share * agents };
        self.stand.upto = (self.stand.upto + first).min(self.rows.len());
        (self.stand.phase, self.stand.pause, self.stand.trying) = (Phase::Works, None, agents);
        self.fails.clear();
        self.note_start(now);
        self.settle(now);
    }

    /// Does all that is left.
    pub fn run(&mut self, now: u64) {
        self.stand.upto = self.rows.len();
        self.stand.trying = 0;
        self.go_on(now);
    }

    /// Goes on after a pause with what may be worked on: a trial, some rows that are done again, or all.
    pub fn go_on(&mut self, now: u64) {
        (self.stand.phase, self.stand.pause) = (Phase::Works, None);
        self.fails.clear();
        self.note_start(now);
        self.settle(now);
    }

    /// Nothing new begins. The agents at work finish what they have.
    pub fn pause(&mut self, why: Why) {
        self.wait(Pause { why, ..Default::default() });
    }

    pub fn wait(&mut self, pause: Pause) {
        (self.stand.phase, self.stand.pause) = (Phase::Paused, Some(pause));
        self.version += 1;
    }

    /// Ends the agents at work too, and gives them back. Their items wait again. One that is not at work stays as it is.
    /// `used` says what an agent's chat took so far.
    pub fn stop(&mut self, used: impl Fn(&str) -> u64) -> Vec<Agent> {
        for at in 0..self.agents.len() {
            self.spend(at, used(&self.agents[at].chat));
        }
        let agents = std::mem::take(&mut self.agents);
        for at in agents.iter().flat_map(|a| &a.items) {
            if self.rows[*at].state == State::Works {
                self.rows[*at].state = State::Waits;
            }
        }
        if self.stand.phase == Phase::Works {
            self.pause(Why::Asked);
        }
        self.version += 1;
        agents
    }

    /// How many agents there should be now.
    pub fn wanted(&self) -> usize {
        match self.stand {
            Stand { phase: Phase::Works, trying: 0, .. } => self.spec.at_once.clamp(1, AT_ONCE),
            Stand { phase: Phase::Works, trying, .. } => trying,
            _ => 0,
        }
    }

    /// Items that wait, for one agent, which all go to the same model.
    fn take(&mut self, model: Option<&str>) -> Option<Work> {
        if self.stand.phase != Phase::Works {
            return None;
        }
        let each = if self.stand.trying > 0 { self.spec.each.clamp(1, TRIAL) } else { self.spec.each.max(1) };
        let mut work: Option<Work> = None;
        for (i, row) in self.rows.iter_mut().enumerate().take(self.stand.upto).filter(|(_, r)| r.state == State::Waits) {
            let by = if row.by.is_empty() { &self.spec.model } else { &row.by };
            if model.is_some_and(|m| m != by) || work.as_ref().is_some_and(|w| w.model != *by) {
                continue;
            }
            let work = work.get_or_insert_with(|| Work { model: by.clone(), items: vec![] });
            work.items.push(i);
            row.state = State::Works;
            if work.items.len() == each {
                break;
            }
        }
        self.version += u64::from(work.is_some());
        work
    }

    /// What new agents shall do, of which there is room for so many. Each has to be given to `hire`, or back to `give_back`.
    pub fn due(&mut self, room: usize) -> Vec<Work> {
        let new = self.wanted().saturating_sub(self.agents.len()).min(room);
        std::iter::from_fn(|| self.take(None)).take(new).collect()
    }

    pub fn hire(&mut self, chat: String, work: Work, now: u64) {
        for at in &work.items {
            let row = &mut self.rows[*at];
            (row.chat, row.by) = (chat.clone(), work.model.clone());
        }
        self.agents.push(Agent { chat, model: work.model, items: work.items, began: now, heard: now, ..Default::default() });
        self.version += 1;
    }

    /// The agent for these could not start.
    pub fn give_back(&mut self, work: &Work, why: String) {
        for at in &work.items {
            self.rows[*at].state = State::Waits;
        }
        self.wait(Pause { why: Why::Fails, said: why, ..Default::default() });
    }

    /// Puts down the rows that an agent gives. The text is for the agent.
    pub fn hand_in(&mut self, chat: &str, rows: &Value) -> (Vec<usize>, Result<String, String>) {
        let Some(agent) = self.agents.iter().find(|a| a.chat == chat) else { return (vec![], Err("This part of the list is over.".into())) };
        let mine: Vec<usize> = agent.items.iter().copied().filter(|at| self.holds(agent, *at)).collect();
        let Some(rows) = rows.as_array().filter(|r| !r.is_empty()) else { return (vec![], Err("Give `rows`, with one row for each item.".into())) };
        let (mut kept, mut wrong) = (vec![], vec![]);
        for row in rows.iter().take(50) {
            let number = row["item"].as_u64().or_else(|| row["item"].as_str()?.trim().parse().ok());
            let Some(at) = number.and_then(|n| (n as usize).checked_sub(1)).filter(|at| mine.contains(at)) else {
                wrong.push(format!("{} is no item of yours", row["item"]));
                continue;
            };
            let old = &mut self.rows[at];
            if old.state == State::Refused {
                continue;
            }
            match words::row(&self.spec.columns, row) {
                Ok(Given::Answers(cells, note)) => old.fill(State::Done, cells, note),
                Ok(Given::Failed(why)) => old.fill(State::Failed, vec![], why),
                Err(why) => {
                    wrong.push(format!("item {}: {why}", at + 1));
                    continue;
                }
            }
            if !kept.contains(&at) {
                kept.push(at);
            }
        }
        self.version += 1;
        let left = mine.iter().filter(|at| self.rows[**at].state == State::Works).count();
        let mut said = format!("{} kept.", kept.len());
        if !wrong.is_empty() {
            said += &format!(" Not kept: {}. Hand those in again.", wrong.join("; "));
        }
        said += &if left == 0 { " Every item has its row now.".to_string() } else { format!(" {left} of yours have no row yet.") };
        (kept, if wrong.is_empty() { Ok(said) } else { Err(said) })
    }

    /// The items of an agent that have no row yet.
    pub fn open(&self, chat: &str) -> Vec<usize> {
        let of = |a: &Agent| a.items.iter().copied().filter(|at| self.holds(a, *at) && self.rows[*at].state == State::Works).collect();
        self.agents.iter().find(|a| a.chat == chat).map(of).unwrap_or_default()
    }

    /// What an agent took cannot be told apart, so each of its items bears the same part. The first one gets the rest.
    fn spend(&mut self, agent: usize, tokens: u64) {
        let items = &self.agents[agent].items;
        for (i, item) in items.iter().enumerate() {
            let n = items.len() as u64;
            self.rows[*item].tokens += tokens / n + if i == 0 { tokens % n } else { 0 };
        }
    }

    /// An agent's answer ended. `window` is how much its model can take in, in tokens.
    pub fn over(&mut self, chat: &str, how: How, tokens: u64, window: u64, now: u64) -> Next {
        let Some(at) = self.agents.iter().position(|a| a.chat == chat) else { return Next::Rest };
        self.version += 1;
        self.spend(at, tokens);
        let (items, open) = (self.agents[at].items.clone(), self.open(chat));
        let mut set = |state: State, note: &str| {
            for at in &open {
                self.rows[*at].fill(state, vec![], note.into());
            }
        };
        let nothing = open.len() == items.len();
        match &how {
            How::Done if open.is_empty() => {
                self.fails.clear();
                let agent = &self.agents[at];
                let room = agent.mind as f32 <= window as f32 * FULL;
                let model = agent.model.clone();
                if let Some(work) = room.then(|| self.take(Some(&model))).flatten() {
                    let agent = &mut self.agents[at];
                    (agent.items, agent.asked, agent.judged, agent.heard, agent.wrong) = (work.items.clone(), false, false, now, 0);
                    for at in &work.items {
                        (self.rows[*at].chat, self.rows[*at].by) = (chat.into(), model.clone());
                    }
                    return Next::Go(work.items);
                }
            }
            How::Done if !self.agents[at].asked && self.stand.phase == Phase::Works => {
                let agent = &mut self.agents[at];
                (agent.asked, agent.judged, agent.heard) = (true, false, now);
                return Next::Ask(open);
            }
            // It was not asked twice, for the list waits. So it is asked later.
            How::Done if !self.agents[at].asked => set(State::Waits, ""),
            How::Done => set(State::Missing, "The model gave no row for it, also when it was asked once more."),
            How::Refused => set(State::Refused, REFUSED),
            How::Limit(..) | How::Stopped => set(State::Waits, ""),
            How::Failed(why) => set(State::Failed, why),
        }
        self.agents.remove(at);
        match how {
            // Several agents come to the same limit, one after another. What the person chose after the first one stays.
            How::Limit(until, said) => {
                let first = self.stand.pause.take().filter(|p| matches!(p.why, Why::Limit | Why::Share));
                let (had, alone) = first.map_or((None, false), |p| (p.until, p.alone));
                self.wait(Pause { why: Why::Limit, until: until.max(had), said, alone });
            }
            How::Stopped => self.pause(Why::Asked),
            _ if nothing => {
                self.fails.push(how == How::Refused);
                if self.fails.len() >= IN_A_ROW as usize && self.stand.phase == Phase::Works {
                    let why = if self.fails.iter().all(|f| *f) { Why::Refused } else { Why::Fails };
                    let said = if let How::Failed(said) = how { said } else { String::new() };
                    self.wait(Pause { why, said, ..Default::default() });
                }
            }
            _ => self.fails.clear(),
        }
        self.settle(now);
        Next::Rest
    }

    /// The history read these answers as refusals, so that is what they are.
    pub fn refused(&mut self, rows: &[usize]) {
        for at in rows {
            if let Some(row) = self.rows.get_mut(*at) {
                let note = std::mem::take(&mut row.note);
                row.fill(State::Refused, vec![], note);
            }
        }
        self.version += 1;
    }

    /// The person says that what this chat answered was no refusal. Its items then have no answer, which `note` explains, and
    /// none of them is asked for by itself. An item that the model refused in its own row stays refused.
    pub fn no_refusal(&mut self, chat: &str, note: &str) {
        for row in self.rows.iter_mut().filter(|r| r.chat == chat && r.state == State::Refused && r.note == REFUSED) {
            row.fill(State::Failed, vec![], note.into());
            self.version += 1;
        }
    }

    /// Until when agents wait for their models, with the reason of the last one and how many they are.
    pub fn held(&self, now: u64) -> Option<(u64, &str, usize)> {
        let all = self.agents.iter().filter_map(|a| a.waits.as_ref()).filter(|(until, _)| *until > now);
        let n = all.clone().count();
        all.max_by_key(|(until, _)| *until).map(|(until, why)| (*until, why.as_str(), n))
    }

    /// The rows that got no answer, and may be done once more.
    pub fn without(&self) -> Vec<usize> {
        self.rows.iter().enumerate().filter(|(_, r)| matches!(r.state, State::Failed | State::Missing) && r.can_again()).map(|(at, _)| at).collect()
    }

    /// Sees whether all that may be done is done. It is not while some of it could not be written down.
    pub fn settle(&mut self, now: u64) {
        if !self.unsaved.is_empty() {
            return;
        }
        // A list that waits, but has nothing left to do, is done.
        if self.stand.phase == Phase::Paused && self.agents.is_empty() && !self.rows.is_empty() && self.left() == 0 {
            (self.stand.phase, self.stand.pause) = (Phase::Done, None);
            self.version += 1;
            return;
        }
        let waits = self.rows.iter().take(self.stand.upto).any(|r| matches!(r.state, State::Waits | State::Works));
        if self.stand.phase != Phase::Works || waits || !self.agents.is_empty() {
            return;
        }
        self.version += 1;
        let trying = std::mem::take(&mut self.stand.trying);
        let items = self.counts().over().saturating_sub(self.since.1);
        if trying > 0 && items > 0 {
            self.stand.trials.push(Trial { agents: trying, items, ms: now.saturating_sub(self.since.0), tokens: self.tokens().saturating_sub(self.since.2) });
        }
        self.stand.phase = if self.left() > 0 { Phase::Tried } else { Phase::Done };
    }

    /// Has some rows done again, with another model if one is given. What a model refused is not among them, whoever asks,
    /// and what the person wrote into them stays.
    pub fn again(&mut self, rows: &[usize], model: Option<&str>, now: u64) -> usize {
        let mut count = 0;
        for at in rows {
            let Some(row) = self.rows.get_mut(*at).filter(|r| r.can_again()) else { continue };
            row.fill(State::Waits, vec![], String::new());
            row.by = model.unwrap_or_default().into();
            count += 1;
        }
        if count > 0 {
            // After a trial only these are done, and the rest still waits for a yes.
            self.stand.upto = self.stand.upto.max(rows.iter().max().map_or(0, |at| at + 1));
            self.stand.trying = 0;
            if self.stand.phase != Phase::Paused {
                self.go_on(now);
            }
        }
        count
    }

    /// Everything that waits goes to another model.
    pub fn use_other(&mut self, model: &str) {
        self.spec.model = model.into();
        self.spec.route.clear();
        for row in self.rows.iter_mut().filter(|r| r.state == State::Waits) {
            row.by.clear();
        }
        self.version += 1;
    }

    /// What the person says an answer has to be. With all of them there the row is done, but a refusal stays one.
    pub fn correct(&mut self, at: usize, cell: usize, text: &str) -> Result<(), String> {
        let (Some(row), Some(column)) = (self.rows.get_mut(at), self.spec.columns.get(cell)) else { return Err("This row is gone.".into()) };
        if row.state == State::Works {
            return Err("An agent works on this row now.".into());
        }
        let text = words::checked(column, &Value::String(text.into())).map_err(|why| format!("{why}."))?;
        row.cells.resize(self.spec.columns.len(), String::new());
        if row.cells[cell] != text {
            row.cells[cell] = text;
            row.hand |= 1 << cell;
        }
        if row.state != State::Refused && row.cells.iter().all(|c| !c.is_empty()) {
            row.state = State::Done;
        }
        self.version += 1;
        Ok(())
    }

    /// How many tokens and milliseconds are still to come, as far as what is done tells.
    pub fn to_come(&self, now: u64) -> Option<(u64, u64)> {
        let left = (self.rows.len() - self.counts().over()) as u64;
        let done = (self.counts().over().saturating_sub(self.since.1)) as u64;
        let at_once = self.spec.at_once.clamp(1, AT_ONCE) as u64;
        if self.stand.phase == Phase::Works && self.stand.trying == 0 && done >= at_once.min(5) {
            let (ms, tokens) = (now.saturating_sub(self.since.0), self.tokens().saturating_sub(self.since.2));
            return Some((tokens * left / done, ms * left / done));
        }
        // The fastest way there was in the trials says how much it helps to have more agents.
        let per = |t: &Trial| t.ms / t.items.max(1) as u64;
        let best = self.stand.trials.iter().filter(|t| t.items > 0).min_by_key(|t| per(t))?;
        let (items, tokens) = self.stand.trials.iter().fold((0, 0), |sum, t| (sum.0 + t.items as u64, sum.1 + t.tokens));
        let alone = self.stand.trials.first().map_or(0, per);
        // The last few items do not keep all agents busy.
        let busy = at_once.min(left.div_ceil(self.spec.each.max(1) as u64)).max(1);
        let ms = if self.stand.trials.len() > 1 { per(best) } else { alone / busy };
        Some((tokens * left / items.max(1), ms * left))
    }

    /// The rows the table shows, in its order.
    pub fn order(&self, which: Which, words: &str, by: Option<(By, bool)>) -> Vec<u32> {
        let words: Vec<String> = words.to_lowercase().split_whitespace().map(str::to_string).collect();
        let has = |row: &Row| {
            let text = || row.given.iter().chain(&row.cells).chain([&row.note]).map(|t| t.to_lowercase()).collect::<Vec<_>>();
            words.is_empty() || {
                let text = text();
                words.iter().all(|w| text.iter().any(|t| t.contains(w)))
            }
        };
        let mut all: Vec<u32> = (0..self.rows.len() as u32).filter(|i| (which == Which::All || which == Which::Is(self.rows[*i as usize].state)) && has(&self.rows[*i as usize])).collect();
        let Some((by, down)) = by else { return all };
        let row = |i: &u32| &self.rows[*i as usize];
        match by {
            By::Item => all.sort_by_cached_key(|i| natural(row(i).label())),
            By::Cell(at) if self.spec.columns.get(at).is_some_and(|c| c.kind == Kind::Number) => {
                let value = |i: &u32| row(i).cells.get(at).and_then(|c| number(c));
                let mut keyed: Vec<_> = all.iter().map(|i| (value(i), *i)).collect();
                keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                all = keyed.into_iter().map(|k| k.1).collect();
            }
            By::Cell(at) => all.sort_by_cached_key(|i| row(i).cells.get(at).map(|c| natural(c))),
        }
        if down {
            all.reverse();
        }
        // What has no answer yet comes last, whichever way it is sorted.
        if let By::Cell(at) = by {
            all.sort_by_key(|i| row(i).cells.get(at).is_none_or(String::is_empty));
        }
        all
    }
}

/// How many more agents fit into the memory that is free, in megabytes. `young` ones have begun and not taken theirs yet.
pub fn room(free: u64, working: usize, young: usize) -> usize {
    let fit = (free.saturating_sub(young as u64 * PROGRAM) / PROGRAM).saturating_sub(2) as usize;
    // One always goes on, unless there is hardly anything left.
    if fit == 0 && working == 0 && free >= 2 * PROGRAM { 1 } else { fit }
}

/// Whether the items are places in a program that IDA has open. It answers one question after another.
pub fn asks_ida<'a>(text: &str, items: impl Iterator<Item = &'a str>) -> bool {
    let words = text.to_lowercase();
    let said = words.split(|c: char| !c.is_alphanumeric()).any(|w| ["ida", "idb", "decompile", "decompiled", "disassemble", "disassembly", "pseudocode"].contains(&w));
    let place = |item: &str| {
        let hex = |t: &str| t.len() > 3 && t.chars().all(|c| c.is_ascii_hexdigit());
        ["sub_", "loc_", "0x", "nullsub_", "qword_", "off_"].iter().any(|start| item.strip_prefix(start).is_some_and(hex))
    };
    let (all, places) = items.take(200).fold((0, 0), |n, item| (n.0 + 1, n.1 + usize::from(place(item))));
    said || all > 0 && places * 2 > all
}

/// A tool of an IDA server that could change its database. Such a tool is never used for a list, whatever a chat may do.
pub fn changes_ida(tool: &str) -> bool {
    const WORDS: [&str; 7] = ["set", "put", "py", "add", "diff", "undo", "edit"];
    const PARTS: [&str; 20] = ["renam", "patch", "defin", "declar", "delet", "append", "upsert", "apply", "exec", "eval", "save", "creat", "retype", "writ", "remov", "insert", "updat", "infer", "rebase", "make_data"];
    let tool = tool.to_lowercase();
    let words = || tool.split(|c: char| !c.is_alphanumeric());
    words().any(|w| w.starts_with("ida") || w == "idb") && (words().any(|w| WORDS.contains(&w)) || PARTS.iter().any(|part| tool.contains(part)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn list(items: usize, each: usize, at_once: usize) -> List {
        let rows = (0..items).map(|n| Row { given: vec![format!("item {n}")], ..Default::default() }).collect();
        let spec = Spec { model: "mock/one".into(), each, at_once, ..Default::default() };
        List::new(1, "D:/work".into(), "Test".into(), spec, rows, Stand::default())
    }

    fn start(list: &mut List, now: u64) {
        for work in list.due(99) {
            let chat = format!("chat-{}", work.items[0]);
            list.hire(chat, work, now);
        }
    }

    fn rows(items: &[usize]) -> Value {
        items.iter().map(|at| json!({ "item": at + 1, "answer": format!("a{at}") })).collect()
    }

    /// Has an agent answer all it has.
    fn answer(list: &mut List, chat: &str, now: u64) -> Next {
        let open = list.open(chat);
        assert!(list.hand_in(chat, &rows(&open)).1.is_ok());
        list.over(chat, How::Done, 100, 1000, now)
    }

    fn finish(list: &mut List, mut now: u64) {
        while list.stand.phase == Phase::Works {
            start(list, now);
            now += 10;
            let chat = list.agents[0].chat.clone();
            answer(list, &chat, now);
        }
    }

    #[test]
    fn a_trial_comes_first_and_says_what_the_rest_takes() {
        let mut l = list(103, 5, 4);
        l.try_some(1, 1000);
        start(&mut l, 1000);
        assert_eq!((l.agents.len(), l.agents[0].items.clone()), (1, vec![0, 1, 2]));
        assert_eq!(answer(&mut l, "chat-0", 4000), Next::Rest);
        assert_eq!((l.stand.phase, l.stand.trials.clone()), (Phase::Tried, vec![Trial { agents: 1, items: 3, ms: 3000, tokens: 100 }]));
        // Nobody works until the person says so.
        assert!(l.due(99).is_empty());
        assert_eq!(l.to_come(5000), Some((3333, 25_000)));
        l.try_some(4, 5000);
        start(&mut l, 5000);
        assert_eq!((l.agents.len(), l.counts().works), (4, 12));
        for chat in ["chat-3", "chat-6", "chat-9", "chat-12"] {
            answer(&mut l, chat, 17_000);
        }
        // Four at once were no faster than one, so more would not be either.
        assert_eq!((l.stand.trials[1], l.to_come(18_000)), (Trial { agents: 4, items: 12, ms: 12_000, tokens: 400 }, Some((2933, 88_000))));
        l.run(20_000);
        start(&mut l, 20_000);
        assert_eq!((l.agents.len(), l.agents[0].items.len()), (4, 5));
        finish(&mut l, 21_000);
        assert_eq!((l.stand.phase, l.counts().done, l.tokens()), (Phase::Done, 103, 100 + 400 + 1800));
    }

    #[test]
    fn a_short_list_is_done_with_its_trial() {
        let mut l = list(2, 5, 4);
        l.try_some(1, 0);
        finish(&mut l, 0);
        assert_eq!((l.stand.phase, l.counts().done), (Phase::Done, 2));
        // Seven items are two agents' work, however many there may be.
        let mut l = list(10, 5, 16);
        l.try_some(1, 0);
        start(&mut l, 0);
        answer(&mut l, "chat-0", 6000);
        assert_eq!(l.to_come(7000).map(|t| t.1), Some(7000));
    }

    #[test]
    fn an_agent_goes_on_until_its_mind_is_two_fifths_full() {
        let mut l = list(20, 5, 1);
        l.run(0);
        start(&mut l, 0);
        l.agents[0].mind = 400;
        assert_eq!(answer(&mut l, "chat-0", 1), Next::Go(vec![5, 6, 7, 8, 9]));
        assert_eq!((l.rows[5].chat.as_str(), l.rows[5].state), ("chat-0", State::Works));
        l.agents[0].mind = 401;
        assert_eq!((answer(&mut l, "chat-0", 1), l.agents.len(), l.counts().waits), (Next::Rest, 0, 10));
    }

    #[test]
    fn missing_items_are_asked_for_once() {
        let mut l = list(4, 4, 1);
        l.run(0);
        start(&mut l, 0);
        let _ = l.hand_in("chat-0", &rows(&[0, 1]));
        assert_eq!(l.over("chat-0", How::Done, 10, 1000, 1), Next::Ask(vec![2, 3]));
        let _ = l.hand_in("chat-0", &rows(&[2]));
        assert_eq!(l.over("chat-0", How::Done, 10, 1000, 1), Next::Rest);
        assert_eq!((l.rows[3].state, l.stand.phase, l.counts().done), (State::Missing, Phase::Done, 3));
        assert_eq!(l.again(&[3], None, 2), 1);
        finish(&mut l, 2);
        assert_eq!(l.counts().done, 4);
    }

    #[test]
    fn rows_of_others_and_wrong_ones_are_not_kept() {
        let mut l = list(10, 5, 2);
        l.spec.columns = vec![Column { name: "Size".into(), kind: Kind::Number, ..Default::default() }];
        l.run(0);
        start(&mut l, 0);
        let (kept, said) = l.hand_in("chat-0", &json!([{ "item": 1, "size": 4 }, { "item": "2", "size": "big" }, { "item": 6, "size": 1 }, { "item": 0, "size": 1 }, { "size": 1 }]));
        assert_eq!(kept, [0]);
        let said = said.unwrap_err();
        assert!(said.contains("1 kept.") && said.contains("item 2: \"Size\" has to be a number") && said.contains("6 is no item of yours") && said.contains("4 of yours have no row yet"), "{said}");
        assert!(l.hand_in("nobody", &rows(&[1])).1.is_err() && l.hand_in("chat-0", &json!("x")).1.is_err());
        assert_eq!((l.rows[5].state, l.rows[1].state), (State::Works, State::Works));
    }

    #[test]
    fn what_was_refused_is_never_sent_again() {
        let mut l = list(10, 5, 1);
        l.run(0);
        start(&mut l, 0);
        let _ = l.hand_in("chat-0", &rows(&[0, 1, 2]));
        assert_eq!(l.over("chat-0", How::Refused, 0, 1000, 1), Next::Rest);
        assert_eq!((l.rows[3].state, l.rows[4].state, l.rows[0].state), (State::Refused, State::Refused, State::Done));
        let all: Vec<usize> = (0..10).collect();
        assert_eq!(l.again(&[3, 4], None, 2) + l.again(&[3, 4], Some("mock/two"), 2), 0);
        assert_eq!(l.again(&all, Some("mock/two"), 2), 3);
        l.use_other("mock/two");
        let mut sent = vec![];
        while l.stand.phase == Phase::Works {
            start(&mut l, 3);
            sent.extend(l.agents[0].items.clone());
            let chat = l.agents[0].chat.clone();
            if let Next::Go(more) = answer(&mut l, &chat, 4) {
                sent.extend(more);
            }
        }
        sent.sort_unstable();
        sent.dedup();
        assert_eq!(sent, [0, 1, 2, 5, 6, 7, 8, 9]);
        // The person can write the answer down. It stays a refusal all the same.
        assert!(l.correct(3, 0, "By hand").is_ok());
        assert_eq!((l.rows[3].state, l.rows[3].hand), (State::Refused, 1));
        // An agent that comes late does not change it either.
        l.agents.push(Agent { chat: l.rows[3].chat.clone(), items: vec![3], ..Default::default() });
        let late = l.rows[3].chat.clone();
        let _ = l.hand_in(&late, &rows(&[3]));
        assert_eq!(l.rows[3].cells, ["By hand"]);
    }

    #[test]
    fn what_the_person_wrote_is_never_lost() {
        let mut l = list(3, 3, 1);
        l.spec.columns = vec![Column { name: "Name".into(), ..Default::default() }, Column { name: "Use".into(), ..Default::default() }];
        let row = |item: usize| json!([{ "item": item, "name": "theirs", "use": "their use" }]);
        assert!(l.correct(0, 0, "mine").is_ok());
        assert_eq!((l.rows[0].state, l.only_tried()), (State::Waits, false));
        l.run(0);
        start(&mut l, 0);
        let _ = l.hand_in("chat-0", &row(1));
        assert_eq!((l.rows[0].state, l.rows[0].cells.clone(), l.rows[0].hand), (State::Done, vec!["mine".to_string(), "their use".into()], 1));
        // The same agent hands it in once more, or says that it failed after all.
        let _ = l.hand_in("chat-0", &row(1));
        assert_eq!(l.rows[0].cells, ["mine", "their use"]);
        let _ = l.hand_in("chat-0", &json!([{ "item": 1, "failed": "No such thing." }]));
        assert_eq!((l.rows[0].state, l.rows[0].cells.clone()), (State::Failed, vec!["mine".to_string(), String::new()]));
        l.over("chat-0", How::Stopped, 0, 1000, 1);
        // Nor does it go when the row is done again.
        assert_eq!(l.again(&[0], None, 2), 1);
        assert_eq!((l.rows[0].state, l.rows[0].cells.clone()), (State::Waits, vec!["mine".to_string(), String::new()]));
        assert!(l.correct(0, 1, "my use").is_ok());
        assert_eq!((l.rows[0].state, l.rows[0].can_again()), (State::Done, false));
    }

    #[test]
    fn a_row_that_is_done_again_belongs_to_its_new_agent_only() {
        let mut l = list(8, 4, 2);
        l.stand.upto = 4;
        l.go_on(0);
        start(&mut l, 0);
        let _ = l.hand_in("chat-0", &rows(&[1]));
        // The person has it done again while its agent is still at the others.
        assert_eq!(l.again(&[1], Some("mock/two"), 1), 1);
        let (kept, said) = l.hand_in("chat-0", &rows(&[1]));
        assert!(kept.is_empty() && said.is_err() && l.rows[1].state == State::Waits);
        start(&mut l, 1);
        assert_eq!((l.agents[1].items.clone(), l.rows[1].chat.as_str(), l.rows[1].by.as_str()), (vec![1], "chat-1", "mock/two"));
        assert_eq!((l.open("chat-0"), l.open("chat-1")), (vec![0, 2, 3], vec![1]));
        // The end of the first one does not touch it.
        l.over("chat-0", How::Failed("Broke off".into()), 0, 1000, 2);
        assert_eq!((l.rows[1].state, l.rows[0].state), (State::Works, State::Failed));
        assert_eq!((answer(&mut l, "chat-1", 3), l.rows[1].state), (Next::Rest, State::Done));
    }

    #[test]
    fn a_second_agent_at_the_limit_does_not_undo_what_was_chosen() {
        let mut l = list(20, 5, 2);
        l.run(0);
        start(&mut l, 0);
        l.over("chat-0", How::Limit(Some(99), "Used up".into()), 0, 1000, 1);
        l.stand.pause.iter_mut().for_each(|p| p.alone = true);
        l.over("chat-5", How::Limit(None, "Used up".into()), 0, 1000, 2);
        assert_eq!((l.stand.pause.clone().map(|p| (p.until, p.alone)), l.waits_alone()), (Some((Some(99), true)), true));
    }

    #[test]
    fn a_limit_after_the_share_does_not_undo_what_was_chosen() {
        let mut l = list(20, 5, 2);
        l.run(0);
        start(&mut l, 0);
        l.wait(Pause { why: Why::Share, until: Some(99), alone: true, ..Default::default() });
        l.over("chat-0", How::Limit(None, "Used up".into()), 0, 1000, 1);
        assert_eq!((l.stand.pause.clone().map(|p| (p.why, p.until, p.alone)), l.waits_alone()), (Some((Why::Limit, Some(99), true)), true));
    }

    #[test]
    fn a_list_is_not_done_before_all_its_rows_are_saved() {
        let mut l = list(2, 5, 1);
        l.run(0);
        start(&mut l, 0);
        l.unsaved = vec![0];
        l.wait(Pause { why: Why::Fails, ..Default::default() });
        assert_eq!(answer(&mut l, "chat-0", 1), Next::Rest);
        assert!(l.agents.is_empty() && l.left() == 0 && l.stand.phase == Phase::Paused && l.owes());
        l.unsaved.clear();
        l.settle(2);
        assert!(l.stand.phase == Phase::Done && !l.owes());
    }

    #[test]
    fn an_agent_that_waits_for_its_model_says_so() {
        let mut l = list(20, 5, 2);
        l.run(0);
        start(&mut l, 0);
        start(&mut l, 0);
        assert_eq!((l.agents.len(), l.held(0)), (2, None));
        l.agents[0].retries(&json!({ "type": "auto_retry_start", "delayMs": 60_000, "errorMessage": "Too many requests.\nraw=C:/somewhere" }), 1000);
        l.agents[0].retries(&json!({ "type": "message_start" }), 2000);
        l.agents[1].retries(&json!({ "type": "auto_retry_start" }), 1000);
        assert_eq!((l.held(2000), l.held(61_000)), (Some((61_000, "Too many requests.", 1)), None));
        l.agents[0].retries(&json!({ "type": "message_update" }), 3000);
        assert_eq!(l.held(3000), None);
    }

    #[test]
    fn five_failures_in_a_row_stop_it() {
        let mut l = list(100, 2, 1);
        l.run(0);
        for n in 0..5 {
            start(&mut l, n);
            assert_eq!(l.stand.phase, Phase::Works);
            let chat = l.agents[0].chat.clone();
            l.over(&chat, How::Failed("No connection.".into()), 0, 1000, n);
        }
        assert_eq!(l.stand.pause.clone().map(|p| (p.why, p.said)), Some((Why::Fails, "No connection.".into())));
        assert_eq!((l.counts().failed, l.due(9).len()), (10, 0));
        // One that works in between counts anew.
        l.go_on(9);
        for n in 0..9 {
            start(&mut l, n);
            let chat = l.agents[0].chat.clone();
            if n == 4 { answer(&mut l, &chat, n); l.agents.clear(); l.rows.iter_mut().filter(|r| r.state == State::Works).for_each(|r| r.state = State::Waits) } else { l.over(&chat, How::Refused, 0, 1000, n); }
        }
        assert_eq!(l.stand.phase, Phase::Works);
        start(&mut l, 10);
        let chat = l.agents[0].chat.clone();
        l.over(&chat, How::Refused, 0, 1000, 10);
        assert_eq!(l.stand.pause.as_ref().map(|p| p.why), Some(Why::Refused));
    }

    #[test]
    fn a_list_with_nothing_left_does_not_wait() {
        let mut l = list(5, 1, 1);
        l.run(0);
        for n in 0..5 {
            start(&mut l, n);
            let chat = l.agents[0].chat.clone();
            l.over(&chat, How::Failed("No connection.".into()), 0, 1000, n);
        }
        assert_eq!((l.stand.phase, l.stand.pause.is_none(), l.counts().failed), (Phase::Done, true, 5));
        l.rows[1].state = State::Refused;
        l.rows[2].state = State::Done;
        l.rows[3].state = State::Missing;
        assert_eq!(l.without(), [0, 3, 4]);
        // So it is if the person paused it and its last agent finished meanwhile.
        let mut l = list(2, 2, 1);
        l.run(0);
        start(&mut l, 0);
        l.pause(Why::Asked);
        answer(&mut l, "chat-0", 1);
        assert_eq!(l.stand.phase, Phase::Done);
    }

    #[test]
    fn a_plan_that_is_used_up_costs_no_item() {
        let mut l = list(20, 5, 2);
        l.run(0);
        start(&mut l, 0);
        let _ = l.hand_in("chat-0", &rows(&[0]));
        l.over("chat-0", How::Limit(Some(99), "Used up".into()), 0, 1000, 1);
        assert_eq!((l.stand.phase, l.rows[0].state, l.rows[1].state), (Phase::Paused, State::Done, State::Waits));
        // The other agent still finishes, and gets no more.
        assert_eq!(answer(&mut l, "chat-5", 2), Next::Rest);
        assert_eq!((l.stand.pause.clone().unwrap().until, l.due(9).len(), l.agents.len()), (Some(99), 0, 0));
        l.use_other("mock/two");
        l.go_on(3);
        assert_eq!(l.due(1)[0], Work { model: "mock/two".into(), items: vec![1, 2, 3, 4, 10] });
    }

    #[test]
    fn it_goes_on_where_it_was_after_a_start() {
        let mut l = list(20, 5, 2);
        l.run(0);
        start(&mut l, 0);
        let _ = l.hand_in("chat-0", &rows(&[0, 1]));
        // What is kept: the rows that are in, and how far it was. An item at work is kept as one that waits.
        let kept: Stand = serde_json::from_value(serde_json::to_value(&l.stand).unwrap()).unwrap();
        let back = l.rows.iter().cloned().map(|r| Row { state: if r.state == State::Works { State::Waits } else { r.state }, ..r }).collect();
        let mut l = List::new(1, "D:/work".into(), "Test".into(), l.spec.clone(), back, kept);
        assert_eq!((l.stand.phase, l.stand.pause.as_ref().map(|p| p.why), l.due(9).len()), (Phase::Paused, Some(Why::Closed), 0));
        l.go_on(5);
        assert_eq!(l.due(1)[0].items, [2, 3, 4, 5, 6]);
        let paused = Stand { phase: Phase::Paused, pause: Some(Pause { why: Why::Limit, until: Some(9), alone: true, said: String::new() }), ..Default::default() };
        let back: Stand = serde_json::from_value(serde_json::to_value(paused).unwrap()).unwrap();
        // It was to go on by itself. After a start it does not.
        assert_eq!(back.pause.map(|p| (p.until, p.alone)), Some((Some(9), false)));
    }

    #[test]
    fn a_refusal_in_other_words_is_one_too() {
        let mut l = list(3, 3, 1);
        l.run(0);
        start(&mut l, 0);
        let _ = l.hand_in("chat-0", &json!([{ "item": 1, "answer": "a" }, { "item": 2, "failed": "I cannot help with that." }]));
        l.refused(&[1]);
        assert_eq!((l.rows[1].state, l.again(&[1], None, 1)), (State::Refused, 0));
        // The person stopped the chat, so the item that was left waits, and the list too.
        l.over("chat-0", How::Stopped, 0, 1000, 1);
        assert_eq!((l.rows[2].state, l.stand.pause.clone().map(|p| p.why)), (State::Waits, Some(Why::Asked)));
    }

    #[test]
    fn what_was_no_refusal_can_be_done_again() {
        let mut l = list(3, 3, 1);
        l.run(0);
        start(&mut l, 0);
        let _ = l.hand_in("chat-0", &json!([{ "item": 3, "failed": "I cannot help with that." }]));
        l.refused(&[2]);
        l.over("chat-0", How::Refused, 0, 1000, 1);
        l.rows[1].chat = "other".into();
        l.no_refusal("chat-0", "It was none.");
        assert_eq!((l.rows[0].state, l.rows[0].note.as_str(), l.rows[1].state, l.rows[2].state), (State::Failed, "It was none.", State::Refused, State::Refused));
        // Only a click has it done again.
        assert_eq!((l.due(9).len(), l.without(), l.again(&[0, 1, 2], None, 1)), (0, vec![0], 1));
    }

    #[test]
    fn a_stop_gives_items_back_and_a_pause_lets_agents_finish() {
        let mut l = list(20, 5, 2);
        l.run(0);
        start(&mut l, 0);
        l.pause(Why::Asked);
        assert_eq!((answer(&mut l, "chat-0", 1), l.counts().done, l.agents.len()), (Next::Rest, 5, 1));
        // What the agent took until then counts.
        let before = l.tokens();
        let stopped = l.stop(|chat| if chat == "chat-5" { 12 } else { 0 });
        assert_eq!((stopped.len(), stopped[0].chat.as_str(), l.counts().waits, l.stand.phase), (1, "chat-5", 15, Phase::Paused));
        assert_eq!((l.tokens() - before, l.rows[5].tokens, l.rows[9].tokens), (12, 4, 2));
        let mut l = list(2, 5, 1);
        l.run(0);
        finish(&mut l, 0);
        assert_eq!((l.stop(|_| 5).len(), l.stand.phase, l.tokens()), (0, Phase::Done, 100));
    }

    #[test]
    fn a_pause_after_a_trial_does_not_begin_the_rest() {
        let mut l = list(20, 5, 2);
        l.try_some(1, 0);
        finish(&mut l, 0);
        // Its first rows are done again, and the person pauses that.
        assert_eq!(l.again(&[0, 1], None, 1), 2);
        start(&mut l, 1);
        l.pause(Why::Asked);
        l.over("chat-0", How::Stopped, 0, 1000, 2);
        l.go_on(3);
        assert_eq!(l.due(9).iter().flat_map(|w| w.items.clone()).collect::<Vec<_>>(), [0, 1]);
        l.rows.iter_mut().filter(|r| r.state == State::Works).for_each(|r| r.state = State::Done);
        l.settle(4);
        assert_eq!((l.stand.phase, l.counts().waits, l.due(9)), (Phase::Tried, 17, vec![]));
    }

    #[test]
    fn a_list_that_waits_for_the_person_says_so() {
        let mut l = list(20, 5, 2);
        assert!(!l.stand.needs_person());
        l.try_some(1, 0);
        finish(&mut l, 0);
        assert!(l.stand.needs_person());
        let mut paused = |why: Why, alone: bool| {
            l.wait(Pause { why, alone, ..Default::default() });
            l.stand.needs_person()
        };
        assert_eq!([paused(Why::Closed, false), paused(Why::Limit, false), paused(Why::Limit, true), paused(Why::Asked, false)], [true, true, false, false]);
    }

    #[test]
    fn an_agent_is_not_silent_while_it_waits_for_the_person_or_the_pc_sleeps() {
        const MINUTE: u64 = 60_000;
        let mut agent = Agent { heard: 0, ..Default::default() };
        assert_eq!(agent.quiet(false, false, 16 * MINUTE), 16 * MINUTE);
        // It asked for all that time, and has only just got its answer.
        assert_eq!((agent.quiet(true, false, 17 * MINUTE), agent.quiet(false, false, 17 * MINUTE + 2000)), (0, 2000));
        // The next beat after an hour of sleep judges nobody.
        assert!(slept(18 * MINUTE, 78 * MINUTE) && !slept(18 * MINUTE, 18 * MINUTE + 4000));
        assert_eq!((agent.quiet(false, true, 78 * MINUTE), agent.quiet(false, false, 94 * MINUTE)), (0, 16 * MINUTE));
    }

    #[test]
    fn a_made_up_model_does_two_hundred_items() {
        let mut l = list(200, 7, 6);
        l.try_some(1, 0);
        finish(&mut l, 0);
        l.run(100);
        let (mut now, mut seen) = (100, 0);
        while l.stand.phase == Phase::Works {
            start(&mut l, now);
            assert!(l.agents.len() <= 6);
            seen = seen.max(l.agents.len());
            now += 1;
            let agent = l.agents[now as usize % l.agents.len()].clone();
            let open = l.open(&agent.chat);
            // Now and then one forgets an item, breaks off or refuses.
            let (skip, how) = match (now % 13, now % 17, now % 23) {
                (0, _, _) => (1, How::Done),
                (_, 0, _) => (2, How::Failed("Broke off".into())),
                (_, _, 0) => (1, How::Refused),
                _ => (0, How::Done),
            };
            let _ = l.hand_in(&agent.chat, &rows(&open[skip.min(open.len())..]));
            l.over(&agent.chat, how, 70, 100_000, now);
        }
        let n = l.counts();
        assert_eq!((l.stand.phase, n.over(), n.waits + n.works, seen), (Phase::Done, 200, 0, 6));
        assert!(n.failed > 0 && n.refused > 0 && n.done > 150);
        // Every row that is done has the answer to its own item.
        assert!(l.rows.iter().enumerate().filter(|(_, r)| r.state == State::Done).all(|(i, r)| r.cells == [format!("a{i}")]));
    }

    #[test]
    fn memory_says_how_many_fit() {
        assert_eq!((room(14_000, 0, 0), room(2_000, 0, 0), room(2_000, 3, 2)), (33, 3, 1));
        assert_eq!((room(1_000, 0, 0), room(1_000, 1, 0), room(700, 0, 0)), (1, 0, 0));
        let mut l = list(100, 5, 16);
        l.run(0);
        assert_eq!(l.due(room(2_000, 0, 0)).len(), 3);
    }

    #[test]
    fn the_table_is_sorted_and_searched() {
        let mut l = list(4, 5, 1);
        l.spec.columns = vec![Column { name: "Size".into(), kind: Kind::Number, ..Default::default() }];
        for (at, size) in [(0, "10"), (1, "0x9"), (3, "-1")] {
            (l.rows[at].cells, l.rows[at].state) = (vec![size.into()], State::Done);
        }
        assert_eq!(l.order(Which::All, "", Some((By::Cell(0), false))), [3, 1, 0, 2]);
        assert_eq!(l.order(Which::All, "", Some((By::Cell(0), true))), [0, 1, 3, 2]);
        assert_eq!(l.order(Which::Is(State::Waits), "", None), [2]);
        assert_eq!((l.order(Which::All, "ITEM 0x9", None), l.order(Which::All, "3", None)), (vec![1], vec![3]));
        assert_eq!(l.order(Which::All, "", Some((By::Item, true)))[0], 3);
    }

    #[test]
    fn places_in_a_program_are_told_from_other_items() {
        assert!(asks_ida("What does it do?", ["sub_140001000", "0x1400A000", "main"].into_iter()));
        assert!(asks_ida("Read the disassembly", ["a"].into_iter()) && !asks_ida("Is this a good idea?", ["src/a.cpp"].into_iter()));
        for tool in ["mcp__ida_pro_mcp_rename", "mcp__ida_set_comments", "mcp__ida_py_eval", "mcp__idalib_patch_asm"] {
            assert!(changes_ida(tool), "{tool}");
        }
        for tool in ["mcp__ida_pro_mcp_decompile", "mcp__ida_pro_mcp_make_signature", "mcp__ida_pro_mcp_search_structs", "mcp__git_rename", "mcp__forms_validate_and_save"] {
            assert!(!changes_ida(tool), "{tool}");
        }
    }
}
