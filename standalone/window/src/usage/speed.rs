//! How fast the models answer and how often they fail, as OMP itself has written it down.

use crate::dialog::{body, foot};
use crate::hub;
use crate::look::*;
use crate::Luma;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use std::os::windows::process::CommandExt as _;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// The first time OMP reads all its old sessions.
const MOST: Duration = Duration::from_secs(60);
const LATER: &str = "OMP is still counting, try again later.";
const PACES: [Column; 5] = [(1.6, 130.), (0., 52.), (0., 46.), (0., 66.), (0., 60.)];

#[derive(Clone, Default)]
pub enum Speed {
    #[default]
    Closed,
    Reading,
    Failed(String),
    Told(Stats),
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stats {
    by_model: Vec<Pace>,
    by_folder: Vec<Pace>,
}

/// How one model did, or all of them in one folder. OMP writes null where it does not know.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Pace {
    model: String,
    provider: String,
    folder: String,
    total_requests: u64,
    failed_requests: u64,
    avg_ttft: Option<f64>,
    avg_tokens_per_second: Option<f64>,
}

fn read(said: &[u8]) -> Result<Stats, String> {
    let mut all: Stats = serde_json::from_slice(said).map_err(|_| "OMP's answer could not be read. Another version of OMP may help.".to_string())?;
    for list in [&mut all.by_model, &mut all.by_folder] {
        list.sort_by_key(|p| std::cmp::Reverse(p.total_requests));
    }
    Ok(all)
}

/// Asks OMP. `known` are the folders that the person has opened, for OMP only gives a short form of their paths.
fn ask(known: &[String]) -> Result<Stats, String> {
    let omp = hub::omp().ok_or("OMP is not installed.")?;
    let mut command = Command::new(omp);
    command.args(["stats", "--json"]).current_dir(hub::home()).creation_flags(CREATE_NO_WINDOW);
    let said = hub::finish(command, MOST).map_err(|e| if e.to_string().starts_with("no answer") { LATER.to_string() } else { format!("OMP could not be started: {e}") })?;
    if said.status.success() {
        let mut all = read(&said.stdout)?;
        let (home, temp) = (whole(hub::user()), whole(std::env::temp_dir()));
        for p in &mut all.by_folder {
            let path = known.iter().find(|path| encoded(path, &home, &temp).eq_ignore_ascii_case(&p.folder));
            p.folder = path.map_or_else(|| p.folder.trim_matches(['-', '/']).to_string(), |path| folder(path));
        }
        return Ok(all);
    }
    let why = String::from_utf8_lossy(&said.stderr);
    Err(format!("OMP could not count: {}", why.trim().lines().last().unwrap_or("it did not say why.")))
}

