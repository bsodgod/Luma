//! The dialog a job is written in, also the short one of "Tonight…" in the menu of a chat.

use super::watch::programs;
use super::*;
use crate::board::first_line;
use crate::folders;
use crate::dialog::put_back;
use crate::settings::entry_line;
use crate::squad::SIZES;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;

/// The kinds of times and changes, in the order of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Once,
    Daily,
    Weekdays,
    Weekly,
    Every,
    Night,
    Files,
    Ends,
    Version,
}

impl Kind {
    const ALL: [(Kind, &str); 9] = [
        (Kind::Once, "Once"),
        (Kind::Daily, "Every day"),
        (Kind::Weekdays, "Monday to Friday"),
        (Kind::Weekly, "On some days"),
        (Kind::Every, "Every few hours"),
        (Kind::Night, "On the night list"),
        (Kind::Files, "When files change"),
        (Kind::Ends, "When a program ends"),
        (Kind::Version, "When a program is updated"),
    ];

    fn of(when: &When) -> Self {
        match when {
            When::Once { .. } => Kind::Once,
            When::Daily { .. } => Kind::Daily,
            When::Weekdays { .. } => Kind::Weekdays,
            When::Weekly { .. } => Kind::Weekly,
            When::Every { .. } => Kind::Every,
            When::Night => Kind::Night,
            When::Files { .. } => Kind::Files,
            When::Ends { .. } => Kind::Ends,
            When::Version { .. } => Kind::Version,
        }
    }

    fn at_a_time(self) -> bool {
        matches!(self, Kind::Once | Kind::Daily | Kind::Weekdays | Kind::Weekly)
    }
}

/// How often "every few hours" is, how long a job may take, and how full its plan may get.
const HOURS: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 24];
const MINUTES: [u32; 9] = [10, 20, 30, 60, 90, 120, 180, 240, 480];
const PERCENT: [u8; 7] = [40, 50, 60, 70, 80, 90, 100];

pub struct Form {
    /// The job as it is, without what stands in the fields.
    job: Job,
    new: bool,
    /// All that stood in it when the dialog opened.
    was: Value,
    kind: Kind,
    day: i64,
    days: [bool; 7],
    hours: u32,
    program: Program,
    /// What runs, with the titles of its windows.
    programs: Vec<(Program, String)>,
    text: Entity<TextareaState>,
    name: Entity<InputState>,
    time: Entity<InputState>,
    path: Entity<InputState>,
    pattern: Entity<InputState>,
    wrong: String,
}

impl Form {
    /// The job as it stands in the form, or what is missing.
    fn read(&self, cx: &App) -> Result<Job, String> {
        let line = |state: &Entity<InputState>| state.read(cx).value().trim().to_string();
        let minute = || rules::minute(&line(&self.time)).ok_or("The time is not one. Write it like 08:00.");
        let path = || {
            let path = line(&self.path);
            match () {
                _ if path.is_empty() => Err("Say what to watch.".to_string()),
                _ if !Path::new(&path).is_absolute() => Err("Write the whole path of what to watch.".into()),
                _ => Ok(path),
            }
        };
        let when = match self.kind {
            Kind::Once => When::Once { day: self.day, minute: minute()? },
            Kind::Daily => When::Daily { minute: minute()? },
            Kind::Weekdays => When::Weekdays { minute: minute()? },
            Kind::Weekly if !self.days.contains(&true) => return Err("Pick a day of the week.".into()),
            Kind::Weekly => When::Weekly { days: self.days, minute: minute()? },
            Kind::Every => When::Every { hours: self.hours },
            Kind::Night => When::Night,
            Kind::Files => When::Files { path: path()?, pattern: line(&self.pattern) },
            Kind::Ends if self.program.id == 0 => return Err("Pick a program that runs now.".into()),
            Kind::Ends => When::Ends { program: self.program.clone() },
            Kind::Version => When::Version { path: path()? },
        };
        let text = self.text.read(cx).value().trim().to_string();
        let name = Some(line(&self.name)).filter(|n| !n.is_empty()).unwrap_or_else(|| first_line(&text).chars().take(60).collect());
        let folder = &self.job.folder;
        // Its switch is not there for these.
        let only_new = self.job.only_new && self.job.swarm.is_none() && self.job.chat.is_empty();
        match () {
            _ if text.is_empty() => Err("Say what the job is.".into()),
            _ if folder.is_empty() => Err("Pick a folder for it.".into()),
            _ if folders::look(folder) != folders::Is::There => Err("The folder is not there.".into()),
            _ => Ok(Job { text, name, when, only_new, ..self.job.clone() }),
        }
    }

