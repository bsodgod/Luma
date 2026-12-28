//! The settings, as a phone gets them, and which of them it may change.

use super::{AGENTS, AWAKE, Item, MAY, NOTICES, PARTS, PERMISSIONS, Part, answered};
use crate::Luma;
use crate::phone::{Back, UNKNOWN};
use gpui_kit::{Context, Window};
use serde_json::{Value, from_value, json};

/// Numbers too go to the phone as words, so that what comes back looks the same.
fn word(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), Into::into)
}

fn seen(item: &Item, value: Value) -> Value {
    let all: Vec<_> = item.all.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
    let (kind, value) = if all.is_empty() { ("switch", value) } else { ("choice", word(&value).into()) };
    json!({ "key": item.key, "title": item.title, "about": item.about, "kind": kind, "value": value, "all": all, "locked": "" })
}

/// What an agent may do. Nobody is asked there, so a phone chooses only what is stricter than now, unless it may `full`.
fn may(now: &str, full: bool) -> Value {
    // A mode this Luma has no name for can only be left for the strictest.
    let from = if full { 0 } else { PERMISSIONS.iter().position(|p| p.0 == now).unwrap_or(PERMISSIONS.len() - 1) };
    let all: Vec<_> = PERMISSIONS[from..].iter().map(|(id, name, about)| json!({ "id": id, "name": name, "about": about })).collect();
    let mut out = seen(&MAY, now.into());
    let strictest = !full && PERMISSIONS.last().is_some_and(|p| p.0 == now);
    out["locked"] = if strictest { "This is the strictest there is. Only the PC can allow more." } else { "" }.into();
    if !full {
        out["about"] = format!("{} From a phone it can only be made stricter.", MAY.about).into();
    }
    (out["kind"], out["all"]) = ("choice".into(), all.into());
    out
}

/// Everything there is, with the value that `now` finds for each.
fn told(version: &str, now: impl Fn(&str) -> Value, full: bool) -> Value {
    let one = |item: &Item| seen(item, now(item.key));
    let agents: Vec<_> = [may(&word(&now(MAY.key)), full)].into_iter().chain(AGENTS.iter().map(one)).collect();
    let group = |part: Part, items: Vec<Value>| json!({ "name": PARTS.iter().find(|p| p.0 == part).map(|p| p.1), "items": items });
    json!({ "version": version, "groups": [group(Part::Agents, agents), group(Part::Notices, vec![one(&NOTICES), one(&AWAKE)])] })
}

/// The value a phone wants for a setting, if it is one of those it was shown.
fn wanted(told: &Value, with: &Value) -> Result<Value, String> {
    let mut items = told["groups"].as_array().into_iter().flatten().flat_map(|group| group["items"].as_array().into_iter().flatten());
    let item = items.find(|item| item["key"] == with["key"]).ok_or(UNKNOWN)?;
    match item["locked"].as_str() {
        Some("") => {}
        why => return Err(why.unwrap_or(UNKNOWN).into()),
    }
    if item["kind"] == "switch" {
        return with["value"].as_bool().map(Into::into).ok_or(UNKNOWN.into());
    }
    let value = word(&with["value"]);
    let there = item["all"].as_array().is_some_and(|all| all.iter().any(|one| one["id"] == value.as_str()));
    // It may have been changed on the PC since.
    there.then(|| answered(&value)).ok_or("That is not one of the choices any more.".into())
}

impl Luma {
    pub fn told_settings(&self) -> Value {
        let now = |key: &str| match key {
            _ if key == NOTICES.key => json!(self.saved.notices),
            _ if key == AWAKE.key => self.saved.awake.into(),
            _ => self.chosen(key),
        };
        let mut all = told(env!("CARGO_PKG_VERSION"), now, self.phone_gives_all());
        if let Some(groups) = all["groups"].as_array_mut() {
            groups.push(crate::apikeys::told(self));
        }
        all
    }