/// A path without the short names that Windows may give for its parts.
fn whole(path: PathBuf) -> String {
    let path = path.canonicalize().unwrap_or(path).display().to_string();
    path.strip_prefix(r"\\?\").unwrap_or(&path).to_string()
}

/// How OMP's counts name a folder: what lies in the person's own folder goes without that, and each stroke is a dash.
fn encoded(path: &str, home: &str, temp: &str) -> String {
    let dashes = |text: &str| text.replace(['\\', '/', ':'], "-");
    let inside = |root: &str| {
        let (start, rest) = path.split_at_checked(root.len()).filter(|_| !root.is_empty())?;
        (start.to_lowercase() == root.to_lowercase()).then(|| rest.trim_start_matches(['\\', '/']))
    };
    match (inside(temp), inside(home)) {
        (Some(rest), _) => format!("-tmp-{}", dashes(rest)),
        (_, Some(rest)) => format!("-{}", dashes(rest)),
        // It takes the two dashes after a drive for a stroke again.
        _ => format!("/{}/", dashes(path.trim_matches(['\\', '/'])).replace("--", "/")),
    }
}

/// A time to the first word, in seconds.
fn seconds(ms: Option<f64>) -> String {
    ms.map_or("—".into(), |ms| format!("{:.1} s", ms / 1000.))
}

impl Luma {
    pub(super) fn ask_speed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.usage.speed = Speed::Reading;
        cx.notify();
        // OMP may still be counting for a dialog that was closed meanwhile.
        if std::mem::replace(&mut self.usage.counting, true) {
            return;
        }
        let known = self.saved.projects.clone();
        let said = cx.background_spawn(async move { ask(&known) });
        cx.spawn_in(window, async move |this, cx| {
            let said = said.await;
            let _ = this.update(cx, |this, cx| {
                this.usage.counting = false;
                if matches!(this.usage.speed, Speed::Reading) {
                    this.usage.speed = said.map_or_else(Speed::Failed, Speed::Told);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn usage_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let inside = match &self.usage.speed {
            Speed::Closed => return None,
            Speed::Reading => col().child(empty("OMP is counting. The first time takes up to a minute.")),
            Speed::Failed(why) => col().child(empty(why.clone())),
            Speed::Told(all) if all.by_model.is_empty() => col().child(empty("No answers in the last 24 hours.")),
            Speed::Told(all) => {
                let row = |kind: &str, i: usize, name: AnyElement, p: &Pace| {
                    let number = |at: usize, text: String, color: u32| cell(PACES[at]).text_right().child(small().truncate().text_color(rgb(color)).child(text));
                    line(SharedString::from(format!("{kind}-{i}")))
                        .child(cell(PACES[0]).child(name))
                        .child(number(1, count(p.total_requests), TEXT))
                        .child(number(2, count(p.failed_requests), if p.failed_requests > 0 { BAD } else { DIM }))
                        .child(number(3, seconds(p.avg_ttft), DIM))
                        .child(number(4, p.avg_tokens_per_second.map_or("—".into(), |n| format!("{n:.0}")), DIM))
                        .into_any_element()
                };
                let models = all.by_model.iter().enumerate().map(|(i, p)| row("pace", i, made(&format!("{}/{}", p.provider, p.model), div().truncate().child(p.model.clone())).into_any_element(), p)).collect();
                let folders = all.by_folder.iter().take(20).enumerate().map(|(i, p)| row("pace-in", i, div().truncate().child(p.folder.clone()).into_any_element(), p)).collect();
                let heads = |first| [first, "Answers", "Failed", "First word", "Tokens/s"];
                col().gap_3().child(numbers(&PACES, &heads("Model"), &[1, 2, 3, 4], models, "")).child(numbers(&PACES, &heads("Folder"), &[1, 2, 3, 4], folders, ""))
            }
        };
        let foot = foot().justify_end().child(self.cancel("Close", cx));
        Some(self.modal(640., "Speed and errors", "The last 24 hours, with what OMP did outside Luma.", body("speed").child(inside), foot, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{encoded, read, seconds};

    #[test]
    fn what_omp_counts_is_read() {
        let said = br#"{"overall":{},"byModel":[{"model":"a","provider":"p","totalRequests":2,"failedRequests":1,"avgTtft":null,"avgTokensPerSecond":27.8},{"model":"b","totalRequests":9,"avgTtft":412.5}],"byFolder":[{"folder":"-tmp-work","totalRequests":11}]}"#;
        let all = read(said).unwrap();
        assert_eq!(all.by_model.iter().map(|p| (p.model.as_str(), p.total_requests, p.failed_requests)).collect::<Vec<_>>(), [("b", 9, 0), ("a", 2, 1)]);
        assert_eq!([seconds(all.by_model[0].avg_ttft), seconds(all.by_model[1].avg_ttft)], ["0.4 s", "—"]);
        assert!(read(b"Synced 3 files").is_err());
    }

    #[test]
    fn a_folder_is_known_by_the_name_omp_gives_it() {
        let home = ["C:", "Users", "x"].join("\\");
        let temp = [home.as_str(), "Temp"].join("\\");
        let name = |parts: &[&str]| encoded(&parts.join("\\"), &home, &temp);
        assert_eq!(name(&["C:", "Users", "x", "src", "My-Game"]), "-src-My-Game");
        assert_eq!(name(&["C:", "users", "X", "Temp", "try"]), "-tmp-try");
        assert_eq!(name(&["D:", "work"]), "/D/work/");
        // In small letters this one is longer.
        let long = "\u{130}".repeat(40);
        assert_eq!(name(&["C:", "Users", "x", &long]), format!("-{long}"));
    }
}
