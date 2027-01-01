//! Luma's own Artex from the page: setting it up, starting and stopping it, its model, and what it may test.

use super::site::{self, Maker, Site, Why};
use super::{Artex, Open, bytes, own};
use crate::Luma;
use crate::computer::seat::guard;
use crate::apikeys;
use crate::hub::{self, Snapshot};
use crate::phone::gate::hex;
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::*;
use std::time::{Duration, Instant};

/// Who a model can come from: the name, Artex's word for it, and whether it needs an address.
pub const MAKERS: [(&str, &str, bool); 3] = [("Anthropic", "anthropic", false), ("OpenAI", "openai-responses", false), ("Another one", "openai", true)];

/// How long Luma waits before it connects the plans anew.
const AGAIN: Duration = Duration::from_secs(60);

pub struct ModelForm {
    /// The plan that the model is from, by OMP's name, or else one of `MAKERS`.
    pub plan: Option<String>,
    pub maker: usize,
    pub address: Entity<InputState>,
    pub key: Entity<InputState>,
    pub model: Entity<InputState>,
    /// What the key can use, once it was asked.
    pub all: Vec<String>,
    pub busy: bool,
    pub wrong: Option<String>,
}

pub struct PlaceForm {
    pub name: Entity<InputState>,
    pub spots: Entity<TextareaState>,
    pub may: bool,
    pub busy: bool,
    pub wrong: Option<String>,
}

/// What came of a start.
enum Came {
    On(own::Own, Option<Result<own::Plans, String>>, Site),
    /// Windows got its Linux part and wants a restart.
    Restart,
}

impl Artex {
    pub(super) fn own(&self) -> bool {
        self.kept.now.own
    }

    /// Windows has its Linux part, but the PC did not start anew since.
    pub(super) fn restarts(&self) -> bool {
        self.kept.now.restart > 0 && own::started().abs_diff(self.kept.now.restart) < 90
    }

    pub(super) fn step(&self) -> Option<&'static str> {
        self.work.as_ref().map(|step| *step.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub(super) fn loses(&self) -> Option<String> {
        if self.work.is_some() {
            return Some("Artex is still being set up or started. Closing breaks that off.".into());
        }
        let runs = self.own.is_some() && self.seen.iter().flat_map(|s| &s.tasks).any(|t| t.running());
        runs.then(|| "A security test runs in Artex, which ends with Luma. The test can go on when you start Artex again.".into())
    }

    /// Luma closes. Nobody waits for it, and its database can bear that.
    pub(super) fn ends(&mut self) {
        self.plans = None;
        if self.own.take().is_some() {
            own::let_go();
        }
    }

    fn word(&self) -> Result<String, String> {
        let word = bytes(&self.kept.now.word).ok_or("The password of Artex is lost.")?;
        String::from_utf8(guard(&word, true)?).map_err(|e| e.to_string())
    }
}

pub struct Plan {
    /// OMP's name for it.
    pub id: String,
    pub name: String,
    pub models: Vec<String>,
}

/// The plans that Artex may use. An account that is paid by use is never one.
pub fn plans(s: &Snapshot) -> Vec<Plan> {
    let mine = s.accounts().into_iter().filter(|a| hub::plan(&a.provider) && !s.may_cost(&a.provider));
    mine.map(|a| {
        let models = s.models(&a.provider, &a.profile).iter().map(|m| m.id.clone()).collect();
        // Without the number of its models.
        let name = a.label.rsplit_once(" (").map_or(a.label.as_str(), |(name, _)| name).to_string();
        Plan { id: a.provider, name, models }
    })
    .collect()
}

fn sealed(text: &str) -> Result<String, String> {
    guard(text.as_bytes(), false).map(|data| hex(&data))
}

impl Luma {
    /// What connects Artex to the plans. The word is made once, for Artex keeps it.
    fn artex_share(&mut self) -> Result<own::Share, String> {
        let plans: Vec<_> = plans(&self.state.snapshot).into_iter().map(|p| p.id).collect();
        if plans.is_empty() {
            return Err("You are signed in to no plan. Sign in on the page Providers, or use an API key.".into());
        }
        let keys = plans.iter().filter(|id| apikeys::beside(&self.state.snapshot.keys, id)).cloned().collect();
        let a = &mut self.parts.artex;
        if a.kept.now.door.is_empty() {
            a.kept.now.door = sealed(&format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple()))?;
            a.kept.save()?;
        }
        let word = bytes(&a.kept.now.door).ok_or("The word between Luma and Artex is lost. Pick the model again.")?;
        Ok(own::Share { plans, keys, word: String::from_utf8(guard(&word, true)?).map_err(|e| e.to_string())?, refused: a.kept.now.refused.clone() })
    }

