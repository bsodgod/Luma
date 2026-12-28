//! The routes, as a phone gets them, and what it may change in one.

use super::{EFFORTS, GROUPS, Half, Pick, group, planned, text};
use crate::Luma;
use crate::hub::{Route, Snapshot, Tested};
use crate::look::maker;
use crate::phone::{Back, UNKNOWN};
use crate::settings;
use gpui_kit::{Context, Window};
use serde_json::{Value, from_value, json};

/// The backend takes no longer task to test.
const LONGEST: usize = 20_000;

fn color(model: &str) -> String {
    format!("#{:06x}", maker(model))
}

fn effort_name(effort: &str) -> &str {
    settings::EFFORTS.iter().find(|e| e.0 == effort).map_or(effort, |e| e.1)
}

fn label<'a>(s: &'a Snapshot, id: &'a str) -> &'a str {
    s.categories.get(id).map(|r| r.label.as_str()).filter(|l| !l.is_empty()).unwrap_or(id)
}

/// The models a route is set to, by OMP's names for the accounts. One that is still to move to a plan shows the plan
/// already, as in the editor on the PC, so that saving it as it is does not keep it on the API key.
fn set_to(s: &Snapshot, r: &Route, keyed: bool) -> (Option<Half>, Option<Half>) {
    let half = |role: &str| r.resolved.chain.iter().find(|s| s.role == role).map(|s| (s.provider.clone(), s.model.clone()));
    match (half("primary"), half("fallback")) {
        (Some(main), spare) if !keyed => {
            let (main, spare) = planned(s, &main, spare.as_ref());
            (Some(main), spare)
        }
        both => both,
    }
}

fn half(s: &Snapshot, (provider, model): Half) -> Value {
    let name = if model.is_empty() { "default" } else { model.rsplit('/').next().unwrap_or(&model) };
    json!({ "provider": provider, "model": model, "name": name, "color": color(&format!("{provider}/{model}")), "ready": s.signed_in(&provider).is_some(), "paid": s.may_cost(&provider) })
}

fn route(s: &Snapshot, id: &str, r: &Route, keyed: bool) -> Value {
    let (main, spare) = set_to(s, r, keyed);
    let now = match r.resolved.chain.iter().find(|s| s.selected).map(|s| s.role.as_str()) {
        Some("primary") => "main",
        Some("fallback") => "spare",
        _ => "",
    };
    let effort = text(&r.effort, "balanced");
    json!({
        "id": id,
        "label": label(s, id),
        "about": r.description,
        "group": GROUPS.iter().find(|g| g.0 == group(r)).map_or(group(r), |g| g.1),
        "builtin": r.builtin,
        "effort": effort,
        "effort_name": effort_name(&effort),
        "keyed": keyed,
        "main": main.map(|h| half(s, h)),
        "spare": spare.map(|h| half(s, h)),
        "now": now,
    })
}

/// The "provider/model" that a phone picked, if it is there. The backend would only look at the account.
fn picked(s: &Snapshot, choice: &str) -> Result<Pick, &'static str> {
    let (provider, model) = choice.split_once('/').filter(|(provider, model)| !provider.is_empty() && !model.is_empty()).ok_or("Pick a model first.")?;
    let account = s.accounts().into_iter().find(|a| a.provider == provider).ok_or("That account is not signed in on the PC. Pick a model of another one.")?;
    if !s.models(provider, &account.profile).iter().any(|m| m.id == model) {
        return Err("That account does not have this model any more. Pick another one.");
    }
    Ok(Pick { provider: account.provider, profile: account.profile, model: model.into() })
}

