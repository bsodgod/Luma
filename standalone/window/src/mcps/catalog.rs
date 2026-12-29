//! The Catalog: servers that were looked through before they came into it, each held at the version that was looked at.
//!
//! A new version comes in by hand: look through what changed, write the version into `catalog.json`, and set `checked` to
//! that moment. Nothing that was published after it is fetched, also of what a server itself needs.

use super::{Mcp, Open};
use crate::dialog::{body, foot};
use crate::look::*;
use crate::{Luma, hub};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::json;
use std::path::Path;
use std::sync::LazyLock;

pub(super) const NO_UV: &str = "needs uv, a free tool that runs Python programs, and it is not on this PC. Install it with: winget install astral-sh.uv. Then start Luma again.";

#[derive(Deserialize)]
struct Catalog {
    /// When the versions were looked at.
    checked: String,
    servers: Vec<Entry>,
}

#[derive(Clone, Deserialize)]
pub(super) struct Entry {
    #[serde(flatten)]
    pub mcp: Mcp,
    /// What the person has to do before it works.
    #[serde(default)]
    pub setup: String,
    /// Not made by those whose program or service it is for.
    #[serde(default)]
    third: bool,
    /// Packages that an older Catalog had for it.
    #[serde(default)]
    was: Vec<String>,
}

static CATALOG: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let Catalog { checked, mut servers } = serde_json::from_str(include_str!("catalog.json")).expect("catalog.json");
    for mcp in servers.iter_mut().map(|e| &mut e.mcp) {
        let until = match mcp.command.as_deref() {
            Some("npx") => "npm_config_before",
            Some("uvx") => "UV_EXCLUDE_NEWER",
            _ => continue,
        };
        mcp.env.insert(until.into(), checked.clone());
    }
    servers
});

pub(super) fn entry(id: &str) -> Option<&'static Entry> {
    CATALOG.iter().find(|e| e.mcp.id == id)
}

/// The name of a package without its version; None for an argument that names no version.
fn package(arg: &str) -> Option<&str> {
    let end = arg.find("==").or_else(|| arg.rfind('@').filter(|at| *at > 0))?;
    (!arg.starts_with('-')).then(|| &arg[..end])
}

impl Entry {
    /// What takes the place of the server the person has, if that one is of another version. Their own arguments stay.
    fn newer(&self, mine: &Mcp) -> Option<Mcp> {
        if mine.args.iter().any(|arg| self.was.iter().any(|old| arg == old || package(arg) == Some(old))) {
            return Some(self.mcp.clone());
        }
        let pinned = self.mcp.args.iter().find(|arg| package(arg).is_some()).filter(|_| mine.command == self.mcp.command)?;
        let at = mine.args.iter().position(|arg| package(arg).unwrap_or(arg) == package(pinned).unwrap_or_default())?;
        if mine.args[at] == *pinned {
            return None;
        }
        let mut new = mine.clone();
        new.args[at] = pinned.clone();
        new.env.extend(self.mcp.env.clone());
        Some(new)
    }

    fn fits(&self, sought: &str) -> bool {
        let mcp = &self.mcp;
        [mcp.name.as_deref().unwrap_or_default(), &mcp.description, &mcp.group].into_iter().chain(mcp.trigger_keywords.iter().map(String::as_str)).any(|text| text.to_lowercase().contains(sought))
    }

    fn needs_uv(&self) -> bool {
        self.mcp.command.as_deref() == Some("uvx") && !on_path("uvx.exe")
    }
}

/// Whether Windows finds this program by its name alone.
fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|all| std::env::split_paths(&all).any(|folder| folder.is_absolute() && Path::new(&folder).join(program).is_file()))
}

/// The first argument that still stands for something the person has to put there.
pub fn blank(args: &[String]) -> Option<&str> {
    args.iter().map(String::as_str).find(|arg| CATALOG.iter().any(|e| arg.starts_with('<') && e.mcp.args.iter().any(|a| a == arg)))
}

