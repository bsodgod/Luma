use super::view::{items, lines, news, search};
use super::{All, Keys, List, One, Store, answer, could, first, key_is_off, mark, meaning, merged, none, of_plan, only_off, plans_own, waits, wall, wants_sign_in, why};
use crate::hub::{PLANS, Snapshot};
use crate::keep::Kept;
use serde_json::{Value, from_value, json};
use std::sync::Arc;

/// A key at these places.
fn key(has: &[&str]) -> One {
    One { has: has.iter().map(|h| h.to_string()).collect(), ..Default::default() }
}

fn beside_plan(has: &[&str]) -> One {
    One { plan: true, ..key(has) }
}

fn named(name: &str) -> One {
    One { name: name.into(), ..key(&["env"]) }
}

fn on(one: One) -> One {
    One { may: true, ..one }
}

fn keys<const N: usize>(all: [(&str, One); N]) -> Keys {
    all.into_iter().map(|(id, one)| (id.to_string(), one)).collect()
}

fn all(list: Keys) -> All {
    All { keys: Arc::new(list), holds: true, ..Default::default() }
}

#[test]
fn a_new_key_starts_on_only_where_it_costs_nothing_unseen() {
    let is = |id: &str, one: One, plan: bool| first(id, &one, plan, false);
    // Typed into OMP: it is the only way to that provider, or it is beside a plan.
    assert!(is("groq", key(&["typed"]), false) && is("groq", key(&["stored", "env"]), false));
    assert!(!is("anthropic", key(&["typed"]), true));
    // Only in Windows or in a file.
    assert!(!is("groq", named("GROQ_API_KEY"), false) && !is("groq", key(&["dotenv"]), false));
    // The person's own file.
    assert!(is("my-server", key(&["file"]), false) && !is("anthropic", key(&["file", "env"]), true));
    assert!(!plans_own("zai", &One { whole: true, ..key(&["file"]) }) && plans_own("zai", &key(&["file"])));
    // The key of a plan, but not one that only reads another account's variable.
    assert!(is("zai", key(&["env"]), true) && is("firepass", key(&["env"]), false));
    assert!(is("opencode-go", key(&["typed"]), false) && !is("opencode-go", named("OPENCODE_API_KEY"), false));
    assert!(!first("groq", &key(&["typed", "file"]), false, true));
}

#[test]
fn a_plan_of_the_same_maker_counts_too() {
    let seen = keys([("openai", key(&["typed"])), ("openai-codex", beside_plan(&[])), ("moonshot", key(&["typed"])), ("kimi-code", key(&["typed"])), ("xai", named("XAI_API_KEY")), ("xai-oauth", named("XAI_API_KEY"))]);
    let (list, rest) = merged(&Keys::new(), &seen, false);
    let may = |id: &str| list[id].may;
    assert!(!may("openai") && !may("moonshot") && may("kimi-code") && !may("xai") && !may("xai-oauth"));
    assert_eq!(rest.keys().collect::<Vec<_>>(), ["openai-codex"]);
}

#[test]
fn what_was_decided_stays() {
    let after = |was: One, now: One| merged(&keys([("anthropic", was)]), &keys([("anthropic", now)]), false).0.get("anthropic").map(|one| (one.may, one.told));
    let mine = |may: bool| One { may, by_you: true, told: true, ..key(&["typed"]) };
    // The person's word, whatever comes or goes.
    assert_eq!([after(mine(true), beside_plan(&["typed"])), after(mine(false), key(&["file"])), after(mine(false), One::default())], [Some((true, true)), Some((false, true)), Some((false, true))]);
    // Signing out of a plan does not turn the key on, and a plan that is new turns it off.
    assert_eq!(after(beside_plan(&["typed"]), key(&["typed"])), Some((false, false)));
    assert_eq!(after(on(key(&["typed"])), beside_plan(&["typed"])), Some((false, false)));
    // One that the person types in later is wanted.
    assert_eq!(after(key(&["env"]), key(&["typed", "env"])), Some((true, false)));
    assert_eq!(after(key(&["env"]), beside_plan(&["typed", "env"])), Some((false, false)));
    // What Luma left off and told stays told, and a key that is gone leaves the list.
    assert_eq!(after(One { told: true, ..key(&["env"]) }, key(&["env"])), Some((false, true)));
    assert_eq!(after(on(key(&["typed"])), One::default()), None);
}

