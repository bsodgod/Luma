//! Talking a message instead of typing it. An OMP of its own listens and writes down what it hears. The words go into
//! the draft of the chat it was started in, or into the small box (`quick`), and are never sent by themselves.

use crate::dialog::{body, foot};
use crate::keys::{Do, SHORTCUTS, key_of, shown};
use crate::layers::list_open;
use crate::link::{CREATE_NO_WINDOW, Link};
use crate::look::*;
use crate::shelf::view::megabytes;
use crate::settings::{answer, entry_line, opening};
use crate::{Page, Luma, hub};
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// A speech model: OMP's name for it, ours, its size, and what it is good for.
type Model = (&'static str, &'static str, &'static str, &'static str);

const MODELS: [Model; 3] = [
    ("whisper-base", "Small", "60 MB", "Quick, for short and clear sentences. Almost any language, with more mistakes."),
    ("whisper-small", "Better", "190 MB", "Fewer mistakes, and a little slower. Almost any language."),
    ("fluid-speech-pro", "Best", "800 MB", "The fewest mistakes. English and 24 more European languages, which it tells apart by itself."),
];

/// The first is for a model that finds out by itself.
const LANGUAGES: [(&str, &str); 22] = [
    ("", "Find out by itself"),
    ("ar", "Arabic"),
    ("zh", "Chinese"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("nl", "Dutch"),
    ("en", "English"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("de", "German"),
    ("el", "Greek"),
    ("hi", "Hindi"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("no", "Norwegian"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ru", "Russian"),
    ("es", "Spanish"),
    ("sv", "Swedish"),
    ("tr", "Turkish"),
];

/// A key held this long is one to talk with while it is down.
const HOLD: Duration = Duration::from_millis(300);
/// Windows repeats a key that is down more often than this.
const REPEAT: Duration = Duration::from_millis(1200);
const BARS: usize = 24;
/// Stands in the place of a chat's ID when the words are for the small box. That one has a window of its own.
pub const BOX: &str = "quick-box";

/// What the person chose, as `window.json` keeps it.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Talking {
    /// OMP's name for the speech model; empty until one was chosen.
    pub model: String,
    /// Two letters, or empty when the model finds out.
    pub language: String,
}

#[derive(Clone, Default, PartialEq, Debug)]
enum Stage {
    #[default]
    Off,
    /// The card with the models is open.
    Asking,
    Getting,
    Starting,
    Recording,
    Transcribing,
    Note(Note),
}

/// What is said in the strip once it is over.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tone {
    Fine,
    Bad,
    /// Windows' own page can help.
    Blocked,
}

#[derive(Clone, PartialEq, Debug)]
struct Note {
    tone: Tone,
    text: String,
}

/// What talking looks like, apart from the window that shows it.
#[derive(Clone, Default)]
pub struct Shown {
    stage: Stage,
    slow: bool,
    got: u64,
    words: String,
    levels: VecDeque<f32>,
    /// The shortcut for it.
    key: String,
    /// Where the words go when that is not here, or that the last ones are on their way.
    place: Option<String>,
}

struct Helper {
    link: Link,
    id: usize,
    wants: Talking,
}

/// The shortcut's key while it is down. Windows sends it again and again until it is let go.
struct Held {
    key: String,
    since: Instant,
    last: Instant,
    /// This press started the recording.
    began: bool,
}

pub struct Voice {
    stage: Stage,
    /// Counts the tries, so that what belongs to an old one is not taken for the new one's.
    run: usize,
    helper: Option<Helper>,
    /// The recording the helper is asked for; empty when there is none.
    capture: String,
    /// The chat that gets the words, or `BOX`.
    chat: String,
    words: String,
    levels: VecDeque<f32>,
    /// It takes longer than it should.
    slow: bool,
    /// How much has arrived of a model.
    got: u64,
    /// Which models are on this computer.
    there: [bool; 3],
    /// How much of each model is on the disk, also of one that did not arrive whole.
    disk: [u64; 3],
    picked: usize,
    /// Words on their way to the chats they are for.
    kept: Vec<(String, String)>,
    held: Option<Held>,
    _active: Subscription,
}

impl Voice {
    /// Somebody talks, and it is written down.
    pub fn hears(&self) -> bool {
        self.stage == Stage::Recording
    }

    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        // Another window gets the news that a key was let go, so this counts as that.
        let _active = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.voice_left(cx);
            }
        });
        Self {
            stage: Stage::Off,
            run: 0,
            helper: None,
            capture: String::new(),
            chat: String::new(),
            words: String::new(),
            levels: VecDeque::new(),
            slow: false,
            got: 0,
            there: [false; 3],
            disk: [0; 3],
            picked: 1,
            kept: vec![],
            held: None,
            _active,
        }
    }

    /// Closes the card.
    pub fn close_form(&mut self) {
        if self.stage == Stage::Asking {
            self.stage = Stage::Off;
        }
    }

    /// Ends it now: the microphone closes, a download stops, and nothing is written down.
    fn end(&mut self) {
        self.run += 1;
        self.stage = Stage::Off;
        self.capture.clear();
        self.words.clear();
        if let Some(helper) = self.helper.take() {
            helper.link.end();
        }
    }

    fn note(&mut self, tone: Tone, text: impl Into<String>) {
        self.stage = Stage::Note(Note { tone, text: text.into() });
    }

    fn give_up(&mut self, why: &str) {
        self.end();
        self.note(Tone::Bad, why);
    }

    fn begins(&self) -> bool {
        matches!(self.stage, Stage::Off | Stage::Note(_))
    }

    /// The microphone is open, or about to be, or its last words are being written down.
    fn busy(&self) -> bool {
        matches!(self.stage, Stage::Starting | Stage::Recording | Stage::Transcribing)
    }

    /// Nobody is listened to out of sight. What was said by then is written down.
    pub fn out_of_sight(&mut self) {
        if self.chat != BOX {
            self.leave();
        }
    }

    /// The same for the small box, which is seen without the window. A question for a speech model goes too, unless the
    /// person went to the window to answer it.
    pub fn box_gone(&mut self, answers: bool) {
        if self.chat != BOX {
        } else if self.stage != Stage::Asking {
            self.leave();
        } else if !answers {
            self.stage = Stage::Off;
        }
    }

    /// The words that have come for the small box.
    pub fn for_box(&mut self) -> Vec<String> {
        self.kept.extract_if(.., |(id, _)| id == BOX).map(|(_, words)| words).collect()
    }

    /// What talking does now is about the small box.
    pub fn is_for_box(&self) -> bool {
        self.chat == BOX
    }

    /// The small box is to talk, and there is no speech model yet. The question about that is in the big window.
    pub fn box_asks(&self) -> bool {
        self.chat == BOX && self.stage == Stage::Asking
    }

    /// The key for talking went down.
    fn hold(&mut self, key: &Keystroke) {
        let now = Instant::now();
        self.held = Some(Held { key: key.key.clone(), since: now, last: now, began: self.begins() });
    }

    /// It is down still, and Windows only repeats it.
    fn still_held(&mut self, key: &Keystroke) -> bool {
        let held = self.held.as_mut().filter(|held| held.key == key.key && held.last.elapsed() < REPEAT);
        held.map(|held| held.last = Instant::now()).is_some()
    }

    fn leave(&mut self) {
        if self.stage == Stage::Starting {
            self.end();
        } else {
            self.stop();
        }
    }

    /// The person is done talking.
    fn stop(&mut self) {
        if self.stage == Stage::Recording && let Some(helper) = &self.helper {
            helper.link.send(&json!({ "id": "stop", "type": "dictation_stop" }));
            self.stage = Stage::Transcribing;
        }
    }

    /// Takes in what the helper says about the recording. True when that was the last of it.
    fn hear(&mut self, event: &Value) -> bool {
        if self.capture.is_empty() || event["captureId"] != self.capture.as_str() {
            return false;
        }
        match (event["type"].as_str().unwrap_or_default(), &self.stage) {
            // Nobody knows when a download ends, so nobody is talking yet. The microphone closes again.
            ("dictation_state", Stage::Getting) if event["state"] == "recording" => {
                if let Some(helper) = &self.helper {
                    helper.link.send(&json!({ "id": "stop", "type": "dictation_stop" }));
                }
            }
            ("dictation_state", Stage::Starting) if event["state"] == "recording" => self.stage = Stage::Recording,
            ("dictation_state", Stage::Recording) if event["state"] == "transcribing" => self.stage = Stage::Transcribing,
            ("dictation_levels", Stage::Recording) => {
                self.levels.push_back(event["level"].as_f64().unwrap_or_default().clamp(0., 1.) as f32);
                self.levels.drain(..self.levels.len().saturating_sub(BARS));
            }
            ("dictation_transcript", Stage::Recording | Stage::Transcribing) => self.words = event["text"].as_str().unwrap_or_default().into(),
            ("dictation_end", _) => {
                self.finish(event["text"].as_str().unwrap_or_default(), event["error"].as_str());
                return true;
            }
            _ => {}
        }
        false
    }

    /// The recording is over, with its words or with what went wrong. It can be both.
    fn finish(&mut self, text: &str, error: Option<&str>) {
        self.capture.clear();
        self.words.clear();
        let (text, error) = (text.trim(), error.map(str::trim).filter(|e| !e.is_empty()));
        let getting = self.stage == Stage::Getting;
        if !getting && !text.is_empty() {
            self.kept.push((self.chat.clone(), text.into()));
        }
        self.stage = match error {
            Some(error) if getting || text.is_empty() => Stage::Note(in_plain_words(error)),
            Some(error) => {
                let why = known(error).map_or_else(|| format!("OMP says: {}.", first_line(error).trim_end_matches('.')), |note| note.text);
                Stage::Note(Note { tone: Tone::Bad, text: format!("{why} What you said is in the box.") })
            }
            None if getting => Stage::Note(Note { tone: Tone::Fine, text: "The speech model is ready. Press the microphone and talk.".into() }),
            None if text.is_empty() => Stage::Note(Note { tone: Tone::Fine, text: "No words were heard.".into() }),
            None => Stage::Off,
        };
    }

    /// The helper ended by itself.
    fn lost(&mut self, why: &str) {
        self.helper = None;
        let words = std::mem::take(&mut self.words);
        if !(self.busy() || self.stage == Stage::Getting) {
            return;
        }
        self.capture.clear();
        if words.trim().is_empty() {
            return self.note(Tone::Bad, why);
        }
        self.kept.push((self.chat.clone(), words.trim().into()));
        self.note(Tone::Bad, "OMP stopped while you talked. What it had understood is in the box.");
    }
}