impl Luma {
    pub(super) fn open_catalog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search servers…"));
        find.update(cx, |find, cx| find.focus(window, cx));
        self.mcps.open = Some(Open::Catalog(find));
        cx.notify();
    }

    fn add_from_catalog(&mut self, entry: &'static Entry, window: &mut Window, cx: &mut Context<Self>) {
        let name = entry.mcp.name.as_deref().unwrap_or(&entry.mcp.id);
        if entry.needs_uv() {
            return self.fail(format!("{name} {NO_UV}"), window, cx);
        }
        let mine = self.state.snapshot.mcps.get(&entry.mcp.id);
        let mcp = match mine {
            Some(mine) => match entry.newer(mine) {
                Some(newer) => newer,
                None => return,
            },
            None => entry.mcp.clone(),
        };
        let data = hub::data().to_string_lossy().replace('\\', "/");
        let env: serde_json::Map<_, _> = mcp.env.iter().map(|(key, value)| (key.clone(), value.replace("{data}", &data).into())).collect();
        let mut args = json!({ "id": mcp.id, "transport": mcp.transport, "env": env });
        if mcp.transport == "http" {
            args["url"] = mcp.url.clone().into();
        } else {
            (args["command"], args["args"]) = (mcp.command.clone().into(), mcp.args.clone().into());
        }
        if !mcp.secret_env_keys.is_empty() {
            args["secretEnvKeys"] = mcp.secret_env_keys.clone().into();
        }
        // Of one that is there already, the person's own choices stay.
        if mine.is_none() {
            let more = json!({ "name": mcp.name, "description": mcp.description, "categories": mcp.categories, "triggerKeywords": mcp.trigger_keywords, "usageHint": mcp.usage_hint, "syncTargets": { "omp": true } });
            args.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        }
        self.mcps.open = None;
        self.change("ai_hub_upsert_mcp", args, window, cx, move |this, window, cx| {
            // One that waits for something asks for it right away, and is tested once it has it.
            let now = this.state.snapshot.mcps.get(&mcp.id).cloned().unwrap_or_else(|| mcp.clone());
            if now.lacks_a_secret() || blank(&now.args).is_some() || (this.mcp_is_new(&now) && !entry.setup.is_empty()) {
                this.edit_mcp(Some(now.id.clone()), now, window, cx);
            } else {
                this.probe_mcp(mcp.id, window, cx);
            }
        });
        cx.notify();
    }

    /// Nobody asked it for its tools yet.
    fn mcp_is_new(&self, mcp: &Mcp) -> bool {
        mcp.tools().is_none()
    }

    pub(super) fn mcp_catalog(&self, find: &Entity<InputState>, cx: &mut Context<Self>) -> AnyElement {
        let sought = find.read(cx).value().trim().to_lowercase();
        let found: Vec<_> = CATALOG.iter().filter(|e| e.fits(&sought)).collect();
        let none = found.is_empty().then(|| small().py_4().text_center().child("None match. + Custom MCP takes any other server."));
        let groups = found.chunk_by(|a, b| a.mcp.group == b.mcp.group).enumerate().map(|(i, group)| {
            let tiles: Vec<_> = group.iter().map(|e| self.catalog_tile(e, cx)).collect();
            col()
                .flex_none()
                .gap_2()
                .when(i > 0, |d| d.pt_2())
                .child(div().font_weight(FontWeight::SEMIBOLD).child(group[0].mcp.group.clone()))
                .child(div().grid().grid_cols(if Room::now().stacked() { 1 } else { 2 }).gap_2().children(tiles))
        });
        let groups: Vec<_> = groups.collect();
        let find = div().flex_none().px(px(18.)).pt_3().child(Input::new(find).bg(rgb(INSET)));
        let content = col().flex_1().min_h_0().child(find).child(body("catalog-body").children(none).children(groups));
        let foot = foot().child(small().flex_1().child("\"Third party\" was not made by the company or program it works with.")).child(self.cancel("Close", cx));
        self.modal(620., "MCP Catalog", "Looked through for anything harmful and held at that version, which is no promise that they are safe.", content, foot, cx)
    }

    fn catalog_tile(&self, entry: &'static Entry, cx: &mut Context<Self>) -> AnyElement {
        let mcp = &entry.mcp;
        let name = mcp.name.clone().unwrap_or_else(|| mcp.id.clone());
        let mine = self.state.snapshot.mcps.get(&mcp.id);
        let newer = mine.is_some_and(|mine| entry.newer(mine).is_some());
        let state = match mine {
            Some(_) if newer => Some(tag("Update").text_color(rgb(LIGHT))),
            Some(_) => Some(tag("Added").text_color(rgb(GOOD))),
            None => entry.needs_uv().then(|| tag("Needs uv")),
        };
        let marks = row().flex_none().gap_1().children(entry.third.then(|| tag("Third party"))).children(state);
        let tile = panel()
            .id(SharedString::from(format!("add-{}", mcp.id)))
            .test_support()
            .aria_label(name.clone())
            .min_w_0()
            .px_3()
            .py(px(10.))
            .gap_1()
            .child(row().justify_between().gap_2().child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(name)).child(marks))
            .child(small().truncate().child(mcp.description.clone()));
        if mine.is_some() && !newer {
            return tile.into_any_element();
        }
        choice(tile).cursor_pointer().hover(|d| d.border_color(rgb(LIGHT))).on_click(cx.listener(move |this, _, window, cx| this.add_from_catalog(entry, window, cx))).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{CATALOG, blank, entry, package};
    use crate::mcps::{Mcp, OWN};

    #[test]
    fn every_server_of_the_catalog_is_whole_and_held_at_one_version() {
        let mut ids: Vec<_> = CATALOG.iter().map(|e| e.mcp.id.as_str()).collect();
        assert!(ids.iter().all(|id| !OWN.contains(id)));
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), CATALOG.len());
        for e in CATALOG.iter() {
            let m = &e.mcp;
            assert!(!m.description.is_empty() && !m.categories.is_empty() && m.usage_hint.len() <= 300, "{}", m.id);
            match m.transport.as_str() {
                "http" => assert!(m.url.as_deref().is_some_and(|url| url.starts_with("https://") || url.starts_with("http://127.0.0.1:")) && m.secret_env_keys.iter().all(|key| key == "BEARER_TOKEN"), "{}", m.id),
                _ => {
                    let pins: Vec<_> = m.args.iter().filter(|a| package(a).is_some()).collect();
                    assert!(pins.len() == 1 && !pins[0].contains("latest"), "{}", m.id);
                    assert!(m.env.contains_key("npm_config_before") || m.env.contains_key("UV_EXCLUDE_NEWER"), "{}", m.id);
                }
            }
            assert!(m.secret_env_keys.is_empty() && blank(&m.args).is_none() || !e.setup.is_empty(), "{} asks for something and does not say what", m.id);
        }
        // Those of a group stand together.
        let mut groups: Vec<_> = CATALOG.iter().map(|e| &e.mcp.group).collect();
        groups.dedup();
        assert_eq!(groups.len(), 5);
    }

    #[test]
    fn a_version_is_told_from_its_package() {
        assert_eq!(["@a/b@1.0", "a@latest", "a==1.0", "@a/b", "a", "--x@y"].map(package), [Some("@a/b"), Some("a"), Some("a"), None, None, None]);
        assert_eq!(package("git+https://github.com/a/b@1e98"), Some("git+https://github.com/a/b"));
    }

    #[test]
    fn a_server_of_an_older_version_can_be_updated() {
        let mine = |command: &str, args: &[&str]| Mcp { command: Some(command.into()), args: args.iter().map(|a| a.to_string()).collect(), ..Default::default() };
        let files = entry("filesystem").unwrap();
        let new = files.newer(&mine("npx", &["-y", "@modelcontextprotocol/server-filesystem@1.0.0", "D:\\Work"])).unwrap();
        assert_eq!(new.args[1..], [files.mcp.args[1].clone(), "D:\\Work".into()]);
        assert!(new.env.contains_key("npm_config_before"));
        assert!(files.newer(&new).is_none());
        // The first Catalog named no version, and had packages that are given up by now.
        assert!(entry("context7").unwrap().newer(&mine("npx", &["-y", "@upstash/context7-mcp"])).is_some());
        assert_eq!(entry("github").unwrap().newer(&mine("npx", &["-y", "@modelcontextprotocol/server-github"])).unwrap().transport, "http");
        assert!(entry("blender").unwrap().newer(&mine("uvx", &["blender-mcp"])).unwrap().args[0].starts_with("mcp-for-blender=="));
        // One of the person's own that only has the same name stays.
        assert!(files.newer(&mine("node", &["mine.js"])).is_none());
        assert!(entry("github").unwrap().newer(&Mcp { url: Some("https://mine.example".into()), ..Default::default() }).is_none());
    }

    #[test]
    fn what_the_person_has_to_put_there_is_found() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert_eq!(blank(&args(&["-y", "<folder>"])), Some("<folder>"));
        assert_eq!(blank(&args(&["-y", "C:\\Work", "<mine>"])), None);
    }
}