/// What a phone wants a route to be: its main model, its fallback, which is empty for none, and its effort.
fn wanted(s: &Snapshot, with: &Value) -> Result<(Pick, Pick, &'static str), &'static str> {
    let main = picked(s, with["main"].as_str().unwrap_or_default())?;
    let spare = match &with["spare"] {
        Value::Null => Pick::default(),
        Value::String(choice) if choice.is_empty() => Pick::default(),
        Value::String(choice) => picked(s, choice)?,
        _ => return Err(UNKNOWN),
    };
    let effort = EFFORTS.into_iter().find(|e| with["effort"] == *e).ok_or(UNKNOWN)?;
    Ok((main, spare, effort))
}

/// Where a task would go.
fn tested(s: &Snapshot, data: Value) -> Option<Value> {
    let t: Tested = from_value(data).ok()?;
    let id = t.category?;
    let model = t.resolved.provider.map(|provider| format!("{provider}/{}", text(&t.resolved.model, "default"))).unwrap_or_default();
    Some(json!({ "route": id, "label": label(s, &id), "color": color(&model), "model": model }))
}

impl Luma {
    pub fn told_routes(&self) -> Value {
        let s = &self.state.snapshot;
        let routes: Vec<_> = s.categories.iter().map(|(id, r)| route(s, id, r, self.saved.keyed.contains(id))).collect();
        json!({ "routes": routes, "efforts": settings::EFFORTS.map(|(id, name)| json!({ "id": id, "name": name })) })
    }

    pub fn route_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "save" => self.route_by_phone(with, back, window, cx),
            "test" => {
                let prompt = with["prompt"].as_str().unwrap_or_default().trim();
                if prompt.is_empty() {
                    return back.no("Write what the task is first.");
                }
                if prompt.encode_utf16().count() > LONGEST {
                    return back.no("This is too long. A few sentences are enough.");
                }
                self.request(json!({ "tool": "ai_hub_classify_task", "args": { "prompt": prompt } }), window, cx, |this, answer, _, _| {
                    back.give(answer.and_then(|answer| tested(&this.state.snapshot, answer.data).ok_or("Luma could not tell where this goes.".into())));
                });
            }
            _ => back.no(UNKNOWN),
        }
    }

    fn route_by_phone(&mut self, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let (s, page) = (&self.state.snapshot, &self.routing);
        let Some(id) = with["id"].as_str().filter(|id| s.categories.contains_key(*id)) else { return back.no("This route is not there any more.") };
        // Saved on the PC later, the form would undo this.
        if page.form.as_ref().is_some_and(|form| form.id.as_deref() == Some(id)) {
            return back.no("This route is open on the PC. Save or close it there first.");
        }
        if page.mover.busy == Some(self.run) {
            return back.no("Luma is changing the routes right now. Try again in a moment.");
        }
        match wanted(s, with) {
            Ok((main, spare, effort)) => {
                let args = json!({ "id": id, "label": label(s, id), "effort": effort });
                self.put_route(args, main, spare, window, cx, |_, answer, _, _| back.done(answer.map(drop)));
            }
            Err(why) => back.no(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{planned, route, set_to, tested, wanted};
    use crate::hub::Snapshot;
    use crate::phone::UNKNOWN;
    use serde_json::{Value, from_value, json};

    /// Two accounts of one maker, of which one is the plan, and a route on the API key.
    fn snapshot() -> Snapshot {
        let account = |models: &[&str]| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "accountCount": 1, "models": models.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>() }] });
        let step = |role: &str, provider: &str, model: &str, selected: bool| json!({ "role": role, "provider": provider, "model": model, "ready": selected, "selected": selected });
        from_value(json!({
            "categories": {
                "coding": { "label": "Coding", "description": "Write code", "group": "engineering", "builtin": true, "primary": { "provider": "openai", "model": "g" }, "resolved": { "chain": [step("primary", "openai", "g", true), step("fallback", "groq", "x", false)] } },
                "mine": { "effort": "deep", "resolved": { "chain": [] } },
                "turned": { "resolved": { "chain": [step("primary", "openai", "g", true), step("fallback", "openai-codex", "g", true)] } },
            },
            "providers": { "openai": account(&["g", "img"]), "openai-codex": account(&["g"]), "openrouter": account(&["z-ai/glm"]) },
        }))
        .unwrap()
    }

    #[test]
    fn a_phone_sees_the_plan_that_a_route_moves_to() {
        let s = snapshot();
        let see = |id: &str, keyed: bool| route(&s, id, &s.categories[id], keyed);
        let (moving, kept) = (see("coding", false), see("coding", true));
        assert!(moving["main"]["provider"] == "openai-codex" && moving["main"]["paid"] == false && moving["keyed"] == false);
        assert!(kept["main"]["provider"] == "openai" && kept["main"]["paid"] == true && kept["main"]["ready"] == true);
        assert!(kept["spare"]["ready"] == false && kept["now"] == "main" && kept["group"] == "Engineering" && kept["effort_name"] == "Balanced");
        let mine = see("mine", false);
        assert!(mine["main"].is_null() && mine["spare"].is_null() && mine["now"] == "" && mine["label"] == "mine" && mine["effort_name"] == "Deep" && mine["group"] == "Custom");
    }

    #[test]
    fn saving_what_is_shown_keeps_no_route_on_the_key() {
        let s = snapshot();
        for id in ["coding", "turned"] {
            let (main, spare) = set_to(&s, &s.categories[id], false);
            let main = main.unwrap();
            assert_eq!(planned(&s, &main, spare.as_ref()), (main, spare), "{id}");
        }
    }

    #[test]
    fn only_models_that_are_there_go_into_a_route() {
        let s = snapshot();
        let ask = |main: &str, spare: Value, effort: &str| wanted(&s, &json!({ "main": main, "spare": spare, "effort": effort })).map(|(main, spare, effort)| [main.provider, main.model, spare.provider, spare.model, effort.into()]);
        assert_eq!(ask("openrouter/z-ai/glm", json!("openai/img"), "fast"), Ok(["openrouter", "z-ai/glm", "openai", "img", "fast"].map(String::from)));
        assert_eq!(ask("openai/g", Value::Null, "deep"), Ok(["openai", "g", "", "", "deep"].map(String::from)));
        for (main, spare, effort) in [("", json!(null), "fast"), ("openai/", json!(null), "fast"), ("openai/gone", json!(null), "fast"), ("groq/x", json!(null), "fast"), ("openai/g", json!("openai-codex/img"), "fast")] {
            assert!(ask(main, spare, effort).is_err_and(|why| why != UNKNOWN), "{main}");
        }
        assert_eq!([ask("openai/g", json!(7), "fast"), ask("openai/g", json!(null), "most")], [Err(UNKNOWN), Err(UNKNOWN)]);
    }

    #[test]
    fn a_tested_task_names_its_route() {
        let s = snapshot();
        let to = tested(&s, json!({ "category": "coding", "resolved": { "provider": "openai-codex", "model": "g", "chain": [] } })).unwrap();
        assert!(to["route"] == "coding" && to["label"] == "Coding" && to["model"] == "openai-codex/g");
        assert_eq!(tested(&s, json!({ "category": "mine", "resolved": { "provider": null } })).unwrap()["model"], "");
        assert!(tested(&s, json!({})).is_none());
    }
}