/// What went wrong, for someone who has never heard of OMP's insides.
fn in_plain_words(error: &str) -> Note {
    known(error).unwrap_or_else(|| Note { tone: Tone::Bad, text: format!("Talking did not work: {}", first_line(error)) })
}

fn first_line(error: &str) -> String {
    error.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("it did not say why").chars().take(300).collect()
}

/// The troubles this window has its own words for.
fn known(error: &str) -> Option<Note> {
    let has = |words: &[&str]| words.iter().any(|word| error.to_lowercase().contains(word));
    let bad = |text: &str| Some(Note { tone: Tone::Bad, text: text.into() });
    if has(&["0x80070005"]) {
        return Some(Note { tone: Tone::Blocked, text: "Windows does not let Luma use the microphone.".into() });
    }
    if has(&["0x80070490"]) {
        return bad("No microphone was found. Plug one in, then try again.");
    }
    if has(&["0x8889000a"]) {
        return bad("Another program keeps the microphone for itself. Close it, then try again.");
    }
    if has(&["0x88890004", "endpoint recovery failed"]) {
        return bad("The microphone was unplugged or switched off.");
    }
    if has(&["offline mode"]) {
        return bad(OFFLINE);
    }
    if has(&["enospc", "no space left", "not enough space"]) {
        return bad("The disk is full, so the speech model does not fit. Make room, then try again.");
    }
    if has(&["failed to download", "without required files", "unable to install", "failed to install", "network connection"]) {
        return bad("The speech model could not be fetched. Check your internet connection, then try again.");
    }
    if has(&["unknown command", "stt.enabled"]) {
        return bad(TOO_OLD);
    }
    if has(&["stt worker lost", "worker connection closed"]) {
        return bad("The program that listens stopped. Try again.");
    }
    None
}

const MISSING: &str = "OMP is not installed. START.txt in the Luma folder has the line that gets it, or see omp.sh. Then try again.";
const TOO_OLD: &str = "This OMP is too old to write down speech. Update it, then try again.";
const OFFLINE: &str = "OMP is set to stay offline, so it cannot use its speech model. Turn off models.offline in OMP's settings.";

/// The text with the spaces it needs between its neighbors.
pub fn spaced(before: Option<char>, text: &str, after: Option<char>) -> String {
    let left = before.is_some_and(|c| !c.is_whitespace() && !"([{\"'“‘„«/".contains(c));
    let right = after.is_some_and(|c| c.is_alphanumeric() || "([{“‘„«".contains(c));
    format!("{}{text}{}", if left { " " } else { "" }, if right { " " } else { "" })
}