#[test]
fn a_decision_without_a_key_is_kept() {
    let old = keys([("groq", One { by_you: true, label: "Groq".into(), ..key(&["env"]) }), ("mistral", key(&["env"]))]);
    let (list, _) = merged(&old, &Keys::new(), false);
    assert_eq!(list.keys().collect::<Vec<_>>(), ["groq"]);
    assert!(!list["groq"].there() && !list["groq"].may);
}

fn store(place: &std::path::Path) -> Store {
    Store::from(Kept::from(place.join("apikeys.json")))
}

#[test]
fn two_that_read_one_variable_have_one_switch() {
    let place = tempdir("pairs");
    let mut s = store(&place);
    s.kept.now.keys = keys([("opencode-zen", named("OPENCODE_API_KEY")), ("opencode-go", named("OPENCODE_API_KEY")), ("groq", named("GROQ_API_KEY"))]);
    s.choose("opencode-zen", true).unwrap();
    assert!(s.kept.now.keys["opencode-go"].may && s.kept.now.keys["opencode-zen"].may && !s.kept.now.keys["groq"].may);
    // A key that was typed in for the plan alone has a switch of its own.
    s.kept.now.keys.insert("opencode-go".into(), on(key(&["typed", "env"])));
    s.choose("opencode-zen", false).unwrap();
    assert!(s.kept.now.keys["opencode-go"].may);
    let again = store(&place);
    assert!(!again.kept.now.keys["opencode-zen"].may && again.kept.now.keys["opencode-zen"].by_you);
}