    /// A model that refused gets nothing more from Artex, and what runs is paused. That lasts until the person picks a model
    /// or allows this one again, also if Luma is closed in between.
    pub(super) fn artex_cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        let Some(off) = a.plans.as_ref().map(|p| std::mem::take(&mut p.heard().off)).filter(|off| !off.is_empty()) else { return };
        let words = format!("{} refused. Luma cut Artex off from it.", off[0]);
        for model in off {
            if !a.kept.now.refused.contains(&model) {
                a.kept.now.refused.push(model);
            }
        }
        let saved = a.kept.save();
        let run: Vec<_> = a.seen.iter().flat_map(|s| &s.tasks).filter(|t| t.running()).map(|t| t.id.clone()).collect();
        match saved {
            Ok(()) => self.say(words, window, cx),
            Err(why) => self.fail(why, window, cx),
        }
        for id in run {
            self.artex_control(id, "pause", window, cx);
        }
        cx.notify();
    }

    /// The person lets Artex ask the model again that refused.
    pub(super) fn artex_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        let Some(model) = a.refused().map(String::from) else { return };
        a.kept.now.refused.retain(|m| *m != model);
        // It is connected anew, for the one that runs keeps the model off.
        (a.plans, a.tried) = (None, None);
        if let Err(why) = a.kept.save() {
            self.fail(why, window, cx);
        }
        self.artex_mend(window, cx);
        cx.notify();
    }

    /// Connects the plans again if that ended by itself.
    pub(super) fn artex_mend(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        let fine = a.plans.as_mut().is_some_and(|plans| plans.runs());
        let trying = matches!(&a.open, Some(Open::Model(ModelForm { busy: true, .. })));
        if fine || trying || a.own.is_none() || !a.kept.now.plan || a.tried.is_some_and(|at| at.elapsed() < AGAIN) {
            return;
        }
        (a.plans, a.tried) = (None, Some(Instant::now()));
        // Without a plan that is signed in, a test says itself that its model does not answer.
        let Ok(share) = self.artex_share() else { return };
        let refused = share.refused.clone();
        self.artex_ask(move || own::Plans::start(&share).map_err(Why::Said), window, cx, move |this, plans, _, _| {
            let a = &mut this.parts.artex;
            if a.kept.now.refused != refused {
                // The person allowed a model meanwhile, and this one does not know.
                a.tried = None;
                return;
            }
            if let (Ok(plans), None, true) = (plans, &a.plans, a.kept.now.plan) {
                a.plans = Some(plans);
            }
        });
    }

    /// Does something with Luma's own Artex in the background, while the page says what.
    fn artex_work<T: Send + 'static>(&mut self, what: impl FnOnce(&own::Step) -> T + Send + 'static, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static) {
        let step = own::Step::default();
        let a = &mut self.parts.artex;
        (a.work, a.wrong) = (Some(step.clone()), None);
        cx.spawn_in(window, async move |this, cx| {
            let done = cx.background_spawn(async move { what(&step) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.artex.work = None;
                then(this, done, window, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Sets it up if it is not there, and starts it.
    pub(super) fn artex_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        if a.work.is_some() || a.own.is_some() {
            return;
        }
        let ready = a.own() && own::there();
        // Windows got its Linux part before this start of the PC, and still has none that works.
        let tried = a.kept.now.restart > 0 && !a.restarts();
        let word = if ready { a.word() } else { Ok(format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())) };
        let word = match word.and_then(|word| Ok((sealed(&word)?, word))) {
            Ok((kept, word)) => {
                a.kept.now.word = kept;
                word
            }
            Err(why) => {
                a.wrong = Some(why);
                return cx.notify();
            }
        };
        // Kept first: without it nobody could sign in to what was set up.
        if let Err(why) = a.kept.save() {
            a.wrong = Some(why);
            return cx.notify();
        }
        let share = if self.parts.artex.kept.now.plan { self.artex_share().ok() } else { None };
        let whole = move |step: &own::Step| -> Result<Came, String> {
            if !ready {
                match own::set_up(step) {
                    Ok(()) => {}
                    Err(own::Stop::Linux) if tried => return Err("Windows cannot run Linux here. Virtualization may be switched off in the BIOS of this PC.".into()),
                    Err(own::Stop::Linux) => {
                        own::add_linux(step)?;
                        return Ok(Came::Restart);
                    }
                    Err(own::Stop::Said(why)) => return Err(why),
                }
            }
            let (own, plans) = own::start(step, share.as_ref())?;
            let site = if ready { Site::sign_in(own::ADDRESS.into(), own::PERSON, &word) } else { own::claim(&word) };
            site.map(|site| Came::On(own, plans, site)).map_err(Why::words)
        };
        self.artex_work(whole, window, cx, |this, came, window, cx| {
            let a = &mut this.parts.artex;
            match came {
                Ok(Came::On(own, plans, site)) => {
                    a.turn += 1;
                    a.plans = plans.and_then(Result::ok);
                    a.tried = Some(Instant::now());
                    (a.own, a.site, a.asking) = (Some(own), Some(site), false);
                    (a.kept.now.own, a.kept.now.restart) = (true, 0);
                    a.kept.now.token.clear();
                }
                Ok(Came::Restart) => a.kept.now.restart = own::started(),
                Err(why) => a.wrong = Some(why),
            }
            if let Err(why) = a.kept.save() {
                this.fail(why, window, cx);
            }
            this.artex_look(window, cx);
        });
    }

    /// Its sign-in ran out while it runs.
    pub(super) fn artex_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        a.turn += 1;
        (a.site, a.asking, a.changing) = (None, false, false);
        a.busy.clear();
        a.live.breaks();
        let word = a.word();
        self.artex_work(move |_| word.and_then(|word| Site::sign_in(own::ADDRESS.into(), own::PERSON, &word).map_err(Why::words)), window, cx, |this, site, window, cx| {
            match site {
                Ok(site) => this.parts.artex.site = Some(site),
                Err(why) => this.parts.artex.wrong = Some(why),
            }
            this.artex_look(window, cx);
        });
    }

    fn artex_off(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<own::Own> {
        self.artex_cut(window, cx);
        let a = &mut self.parts.artex;
        a.turn += 1;
        (a.site, a.seen, a.open, a.asking, a.changing) = (None, None, None, false, false);
        a.busy.clear();
        a.told.clear();
        a.live.leave();
        a.trail.leave();
        a.tune.leave();
        a.plans = None;
        a.own.take()
    }

    /// It ended by itself.
    pub(super) fn artex_fell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        drop(self.artex_off(window, cx));
        self.parts.artex.wrong = Some("Artex ended by itself. Start it again.".into());
        self.drop_notice(super::ROW, cx);
        cx.notify();
    }

    pub(super) fn artex_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own = self.artex_off(window, cx);
        self.drop_notice(super::ROW, cx);
        self.artex_work(move |step| own::stop(own, step), window, cx, |_, (), _, _| {});
    }

    pub(super) fn artex_remove(&mut self, cx: &mut Context<Self>) {
        self.confirm("Remove Artex from this PC?", "All its tests and findings, its model key and the addresses you allowed are deleted for good. This frees about 9 GB.", "Remove", |this, window, cx| {
            let own = this.artex_off(window, cx);
            this.drop_notice(super::ROW, cx);
            let gone = move |step: &own::Step| {
                own::stop(own, step);
                own::remove()
            };
            this.artex_work(gone, window, cx, |this, gone, window, cx| {
                let a = &mut this.parts.artex;
                let kept = gone.and_then(|()| {
                    (a.kept.now.own, a.kept.now.plan) = (false, false);
                    (a.kept.now.word, a.kept.now.door) = Default::default();
                    a.kept.save()
                });
                match kept {
                    Ok(()) => this.say("Artex is removed.", window, cx),
                    Err(why) => a.wrong = Some(why),
                }
            });
        }, cx);
    }

    /// For Artex's own page in the browser, which asks for it.
    pub(super) fn artex_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.parts.artex.word() {
            Ok(word) => self.copy(word, window, cx),
            Err(why) => self.fail(why, window, cx),
        }
    }

    pub(super) fn artex_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let address = cx.new(|cx| InputState::new(window, cx).placeholder("https://openrouter.ai/api/v1"));
        let key = cx.new(|cx| InputState::new(window, cx).masked(true));
        let model = cx.new(|cx| InputState::new(window, cx));
        // A plan is paid already, so it comes first.
        let plan = if self.parts.artex.own() { plans(&self.state.snapshot).into_iter().next().map(|p| p.id) } else { None };
        if plan.is_none() {
            key.update(cx, |field, cx| field.focus(window, cx));
        }
        self.parts.artex.open = Some(Open::Model(ModelForm { plan, maker: 0, address, key, model, all: vec![], busy: false, wrong: None }));
        cx.notify();
    }

    /// Asks what the key can use, or takes the model that was picked.
    pub(super) fn artex_take(&mut self, pick: bool, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        let (Some(site), Some(Open::Model(form))) = (a.site.clone(), &mut a.open) else { return };
        if form.busy {
            return;
        }
        if let Some(plan) = form.plan.clone() {
            return self.artex_take_plan(site, &plan, window, cx);
        }
        let [address, key, model] = [&form.address, &form.key, &form.model].map(|f| f.read(cx).value().trim().to_string());
        let (_, format, other) = MAKERS[form.maker];
        let address = if other { address } else { String::new() };
        form.wrong = match () {
            () if other && !address.starts_with("https://") => Some("Type the address of its API. It begins with https://."),
            () if key.is_empty() => Some("Paste the API key."),
            () if pick && model.is_empty() => Some("Pick a model."),
            () => None,
        }
        .map(String::from);
        if form.wrong.is_some() {
            return cx.notify();
        }
        form.busy = true;
        let ask = move || {
            let maker = Maker { format, address, key };
            if pick { site.use_model(&maker, &model).map(|()| vec![]) } else { site.models(&maker) }
        };
        self.artex_ask(ask, window, cx, move |this, said, window, cx| {
            let Some(Open::Model(form)) = &mut this.parts.artex.open else { return };
            form.busy = false;
            match said {
                Ok(_) if pick => {
                    let a = &mut this.parts.artex;
                    (a.open, a.plans, a.kept.now.plan) = (None, None, false);
                    if let Err(why) = a.kept.save() {
                        this.fail(why, window, cx);
                    }
                    this.say("Artex uses this model now.", window, cx);
                    this.artex_look(window, cx);
                }
                Ok(all) if all.is_empty() => form.wrong = Some("It names no models. Type the name of one.".into()),
                Ok(all) => form.all = all,
                Err(why) => form.wrong = Some(why.words()),
            }
        });
    }

    /// Takes a model of a plan. The plans are connected anew for it, because others may be signed in by now.
    fn artex_take_plan(&mut self, site: Site, plan: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open::Model(form)) = &self.parts.artex.open else { return };
        let model = form.model.read(cx).value().trim().to_string();
        let known = plans(&self.state.snapshot).iter().any(|p| p.id == plan && p.models.contains(&model));
        let model = format!("{plan}/{model}");
        if known {
            // Who picks it again allows it again.
            self.parts.artex.kept.now.refused.retain(|m| *m != model);
        }
        let share = if known { self.artex_share() } else { Err("Pick a model of this plan.".into()) };
        let old = share.is_ok().then(|| self.parts.artex.plans.take()).flatten();
        let Some(Open::Model(form)) = &mut self.parts.artex.open else { return };
        let share = match share {
            Ok(share) => share,
            Err(why) => {
                form.wrong = Some(why);
                return cx.notify();
            }
        };
        (form.busy, form.wrong) = (true, None);
        let ask = move || {
            drop(old);
            let plans = own::Plans::start(&share).map_err(Why::Said)?;
            let maker = Maker { format: "openai", address: own::DOOR.into(), key: share.word };
            // If Artex cannot use it, the plans stay connected for the model that it has.
            Ok((plans, site.use_model(&maker, &model)))
        };
        self.artex_ask(ask, window, cx, |this, said, window, cx| {
            let a = &mut this.parts.artex;
            let done = said.and_then(|(plans, done)| {
                a.plans = Some(plans);
                done
            });
            match done {
                Ok(()) => {
                    (a.open, a.kept.now.plan) = (None, true);
                    match a.kept.save() {
                        Ok(()) => this.say("Artex uses your plan now.", window, cx),
                        Err(why) => this.fail(why, window, cx),
                    }
                    this.artex_look(window, cx);
                }
                Err(why) => {
                    if let Some(Open::Model(form)) = &mut a.open {
                        (form.busy, form.wrong) = (false, Some(why.words()));
                    }
                }
            }
        });
    }

    pub(super) fn artex_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("My shop"));
        let spots = cx.new(|cx| TextareaState::new(window, cx).placeholder("shop.example.com\n203.0.113.7").auto_grow(3, 8));
        name.update(cx, |field, cx| field.focus(window, cx));
        self.parts.artex.open = Some(Open::Place(PlaceForm { name, spots, may: false, busy: false, wrong: None }));
        cx.notify();
    }

    pub(super) fn artex_allow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        let (Some(site), Some(Open::Place(form))) = (a.site.clone(), &mut a.open) else { return };
        if form.busy {
            return;
        }
        let name = form.name.read(cx).value().trim().to_string();
        let typed = form.spots.read(cx).value().to_string();
        let lines: Vec<&str> = typed.split(['\n', ',']).map(str::trim).filter(|l| !l.is_empty()).collect();
        let bad = lines.iter().find(|l| site::spot(l).is_none());
        form.wrong = match bad {
            _ if name.is_empty() => Some("Give it a name.".into()),
            _ if lines.is_empty() => Some("Type at least one address.".into()),
            Some(bad) => Some(format!("This is not an address: {}", crate::net::short(bad, 60))),
            None if !form.may => Some("Say that you may test it.".into()),
            None => None,
        };
        if form.wrong.is_some() {
            return cx.notify();
        }
        form.busy = true;
        let spots: Vec<String> = lines.iter().filter_map(|l| site::spot(l)).collect();
        self.artex_ask(move || site.allow(&name, &spots), window, cx, |this, done, window, cx| {
            match done {
                Ok(()) => this.parts.artex.open = None,
                Err(why) => {
                    if let Some(Open::Place(form)) = &mut this.parts.artex.open {
                        (form.busy, form.wrong) = (false, Some(why.words()));
                    }
                }
            }
            this.artex_look(window, cx);
        });
    }

    pub(super) fn artex_forbid(&mut self, place: u64, name: &str, cx: &mut Context<Self>) {
        self.confirm(format!("Remove {name}?"), "New tests can no longer use these addresses. Findings stay.", "Remove", move |this, window, cx| {
            let Some(site) = this.parts.artex.site.clone() else { return };
            this.artex_ask(move || site.forbid(place), window, cx, |this, done, window, cx| {
                if let Err(why) = done {
                    this.fail(why.words(), window, cx);
                }
                this.artex_look(window, cx);
            });
        }, cx);
    }
}