/// Whether all that OMP would otherwise fetch for this model is here. OMP fetches without a word, so this looks for the
/// same files as OMP does: the model, the one that hears when someone speaks, and the programs that run them. Their
/// folders end with a version that only OMP knows, so any counts.
fn present(cache: &Path, model: &str) -> bool {
    let names = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|file| file.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
    let (models, programs) = (cache.join("tiny-models"), cache.join("stt-runtime"));
    let program = |start: &str, parts: &[&str]| names(&programs).iter().any(|name| name.starts_with(start) && parts.iter().all(|part| programs.join(name).join("node_modules").join(part).join("package.json").is_file()));
    let listens = program("sherpa-", &["sherpa-onnx-node", "sherpa-onnx-win-x64"]) && models.join("istupakov/silero-vad-onnx/silero_vad.onnx").is_file();
    if model == "fluid-speech-pro" {
        let dir = models.join("FluidVoice-Labs/fluid-speech-pro-onnx");
        let parts = ["encoder-model.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx"];
        return listens && dir.join("vocab.txt").is_file() && parts.iter().all(|part| dir.join(part).is_file() && dir.join(format!("{part}.data")).is_file());
    }
    let dir = models.join("onnx-community").join(model);
    let files = names(&dir.join("onnx"));
    // Others of these files are for a precision that is not asked for here.
    let part = |start: &str| files.iter().any(|name| name.starts_with(start) && name.ends_with("_quantized.onnx"));
    listens && program("transformers-", &["@huggingface/transformers", "onnxruntime-node"]) && dir.join("config.json").is_file() && part("encoder") && part("decoder")
}

fn cache() -> PathBuf {
    hub::agent().join("cache")
}

/// The folder that holds this model and nothing else. Only for one of ours, never for a word from elsewhere.
fn folder_of(cache: &Path, model: &str) -> Option<PathBuf> {
    let models = cache.join("tiny-models");
    match MODELS.iter().find(|m| m.0 == model)?.0 {
        "fluid-speech-pro" => Some(models.join("FluidVoice-Labs").join("fluid-speech-pro-onnx")),
        name => Some(models.join("onnx-community").join(name)),
    }
}

/// How much is in the folders that a model and its programs go to.
fn size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|file| match file.metadata() {
        Ok(about) if about.is_dir() => size(&file.path()),
        Ok(about) => about.len(),
        Err(_) => 0,
    }).sum()
}

fn arrived() -> u64 {
    size(&cache().join("tiny-models")) + size(&cache().join("stt-runtime"))
}

fn log() -> PathBuf {
    hub::home().join("voice.log")
}

/// Settings for the helper, above the person's own and those of `safe.yml`.
fn settings(wants: &Talking, off: Vec<Value>) -> Value {
    // The models that run here count as a provider too.
    let off: Vec<_> = off.into_iter().filter(|name| name != "local").collect();
    json!({
        "disabledProviders": off,
        "stt": { "enabled": true, "language": wants.language, "submitTrigger": "never" },
        "providers": { "tinyModelDtype": "default" },
        "modelRoles": { "dictation": format!("local/{}", wants.model) },
        "retry": { "fallbackChains": { "dictation": [] } },
    })
}

/// Starts the OMP that listens. It has no session, no tools and no folder of the person's.
fn wake(wants: &Talking) -> Result<(Link, mpsc::UnboundedReceiver<Value>), String> {
    let omp = hub::omp().ok_or(MISSING)?;
    let mut off = hub::switched_off(&omp)?;
    off.extend(["native".into(), "ssh-json".into(), "opencode".into()]);
    let files = [("safe.yml", include_str!("safe.yml").to_string()), ("voice.yml", settings(wants, off).to_string())].map(|(name, text)| (hub::package().join(name), text));
    for (file, text) in &files {
        hub::put(file, text.as_bytes()).map_err(|e| format!("{} cannot be written: {e}", file.display()))?;
    }
    let command = |args: &[&str]| {
        let mut command = Command::new(&omp);
        command.args(args).args(files.iter().flat_map(|(file, _)| [OsStr::new("--config"), file.as_os_str()])).current_dir(hub::home()).creation_flags(CREATE_NO_WINDOW);
        // OMP keeps its speech model in a program that all OMPs share. This one gets its own, which ends with it.
        command.env("OMP_DAEMON_DIR", hub::home().join("voice")).env("PI_AUTO_QA", "0").env_remove("PI_TINY_DTYPE");
        if let Some(full) = std::env::var_os("PATH").and_then(|all| std::env::join_paths(std::env::split_paths(&all).filter(|dir| dir.is_absolute())).ok()) {
            command.env("PATH", full);
        }
        command
    };
    // For a model it does not know, OMP would take its own choice and fetch that unasked.
    let said = hub::finish(command(&["models", "--kind", "stt", "--json"]), Duration::from_secs(20)).map_err(|e| format!("OMP did not say which speech models it has: {e}"))?;
    if !said.status.success() {
        return Err(TOO_OLD.into());
    }
    let list: Value = serde_json::from_slice(&said.stdout).unwrap_or_default();
    if !list["models"].as_array().is_some_and(|all| all.iter().any(|m| m["provider"] == "local" && m["id"] == wants.model.as_str())) {
        return Err("This OMP does not have that speech model. Choose another one under Settings, or update OMP.".into());
    }
    let helper = command(&["--mode", "rpc", "--no-session", "--no-tools", "--no-lsp", "--no-skills", "--no-rules", "--no-extensions", "--no-context-files", "--approval-mode", "always-ask"]);
    Link::start(helper, &log(), true).map_err(|e| format!("OMP could not start: {e}"))
}

/// Why the helper ended, as far as it said.
fn last_words(log: &str) -> String {
    if log.contains("No default model") {
        return "OMP needs a model before it starts. Sign in to a provider on the Providers page.".into();
    }
    format!("OMP stopped. Details are in {}.", self::log().display())
}