fn tempdir(name: &str) -> std::path::PathBuf {
    let place = std::env::temp_dir().join(format!("luma-apikeys-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(&place).unwrap();
    place
}

#[test]
fn a_damaged_list_turns_all_off() {
    let place = tempdir("damaged");
    std::fs::write(place.join("apikeys.json"), "{ \"keys\": { \"groq\"").unwrap();
    let mut s = store(&place);
    let said = super::Said { luma_keys: keys([("groq", key(&["typed"])), ("zai", key(&["typed"]))]), holds: true };
    s.take("omp".into(), said).unwrap();
    assert!(s.kept.now.keys.values().all(|one| !one.may) && s.kept.now.holds);
    assert!(place.join("apikeys.broken.json").exists());
    // Luma may end before OMP said anything. The next one still knows of it.
    std::fs::write(place.join("apikeys.json"), "").unwrap();
    drop(store(&place));
    let said = || super::Said { luma_keys: keys([("groq", key(&["typed"])), ("mistral", key(&["typed"]))]), holds: true };
    let mut s = store(&place);
    assert!(s.kept.now.damaged && s.kept.now.omp.is_empty());
    s.take("omp".into(), said()).unwrap();
    assert!(s.kept.now.keys.values().all(|one| !one.may) && store(&place).kept.now.damaged);
    // It is over once the person heard of it or chose. A key that comes after that starts as any other.
    s.heard().unwrap();
    assert!(!store(&place).kept.now.damaged);
    s.choose("groq", true).unwrap();
    assert!(!s.kept.now.damaged && s.kept.now.keys["groq"].may);
    s.take("omp".into(), super::Said { luma_keys: keys([("cohere", key(&["typed"]))]), holds: true }).unwrap();
    assert!(s.kept.now.keys["cohere"].may);
    let _ = std::fs::remove_dir_all(place);
}

#[test]
fn what_something_else_wrote_is_put_back() {
    let place = tempdir("back");
    let file = place.join("apikeys.json");
    let mut s = store(&place);
    // Nothing was chosen yet, so nothing is written.
    assert!(!s.put_back() && !file.exists());
    s.kept.now.keys = keys([("groq", key(&["typed"]))]);
    s.choose("groq", false).unwrap();
    assert!(!s.put_back());
    let mine = std::fs::read_to_string(&file).unwrap();
    for other in [mine.replace("\"may\": false", "\"may\": true"), "{".into(), "{}".into()] {
        assert_ne!(other, mine);
        std::fs::write(&file, other).unwrap();
        assert!(s.put_back() && std::fs::read_to_string(&file).unwrap() == mine);
    }
    std::fs::remove_file(&file).unwrap();
    assert!(s.put_back() && !s.put_back());
    let _ = std::fs::remove_dir_all(place);
}

#[test]
fn a_list_that_cannot_be_read_is_tried_again() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let place = tempdir("locked");
    let file = place.join("apikeys.json");
    std::fs::write(&file, serde_json::to_vec(&List { omp: "a".into(), holds: true, damaged: false, keys: keys([("groq", One { by_you: true, ..key(&["env"]) })]) }).unwrap()).unwrap();
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
    let mut s = store(&place);
    assert!(s.kept.stuck() && s.put(List::default()).is_err());
    drop(held);
    // What the person chose is there again, and decides.
    s.take("b".into(), super::Said { luma_keys: keys([("groq", key(&["typed"]))]), holds: true }).unwrap();
    assert!(s.kept.now.omp == "b" && s.kept.now.keys["groq"].by_you && !s.kept.now.keys["groq"].may);
    let _ = std::fs::remove_dir_all(place);
}

#[test]
fn what_omp_says_is_read_by_name() {
    let out = "{\"type\":\"ready\"}\n{\"lumaKeys\":{\"groq\":{\"has\":[\"env\"],\"plan\":false,\"name\":\"GROQ_API_KEY\",\"label\":\"Groq (free)\"},\"mistral\":{\"has\":[\"typed\",\"env\"],\"plan\":false,\"name\":\"MISTRAL_API_KEY\"}},\"holds\":true}\n";
    let said = answer(out, |name| name == "GROQ_API_KEY").unwrap();
    assert!(said.holds && said.luma_keys["groq"].has == ["env"] && said.luma_keys["groq"].label == "Groq");
    assert_eq!(said.luma_keys["mistral"].has, ["typed", "dotenv"]);
    assert!(answer("{\"type\":\"ready\"}\n", |_| true).is_none() && answer("{\"lumaKeys\":3}", |_| true).is_none());
}

#[test]
fn another_omp_is_looked_at_again() {
    let place = tempdir("mark");
    let omp = place.join("omp.exe");
    assert!(mark(&omp).is_err());
    std::fs::write(&omp, "one").unwrap();
    let one = mark(&omp).unwrap();
    assert_eq!(mark(&omp).unwrap(), one);
    std::fs::write(&omp, "another").unwrap();
    assert_ne!(mark(&omp).unwrap(), one);
    let _ = std::fs::remove_dir_all(place);
}

fn snapshot(accounts: &[(&str, &str, u64)], chain: &[(&str, bool)]) -> Snapshot {
    let account = |(id, kind, count): &(&str, &str, u64)| (id.to_string(), json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": kind, "accountCount": count, "models": [{ "id": "m" }] }] }));
    let steps: Vec<_> = chain.iter().map(|(id, selected)| json!({ "role": "primary", "provider": id, "profile": "omp", "model": "m", "ready": true, "selected": selected })).collect();
    let first = chain.first().map(|c| c.0);
    from_value(json!({ "providers": accounts.iter().map(account).collect::<serde_json::Map<_, _>>(), "categories": { "coding": { "label": "Coding", "resolved": { "provider": first, "profile": "omp", "model": "m", "chain": steps } } } })).unwrap()
}

#[test]
fn what_is_off_is_nowhere_and_what_costs_says_so() {
    let mut s = snapshot(
        &[("anthropic", "oauth", 1), ("groq", "api_key", 1), ("mistral", "api_key", 1), ("my-server", "", 0), ("zai", "api_key", 1), ("google", "api_key", 1)],
        &[("groq", true), ("anthropic", false)],
    );
    let list = keys([("anthropic", beside_plan(&["typed"])), ("groq", named("GROQ_API_KEY")), ("mistral", on(key(&["typed"]))), ("zai", on(key(&["typed"]))), ("google", key(&["env"]))]);
    wall(&mut s, &all(list.clone()));
    assert_eq!(s.accounts().iter().map(|a| a.provider.as_str()).collect::<Vec<_>>(), ["anthropic", "mistral", "my-server", "zai"]);
    assert!(s.off("groq") && s.off("gemini") && !s.off("anthropic") && !s.off("mistral") && !s.off("my-server"));
    assert!(!s.has("groq", "m") && s.has("mistral", "m") && s.signed_in("groq").is_none() && !s.choices().iter().any(|c| c.starts_with("groq")));
    let r = &s.categories["coding"].resolved;
    assert_eq!((r.provider.as_deref(), r.chain[0].ready, r.chain[0].selected, r.chain[1].selected), (Some("anthropic"), false, false, true));
    // A plan alone, a key that may be used, the key of a plan, and what nobody knows.
    assert_eq!(["anthropic", "mistral", "zai", "my-server"].map(|id| s.may_cost(id)), [false, true, false, true]);
    // An allowed key beside the sign-in is used as soon as that fails.
    let mut both = list;
    both.insert("anthropic".into(), on(beside_plan(&["typed"])));
    wall(&mut s, &all(both.clone()));
    assert!(s.may_cost("anthropic") && s.mark("anthropic/m") == " (API key)");
    // A sign-in that is only in a variable costs nothing either.
    let signed_in = All { rest: keys([("openai-codex", beside_plan(&[]))]), ..all(both.clone()) };
    wall(&mut s, &signed_in);
    assert!(!s.may_cost("openai-codex") && !s.off("openai-codex"));
    // A server on this PC never does, but one that is rented is in the list like all others.
    assert!(!s.may_cost("vllm"));
    wall(&mut s, &all(keys([("vllm", on(key(&["file"])))])));
    assert!(s.may_cost("vllm"));
    // With an address of its own nothing is left of the provider, and the same if the wall does not fit.
    both.insert("anthropic".into(), One { whole: true, ..beside_plan(&["file"]) });
    wall(&mut s, &all(both.clone()));
    assert!(s.off("anthropic"));
    both.insert("anthropic".into(), beside_plan(&["typed"]));
    wall(&mut s, &All { holds: false, ..all(both) });
    assert!(s.off("anthropic") && !s.off("mistral") && s.categories["coding"].resolved.chain.iter().all(|step| !step.ready));
}

#[test]
fn an_agent_gets_the_model_that_may_answer() {
    let route = |chain: &[(&str, bool)], list: Keys| {
        let mut s = snapshot(&[("groq", "api_key", 1), ("mistral", "api_key", 1)], chain);
        wall(&mut s, &all(list));
        let route = &s.categories["coding"];
        (super::lacking(&s, route), super::instead(&s, route).map(|(provider, model)| format!("{provider}/{model}")))
    };
    let (off, typed) = (named("GROQ_API_KEY"), on(key(&["typed"])));
    let chain = [("groq", true), ("mistral", false)];
    assert_eq!(route(&chain, keys([("groq", off.clone()), ("mistral", typed.clone())])), (None, Some("mistral/m".into())));
    // The first one may answer, so the backend goes by the route itself.
    assert_eq!(route(&chain, keys([("groq", on(off.clone())), ("mistral", typed)])), (None, None));
    let (why, other) = route(&chain, keys([("groq", off), ("mistral", key(&["typed"]))]));
    assert_eq!((why.is_some_and(|w| w.contains("Groq, Mistral")), other), (true, None));
}

#[test]
fn every_judge_says_the_same_of_who_pays() {
    use crate::check::{Paid, paid};
    for (id, plans) in PLANS {
        assert!(plans.iter().all(|plan| of_plan(plan)) && !of_plan(id));
        let accounts: Vec<_> = plans.iter().chain([&id]).map(|p| (*p, if *p == id { "api_key" } else { "oauth" }, 1)).collect();
        let mut s = snapshot(&accounts, &[]);
        let list = plans.iter().map(|plan| (plan.to_string(), beside_plan(&[]))).chain([(id.to_string(), on(key(&["typed"])))]).collect();
        wall(&mut s, &all(list));
        for account in s.accounts() {
            let costs = account.provider == id;
            let agree = [s.may_cost(&account.provider), s.paid(&account.provider) == "API key", paid(&s, &account.provider) == Paid::ByUse, crate::doors::paid(&s, &format!("{}/m", account.provider))];
            assert_eq!(agree, [costs; 4], "{}", account.provider);
        }
    }
}

#[test]
fn a_missing_key_is_said_in_words() {
    let off = why("groq", &One { label: "Groq".into(), ..key(&["env"]) });
    let both = why("anthropic", &beside_plan(&["typed"]));
    let whole = why("anthropic", &One { whole: true, ..beside_plan(&["file"]) });
    let none = why("groq", &One::default());
    assert_eq!(off, "Groq's API key is off, so this model cannot answer.");
    assert_eq!(both, "The sign-in of your Claude plan does not work, and Claude's API key is off.");
    assert_eq!(whole, "Claude's API key is off, so this model cannot answer.");
    assert_eq!(none, "There is no sign-in and no API key for Groq.");
    assert_eq!([&off, &both, &none].map(|e| (key_is_off(e), wants_sign_in(e))), [(true, false), (true, true), (false, true)]);
    assert!([&off, &both, &whole, &none].iter().all(|e| meaning(e).is_some()));
    assert!(meaning("503 The service is busy").is_none() && !key_is_off("Your API key is not valid"));
    // The person allowed it after that answer.
    let now = why("groq", &on(One { label: "Groq".into(), ..key(&["env"]) }));
    assert_eq!(now, "Groq's API key was off or missing when this was asked. It is on now.");
    assert!(meaning(&now).is_some() && !key_is_off(&now) && !wants_sign_in(&now));
}

#[test]
fn without_any_model_a_key_can_help() {
    let mut s = snapshot(&[("groq", "api_key", 1)], &[]);
    assert!(!could(&s) && !none(&s).contains("API key") && !waits(&s, "groq"));
    wall(&mut s, &all(keys([("groq", key(&["typed"]))])));
    assert!(could(&s) && waits(&s, "groq") && !waits(&s, "mistral") && s.choices().is_empty() && none(&s).contains("API key"));
}

#[test]
fn both_of_omps_sentences_are_known() {
    let said = super::without_key;
    assert_eq!(said("Error: No API key found for groq.\n\nUse /login, or set the variable."), Some("groq"));
    assert_eq!([said("No API key for provider: opencode-zen"), said("No API key found for "), said("401 invalid x-api-key")], [Some("opencode-zen"), None, None]);
    // The rest of what a service said stays as it came.
    assert_eq!(super::plain("401 invalid x-api-key"), "401 invalid x-api-key");
}

fn told(list: Keys, rest: Keys, mut s: Snapshot, find: &str) -> [Vec<(String, String, String)>; 2] {
    let all = All { rest, ..all(list) };
    wall(&mut s, &all);
    [lines(&all, &s), search(&all, &s, find)].map(|all| all.into_iter().map(|l| (l.name, l.about, l.wants)).collect())
}

#[test]
fn a_line_says_where_a_key_is_and_what_happens() {
    let s = snapshot(&[], &[("groq", true), ("anthropic", false)]);
    let named_in = |one: One, label: &str| One { label: label.into(), ..one };
    let list = keys([
        ("anthropic", beside_plan(&["typed", "env"])), ("groq", named_in(named("GROQ_API_KEY"), "Groq")), ("mistral", named_in(on(key(&["typed"])), "Mistral")), ("zai", on(key(&["typed"]))),
        ("opencode-zen", on(named("OPENCODE_API_KEY"))), ("opencode-go", on(named("OPENCODE_API_KEY"))), ("my-server", on(key(&["file"]))), ("cohere", One { by_you: true, ..Default::default() }),
    ]);
    let rest = keys([("deepseek", named_in(One::default(), "DeepSeek")), ("deepinfra", named_in(One::default(), "DeepInfra")), ("openai-codex", beside_plan(&[]))]);
    let [seen, found] = told(list, rest, s, " deep");
    let seen: Vec<_> = seen.iter().map(|(name, about, wants)| (name.as_str(), about.as_str(), wants.as_str())).collect();
    assert_eq!(seen, [
        ("Claude", "Saved in OMP. Also set in Windows. Not used. Your plan goes on without it.", ""),
        ("Cohere", "No key yet. One you add will not be used.", ""),
        ("Groq", "Set in Windows as GROQ_API_KEY. Not used.", "1 route wants it: Coding."),
        ("Mistral", "Saved in OMP. Used. It may cost money.", ""),
        ("my-server", "In OMP's own file models.yml. Used. It may cost money.", ""),
        ("OpenCode Zen and Go", "Set in Windows as OPENCODE_API_KEY. Used. It may cost money.", ""),
        ("Z.AI", "Saved in OMP. This is the key of a plan. Used.", ""),
    ]);
    assert_eq!(found.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["DeepInfra", "DeepSeek"]);
    // One that was decided about is still found, as it is now.
    let decided = One { may: true, by_you: true, ..Default::default() };
    let [_, found] = told(keys([("cohere", decided)]), keys([("cohere", One::default())]), snapshot(&[], &[]), "coh");
    assert_eq!(found, [("Cohere".to_string(), "No key yet. One you add will be used.".to_string(), String::new())]);
}

#[test]
fn new_keys_are_told_once() {
    let one = |told: bool, label: &str| One { told, label: label.into(), ..key(&["env"]) };
    let say = |list: Keys| news(&all(list));
    assert_eq!(say(keys([("groq", one(false, "Groq")), ("mistral", one(false, "Mistral")), ("zai", on(key(&["typed"])))])).unwrap(), "Luma found 2 API keys and leaves them unused: Groq, Mistral.");
    assert_eq!(say(keys([("groq", one(true, "Groq")), ("mistral", one(false, "Mistral"))])).unwrap(), "Luma found a new API key and leaves it unused: Mistral.");
    assert_eq!(say(keys([("groq", one(true, "Groq"))])), None);
    let damaged = All { damaged: true, ..all(keys([("groq", one(false, "Groq"))])) };
    assert_eq!(news(&damaged).unwrap(), "Luma could not read its list of allowed API keys, so all of them are off now: Groq.");
    // Later on a new key is one that was found, whatever happened to the list before.
    let later = All { damaged: true, ..all(keys([("groq", one(true, "Groq")), ("mistral", one(false, "Mistral"))])) };
    assert_eq!(news(&later).unwrap(), "Luma found a new API key and leaves it unused: Mistral.");
    // One that was in use did not just turn up.
    let (now, _) = merged(&keys([("anthropic", on(key(&["typed"])))]), &keys([("anthropic", beside_plan(&["typed"])), ("groq", one(false, "Groq"))]), false);
    assert_eq!(say(now.clone()).unwrap(), "You have a plan for Claude now, so Luma turned its API key off. Luma found an API key and leaves it unused: Groq. Your plans work as before.");
    let (again, _) = merged(&now, &keys([("anthropic", beside_plan(&["typed"]))]), false);
    assert_eq!(say(again).unwrap(), "You have a plan for Claude now, so Luma turned its API key off.");
    let plan = keys([("groq", one(false, "Groq")), ("anthropic", beside_plan(&["typed"]))]);
    assert_eq!(say(plan).unwrap(), "Luma found 2 API keys and leaves them unused: Claude, Groq. Your plans work as before.");
}

#[test]
fn a_phone_only_turns_off() {
    let list = keys([("groq", named("GROQ_API_KEY")), ("mistral", on(key(&["typed"])))]);
    let list = all(list);
    let mut s = snapshot(&[], &[("groq", true)]);
    wall(&mut s, &list);
    let told: Value = items(&lines(&list, &s));
    let all = told["items"].as_array().unwrap();
    assert_eq!(all.iter().map(|i| (i["key"].as_str().unwrap(), i["value"] == true, i["locked"].as_str().unwrap())).collect::<Vec<_>>(), [
        ("apikeys:groq", false, "Set in Windows as GROQ_API_KEY. Not used. 1 route wants it: Coding. Only the PC can turn a key on."),
        ("apikeys:mistral", true, ""),
    ]);
    // Whatever a phone sends, it is held against this too.
    assert!(only_off(true).is_err() && only_off(false).is_ok());
    assert!(!told.to_string().contains("test-not-a-key"));
}
