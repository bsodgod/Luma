//! A question the model asks as a small HTML form. OMP reads the same HTML, so the fields found
//! here, and the answers they give, follow its rules.

use html5ever::tendril::TendrilSink as _;
use html5ever::{ParseOpts, parse_document};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Form {
    /// What is on it, from top to bottom.
    pub parts: Vec<Part>,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Title(String),
    Text(String),
    Code(String),
    Field(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub label: String,
    pub required: bool,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// With `other`, the person can type an answer that is not in the list.
    Choice { many: bool, options: Vec<Choice>, other: bool },
    Text { value: String, hint: String, number: bool, long: bool, secret: bool },
    /// One card of a yes-or-no deck.
    Card { yes: String, no: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub on: bool,
    pub off_limits: bool,
}

/// What the person gave a field.
#[derive(Clone, Debug, PartialEq)]
pub enum Given {
    Choice(Vec<bool>, String),
    Text(String),
    Card(Option<bool>),
}

impl Form {
    pub fn read(html: &str) -> Self {
        let dom = parse_document(RcDom::default(), ParseOpts::default()).one(html);
        let mut reader = Reader::default();
        reader.labels(&dom.document);
        reader.children(&dom.document);
        reader.flush(false);
        let mut form = reader.form;
        for field in &mut form.fields {
            if let Kind::Choice { options, other, .. } = &mut field.kind {
                *other = *other && options.len() > 1 && !options.iter().any(|o| o.label.trim().to_lowercase().split(|c: char| !c.is_alphanumeric()).next() == Some("other"));
            }
        }
        form
    }

    /// A question with one box to type in.
    pub fn text(value: &str, hint: &str, long: bool) -> Self {
        let kind = Kind::Text { value: value.into(), hint: hint.into(), number: false, long, secret: false };
        Self { parts: vec![Part::Field(0)], fields: vec![Field { name: "value".into(), label: String::new(), required: false, kind }] }
    }

    /// The question a field answers.
    fn question(&self, i: usize) -> &str {
        let own = &self.fields[i].label;
        let before = self.parts.iter().take_while(|p| **p != Part::Field(i)).filter_map(|p| match p {
            Part::Title(text) | Part::Text(text) => Some(text.as_str()),
            _ => None,
        });
        if own.is_empty() { before.last().unwrap_or(&self.fields[i].name) } else { own }
    }

    /// The answers as OMP takes them, or what is still missing.
    pub fn answers(&self, given: &[Given]) -> Result<Value, String> {
        let mut data = json!({});
        for (i, (field, given)) in self.fields.iter().zip(given).enumerate() {
            let value = match (&field.kind, given) {
                (Kind::Choice { many, options, other }, Given::Choice(on, typed)) => {
                    let typed = Some(typed.trim()).filter(|t| *other && !t.is_empty());
                    let mut picked: Vec<&str> = options.iter().zip(on).filter(|(o, on)| **on && !o.off_limits).map(|(o, _)| o.value.as_str()).collect();
                    if *many && options.len() > 1 {
                        picked.extend(typed);
                        (!picked.is_empty() || !field.required).then(|| json!(picked))
                    } else {
                        typed.or(picked.first().copied()).map(Into::into)
                    }
                }
                (Kind::Text { number, .. }, Given::Text(text)) => match text.trim() {
                    "" if field.required => None,
                    trimmed if *number && !trimmed.is_empty() => {
                        let n: f64 = trimmed.parse().map_err(|_| format!("Enter a number for: {}", self.question(i)))?;
                        Some(if n.fract() == 0. && n.abs() < 9e15 { json!(n as i64) } else { json!(n) })
                    }
                    _ => Some(json!(text)),
                },
                (Kind::Card { .. }, Given::Card(side)) => side.map(Into::into),
                _ => None,
            };
            match value {
                Some(value) => data[&field.name] = value,
                None if field.required => return Err(format!("Still to answer: {}", self.question(i))),
                None => {}
            }
        }
        Ok(data)
    }
}

#[derive(Default)]
struct Reader {
    form: Form,
    /// Text that has not become a part yet.
    line: String,
    /// The radio buttons or checkboxes of one name are one field.
    groups: HashMap<(bool, String), usize>,
    /// The labels that name their control by id.
    labels: HashMap<String, String>,
}

fn tag(node: &Handle) -> &str {
    match &node.data {
        NodeData::Element { name, .. } => &name.local,
        _ => "",
    }
}

fn attribute(node: &Handle, key: &str) -> Option<String> {
    let NodeData::Element { attrs, .. } = &node.data else { return None };
    attrs.borrow().iter().find(|a| &*a.name.local == key).map(|a| a.value.to_string())
}

fn skipped(tag: &str) -> bool {
    matches!(tag, "button" | "head" | "iframe" | "link" | "meta" | "noscript" | "script" | "style" | "template" | "title" | "svg")
}

fn control(tag: &str) -> bool {
    matches!(tag, "input" | "select" | "textarea")
}

fn block(tag: &str) -> bool {
    matches!(
        tag,
        "address" | "article" | "aside" | "blockquote" | "dd" | "details" | "div" | "dl" | "dt" | "fieldset" | "figure" | "figcaption" | "footer" | "form" | "header" | "hr" | "li" | "main" | "nav" | "ol" | "p" | "section" | "summary" | "table" | "tr" | "ul"
    )
}

fn tidy(text: &str) -> String {
    text.lines().map(|line| line.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n").trim().into()
}

/// The words in a node, without those of the controls in it.
fn words(node: &Handle, raw: bool) -> String {
    fn walk(node: &Handle, raw: bool, out: &mut String) {
        match &node.data {
            NodeData::Text { contents } => match raw {
                true => out.push_str(&contents.borrow()),
                false => out.push_str(&contents.borrow().replace(['\n', '\r'], " ")),
            },
            _ if skipped(tag(node)) || control(tag(node)) => {}
            _ => {
                match tag(node) {
                    "br" => out.push('\n'),
                    "img" => out.push_str(&attribute(node, "alt").unwrap_or_default()),
                    t if block(t) && !raw => out.push(' '),
                    _ => {}
                }
                node.children.borrow().iter().for_each(|child| walk(child, raw, out));
            }
        }
    }
    let mut out = String::new();
    walk(node, raw, &mut out);
    if raw { out.trim_matches('\n').trim_end().into() } else { tidy(&out) }
}

fn controls(node: &Handle, out: &mut Vec<Handle>) {
    for child in node.children.borrow().iter() {
        if control(tag(child)) { out.push(child.clone()) } else { controls(child, out) }
    }
}

fn find(node: &Handle, name: &str, out: &mut Vec<Handle>) {
    for child in node.children.borrow().iter() {
        if tag(child) == name {
            out.push(child.clone());
        }
        find(child, name, out);
    }
}

impl Reader {
    fn labels(&mut self, root: &Handle) {
        let mut all = vec![];
        find(root, "label", &mut all);
        for label in all {
            if let Some(id) = attribute(&label, "for") {
                self.labels.entry(id).or_insert_with(|| words(&label, false));
            }
        }
    }

    fn children(&mut self, node: &Handle) {
        let children = node.children.borrow().clone();
        children.iter().for_each(|child| self.walk(child));
    }

    fn flush(&mut self, title: bool) {
        let text = tidy(&std::mem::take(&mut self.line));
        if !text.is_empty() {
            self.form.parts.push(if title { Part::Title(text) } else { Part::Text(text) });
        }
    }

    fn walk(&mut self, node: &Handle) {
        if let NodeData::Text { contents } = &node.data {
            return self.line.push_str(&contents.borrow().replace(['\n', '\r'], " "));
        }
        match tag(node) {
            "br" => self.line.push('\n'),
            "img" => self.line.push_str(&attribute(node, "alt").unwrap_or_default()),
            "input" | "select" | "textarea" => self.control(node, String::new()),
            "label" => {
                let mut inside = vec![];
                controls(node, &mut inside);
                if inside.is_empty() {
                    // It is shown with the control it names.
                    if attribute(node, "for").is_none() {
                        self.children(node);
                    }
                } else {
                    self.flush(false);
                    let label = words(node, false);
                    inside.iter().for_each(|c| self.control(c, label.clone()));
                }
            }
            "legend" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush(false);
                self.children(node);
                self.flush(true);
            }
            "pre" => {
                self.flush(false);
                self.form.parts.push(Part::Code(words(node, true)));
            }
            "li" => {
                self.flush(false);
                let mut inside = vec![];
                controls(node, &mut inside);
                if inside.is_empty() {
                    self.line.push_str("• ");
                }
                self.children(node);
                self.flush(false);
            }
            "td" | "th" => {
                self.children(node);
                self.line.push_str("   ");
            }
            "booldeck" => {
                self.flush(false);
                let side = |node: &Handle, key: &str| attribute(node, key).map(|t| tidy(&t)).filter(|t| !t.is_empty());
                let mut cards = vec![];
                find(node, "card", &mut cards);
                for card in cards {
                    let side = |key: &str, or: &str| side(&card, key).or_else(|| side(node, key)).unwrap_or_else(|| or.into());
                    let kind = Kind::Card { yes: side("yes", "Yes"), no: side("no", "No") };
                    self.add(attribute(&card, "name").unwrap_or_default(), words(&card, false), false, kind);
                }
            }
            t if skipped(t) => {}
            t if block(t) => {
                self.flush(false);
                self.children(node);
                self.flush(false);
            }
            _ => self.children(node),
        }
    }

    fn add(&mut self, name: String, label: String, required: bool, kind: Kind) {
        // A nameless one is not part of the answer.
        if !name.is_empty() {
            self.form.parts.push(Part::Field(self.form.fields.len()));
            self.form.fields.push(Field { name, label, required, kind });
        }
    }

    fn control(&mut self, node: &Handle, label: String) {
        self.flush(false);
        let own = || attribute(node, "id").and_then(|id| self.labels.get(&id).cloned()).or_else(|| attribute(node, "aria-label")).or_else(|| attribute(node, "title"));
        let label = if label.is_empty() { own().unwrap_or_default() } else { label };
        let name = attribute(node, "name").unwrap_or_default();
        let required = attribute(node, "required").is_some();
        let spoken = |label: String| if label.is_empty() { name.replace(['_', '-'], " ") } else { label };
        let hint = attribute(node, "placeholder").map(|h| h.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        let value = attribute(node, "value");
        let kind = attribute(node, "type").unwrap_or_default().to_lowercase();
        match (tag(node), kind.as_str()) {
            ("select", _) => {
                let many = attribute(node, "multiple").is_some();
                let mut found = vec![];
                find(node, "option", &mut found);
                let mut options: Vec<_> = found
                    .iter()
                    .map(|o| {
                        let label = words(o, false);
                        Choice { value: attribute(o, "value").unwrap_or_else(|| label.clone()), label, on: attribute(o, "selected").is_some(), off_limits: attribute(o, "disabled").is_some() }
                    })
                    .collect();
                if !many && !options.iter().any(|o| o.on) {
                    options.iter_mut().find(|o| !o.off_limits).into_iter().for_each(|o| o.on = true);
                }
                self.add(name, label, required, Kind::Choice { many, options, other: false });
            }
            ("textarea", _) => {
                let label = spoken(label);
                self.add(name, label, required, Kind::Text { value: node.children.borrow().iter().map(|c| words(c, true)).collect(), hint, number: false, long: true, secret: false });
            }
            (_, "hidden" | "submit" | "button" | "reset" | "file" | "image") => {}
            (_, "radio" | "checkbox") => {
                let many = kind == "checkbox";
                let label = if label.is_empty() { value.clone().unwrap_or_else(|| name.clone()) } else { label };
                let option = Choice { value: value.unwrap_or_else(|| "on".into()), label, on: attribute(node, "checked").is_some(), off_limits: attribute(node, "disabled").is_some() };
                if let Some(field) = self.groups.get(&(many, name.clone())).and_then(|i| self.form.fields.get_mut(*i)) {
                    field.required |= required;
                    if let Kind::Choice { options, .. } = &mut field.kind {
                        options.push(option);
                    }
                    return;
                }
                self.groups.insert((many, name.clone()), self.form.fields.len());
                self.add(name, String::new(), required, Kind::Choice { many, options: vec![option], other: true });
            }
            _ => {
                let label = spoken(label);
                self.add(name, label, required, Kind::Text { value: value.unwrap_or_default(), hint, number: matches!(kind.as_str(), "number" | "range"), long: false, secret: kind == "password" });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn untouched(form: &Form) -> Vec<Given> {
        let given = |f: &Field| match &f.kind {
            Kind::Choice { options, .. } => Given::Choice(options.iter().map(|o| o.on).collect(), String::new()),
            Kind::Text { value, .. } => Given::Text(value.clone()),
            Kind::Card { .. } => Given::Card(None),
        };
        form.fields.iter().map(given).collect()
    }

    #[test]
    fn choices_keep_their_question_and_answer_like_omp_wants() {
        let form = Form::read(
            r#"<form><fieldset><legend>Which database?</legend>
            <label><input type="radio" name="db" value="pg" checked> Postgres: <b>relational</b></label>
            <label><input type="radio" name="db" value="lite"> SQLite</label></fieldset>
            <p>Which flows?</p><label><input type="checkbox" name="auth" value="pw" checked> Password</label>
            <label><input type="checkbox" name="auth" value="saml"> SAML</label></form>"#,
        );
        assert_eq!(form.parts, [Part::Title("Which database?".into()), Part::Field(0), Part::Text("Which flows?".into()), Part::Field(1)]);
        let Kind::Choice { many: false, options, other: true } = &form.fields[0].kind else { panic!() };
        assert_eq!(options[0].label, "Postgres: relational");
        assert_eq!(form.answers(&untouched(&form)), Ok(json!({ "db": "pg", "auth": ["pw"] })));
        let typed = [Given::Choice(vec![true, false], " Redis ".into()), Given::Choice(vec![false, true], "Magic".into())];
        assert_eq!(form.answers(&typed), Ok(json!({ "db": "Redis", "auth": ["saml", "Magic"] })));
    }

    #[test]
    fn a_required_answer_is_asked_for_by_its_question() {
        let form = Form::read(r#"<form><label for="p">Port</label><input id="p" type="number" name="port" required><textarea name="why_so" placeholder="Say more"></textarea><button>Send</button></form>"#);
        assert_eq!(form.answers(&untouched(&form)), Err("Still to answer: Port".into()));
        assert_eq!(form.answers(&[Given::Text("80a".into()), Given::Text(String::new())]), Err("Enter a number for: Port".into()));
        assert_eq!(form.answers(&[Given::Text("8080".into()), Given::Text("a".into())]), Ok(json!({ "port": 8080, "why_so": "a" })));
        assert_eq!(form.fields[1].label, "why so");
    }

    #[test]
    fn an_offered_other_a_lone_box_a_list_and_cards() {
        let form = Form::read(
            r#"<form><input type="hidden" name="h" value="1"><label><input type="radio" name="a" value="x"> X</label><label><input type="radio" name="a" value="o"> Other...</label>
            <label><input type="checkbox" name="ok"> I agree</label><select name="s"><option>One<option value="2">Two</select>
            <booldeck yes="Keep" no="Drop"><card name="c1"><p>Dark mode?</p></card></booldeck></form>"#,
        );
        assert!(matches!(form.fields[0].kind, Kind::Choice { other: false, .. }));
        assert_eq!(form.fields[3].kind, Kind::Card { yes: "Keep".into(), no: "Drop".into() });
        assert_eq!(form.fields[3].label, "Dark mode?");
        assert_eq!(form.answers(&untouched(&form)), Ok(json!({ "s": "One" })));
        let given = [Given::Choice(vec![false, true], String::new()), Given::Choice(vec![true], String::new()), Given::Choice(vec![false, true], String::new()), Given::Card(Some(false))];
        assert_eq!(form.answers(&given), Ok(json!({ "a": "o", "ok": "on", "s": "2", "c1": false })));
    }
}