impl Luma {
    /// The microphone button, and its shortcut.
    pub fn talk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.talk_to(self.current.clone(), window, cx);
    }

    /// The same for the draft of any chat, or for the small box.
    pub fn talk_to(&mut self, chat: String, window: &mut Window, cx: &mut Context<Self>) {
        match self.voice.stage {
            Stage::Off | Stage::Note(_) => self.begin_talking(chat, window, cx),
            Stage::Starting => self.voice.end(),
            Stage::Recording => self.voice.stop(),
            Stage::Asking | Stage::Getting | Stage::Transcribing => {}
        }
        cx.notify();
    }

    fn begin_talking(&mut self, chat: String, window: &mut Window, cx: &mut Context<Self>) {
        let voice = &mut self.voice;
        voice.run += 1;
        (voice.stage, voice.slow, voice.chat) = (Stage::Starting, false, chat);
        voice.words.clear();
        voice.levels.clear();
        let run = voice.run;
        let look = cx.background_spawn(async { hub::omp().map(|_| MODELS.map(|m| present(&cache(), m.0))) });
        cx.spawn_in(window, async move |this, cx| {
            let there = look.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.voice.run != run {
                    return;
                }
                let Some(there) = there else { return this.voice.note(Tone::Bad, MISSING) };
                this.voice.there = there;
                let chosen = MODELS.iter().position(|m| m.0 == this.saved.talking.model);
                // One that is here already, from the person's own use of OMP, needs no question.
                let model = chosen.or_else(|| there.iter().rposition(|here| *here));
                match model.filter(|i| there[*i]) {
                    Some(i) => this.record(i, window, cx),
                    None => (this.voice.stage, this.voice.picked) = (Stage::Asking, model.unwrap_or(1)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Yes to the card.
    fn get_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The first of two quick clicks has closed it.
        if self.voice.stage != Stage::Asking {
            return;
        }
        let i = self.voice.picked;
        if self.voice.box_asks() {
            // The card is here, so what is said next is said here.
            self.voice.chat = self.current.clone();
        }
        self.saved.talking.model = MODELS[i].0.into();
        self.save(window, cx);
        self.voice.stage = if self.voice.there[i] { Stage::Starting } else { Stage::Getting };
        if self.voice.stage == Stage::Getting {
            self.count_arriving(window, cx);
        }
        self.record(i, window, cx);
        cx.notify();
    }

    /// OMP does not say how far a download is, so its folders are measured.
    fn count_arriving(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.voice.got = 0;
        let run = self.voice.run;
        cx.spawn_in(window, async move |this, cx| {
            let before = cx.background_spawn(async { arrived() }).await;
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let now = cx.background_spawn(async { arrived() }).await;
                let on = this.update(cx, |this, cx| {
                    let on = this.voice.run == run && this.voice.stage == Stage::Getting;
                    this.voice.got = now.saturating_sub(before);
                    cx.notify();
                    on
                });
                if !on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Asks the helper for a recording, and starts it first if there is none for this model.
    fn record(&mut self, model: usize, window: &mut Window, cx: &mut Context<Self>) {
        let wants = Talking { model: MODELS[model].0.into(), language: self.saved.talking.language.clone() };
        let run = self.voice.run;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(15)).await;
            let _ = this.update(cx, |this, cx| {
                this.voice.slow |= this.voice.run == run;
                cx.notify();
            });
        })
        .detach();
        if self.voice.helper.as_ref().is_some_and(|helper| helper.wants == wants) {
            return self.start_recording(window, cx);
        }
        if let Some(old) = self.voice.helper.take() {
            old.link.end();
        }
        let started = cx.background_spawn({
            let wants = wants.clone();
            async move { wake(&wants) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let state = this.update_in(cx, |this, window, cx| match started {
                Ok((link, _)) if this.voice.run != run => {
                    link.end();
                    None
                }
                Ok((link, events)) => {
                    let state = link.call(json!({ "type": "get_state" })).1;
                    this.voice.helper = Some(Helper { link, id: run, wants });
                    this.hear_helper(run, events, window, cx);
                    Some(state)
                }
                Err(why) => {
                    if this.voice.run == run {
                        this.voice.note(Tone::Bad, why);
                        cx.notify();
                    }
                    None
                }
            });
            let Ok(Some(state)) = state else { return };
            // Without an answer it has ended, which is heard elsewhere.
            let Ok(state) = state.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                if this.voice.run != run {
                    return;
                }
                match state["data"]["dictationAvailable"].as_bool() {
                    Some(true) => return this.start_recording(window, cx),
                    Some(false) => this.voice.give_up(OFFLINE),
                    None => this.voice.give_up(TOO_OLD),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let voice = &mut self.voice;
        let Some(helper) = &voice.helper else { return };
        voice.capture = format!("talk-{}", voice.run);
        let (capture, answer) = (voice.capture.clone(), helper.link.call(json!({ "type": "dictation_start", "captureId": voice.capture })).1);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            if answer["success"] == true {
                return;
            }
            // Mostly the end of the recording says it too, perhaps with words, and it may come a moment later.
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.voice.capture == capture {
                    this.voice.finish("", Some(answer["error"].as_str().unwrap_or("OMP refused.")));
                    this.rest(window, cx);
                }
            });
        })
        .detach();
    }

    fn hear_helper(&self, id: usize, mut events: mpsc::UnboundedReceiver<Value>, window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let own = |this: &Self| this.voice.helper.as_ref().is_some_and(|helper| helper.id == id);
            while let Some(event) = events.next().await {
                let on = this.update_in(cx, |this, window, cx| {
                    if !own(this) {
                        return false;
                    }
                    if event["type"].as_str().is_some_and(|kind| kind.starts_with("dictation_")) {
                        if this.voice.hear(&event) {
                            this.rest(window, cx);
                        }
                        cx.notify();
                    }
                    true
                });
                if !on.unwrap_or(false) {
                    return;
                }
            }
            let said = cx.background_spawn(async { std::fs::read(log()).unwrap_or_default() }).await;
            let _ = this.update(cx, |this, cx| {
                if own(this) {
                    this.voice.lost(&last_words(&String::from_utf8_lossy(&said)));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The helper waits a while for more, since loading a model takes time. After trouble the next try gets a new one.
    fn rest(&mut self, window: &Window, cx: &mut Context<Self>) {
        cx.notify();
        if matches!(&self.voice.stage, Stage::Note(note) if note.tone != Tone::Fine) {
            if let Some(helper) = self.voice.helper.take() {
                helper.link.end();
            }
            return;
        }
        let run = self.voice.run;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(120)).await;
            let _ = this.update(cx, |this, _| {
                if this.voice.run == run && let Some(helper) = this.voice.helper.take() {
                    helper.link.end();
                }
            });
        })
        .detach();
    }

    /// Runs before every frame.
    pub fn watch_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.page == Page::Chat || self.beside();
        let known = |id: &str| id == BOX || self.chats.iter().any(|c| c.known.id == id) || self.saved.chats.iter().any(|c| c.id == id);
        if self.voice.busy() && !known(&self.voice.chat) {
            self.voice.end();
        } else if !shown {
            self.voice.out_of_sight();
        }
        if self.voice.kept.iter().any(|(id, _)| self.takes_words(id, cx)) {
            cx.defer_in(window, |this, window, cx| this.put_words(window, cx));
        }
    }

    /// Whether words can go into the draft of this chat now. If not, they wait until it is opened.
    fn takes_words(&self, id: &str, cx: &App) -> bool {
        // The letters of a word may still be being chosen in the box.
        if self.current == id { !self.input.read(cx).is_composing() } else { self.chats.iter().any(|c| c.known.id == id) }
    }

    /// Puts words into the drafts they are for: on screen where the cursor is, elsewhere at the end.
    fn put_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (now, later): (Vec<_>, _) = std::mem::take(&mut self.voice.kept).into_iter().partition(|(id, _)| self.takes_words(id, cx));
        self.voice.kept = later;
        for (id, words) in now {
            if self.current == id {
                // Whoever types somewhere else meanwhile goes on there.
                let free = window.focused(cx).is_none() || self.focus.is_focused(window) || self.input.focus_handle(cx).is_focused(window);
                let focus = self.page == Page::Chat && free && !self.covered() && !self.quoting_open();
                self.input.update(cx, |input, cx| {
                    let (text, at) = (input.value(), input.cursor());
                    let (before, after) = text.split_at_checked(at).unwrap_or((&text, ""));
                    input.insert(spaced(before.chars().next_back(), &words, after.chars().next()), window, cx);
                    if focus {
                        input.focus(window, cx);
                    }
                });
            } else if let Some(chat) = self.chat_mut(&id) {
                chat.jot(&words);
                let title = Some(&chat.known.title).filter(|t| !t.is_empty()).map_or("the other chat".into(), |t| format!("“{t}”"));
                self.say(format!("What you said is in the box of {title}."), window, cx);
            }
        }
        cx.notify();
    }

    /// Whether the list over the message box is there, of skills or of recipes.
    pub fn offers(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window) && (self.recipes_offers(cx) || self.skills_offer(cx))
    }

    /// What a key means for talking. True when it was meant for that.
    pub fn voice_key(&mut self, key: &Keystroke, chord: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.voice.still_held(key) {
            return true;
        }
        if self.palette.is_some() || self.dialog_open {
            return false;
        }
        // A list or a card that is open closes first, and the recording goes on.
        if chord == "escape" && self.voice.busy() && !self.quoting_open() && !list_open(window) && !self.offers(window, cx) {
            self.voice.end();
            cx.notify();
            return true;
        }
        if chord.is_empty() || chord != self.talk_key() {
            return false;
        }
        self.voice.hold(key);
        self.perform(Do::Talk, window, cx);
        true
    }

    /// The same for the small box.
    pub fn voice_key_in_box(&mut self, key: &Keystroke, chord: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.voice.still_held(key) {
            return true;
        }
        if chord == "escape" && self.voice.chat == BOX && self.voice.busy() {
            self.voice.end();
            cx.notify();
            return true;
        }
        if chord.is_empty() || chord != self.talk_key() {
            return false;
        }
        self.voice.hold(key);
        self.talk_to(BOX.into(), window, cx);
        true
    }

    fn talk_key(&self) -> &str {
        SHORTCUTS.iter().find(|s| matches!(s.3, Do::Talk)).map_or("", |s| key_of(&self.saved.keys, s))
    }

    pub fn voice_key_up(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(held) = self.voice.held.take_if(|held| held.key == key) {
            self.let_go_of_key(&held, cx);
        }
    }

    /// The window with the talk key lost the keyboard, so nobody will say that the key was let go.
    pub fn voice_left(&mut self, cx: &mut Context<Self>) {
        if let Some(held) = self.voice.held.take() {
            self.let_go_of_key(&held, cx);
        }
    }

    /// After a short press it goes on until the next one.
    fn let_go_of_key(&mut self, held: &Held, cx: &mut Context<Self>) {
        if !held.began || held.since.elapsed() < HOLD {
            return;
        }
        if self.voice.stage == Stage::Starting {
            self.voice.end();
            self.voice.note(Tone::Fine, "The microphone was not open yet. Hold the keys until the bars move, or press them only once.");
        }
        self.voice.stop();
        cx.notify();
    }

    /// The button left of Send.
    pub fn mic(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.talking(&self.current).mic(cx.listener(|this, _, window, cx| this.talk(window, cx)))
    }

    /// What talking is doing, over the box.
    pub fn voice_strip(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let view = cx.weak_entity();
        self.talking(&self.current).strip(move |keep, cx| _ = view.update(cx, |this, cx| this.end_talk(keep, cx)))
    }

    /// Ends the recording, or drops it.
    pub fn end_talk(&mut self, keep: bool, cx: &mut Context<Self>) {
        if keep { self.voice.stop() } else { self.voice.end() }
        cx.notify();
    }

    /// How talking stands, seen from the draft of `here`.
    pub fn talking(&self, here: &str) -> Shown {
        let voice = &self.voice;
        // The words stay with the chat they began in.
        let other = (voice.chat != here && voice.busy()).then(|| if voice.chat == BOX { "the small box".into() } else { self.saved.chats.iter().find(|c| c.id == voice.chat).map_or("another chat".into(), |c| format!("“{}”", c.title)) });
        let ending = (voice.stage == Stage::Transcribing && !voice.words.trim().is_empty()).then_some("Writing down the last words…");
        let place = other.map(|name| format!("For {name}")).or(ending.map(str::to_string));
        Shown { stage: voice.stage.clone(), slow: voice.slow, got: voice.got, words: voice.words.clone(), levels: voice.levels.clone(), key: self.talk_key().into(), place }
    }
}

impl Shown {
    pub fn mic(&self, talk: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Button {
        let key = &self.key;
        let recording = self.stage == Stage::Recording;
        let name = if recording { "Stop talking" } else { "Talk instead of typing" };
        let hint = if key.is_empty() { name.to_string() } else { format!("{name} ({})", shown(key)) };
        let button = Button::new("talk").ghost().small().h(px(24.)).w(px(28.)).tooltip(hint).accessibility_label(name).disabled(matches!(self.stage, Stage::Asking | Stage::Getting | Stage::Transcribing));
        let picture = if recording { div().size(px(10.)).rounded(px(2.)).bg(rgb(BAD)).into_any_element() } else { Icon::empty().path("icons/mic.svg").size(px(15.)).into_any_element() };
        button.child(picture).on_click(talk)
    }

    /// The strip over a draft. `end` is told whether what was said is kept.
    pub fn strip(&self, end: impl Fn(bool, &mut App) + Clone + 'static) -> Option<AnyElement> {
        let voice = self;
        let act = |b: Button, keep: bool| {
            let end = end.clone();
            b.on_click(move |_, _, cx| end(keep, cx))
        };
        let drop = |label: &'static str| act(button("voice-drop", label).ghost(), false);
        let place = voice.place.clone().map(|text| small().truncate().child(text));
        let quiet = |text: String| div().min_w_0().text_color(rgb(SOFT)).child(text);
        let words = |waiting: &str| {
            let text = if voice.words.trim().is_empty() { quiet(waiting.into()) } else { div().min_w_0().child(tail(voice.words.trim(), if Room::now().tight() { 90 } else { 220 })) };
            text.into_any_element()
        };
        let (mark, text, buttons) = match &voice.stage {
            Stage::Off | Stage::Asking => return None,
            Stage::Getting => {
                let so_far = if voice.got >= 1 << 20 { format!(" {} MB so far.", voice.got >> 20) } else { String::new() };
                (dot(SOFT).into_any_element(), quiet(format!("Getting the speech model. This happens once, and you can go on typing.{so_far}")).into_any_element(), vec![drop("Cancel")])
            }
            Stage::Starting => {
                let text = if voice.slow { "Still opening the microphone. OMP may be renewing its speech program." } else { "Opening the microphone…" };
                (dot(SOFT).into_any_element(), quiet(text.into()).into_any_element(), vec![drop("Cancel")])
            }
            Stage::Recording => {
                let stop = act(button("voice-stop", "Stop talking").outline(), true);
                (bars(&voice.levels).into_any_element(), words("Listening…"), vec![drop("Discard"), stop])
            }
            Stage::Transcribing => (dot(LIGHT).into_any_element(), words("Writing down what you said…"), vec![drop("Discard")]),
            Stage::Note(note) => {
                let mut buttons = vec![drop("Close")];
                if note.tone == Tone::Blocked {
                    buttons.push(privacy("voice-privacy"));
                }
                (dot(if note.tone == Tone::Fine { SOFT } else { BAD }).into_any_element(), quiet(note.text.clone()).into_any_element(), buttons)
            }
        };
        let text = col().flex_1().min_w(px(150.)).children(place).child(text);
        let strip = row().id("voice").test_support().flex_wrap().gap_x_3().gap_y_1().px_2().pt_1().pb_2().mb_1().border_b_1().border_color(rgb(LINE)).text_size(px(12.5));
        Some(strip.child(row().flex_1().min_w(px(190.)).gap_3().child(mark).child(text)).child(row().flex_none().gap_1().ml_auto().children(buttons)).into_any_element())
    }
}

impl Luma {
    /// The card that asks before anything is fetched.
    pub fn voice_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.voice.stage != Stage::Asking {
            return None;
        }
        let models = MODELS.iter().enumerate().map(|(i, (id, name, size, about))| {
            let on = i == self.voice.picked;
            let size = if self.voice.there[i] { tag("On this computer") } else { tag(*size) };
            let name = row().gap_2().child(div().font_weight(FontWeight::SEMIBOLD).child(*name)).child(size);
            let mark = div().flex_none().size(px(13.)).rounded_full().border_1().border_color(rgb(if on { LIGHT } else { EDGE })).flex().items_center().justify_center().when(on, |d| d.child(dot(LIGHT)));
            keyed(entry(SharedString::from(format!("speech-{id}")), on))
                .aria_label(*id)
                .child(row().gap_3().px_1().child(mark).child(col().flex_1().min_w_0().child(name).child(small().child(*about))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.voice.picked = i;
                    cx.notify();
                }))
        });
        let here = self.voice.there[self.voice.picked];
        let content = body("speech-models")
            .child(div().text_color(rgb(SOFT)).child("Your speech is turned into text on this computer and not sent to anyone. That needs a speech model, which OMP gets from the internet once."))
            .child(col().gap_1().children(models))
            .child(small().child("The programs that run it are fetched along with it and come on top of its size. You can change the model later under Settings."));
        let go = button("get-speech", if here { "Use it" } else { "Get it" }).primary().on_click(cx.listener(|this, _, window, cx| this.get_model(window, cx)));
        Some(self.modal(500., "Talk instead of typing", "", content, foot().justify_end().child(self.cancel("Not now", cx)).child(go), cx))
    }

    /// Looks how much of each speech model is on the disk.
    pub fn speech_opened(&self, cx: &mut Context<Self>) {
        let look = cx.background_spawn(async { MODELS.map(|m| folder_of(&cache(), m.0).map_or(0, |dir| size(&dir))) });
        cx.spawn(async move |this, cx| {
            let disk = look.await;
            let _ = this.update(cx, |this, cx| {
                this.voice.disk = disk;
                cx.notify();
            });
        })
        .detach();
    }

    fn delete_speech(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let model = MODELS[i].0;
        if self.voice.busy() || matches!(self.voice.stage, Stage::Getting | Stage::Asking) {
            return self.fail("Luma is using a speech model right now. Try again when it is done.".into(), window, cx);
        }
        // It keeps the files of its model open for a while.
        if let Some(helper) = self.voice.helper.take_if(|helper| helper.wants.model == model) {
            helper.link.end();
        }
        let gone = cx.background_spawn(async move { folder_of(&cache(), model).map_or(Ok(()), std::fs::remove_dir_all) });
        cx.spawn_in(window, async move |this, cx| {
            let gone = gone.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match gone {
                    Ok(()) => this.say("Deleted the speech model.", window, cx),
                    Err(why) => this.fail(format!("The speech model could not be deleted: {why}"), window, cx),
                }
                this.speech_opened(cx);
            });
        })
        .detach();
    }

    /// The part of the settings page about talking.
    pub fn voice_part(&self, cx: &mut Context<Self>) -> Div {
        let now = &self.saved.talking;
        let mut at = 0..;
        let models = MODELS.map(|(id, name, size, about)| {
            let i = at.next().unwrap_or_default();
            let disk = self.voice.disk[i];
            let size = if disk > 0 { format!("on this computer, {}", megabytes(disk)) } else { size.to_string() };
            let delete = (disk > 0 && id != now.model).then(|| {
                button(SharedString::from(format!("delete-speech-{name}")), "Delete").danger().on_click(cx.listener(move |this, _, _, cx| {
                    let about = format!("Frees {}. OMP uses it too, and fetches it again if it needs it.", megabytes(this.voice.disk[i]));
                    this.confirm("Delete this speech model?", about, "Delete", move |this, window, cx| this.delete_speech(i, window, cx), cx);
                }))
            });
            let pick = answer(SharedString::from(format!("speech-{name}")), id == now.model, format!("{name}, {size}"), about).on_click(cx.listener(move |this, _, window, cx| {
                this.saved.talking.model = id.into();
                this.save(window, cx);
                cx.notify();
            }));
            row().gap_2().child(div().flex_1().min_w_0().child(pick)).children(delete)
        });
        let chosen = MODELS.iter().position(|m| m.0 == now.model);
        let about = if chosen.is_some_and(|i| self.voice.disk[i] > 0) { "The marked one is used." } else if chosen.is_some() { "Luma asks before it is fetched." } else { "Not chosen yet. Luma takes one that OMP already has, or asks you." };
        let (view, language) = (cx.entity(), now.language.clone());
        let list = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            LANGUAGES.iter().fold(menu.scrollable(true).max_h(px(320.)), |menu, &(code, name)| {
                let view = view.clone();
                menu.item(PopupMenuItem::new(name).checked(code == language).on_click(move |_, window, cx| {
                    view.update(cx, |this, cx| {
                        this.saved.talking.language = code.into();
                        this.save(window, cx);
                        cx.notify();
                    })
                }))
            })
        };
        let spoken = LANGUAGES.iter().find(|l| l.0 == now.language).map_or(now.language.clone(), |l| l.1.into());
        let language = button("speech-language", spoken).outline().dropdown_caret(true).dropdown_menu(list);
        let head = col().px(px(12.)).pt(px(6.)).pb(px(2.)).child(div().font_weight(FontWeight::MEDIUM).child("Speech model")).child(say(about));
        col()
            .child(opening("Talking", "Your speech becomes text on this computer. It is not sent to anyone."))
            .child(col().gap(px(4.)).p(px(8.)).mb(px(14.)).rounded(px(12.)).bg(rgb(RAISED)).child(head).children(models))
            .child(entry_line("Language you speak", "Saying it helps the Small and the Better model with short sentences. Best always finds out by itself.", language).border_t_0())
            .child(entry_line("If the microphone is blocked", "Windows has two switches for it: “Microphone access” and “Let desktop apps access your microphone”. Both must be on.", privacy("speech-privacy")))
    }
}

