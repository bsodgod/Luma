//! Jobs that wait for something to change: files, a program that ends, a program that is updated.

use super::rules::Turn;
use super::*;

impl Luma {
    pub(super) fn jobs_by_change(&mut self, now: u64, window: &mut Window, cx: &mut Context<Self>) {
        let waits = |j: &Job| j.on && matches!(j.when, When::Files { .. } | When::Ends { .. } | When::Version { .. });
        let jobs: Vec<(String, When)> = self.parts.jobs.kept.now.jobs.iter().filter(|j| waits(j)).map(|j| (j.id.clone(), j.when.clone())).collect();
        self.parts.jobs.watching.retain(|id, (when, _)| jobs.iter().any(|j| j.0 == *id && j.1 == *when));
        for (id, when) in jobs {
            match self.parts.jobs.watching.get(&id) {
                None => self.jobs_watch(&id, when, now, window, cx),
                Some((_, Watching::Lost(_, again))) if *again <= now => self.jobs_watch(&id, when, now, window, cx),
                _ => self.jobs_look(&id, now, window, cx),
            }
        }
    }

    /// Begins to watch what a job waits for.
    fn jobs_watch(&mut self, id: &str, when: When, now: u64, window: &mut Window, cx: &mut Context<Self>) {
        let watching = match &when {
            When::Files { path, pattern } => match Folder::new(Path::new(path), pattern) {
                Ok(folder) => Watching::Files { folder: Box::new(folder), calm: Calm::default(), searches: Searches::default(), checked: now },
                Err(why) => Watching::Lost(why, now + LATER),
            },
            When::Ends { program } => match Running::new(program) {
                Some(running) => Watching::Program(running),
                // It ended while Luma was closed. How is not known any more.
                None => return self.jobs_ended_unseen(id, program.name.clone(), now, window, cx),
            },
            _ => Watching::Version { new: None, next: now },
        };
        self.parts.jobs.watching.insert(id.into(), (when, watching));
        cx.notify();
    }

    fn jobs_ended_unseen(&mut self, id: &str, name: String, now: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.parts.jobs.job(id) else { return };
        // Whatever comes of it, it does not end a second time.
        (job.on, job.past.off) = (false, format!("{name} ended while Luma was closed."));
        let (catch_up, title) = (job.catch_up, job.name.clone());
        if catch_up {
            self.jobs_line_up(Waits::new(id, now, Cause::Ended(name, None), now), window, cx);
        } else {
            let why = format!("{name} ended while Luma was closed.");
            self.jobs_note(id, now, State::Missed, why.clone(), window, cx);
            self.jobs_say(id, &format!("{title} was missed"), &why, News::Failed, window, cx);
        }
        self.jobs_keep(window, cx);
    }

    /// Looks whether something changed. That costs nothing worth naming, however large a folder is.
    fn jobs_look(&mut self, id: &str, now: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.jobs_find(id) else { return };
        let (writes, later, rests) = (self.jobs_mode(job) != Mode::Read, rules::put_off_until_now(&job.past, now, &wall), job.past.rests.is_some_and(|until| now < until));
        let deaf = self.parts.jobs.deaf.get(id).is_some_and(|until| now < *until);
        // While it only waits for its turn, what changes is not its own doing.
        let works = self.jobs_works(id);
        let (own, busy, waits) = (writes && (works || deaf), self.jobs_busy(id), !works && self.parts.jobs.waits(id));
        let Some((when, watching)) = self.parts.jobs.watching.get_mut(id) else { return };
        match watching {
            Watching::Files { folder, calm, searches, checked } => {
                // A folder that is renamed is still watched under its new name, which is not what was asked for.
                let there = now.saturating_sub(*checked) < MINUTE || matches!(when, When::Files { path, .. } if folder.needs(Path::new(path)).exists());
                if now.saturating_sub(*checked) >= MINUTE {
                    *checked = now;
                }
                // What changes while a job writes there may be its own, so nothing is looked for either.
                if own {
                    searches.forget();
                }
                let mut search = None;
                let changed = match folder.look() {
                    Seen::Gone => return self.jobs_lost(id, now, cx),
                    _ if !there => return self.jobs_lost(id, now, cx),
                    Seen::Nothing => None,
                    Seen::Changed(names) => Some(names),
                    Seen::Lost(lost) => {
                        search = if own { None } else { searches.lost(lost).map(|search| (when.clone(), search)) };
                        None
                    }
                };
                let due = calm.look(changed, busy || own, own, now).or(later.filter(|_| !busy && !own));
                // What else changes while it waits for its turn goes with that run, also if Luma is closed until then.
                let more = if waits { calm.take() } else { None };
                if let Some((when, search)) = search {
                    self.jobs_search(id, when, search, cx);
                }
                if let Some(names) = due {
                    self.jobs_changed(id, now, Cause::Files(names), window, cx);
                }
                if let Some(names) = more && let Some(job) = self.parts.jobs.job(id) {
                    let before = job.past.later.clone();
                    rules::put_off(&mut job.past.later, names);
                    if job.past.later != before {
                        self.jobs_keep(window, cx);
                    }
                }
            }
            Watching::Program(running) => {
                let (Some(code), When::Ends { program }) = (running.ended(), when) else { return };
                let name = program.name.clone();
                self.parts.jobs.watching.remove(id);
                self.jobs_line_up(Waits::new(id, now, Cause::Ended(name, Some(code)), now), window, cx);
                if let Some(job) = self.parts.jobs.job(id) {
                    job.on = false;
                }
                self.jobs_keep(window, cx);
            }
            Watching::Version { next, .. } if *next <= now && !busy && !rests => {
                let When::Version { path } = when else { return };
                *next = now + VERSIONS;
                let (id, path) = (id.to_string(), path.clone());
                // Reading a large file's version can take a moment, and a drive may be asleep.
                let stamp = cx.background_spawn(async move { watch::stamp(Path::new(&path)) });
                cx.spawn_in(window, async move |this, cx| {
                    let stamp = stamp.await;
                    let _ = this.update_in(cx, |this, window, cx| this.jobs_stamped(&id, stamp, window, cx));
                })
                .detach();
            }
            _ => {}
        }
    }