    pub fn setting_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        if what != "save" {
            return back.no(UNKNOWN);
        }
        let value = match wanted(&self.told_settings(), with) {
            Ok(value) => value,
            Err(why) => return back.no(why),
        };
        if let Some(id) = with["key"].as_str().and_then(|key| key.strip_prefix("apikeys:")) {
            return back.done(self.apikeys_from_phone(id, value == true, window, cx));
        }
        match AGENTS.iter().chain([&MAY]).map(|item| item.key).find(|key| with["key"] == *key) {
            Some(key) => self.put_default(key, value, window, cx, |_, answer, _, _| back.done(answer.map(drop))),
            None => back.done(self.keep_setting(with["key"] == AWAKE.key, value, cx)),
        }
    }

    /// One of the two that the window keeps itself. It stays as it was when it cannot be saved.
    fn keep_setting(&mut self, awake: bool, value: Value, cx: &mut Context<Self>) -> Result<(), String> {
        let before = (self.saved.notices, self.saved.awake);
        if awake {
            self.saved.awake = value == true;
        } else {
            self.saved.notices = from_value(value).map_err(|_| UNKNOWN)?;
        }
        if let Err(error) = self.saved.save() {
            (self.saved.notices, self.saved.awake) = before;
            // Windows' own words name no folder. Luma's do, with the person's name in it.
            return Err(if error.raw_os_error().is_some() { format!("The PC could not save this: {error}") } else { "Luma could not read its own settings when it started, so it leaves them alone. Quit it on the PC and start it there again.".into() });
        }
        if awake {
            self.stay_awake(cx);
        }
        cx.notify();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{may, told, wanted};
    use crate::phone::UNKNOWN;
    use serde_json::{Value, json};

    fn all(full: bool) -> Value {
        let now = |key: &str| match key {
            "defaultConcurrency" => 4.into(),
            "defaultTimeoutSeconds" => 600.into(),
            "defaultEffort" => "deep".into(),
            "defaultPermissionMode" => "acceptEdits".into(),
            "notices" => "asks".into(),
            _ => true.into(),
        };
        told("1.2.3", now, full)
    }

    #[test]
    fn a_phone_sees_what_is_chosen_among_the_answers() {
        let told = all(false);
        assert_eq!([&told["groups"][0]["name"], &told["groups"][1]["name"], &told["version"]], ["Agents", "Notices and power", "1.2.3"]);
        let items: Vec<_> = told["groups"].as_array().unwrap().iter().flat_map(|g| g["items"].as_array().unwrap()).collect();
        assert_eq!(items.len(), 9);
        for item in items {
            let there = item["all"].as_array().unwrap().iter().any(|one| one["id"] == item["value"]);
            assert_eq!(there, item["kind"] == "choice", "{item}");
            assert_eq!(item["value"].is_boolean(), item["kind"] == "switch", "{item}");
        }
    }

    #[test]
    fn a_phone_makes_agents_only_stricter() {
        let ids = |now: &str, full: bool| may(now, full)["all"].as_array().unwrap().iter().map(|one| one["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(ids("bypassPermissions", false), ["bypassPermissions", "acceptEdits", "default"]);
        assert_eq!([ids("acceptEdits", false), ids("default", false), ids("other", false)], [vec!["acceptEdits", "default"], vec!["default"], vec!["default"]]);
        assert_eq!(ids("default", true).len(), 3);
        let locked = |now: &str, full: bool| may(now, full)["locked"] != "";
        assert_eq!([locked("default", false), locked("default", true), locked("acceptEdits", false), locked("other", false)], [true, false, false, false]);
    }

    #[test]
    fn only_what_was_shown_is_saved() {
        let ask = |full: bool, key: &str, value: Value| wanted(&all(full), &json!({ "key": key, "value": value }));
        assert_eq!([ask(false, "defaultConcurrency", "8".into()), ask(false, "defaultConcurrency", 8.into())], [Ok(8.into()), Ok(8.into())]);
        assert_eq!(ask(false, "notices", "off".into()), Ok("off".into()));
        assert_eq!(ask(false, "logUsage", false.into()), Ok(false.into()));
        assert_eq!(ask(false, "defaultPermissionMode", "default".into()), Ok("default".into()));
        assert!(ask(false, "defaultPermissionMode", "bypassPermissions".into()).is_err() && ask(true, "defaultPermissionMode", "bypassPermissions".into()).is_ok());
        assert!(ask(false, "defaultConcurrency", 7.into()).is_err() && ask(false, "defaultEffort", Value::Null).is_err());
        for (key, value) in [("logUsage", json!("yes")), ("awake", Value::Null), ("phone", json!(false)), ("", json!(1))] {
            assert_eq!(ask(true, key, value), Err(UNKNOWN.into()), "{key}");
        }
    }
}
