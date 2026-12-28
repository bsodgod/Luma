//! What a phone sees of the recipes, and how it fills one in. It has a page of its own, `page/recipes.js`, which takes the
//! text to the forms that the phone has for messages and swarms. So it can do no more with it than with what it writes.

use super::form::barred;
use super::recipe::{Kind, Recipe, Values, What, fill};
use crate::Luma;
use crate::chat::mild;
use crate::phone::Back;
use gpui_kit::*;
use serde_json::{Value, json};

fn brief(r: &Recipe) -> Value {
    let blanks: Vec<_> = r.blanks.iter().map(|b| json!({ "key": b.key, "label": mild(&b.label), "kind": b.kind.id(), "options": b.options, "first": mild(b.first()), "must": b.must })).collect();
    json!({ "name": r.name, "about": mild(&r.about), "swarm": r.kind == What::Swarm, "text": mild(&r.words()), "blanks": blanks })
}

/// The recipe with what the phone wrote into its blanks. One without a word there has what it says at first.
fn filled(r: &Recipe, with: &Value) -> Result<Value, String> {
    let mut values: Values = r.first();
    for b in &r.blanks {
        let Some(value) = with[&b.key].as_str() else { continue };
        if b.kind == Kind::Choice && !b.options.iter().any(|o| o == value) {
            return Err(format!("“{}” has no such choice.", b.label));
        }
        // What was only shown shortened stays as it is.
        if value != mild(b.first()) {
            values.insert(b.key.clone(), value.into());
        }
    }
    if let Some(b) = r.misses(&values) {
        return Err(format!("Fill in “{}” first.", b.label));
    }
    if let Some(why) = barred(r, &values) {
        return Err(why);
    }
    let access = r.access.unwrap_or_default();
    Ok(json!({ "text": mild(&fill(&r.text, &values)), "swarm": r.kind == What::Swarm, "size": r.size(), "mode": access }))
}

impl Luma {
    pub(super) fn recipes_told(&self, _: &str) -> Value {
        json!({ "list": self.parts.recipes.all().iter().map(brief).collect::<Vec<_>>() })
    }

    pub(super) fn recipes_act(&mut self, what: &str, with: &Value, back: Back, _: &mut Window, _: &mut Context<Self>) {
        let name = with["name"].as_str().unwrap_or_default();
        back.give(match (what, self.parts.recipes.named(name)) {
            (_, None) => Err("This recipe is gone.".into()),
            ("fill", Some(recipe)) => filled(recipe, &with["values"]),
            _ => Err("This cannot be done from a phone.".into()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Recipe, brief, filled};
    use serde_json::{Value, json};
    use crate::recipes::recipe::starters;

    #[test]
    fn a_phone_fills_in_what_is_asked_and_no_more() {
        let all = starters();
        let explain = &all[0];
        let done = filled(explain, &json!({ "function": "main {{file}}", "file": "src/main.rs", "how": "in three sentences", "other": "x" })).unwrap();
        assert!(done["text"].as_str().unwrap().starts_with("Explain the function main {{file}} in @src/main.rs in three sentences."), "{done}");
        assert_eq!(done["swarm"], false);
        for (values, why) in [
            (json!({ "function": "main" }), "Fill in “File” first."),
            (json!({ "function": "main", "file": "a", "how": "any other way" }), "“How” has no such choice."),
            (json!({ "function": "main", "file": ".env" }), ".env may hold keys, so it cannot be given to a model."),
        ] {
            assert_eq!(filled(explain, &values), Err(why.to_string()));
        }
        let team = filled(&all[2], &Value::Null).unwrap();
        assert_eq!((&team["swarm"], &team["size"], &team["mode"]), (&json!(true), &json!(4), &json!("ask")));
    }

    #[test]
    fn a_phone_sees_the_blanks_by_their_names() {
        let mut r = Recipe { text: r"See {{ the_file }}, not \{{the_file}}.".into(), ..Default::default() };
        r.sort_blanks();
        assert_eq!(brief(&r)["text"], "See [The file], not {{the_file}}.");
        assert_eq!(r.gist(), "See [The file], not {{the_file}}.");
    }

    #[test]
    fn the_account_of_this_pc_stays_here() {
        let home = crate::hub::user().display().to_string();
        let mut r = Recipe { text: format!("Look at {home}\\x and {{{{file}}}}"), ..Default::default() };
        r.sort_blanks();
        r.blanks[0].default = format!("{home}\\y");
        let told = brief(&r).to_string();
        assert!(!told.contains(&home.replace('\\', "\\\\")) && told.contains('~'), "{told}");
        assert!(!filled(&r, &Value::Null).unwrap()["text"].as_str().unwrap().contains(&home));
    }
}