    /// Looks whether files a job waits for are among those that Windows lost count of.
    fn jobs_search(&self, id: &str, when: When, search: Search, cx: &mut Context<Self>) {
        let (id, found) = (id.to_string(), cx.background_spawn(async move { search.find() }));
        cx.spawn(async move |this, cx| {
            let names = found.await;
            let _ = this.update(cx, |this, cx| this.jobs_found(&id, when, names, cx));
        })
        .detach();
    }

    fn jobs_found(&mut self, id: &str, when: When, names: Vec<String>, cx: &mut Context<Self>) {
        let Some((_, Watching::Files { calm, searches, .. })) = self.parts.jobs.watching.get_mut(id).filter(|w| w.0 == when) else { return };
        if !names.is_empty() {
            calm.heard(names, now());
            cx.notify();
        }
        if let Some(next) = searches.found() {
            self.jobs_search(id, when, next, cx);
        }
    }

    fn jobs_lost(&mut self, id: &str, now: u64, cx: &mut Context<Self>) {
        if let Some((when, watching)) = self.parts.jobs.watching.get_mut(id) && let When::Files { path, .. } = when {
            *watching = Watching::Lost(format!("{} is gone.", folder(path)), now + LATER);
            cx.notify();
        }
    }

    /// Lines a job up because something changed, or puts that off until the morning.
    fn jobs_changed(&mut self, id: &str, now: u64, mut cause: Cause, window: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.parts.jobs.job(id) else { return };
        let (turn, name) = (rules::changed(&mut job.past, now, &wall), job.name.clone());
        // Written down until a run begins for them, for that may take long or never come.
        if let Cause::Files(names) = &mut cause {
            rules::put_off(&mut job.past.later, std::mem::take(names));
        }
        match turn {
            Turn::Now => self.jobs_line_up(Waits::new(id, now, cause, now), window, cx),
            Turn::Enough => {
                let title = format!("{name} ran {} times today", rules::A_DAY);
                self.jobs_note(id, now, State::Skipped, format!("It ran {} times today. For what changed since, it runs tomorrow.", rules::A_DAY), window, cx);
                self.jobs_say(id, &title, "For what changed since, it runs tomorrow.", News::Failed, window, cx);
            }
            Turn::Later => {}
        }
        self.jobs_keep(window, cx);
    }

    /// Forgets what changed just now, for the person stopped the run for it.
    pub(super) fn jobs_unheard(&mut self, id: &str) {
        if let Some((_, Watching::Files { calm, .. })) = self.parts.jobs.watching.get_mut(id) {
            *calm = Calm::default();
        }
    }

    /// Compares a program's file with how it was. One that changed is looked at again a little later, for it may still be
    /// written.
    fn jobs_stamped(&mut self, id: &str, stamp: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(stamp), now) = (stamp.filter(|_| !self.jobs_busy(id)), now()) else { return };
        let j = &mut self.parts.jobs;
        let Some(job) = j.kept.now.jobs.iter_mut().find(|j| j.id == id) else { return };
        let (Some((_, Watching::Version { new, next })), When::Version { path }) = (j.watching.get_mut(id), &job.when) else { return };
        if !watch::newer(&job.past.stamp, &stamp) {
            *new = None;
            if job.past.stamp != stamp {
                job.past.stamp = stamp;
                self.jobs_keep(window, cx);
            }
        } else if new.as_ref() == Some(&stamp) {
            let cause = Cause::Version(folder(path), stamp);
            *new = None;
            // The file still counts as new until a run begins for it.
            self.jobs_changed(id, now, cause, window, cx);
        } else {
            (*new, *next) = (Some(stamp), now + SETTLED);
        }
    }
}