/// Opens the page of Windows where the person can let programs use the microphone.
fn privacy(id: &'static str) -> Button {
    button(id, "Open Windows' microphone page").outline().on_click(|_, _, cx| cx.open_url("ms-settings:privacy-microphone"))
}

/// How loud it was in the last moments, the newest at the right.
fn bars(levels: &VecDeque<f32>) -> impl IntoElement + use<> {
    let quiet = std::iter::repeat_n(0., BARS - levels.len().min(BARS));
    let bar = |level: f32| div().w(px(2.)).h(px(3. + 17. * level.sqrt())).rounded_full().bg(rgb(if level > 0.02 { LIGHT } else { DIM }));
    row().id("voice-level").test_support().aria_label("How loud you are").flex_none().h(px(20.)).gap(px(2.)).children(quiet.chain(levels.iter().copied()).map(bar))
}

/// The end of a long text, from a whole word on.
fn tail(text: &str, most: usize) -> String {
    let over = text.chars().count().saturating_sub(most);
    let Some((at, _)) = text.char_indices().nth(over).filter(|_| over > 0) else { return text.into() };
    let rest = &text[at..];
    format!("… {}", rest.split_once(' ').map_or(rest, |(_, words)| words))
}

#[cfg(test)]
mod tests {
    use super::{BOX, MODELS, folder_of, Note, Stage, Talking, Tone, Voice, in_plain_words, present, settings, spaced, tail};
    use serde_json::json;
    use std::path::Path;