    /// Whether it changes this job.
    pub fn about(&self, id: &str) -> bool {
        self.job.id == id
    }

    /// Whether it is about the same job as the other, which nobody changed since.
    fn same(&self, other: &Form) -> bool {
        (&self.job.id, &self.job.chat, &self.job.text) == (&other.job.id, &other.job.chat, &other.job.text)
    }

    /// Whether it is different from what it was when it opened.
    pub fn typed(&self, cx: &App) -> bool {
        self.all(cx) != self.was
    }

    fn all(&self, cx: &App) -> Value {
        let lines = [&self.name, &self.time, &self.path, &self.pattern].map(|line| line.read(cx).value().to_string());
        json!([self.job, self.kind as u8, self.day, self.days, self.hours, self.program, self.text.read(cx).value().to_string(), lines])
    }
}

/// Names the models that a yes to pay is for.
fn costs(paid: &[String]) -> String {
    let names: Vec<_> = paid.iter().map(|model| short(model)).collect();
    match &names[..] {
        [one] => format!("{one} costs money each time this runs."),
        [some @ .., last] => format!("{} and {last} cost money each time this runs.", some.join(", ")),
        [] => String::new(),
    }
}

/// A button with a list to pick from. Each choice has a word for the program and one for the person.
fn pick(id: &'static str, label: String, choices: Vec<(String, String)>, now: String, view: Entity<Luma>, set: fn(&mut Form, &str)) -> AnyElement {
    let menu = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
        choices.iter().fold(menu.scrollable(true).max_h(px(320.)), |menu, (value, name)| {
            let (view, value) = (view.clone(), value.clone());
            menu.item(PopupMenuItem::new(name.clone()).checked(value == now).on_click(move |_, _, cx| view.update(cx, |this, cx| {
                if let Some(form) = &mut this.parts.jobs.form {
                    set(form, &value);
                    form.wrong.clear();
                }
                cx.notify();
            })))
        })
    };
    button(id, label).outline().h(px(28.)).max_w_full().dropdown_caret(true).dropdown_menu(menu).into_any_element()
}

/// Whether the file of a program can be watched.
fn file_there(path: &Path) -> Result<(), String> {
    // Asked first, for a computer that is off would take half a minute to say that the file is not there.
    match folders::look(path.parent().unwrap_or(path)) {
        folders::Is::Away => Err("The computer or drive with this program does not answer.".into()),
        folders::Is::There if path.is_file() => Ok(()),
        _ => Err("The program's file is not there.".into()),
    }
}

impl Luma {
    /// Opens the dialog for a job, or for a new one.
    pub(super) fn jobs_write(&mut self, id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let old = id.and_then(|id| self.jobs_find(id)).cloned();
        if id.is_some() && old.is_none() {
            return;
        }
        let new = old.is_none();
        let job = old.unwrap_or_else(|| Job { folder: self.saved.project.clone().unwrap_or_default(), ..Default::default() });
        self.jobs_fill(job, new, window, cx);
    }

    /// Opens it for a message that goes on in a chat at night.
    pub(super) fn jobs_tonight(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(known) = self.saved.chats.iter().find(|c| c.id == chat).cloned() else { return };
        let job = Job { name: known.title, folder: known.project, chat: known.id, mode: known.mode, when: When::Night, ..Default::default() };
        self.jobs_fill(job, true, window, cx);
    }

    /// Opens it for a text from elsewhere, such as a recipe.
    pub fn jobs_of(&mut self, name: &str, text: String, swarm: Option<usize>, mode: Option<Mode>, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.saved.project.clone().unwrap_or_default();
        self.jobs_fill(Job { name: name.into(), text, swarm, folder, mode: mode.unwrap_or(Mode::Read), ..Default::default() }, true, window, cx);
    }

