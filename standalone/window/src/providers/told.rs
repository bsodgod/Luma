//! The accounts, as a phone gets them.

use super::own_words;
use crate::Luma;
use crate::hub::{HERE, Profile, Provider, Snapshot, by_use};
use crate::look::maker;
use crate::phone::{Back, UNKNOWN};
use gpui_kit::{Context, Window};
use serde_json::{Value, json};

fn color(model: &str) -> String {
    format!("#{:06x}", maker(model))
}

/// How one without a sign-in is paid. The backend also calls it a plan when it cannot know.
fn kind(provider: &str, f: &Profile) -> &'static str {
    match f.credential_type.as_str() {
        "api_key" => "API key",
        "oauth" if f.account_count > 0 => "Plan",
        _ if by_use(provider) => "API key",
        _ => "",
    }
}

/// An account without what the backend says about it, for that is mostly the person's address.
fn account(s: &Snapshot, id: &str, p: &Provider, f: &Profile) -> Value {
    let name = [&f.label, &p.display_name].into_iter().find(|n| !n.is_empty()).map_or(id, |n| n);
    let (off, may_cost) = (s.off(id), s.may_cost(id));
    let kind = match f.ready {
        _ if off => "API key",
        true if may_cost => "API key",
        true if f.account_count > 0 && !HERE.contains(&id) => "Plan",
        true => "",
        false => kind(id, f),
    };
    let about = match kind {
        _ if off => "Its API key is off".into(),
        _ if !f.ready => "Not signed in".into(),
        _ if s.beside_plan(id) => "Paid by use, though you also have a plan of the same maker".into(),
        _ if f.account_count == 0 => "Found on the PC, not signed in through OMP".into(),
        _ if f.account_count > 1 => format!("{} accounts signed in", f.account_count),
        // Some plans come with a key too, so this does not say that it is paid by use.
        "API key" => "Signed in with an API key".into(),
        "Plan" => "Signed in with your plan".into(),
        _ => "Signed in through OMP".to_string(),
    };
    json!({ "id": id, "name": own_words(id, name, "").0, "about": about, "ready": f.ready && !off, "kind": kind, "models": f.models.len(), "default": f.default_model, "color": color(id) })
}

/// Those that can be used stand in the order of the page, and the others after them.
fn accounts(s: &Snapshot) -> Vec<Value> {
    let find = |provider: &str, profile: &str| s.providers.get(provider).and_then(|p| Some((p, p.profiles.iter().find(|f| f.name == profile)?)));
    let ready = s.accounts().into_iter().filter_map(|a| find(&a.provider, &a.profile).map(|(p, f)| account(s, &a.provider, p, f)));
    let others = s.providers.iter().filter(|(_, p)| p.enabled).flat_map(|(id, p)| p.profiles.iter().filter(|f| !f.ready || s.off(id)).map(move |f| account(s, id, p, f)));
    ready.chain(others).collect()
}

impl Luma {
    pub fn told_accounts(&self) -> Value {
        let s = &self.state.snapshot;
        json!({ "omp": { "installed": s.omp.installed, "version": s.omp.version, "models": s.omp.total_models }, "reading": self.reads_catalog(), "accounts": accounts(s) })
    }

    pub fn account_from_phone(&mut self, what: &str, _with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        if what != "refresh" {
            return back.no(UNKNOWN);
        }
        // It takes longer than a phone waits. The page shows that it goes on.
        if !self.reads_catalog() {
            self.ask_catalog(window, cx, |_, _, _, _| {});
        }
        back.done(Ok(()));
    }
}

#[cfg(test)]
mod tests {
    use super::accounts;
    use crate::hub::Snapshot;
    use serde_json::{from_value, json};

    #[test]
    fn a_phone_sees_accounts_but_no_address() {
        let account = |ready: bool, kind: &str, count: usize| json!({ "enabled": true, "displayName": "Name", "profiles": [{ "name": "omp", "ready": ready, "credentialType": kind, "accountCount": count, "statusText": "me@home.net", "defaultModel": "a", "models": [{ "id": "a" }] }] });
        let s: Snapshot = from_value(json!({ "providers": {
            "anthropic": account(true, "oauth", 2), "groq": account(false, "api_key", 0), "ollama": account(true, "oauth", 0),
            "openai": account(true, "oauth", 0), "openai-codex": account(true, "oauth", 1), "openrouter": account(true, "api_key", 1), "stencil": account(true, "oauth", 1),
        } }))
        .unwrap();
        let seen = accounts(&s);
        assert!(!json!(seen).to_string().contains('@'));
        let kinds: Vec<_> = seen.iter().map(|a| [&a["id"], &a["kind"]].map(|v| v.as_str().unwrap())).collect();
        assert_eq!(kinds, [["anthropic", "Plan"], ["ollama", ""], ["openai-codex", "Plan"], ["openai", "API key"], ["openrouter", "API key"], ["stencil", "Plan"], ["groq", "API key"]]);
        let about = |i: usize| seen[i]["about"].as_str().unwrap();
        assert!(about(0).starts_with("2 accounts") && about(3).starts_with("Paid by use") && about(4) == "Signed in with an API key" && about(6) == "Not signed in");
        assert!(seen[5]["name"] == "Stencil" && seen[0]["models"] == 1 && seen[0]["default"] == "a" && seen[6]["ready"] == false);
    }
}