    fn voice(stage: Stage) -> Voice {
        Voice {
            stage,
            run: 1,
            helper: None,
            capture: "talk-1".into(),
            chat: "a".into(),
            words: String::new(),
            levels: Default::default(),
            slow: false,
            got: 0,
            there: [false; 3],
            disk: [0; 3],
            picked: 1,
            kept: vec![],
            held: None,
            _active: gpui_kit::Subscription::new(|| {}),
        }
    }

    fn tone(voice: &Voice) -> Option<Tone> {
        match &voice.stage {
            Stage::Note(note) => Some(note.tone),
            _ => None,
        }
    }

    #[test]
    fn words_are_kept_for_the_chat_they_began_in() {
        let mut v = voice(Stage::Starting);
        v.hear(&json!({ "type": "dictation_state", "captureId": "talk-1", "state": "starting" }));
        assert_eq!(v.stage, Stage::Starting);
        v.hear(&json!({ "type": "dictation_state", "captureId": "talk-1", "state": "recording" }));
        assert_eq!(v.stage, Stage::Recording);
        for i in 0..100 {
            v.hear(&json!({ "type": "dictation_levels", "captureId": "talk-1", "level": i }));
        }
        assert_eq!((v.levels.len(), v.levels.back()), (super::BARS, Some(&1.)));
        v.hear(&json!({ "type": "dictation_transcript", "captureId": "talk-1", "text": "hello" }));
        v.hear(&json!({ "type": "dictation_transcript", "captureId": "talk-1", "text": "hello you" }));
        assert_eq!(v.words, "hello you");
        assert!(v.hear(&json!({ "type": "dictation_end", "captureId": "talk-1", "text": " Hello you. " })));
        assert_eq!((v.stage, v.kept), (Stage::Off, vec![("a".to_string(), "Hello you.".to_string())]));
    }