    fn jobs_fill(&mut self, job: Job, new: bool, window: &mut Window, cx: &mut Context<Self>) {
        let today = rules::today(now(), &wall);
        let (mut minute, mut day, mut days, mut hours) = (8 * 60, today + 1, [true, false, false, false, false, false, false], 3);
        let (mut path, mut pattern, mut program) = (String::new(), String::new(), Program::default());
        match job.when.clone() {
            When::Once { day: on, minute: at } => (day, minute) = (on, at),
            When::Daily { minute: at } | When::Weekdays { minute: at } => minute = at,
            When::Weekly { days: on, minute: at } => (days, minute) = (on, at),
            When::Every { hours: every } => hours = every,
            When::Files { path: at, pattern: fits } => (path, pattern) = (at, fits),
            When::Ends { program: one } => program = one,
            When::Version { path: at } => path = at,
            When::Night => {}
        }
        let mut line = |hint: &'static str, value: String| cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value));
        // A name that is only the text's beginning goes on following it.
        let named = !new && job.name != first_line(&job.text).chars().take(60).collect::<String>() || new && !job.name.is_empty();
        let name = line("Taken from the text", if named { job.name.clone() } else { String::new() });
        let time = line("08:00", rules::time(minute));
        let path = line("The whole path", path);
        let pattern = line("All files, or such as *.log", pattern);
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("What to do").auto_grow(3, 8).default_value(job.text.clone()));
        text.update(cx, |input, cx| {
            input.focus(window, cx);
            input.set_selected_range(job.text.len()..job.text.len(), cx);
        });
        let mut form = Form { was: Value::Null, kind: Kind::of(&job.when), job, new, day, days, hours, program, programs: vec![], text, name, time, path, pattern, wrong: String::new() };
        form.was = form.all(cx);
        let j = &mut self.parts.jobs;
        j.left.extend(j.form.take());
        if let Some(left) = put_back(&mut j.left, |left| left.typed(cx), |left| left.same(&form)) {
            form = left;
        }
        if form.kind == Kind::Ends {
            form.programs = programs();
        }
        self.parts.jobs.form = Some(form);
        cx.notify();
    }

    /// Saves what stands in the form, after a yes to full access if it needs one.
    fn jobs_save(&mut self, sure: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.parts.jobs.form else { return };
        // One that waits for its turn goes on waiting if it is for the same as before.
        let waits = |job: &Job| self.parts.jobs.waits(&job.id) && self.jobs_find(&job.id).is_some_and(|old| old.when == job.when);
        let read = form.read(cx).and_then(|job| self.jobs_check(&job, waits(&job)).map(|()| (waits(&job), job)));
        let (waits, mut job) = match read {
            Ok(read) => read,
            Err(why) => {
                if let Some(form) = &mut self.parts.jobs.form {
                    form.wrong = why;
                }
                return cx.notify();
            }
        };
        if self.jobs_mode(&job) == Mode::Full && job.trusted != job.sealed() {
            if !sure {
                let text = format!("It changes files and runs any command in {} and elsewhere on this PC, and nobody is asked first. You are asked again when you change what it does.", folder(&job.folder));
                return self.confirm("Nobody watches while this runs any command", text, "Allow and save", |this, window, cx| this.jobs_save(true, window, cx), cx);
            }
            job.trusted = job.sealed();
        }
        let now = now();
        let past = match self.jobs_find(&job.id) {
            // It goes on waiting for the same as before.
            Some(old) if old.when == job.when => old.past.clone(),
            Some(old) => old.past.anew(now),
            None => rules::Past { set: now, ..Default::default() },
        };
        job.past = rules::Past { failed: vec![], rests: None, held: None, waits: 0, off: String::new(), done: None, next: rules::upcoming(&job.when, &past, now, &wall), ..past };
        if job.past.refused != job.text {
            job.past.refused.clear();
        }
        // Other work has nothing that an earlier run did.
        job.past.cut &= self.jobs_find(&job.id).is_some_and(|old| (&old.text, &old.folder, old.swarm) == (&job.text, &job.folder, job.swarm));
        let (new, tonight) = (job.id.is_empty(), !job.chat.is_empty());
        if new {
            job.id = uuid::Uuid::new_v4().to_string();
        }
        // Whoever saves a job wants it to run. The program that one waits for has ended already.
        job.on = !(waits && matches!(job.when, When::Ends { .. }));
        job.skill = Some(self.market_whose(&job.text));
        let j = &mut self.parts.jobs;
        j.watching.remove(&job.id);
        j.queue.retain(|w| waits || w.job != job.id || w.cause == Cause::Hand);
        // What kept it from starting may be what was changed.
        j.queue.iter_mut().filter(|w| w.job == job.id).for_each(|w| w.after = 0);
        j.left.retain(|left| new || !left.about(&job.id));
        let jobs = &mut j.kept.now.jobs;
        match jobs.iter_mut().find(|old| old.id == job.id) {
            Some(old) => *old = job,
            None => jobs.push(job),
        }
        j.form = None;
        self.jobs_keep(window, cx);
        if tonight && new {
            self.say("It is on the night list, on the page Jobs.", window, cx);
        }
    }

    /// Whether a job could run as it is, so that the person hears of it now and not in the morning. One that `waits` for its
    /// turn has no need of its time or its program any more.
    fn jobs_check(&self, job: &Job, waits: bool) -> Result<(), String> {
        // The yes to full access comes after this.
        self.jobs_allowed(&Job { trusted: job.sealed(), ..job.clone() }).map_err(|end| end.why())?;
        match &job.when {
            When::Once { .. } if !waits && rules::next(&job.when, 0, now(), &wall).is_none() => Err("This time has passed.".into()),
            When::Files { path, pattern } => Folder::new(Path::new(path), pattern).map(drop),
            When::Ends { program } if !waits && Running::new(program).is_none() => Err(not_running(program)),
            When::Version { path } => file_there(Path::new(path)),
            _ => Ok(()),
        }
    }

    pub(super) fn jobs_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.parts.jobs.form.as_ref()?;
        let (job, narrow, tonight) = (&form.job, Room::now().window <= 560., !form.job.chat.is_empty());
        let two = |a: Div, b: Div| div().flex_none().grid().grid_cols(if narrow { 1 } else { 2 }).gap_3().child(a.min_w_0()).child(b.min_w_0());
        let line = |state: &Entity<InputState>| Input::new(state).bg(rgb(INSET));
        let text = Textarea::new(&form.text).bg(rgb(INSET));
        let mut body = crate::dialog::body("job-form");
        if tonight {
            body = body.child(field("Message", text));
        } else {
            let name = field("Name", line(&form.name));
            let place = field("Folder", self.jobs_folder(form, cx));
            body = body.child(self.jobs_what(form, text, cx)).child(two(name, place)).child(self.jobs_when(form, cx)).child(two(field("Access", self.jobs_access(form, cx)), field("Model", self.jobs_model(form, cx))));
            let more = match job.mode {
                Mode::Read => job.mode.about(),
                Mode::Ask => "You are asked before it changes a file or runs a command. The question waits on the page Needs you.",
                Mode::Full => job.mode.about(),
            };
            body = body.child(small().flex_none().child(more));
        }
        let body = body.child(self.jobs_limits(form, cx));
        let save = button("save-job", if form.new { "Add" } else { "Save" }).primary().on_click(cx.listener(|this, click: &ClickEvent, window, cx| if click.click_count() < 2 { this.jobs_save(false, window, cx) }));
        let cancel = button("job-cancel", "Cancel").outline().on_click(cx.listener(|this, _, _, cx| {
            this.parts.jobs.form = None;
            cx.notify();
        }));
        let wrong = (!form.wrong.is_empty()).then(|| small().text_color(rgb(BAD)).child(form.wrong.clone()));
        let foot = crate::dialog::foot().child(div().flex_1().min_w_0().children(wrong)).child(cancel).child(save);
        let (title, about) = match (tonight, form.new) {
            (true, _) => ("Tonight in this chat", job.name.clone()),
            (_, true) => ("New job", String::new()),
            _ => ("Edit job", String::new()),
        };
        Some(self.modal(620., title, about, body, foot, cx))
    }

    fn jobs_pick(&self, id: &'static str, label: String, choices: Vec<(String, String)>, now: String, cx: &mut Context<Self>, set: fn(&mut Form, &str)) -> AnyElement {
        pick(id, label, choices, now, cx.entity(), set)
    }

    /// The folders the person works in, and a way to any other.
    fn jobs_folder(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let now = &form.job.folder;
        let known = self.saved.projects.iter();
        let mut folders: Vec<&String> = known.clone().chain((!now.is_empty() && !known.clone().any(|p| p == now)).then_some(now)).collect();
        folders.sort_by_key(|p| folder(p).to_lowercase());
        // Two with the same name are told apart by where they are.
        let name = |path: &String| if folders.iter().filter(|p| folder(p) == folder(path)).count() > 1 { path.clone() } else { folder(path) };
        let label = if now.is_empty() { "Pick a folder".into() } else { folder(now) };
        let pick = self.jobs_pick("job-folder", label, folders.iter().map(|p| (p.to_string(), name(p))).collect(), now.clone(), cx, |form, value| form.job.folder = value.into());
        let other = button("job-folder-other", "Browse").outline().h(px(28.)).on_click(cx.listener(|this, _, window, cx| this.jobs_browse(false, |form, path, _, _| form.job.folder = path, window, cx)));
        row().min_w_0().gap(px(6.)).child(div().min_w_0().child(pick)).child(other)
    }

    /// A message or a goal, and how many work on it.
    fn jobs_what(&self, form: &Form, text: Textarea, cx: &mut Context<Self>) -> Div {
        let swarm = form.job.swarm;
        let kind = |id: &'static str, label: &'static str, to: Option<usize>, cx: &mut Context<Self>| part(id, label, swarm.is_some() == to.is_some()).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(form) = this.parts.jobs.form.as_mut().filter(|f| f.job.swarm.is_some() != to.is_some()) {
                form.job.swarm = to;
            }
            cx.notify();
        }));
        let kinds = segment().child(kind("job-message", "A message", None, cx)).child(kind("job-goal", "A swarm's goal", Some(4), cx));
        let size = swarm.map(|size| {
            let sizes = SIZES.iter().map(|n| (n.to_string(), format!("{n} agents"))).collect();
            self.jobs_pick("job-size", format!("{size} agents"), sizes, size.to_string(), cx, |form, value| form.job.swarm = value.parse().ok())
        });
        col().flex_none().gap(px(8.)).child(row().gap(px(8.)).child(kinds).children(size)).child(text)
    }

    fn jobs_when(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let kinds = Kind::ALL.iter().map(|(kind, name)| (format!("{kind:?}"), name.to_string())).collect();
        let name = Kind::ALL.iter().find(|k| k.0 == form.kind).map_or("", |k| k.1);
        let kind = self.jobs_pick("job-kind", name.into(), kinds, format!("{:?}", form.kind), cx, |form, value| {
            form.kind = Kind::ALL.iter().find(|k| format!("{:?}", k.0) == value).map_or(form.kind, |k| k.0);
            if form.kind == Kind::Ends {
                form.programs = programs();
            }
        });
        let time = form.kind.at_a_time().then(|| div().flex_none().w(px(70.)).child(Input::new(&form.time).bg(rgb(INSET))));
        let first = div().flex().flex_wrap().items_center().gap(px(8.)).child(kind);
        let today = rules::today(now(), &wall);
        let first = match form.kind {
            Kind::Once => {
                let days = (today..today + 15).map(|day| (day.to_string(), rules::day_name(day, today))).collect();
                first.child(self.jobs_pick("job-day", rules::day_name(form.day, today), days, form.day.to_string(), cx, |form, value| form.day = value.parse().unwrap_or(form.day)))
            }
            Kind::Every => {
                let name = |hours: u32| if hours == 1 { "1 hour".to_string() } else { format!("{hours} hours") };
                first.child(self.jobs_pick("job-hours", name(form.hours), HOURS.iter().map(|h| (h.to_string(), name(*h))).collect(), form.hours.to_string(), cx, |form, value| form.hours = value.parse().unwrap_or(form.hours)))
            }
            Kind::Ends => {
                let label = if form.program.id == 0 { "Pick a program".to_string() } else { form.program.name.clone() };
                let one = |(p, title): &(Program, String)| (p.start.to_string() + &p.name, if title.is_empty() { format!("{}, since {}", p.name, wait::clock(p.since(), now())) } else { format!("{}: {}", p.name, title.chars().take(50).collect::<String>()) });
                first.child(self.jobs_pick("job-program", label, form.programs.iter().map(one).collect(), form.program.start.to_string() + &form.program.name, cx, |form, value| {
                    if let Some((p, _)) = form.programs.iter().find(|(p, _)| p.start.to_string() + &p.name == value) {
                        form.program = p.clone();
                    }
                }))
            }
            _ => first,
        };
        let first = first.children((form.kind == Kind::Night).then(|| small().child("From 23:30 to 08:00, one after another."))).children(time);
        let days = (form.kind == Kind::Weekly).then(|| chips().children(rules::WEEK.iter().enumerate().map(|(at, name)| {
            chip(*name, *name, form.days[at]).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(form) = &mut this.parts.jobs.form {
                    form.days[at] ^= true;
                }
                cx.notify();
            }))
        })));
        let browse = |id: &'static str, label: &'static str, files: bool, cx: &mut Context<Self>| button(id, label).outline().h(px(28.)).on_click(cx.listener(move |this, _, window, cx| this.jobs_browse(files, |form, path, window, cx| form.path.update(cx, |field, cx| field.set_value(path, window, cx)), window, cx)));
        let path = matches!(form.kind, Kind::Files | Kind::Version).then(|| {
            let folders = form.kind == Kind::Files;
            let pattern = folders.then(|| div().flex_none().w(px(180.)).child(Input::new(&form.pattern).bg(rgb(INSET))));
            let picks = row().flex_none().gap(px(6.)).children(folders.then(|| browse("job-watch-folder", "Folder", false, cx))).child(browse("job-watch-file", "File", true, cx));
            div().flex().flex_wrap().items_center().gap(px(6.)).child(div().flex_1().min_w(px(200.)).child(Input::new(&form.path).bg(rgb(INSET)))).child(picks).children(pattern)
        });
        let often = matches!(form.kind, Kind::Files | Kind::Version).then(|| {
            let own = if form.kind == Kind::Files && self.jobs_mode(&form.job) != Mode::Read { " What changes while it works does not start it again, for that may be its own doing." } else { "" };
            small().child(format!("It runs {} times a day at most.{own}", rules::A_DAY))
        });
        field("When", col().gap(px(8.)).child(first).children(days).children(path).children(often)).flex_none()
    }

    /// Has the person pick a file or a folder.
    fn jobs_browse(&mut self, files: bool, set: fn(&mut Form, String, &mut Window, &mut Context<Self>), window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files, directories: !files, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.first().map(|p| p.display().to_string()) else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(form) = &mut this.parts.jobs.form {
                    set(form, path, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn jobs_access(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let modes = Mode::ALL.map(|mode| {
            part(mode.name(), mode.name(), form.job.mode == mode).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(form) = &mut this.parts.jobs.form {
                    form.job.mode = mode;
                }
                cx.notify();
            }))
        });
        row().child(segment().children(modes))
    }

    fn jobs_model(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let (s, job) = (&self.state.snapshot, &form.job);
        if job.swarm.is_some() {
            return row().h(px(28.)).child(say("From your routes"));
        }
        let named = |model: &str| if paid(s, model) { format!("{} (API key)", short(model)) } else { short(model).to_string() };
        let usual = self.model_of(None).map_or("As in new chats".to_string(), |m| format!("As in new chats: {}", named(&m)));
        let routes = s.categories.iter().map(|(id, route)| (format!("route:{id}"), format!("Route: {}", if route.label.is_empty() { id } else { &route.label })));
        let models = s.choices().into_iter().map(|m| (m.clone(), crate::cyber::with(named(&m), &m)));
        let choices: Vec<_> = [(String::new(), usual)].into_iter().chain(routes).chain(models).collect();
        let label = choices.iter().find(|c| c.0 == job.model).map_or_else(|| format!("{} is gone", short(&job.model)), |c| c.1.clone());
        let pick = self.jobs_pick("job-model", label, choices, job.model.clone(), cx, |form, value| {
            form.job.model = value.into();
            form.job.paid.clear();
        });
        row().min_w_0().child(pick)
    }

    /// What ends it, and what is told.
    fn jobs_limits(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let (job, kind) = (&form.job, form.kind);
        let time = |minutes: u32| if minutes < 60 || !minutes.is_multiple_of(60) { format!("{minutes} minutes") } else if minutes == 60 { "1 hour".into() } else { format!("{} hours", minutes / 60) };
        let minutes = self.jobs_pick("job-minutes", time(job.minutes), MINUTES.iter().map(|m| (m.to_string(), time(*m))).collect(), job.minutes.to_string(), cx, |form, value| form.job.minutes = value.parse().unwrap_or(60));
        let percent = self.jobs_pick("job-percent", format!("{} %", job.percent), PERCENT.iter().map(|p| (p.to_string(), format!("{p} %"))).collect(), job.percent.to_string(), cx, |form, value| form.job.percent = value.parse().unwrap_or(80));
        let switch = |id: &'static str, title: &'static str, about: String, on: bool, cx: &mut Context<Self>, set: Box<dyn Fn(&mut Job, bool)>| {
            let click = cx.listener(move |this, on: &bool, _, cx| {
                if let Some(form) = &mut this.parts.jobs.form {
                    set(&mut form.job, *on);
                    form.wrong.clear();
                }
                cx.notify();
            });
            entry_line(title, about, Switch::new(id).accessibility_label(title).checked(on).on_click(click)).py(px(10.))
        };
        let costs = self.jobs_models(job).map(|models| self.jobs_paid(&models)).ok().filter(|paid| !paid.is_empty()).map(|paid| {
            let allowed = paid.iter().all(|model| job.paid.contains(model));
            // The yes is for the models that stand here, and for no others.
            switch("job-pays", "Paid by use", costs(&paid), allowed, cx, Box::new(move |job, on| job.paid = if on { paid.clone() } else { vec![] }))
        });
        let missed = (kind.at_a_time() || matches!(kind, Kind::Every | Kind::Ends)).then(|| switch("job-late", "Make up for a missed run", "It then starts late. Otherwise you are told that it was missed.".into(), job.catch_up, cx, Box::new(|job, on| job.catch_up = on)));
        let news = (job.swarm.is_none() && job.chat.is_empty()).then(|| switch("job-news", "Only tell me if something is new", "The model decides that, and knows its last answer.".into(), job.only_new, cx, Box::new(|job, on| job.only_new = on)));
        let nightly = (kind == Kind::Night).then(|| switch("job-nightly", "Every night", "Otherwise it leaves the list a day after it went well.".into(), job.nightly, cx, Box::new(|job, on| job.nightly = on)));
        let stop = div().flex().flex_wrap().items_center().gap(px(8.)).child(minutes).child(say("or when its plan is used to")).child(percent);
        col().flex_none().gap(px(12.)).child(field("Stop after", stop)).child(col().children(costs).children(nightly).children(missed).children(news))
    }
}

