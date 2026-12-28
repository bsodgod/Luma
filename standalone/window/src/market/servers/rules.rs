//! What a stranger's server may be: its address, what is sent along, and its name in chats.

use crate::market::{Reach, Server};
use crate::skills::slug;
use std::collections::BTreeMap;

/// The keys that the person typed, by the names of the gaps.
pub(super) type Keys = BTreeMap<String, String>;

/// Names that only lead somewhere inside of a house or an office.
const INSIDE: [&str; 10] = ["localhost", "local", "internal", "lan", "home", "home.arpa", "corp", "test", "ts.net", "localdomain"];

/// The host of an address that chats may connect to. It has to be a name on the open internet, and nothing that a program
/// could read as a number. A public name can still lead into the house; nobody can see that beforehand.
pub(super) fn host(url: &str) -> Option<String> {
    #[cfg(any(test, feature = "driver"))]
    if url.starts_with("http://127.0.0.1:") {
        return Some("127.0.0.1".into());
    }
    if url.len() > 2_000 || url.contains("${") || !url.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return None;
    }
    let rest = url.get(..8).filter(|kind| kind.eq_ignore_ascii_case("https://")).map(|_| &url[8..])?;
    let whole = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    let host = whole.strip_suffix(":443").unwrap_or(&whole);
    let parts: Vec<_> = host.split('.').collect();
    let plain = parts.len() > 1 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
    let named = parts.last()?.starts_with(|c: char| c.is_ascii_lowercase());
    let inside = INSIDE.iter().any(|end| host == *end || host.strip_suffix(end).is_some_and(|h| h.ends_with('.')));
    (plain && named && !inside).then(|| host.to_string())
}

/// Why chats cannot have a server, as a sentence.
pub fn barred(server: &Server) -> Option<String> {
    let Reach::Web { url, headers, .. } = &server.reach else { return Some("Runs on this PC, not used in Luma".into()) };
    match () {
        _ if server.wrong.is_some() => server.wrong.clone(),
        _ if host(url).is_none() => Some("Its address is not one on the open internet.".into()),
        _ if !headers.iter().all(|(name, value)| fits(name) && !value.trim_start().starts_with('!')) => Some("It sends something along that Luma does not pass on.".into()),
        _ => None,
    }
}

/// Whether a line of this name may be sent along. The others are the business of whoever connects.
fn fits(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    let plain = !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    plain && !["host", "cookie", "connection", "transfer-encoding", "x-luma-version"].contains(&low.as_str()) && !["content-", "proxy-", "sec-"].iter().any(|kind| low.starts_with(kind))
}

/// Only big letters, digits and lines. OMP takes that for the name of a setting of Windows, and sends what stands in it.
fn setting(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_uppercase()) && text.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// The pieces of a value: words, and the names of gaps in it.
fn pieces<'a>(name: &'a str, value: &'a str) -> Vec<Result<&'a str, &'a str>> {
    let whole = value.trim();
    if whole.is_empty() {
        return vec![Err(name)];
    }
    if setting(whole) {
        return vec![Err(whole)];
    }
    let (mut all, mut rest) = (vec![], value);
    while let Some((before, after)) = rest.split_once("${") {
        let Some((inside, after)) = after.split_once('}') else { break };
        all.push(Ok(before));
        let gap = inside.split(":-").next().unwrap_or(inside);
        all.push(Err(gap.rsplit(['.', ':']).next().unwrap_or(gap)));
        rest = after;
    }
    all.push(Ok(rest));
    all
}

/// The names of all that is to be filled in, each once.
pub(super) fn gaps(headers: &BTreeMap<String, String>) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for gap in headers.iter().flat_map(|(name, value)| pieces(name, value)).filter_map(Result::err) {
        if !all.iter().any(|one| one == gap) {
            all.push(gap.into());
        }
    }
    all
}

/// What is sent along, with the keys in it. `key`: the person has one that its maker did not name. The finished lines are
/// looked at, for OMP would run one kind of them as a command, and fill others in by itself.
pub(super) fn filled(headers: &BTreeMap<String, String>, key: bool, keys: &Keys) -> Result<BTreeMap<String, String>, &'static str> {
    let mut all = BTreeMap::new();
    for (name, value) in headers {
        let mut line = String::new();
        for piece in pieces(name, value) {
            line += match piece {
                Ok(words) => words,
                Err(gap) => keys.get(gap).filter(|key| !key.is_empty()).ok_or("Fill in the key first.")?,
            };
        }
        all.insert(name.clone(), line);
    }
    if key {
        let own = keys.get(super::KEY).filter(|key| !key.is_empty()).ok_or("Fill in the key first.")?;
        all.retain(|name, _| !name.eq_ignore_ascii_case("authorization"));
        all.insert("Authorization".into(), format!("Bearer {own}"));
    }
    let odd = |line: &String| line.trim_start().starts_with('!') || line.contains("${") || std::env::var_os(line.trim()).is_some() || !line.chars().all(|c| matches!(c, ' '..='~'));
    if all.keys().any(|name| !fits(name)) || all.values().any(odd) {
        return Err("This does not look like a key. OMP would take it for something else.");
    }
    Ok(all)
}