    #[test]
    fn the_small_box_listens_without_the_window() {
        let boxed = |stage| Voice { chat: BOX.into(), ..voice(stage) };
        let mut v = boxed(Stage::Recording);
        v.out_of_sight();
        assert_eq!(v.stage, Stage::Recording);
        v.hear(&json!({ "type": "dictation_end", "captureId": "talk-1", "text": "Hello." }));
        assert_eq!((v.for_box(), v.for_box()), (vec!["Hello.".to_string()], vec![]));
        // Put away, it does not listen on, and asks nothing either.
        let mut v = boxed(Stage::Starting);
        v.box_gone(false);
        assert_eq!(v.stage, Stage::Off);
        let mut v = boxed(Stage::Asking);
        v.box_gone(true);
        assert!(v.box_asks());
        v.box_gone(false);
        assert_eq!(v.stage, Stage::Off);
        // What the window listens to is not its business.
        let mut v = voice(Stage::Recording);
        v.box_gone(false);
        assert_eq!(v.stage, Stage::Recording);
    }

    #[test]
    fn an_old_recording_changes_nothing() {
        let mut v = voice(Stage::Recording);
        assert!(!v.hear(&json!({ "type": "dictation_end", "captureId": "talk-0", "text": "old" })));
        v.end();
        assert!(!v.hear(&json!({ "type": "dictation_end", "captureId": "talk-1", "text": "thrown away" })));
        assert!(v.stage == Stage::Off && v.kept.is_empty());
    }