#[cfg(test)]
mod tests {
    use super::{HOURS, Kind, MINUTES, PERCENT, costs, file_there};
    use crate::jobs::rules::{Job, When};

    #[test]
    fn a_program_whose_drive_is_away_is_not_missing() {
        let here = std::env::current_exe().unwrap();
        assert_eq!(file_there(&here), Ok(()));
        assert_eq!(file_there(&here.with_file_name("not-there.exe")), Err("The program's file is not there.".into()));
        assert_eq!(file_there(&here.with_file_name("nowhere").join("a.exe")), Err("The program's file is not there.".into()));
        if let Some(free) = ('E'..='Z').map(|l| format!("{l}:\\")).find(|drive| !std::path::Path::new(drive).exists()) {
            assert_eq!(file_there(std::path::Path::new(&format!("{free}a.exe"))), Err("The computer or drive with this program does not answer.".into()));
        }
    }

    #[test]
    fn what_a_job_begins_with_can_be_picked() {
        let job = Job::default();
        assert!(MINUTES.contains(&job.minutes) && PERCENT.contains(&job.percent) && HOURS.contains(&3));
        assert_eq!(Kind::of(&job.when), Kind::Daily);
        assert_eq!(Kind::of(&When::Night), Kind::Night);
    }

    #[test]
    fn a_yes_to_pay_names_its_models() {
        let said = |all: &[&str]| costs(&all.iter().map(|m| m.to_string()).collect::<Vec<_>>());
        assert_eq!(said(&["x/a"]), "a costs money each time this runs.");
        assert_eq!([said(&["x/a", "y/b"]), said(&["x/a", "y/b", "z/c"])], ["a and b cost money each time this runs.", "a, b and c cost money each time this runs."]);
    }
}