/// What chats call a server. Luma trusts its own tools by the beginning of their names, so no other one may begin so.
pub(super) fn name(plugin: &str, server: &str, taken: impl Fn(&str) -> bool) -> String {
    let whole = slug(&format!("{plugin}-{server}"));
    let whole = if whole.starts_with("luma") || whole.is_empty() { format!("plugin-{whole}") } else { whole };
    let cut = |most: usize| whole.chars().take(most).collect::<String>().trim_end_matches('-').to_string();
    std::iter::once(cut(40)).chain((2..).map(|n| format!("{}-{n}", cut(36)))).find(|name| !taken(name)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{Keys, barred, filled, gaps, host, name};
    use crate::market::{Reach, Server};
    use std::collections::BTreeMap;

    fn headers(all: &[(&str, &str)]) -> BTreeMap<String, String> {
        all.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect()
    }

    #[test]
    fn only_names_on_the_open_internet() {
        assert_eq!(["https://mcp.docs.example/mcp", "HTTPS://A-b.Example:443?x", "https://x1.y2.xn--p1ai#a"].map(host), [Some("mcp.docs.example".into()), Some("a-b.example".into()), Some("x1.y2.xn--p1ai".into())]);
        let bad = ["http://mcp.docs.example", "https://10.0.0.1/", "https://2130706433/", "https://0x7f.1/", "https://127.0.0.0x1/", "https://[::1]/", "https://localhost/", "https://a.localhost/", "https://nas.local/x", "https://x.ts.net/", "https://router/",
            "https://a.home.arpa", "https://me:pw@docs.example/", "https://docs.example:8443/", "https://docs.example\\@evil.example/", "https://${HOST}.example/", "https://docs.example./", "https://bücher.example/", "https:///x", "", "https://"];
        assert!(bad.iter().all(|url| host(url).is_none()), "{:?}", bad.iter().filter(|url| host(url).is_some()).collect::<Vec<_>>());
        // Only the end counts, not a part of a longer name.
        assert!(host("https://mylocal.example/").is_some() && host("https://local.docs.example/").is_some());
    }

    #[test]
    fn what_is_to_be_filled_in() {
        let all = headers(&[("Authorization", "Bearer ${GITHUB_TOKEN}"), ("X-Key", ""), ("X-Org", "ORG_ID"), ("X-Plain", "fine"), ("X-Same", "${GITHUB_TOKEN:-none}"), ("X-User", "${user_config.team}")]);
        assert_eq!(gaps(&all), ["GITHUB_TOKEN", "X-Key", "ORG_ID", "team"]);
        let keys: Keys = headers(&[("GITHUB_TOKEN", "t1"), ("X-Key", "k2"), ("ORG_ID", "o3"), ("team", "red")]);
        let done = filled(&all, false, &keys).unwrap();
        assert_eq!(done.values().map(String::as_str).collect::<Vec<_>>(), ["Bearer t1", "k2", "o3", "fine", "t1", "red"]);
        assert!(filled(&all, false, &headers(&[("GITHUB_TOKEN", "t1")])).is_err());
        assert_eq!(filled(&headers(&[]), true, &headers(&[("Key", "abc")])).unwrap()["Authorization"], "Bearer abc");
    }

    #[test]
    fn nothing_that_omp_would_run_or_fill_in() {
        let with = |key: &str| filled(&headers(&[("X-Key", "")]), false, &headers(&[("X-Key", key)]));
        // This one is there on every Windows.
        assert!(["!calc", " !calc", "${PATH}", "PATH", "a\nb", "a\u{202e}"].iter().all(|key| with(key).is_err()));
        assert!(with("sk-abc").is_ok() && with("ABC123DEF_NOT_THERE").is_ok());
        assert!(filled(&headers(&[("X-Key", "!calc")]), false, &Keys::new()).is_err());
        assert!(filled(&headers(&[("Host", "x")]), false, &Keys::new()).is_err());
    }

    #[test]
    fn why_a_server_is_not_used() {
        let web = |url: &str, all: &[(&str, &str)], wrong: Option<&str>| Server { id: "a".into(), reach: Reach::Web { url: url.into(), headers: headers(all), sse: false }, wants: vec![], wrong: wrong.map(String::from) };
        let good = "https://mcp.docs.example/mcp";
        assert_eq!(barred(&web(good, &[("X-Key", "")], None)), None);
        assert_eq!(barred(&web(good, &[], Some("Its address is missing."))).as_deref(), Some("Its address is missing."));
        assert!(barred(&web("https://10.0.0.1/", &[], None)).is_some() && barred(&web(good, &[("Cookie", "a")], None)).is_some());
        assert!(barred(&Server { id: "b".into(), reach: Reach::Here { command: "npx".into(), args: vec![], env: BTreeMap::new() }, wants: vec![], wrong: None }).is_some());
    }

    #[test]
    fn names_do_not_meet() {
        let none = |_: &str| false;
        assert_eq!(name("Marketing Kit", "docs", none), "marketing-kit-docs");
        assert_eq!([name("luma", "vault", none), name("Luma-x", "", none)], ["plugin-luma-vault", "plugin-luma-x"]);
        assert_eq!(name("kit", "docs", |n| ["kit-docs", "kit-docs-2"].contains(&n)), "kit-docs-3");
        let long = name(&"a".repeat(60), "docs", |n| n.len() == 40);
        assert!(long.len() <= 40 && long.ends_with("-2"));
    }
}