    #[test]
    fn a_download_ends_without_listening() {
        let mut v = voice(Stage::Getting);
        v.hear(&json!({ "type": "dictation_state", "captureId": "talk-1", "state": "recording" }));
        assert_eq!(v.stage, Stage::Getting);
        v.hear(&json!({ "type": "dictation_end", "captureId": "talk-1", "text": "someone in the room" }));
        assert!(tone(&v) == Some(Tone::Fine) && v.kept.is_empty());
    }

    #[test]
    fn trouble_does_not_cost_what_was_said() {
        let mut v = voice(Stage::Recording);
        v.hear(&json!({ "type": "dictation_end", "captureId": "talk-1", "text": "Half of it", "error": "endpoint recovery failed after 5 attempts" }));
        assert!(tone(&v) == Some(Tone::Bad) && v.kept.len() == 1);
        let mut v = voice(Stage::Recording);
        v.words = "Half of it".into();
        v.lost("OMP stopped.");
        assert!(tone(&v) == Some(Tone::Bad) && v.kept.len() == 1);
        // Between two recordings nobody has to hear of it.
        let mut v = voice(Stage::Off);
        v.lost("OMP stopped.");
        assert_eq!(v.stage, Stage::Off);
    }

    #[test]
    fn failures_are_told_in_plain_words() {
        let told = |error: &str| in_plain_words(error);
        assert_eq!(told("Failed to open the default microphone: IAudioClient failed (HRESULT 0x80070005)").tone, Tone::Blocked);
        for (error, word) in [
            ("Failed to open the default microphone: GetDefaultAudioEndpoint failed (HRESULT 0x80070490)", "No microphone"),
            ("Initialize failed (HRESULT 0x8889000A)", "Another program"),
            ("WASAPI capture endpoint recovery failed after 5 attempts", "unplugged"),
            ("Failed to download speech model (a/b): fetch failed. Check your network connection.", "internet"),
            ("Unable to install or load @huggingface/transformers@4: x", "internet"),
            ("Failed to download speech model (a/b): ENOSPC: no space left on device", "disk is full"),
            ("No dictation model matches the active session provider in offline mode.", "offline"),
            ("Unknown command: dictation_start", "too old"),
            ("Something else\nwith more", "Talking did not work: Something else"),
        ] {
            let Note { tone, text } = told(error);
            assert!(tone == Tone::Bad && text.contains(word), "{error}: {text}");
        }
    }

    #[test]
    fn spaces_go_where_words_would_touch() {
        assert_eq!(spaced(None, "Hello", None), "Hello");
        assert_eq!(spaced(Some('e'), "Hello", Some('w')), " Hello ");
        assert_eq!(spaced(Some(' '), "Hello", Some('.')), "Hello");
        assert_eq!(spaced(Some('('), "Hello", Some(')')), "Hello");
        assert_eq!(spaced(Some('.'), "Hello", Some('\n')), " Hello");
    }

    #[test]
    fn a_long_text_shows_its_end() {
        assert_eq!(tail("one two", 20), "one two");
        assert_eq!(tail("one two three", 8), "… three");
        assert_eq!(tail("ääää öööö üü", 5), "… üü");
    }

    #[test]
    fn only_a_models_own_folder_can_go() {
        let models = Path::new("cache").join("tiny-models");
        for (model, ..) in MODELS {
            let dir = folder_of(Path::new("cache"), model).unwrap();
            assert!(dir.strip_prefix(&models).is_ok_and(|rest| rest.components().count() == 2), "{model}");
        }
        assert_eq!(["", "..", "whisper-large", "onnx-community", "../stt-runtime"].map(|word| folder_of(Path::new("cache"), word)), [const { None }; 5]);
    }

    #[test]
    fn nothing_is_fetched_unasked() {
        let cache = std::env::temp_dir().join(format!("luma-voice-{}", std::process::id()));
        let put = |file: &str| {
            let file = cache.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        };
        let all = |cache: &Path| MODELS.map(|m| present(cache, m.0));
        assert_eq!(all(&cache), [false; 3]);
        for file in ["config.json", "onnx/encoder_model.onnx", "onnx/decoder_model_merged_quantized.onnx"] {
            put(&format!("tiny-models/onnx-community/whisper-base/{file}"));
        }
        for part in ["encoder-model", "decoder", "joiner"] {
            put(&format!("tiny-models/FluidVoice-Labs/fluid-speech-pro-onnx/{part}.int8.onnx"));
            put(&format!("tiny-models/FluidVoice-Labs/fluid-speech-pro-onnx/{part}.int8.onnx.data"));
        }
        put("tiny-models/FluidVoice-Labs/fluid-speech-pro-onnx/vocab.txt");
        put("tiny-models/istupakov/silero-vad-onnx/silero_vad.onnx");
        assert_eq!(all(&cache), [false; 3], "the programs that run them are missing");
        put("stt-runtime/sherpa-9.9.9/node_modules/sherpa-onnx-node/package.json");
        assert_eq!(all(&cache), [false; 3]);
        put("stt-runtime/sherpa-9.9.9/node_modules/sherpa-onnx-win-x64/package.json");
        assert_eq!(all(&cache), [false, false, true]);
        put("stt-runtime/transformers-9.9.9/node_modules/@huggingface/transformers/package.json");
        put("stt-runtime/transformers-9.9.9/node_modules/onnxruntime-node/package.json");
        assert_eq!(all(&cache), [false, false, true], "one half of it has another precision");
        put("tiny-models/onnx-community/whisper-base/onnx/encoder_model_quantized.onnx");
        assert_eq!(all(&cache), [true, false, true]);
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn the_models_here_stay_on_whatever_the_person_switched_off() {
        let set = settings(&Talking { model: "whisper-small".into(), language: "de".into() }, vec!["ollama".into(), "local".into()]);
        assert_eq!(set["disabledProviders"], json!(["ollama"]));
        assert_eq!([&set["stt"]["language"], &set["stt"]["submitTrigger"], &set["modelRoles"]["dictation"]], ["de", "never", "local/whisper-small"]);
    }
}
