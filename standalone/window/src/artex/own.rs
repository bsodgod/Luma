//! Artex on this PC. It lives in a small Linux of its own that Luma makes and takes away again. That Linux does not see the
//! drives of Windows and cannot start its programs. It runs only while Luma does.

use super::site::{Site, Told, Why};
use crate::link::Job;
use crate::phone::gate::{hash, hex};
use crate::update::of_windows;
use crate::{apikeys, hub, omp};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const ADDRESS: &str = "http://127.0.0.1:8787";
/// The name that Artex gives its one person.
pub const PERSON: &str = "artex";
const ROOT: &str = "https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/x86_64/alpine-minirootfs-3.25.1-x86_64.tar.gz";
const ROOT_SUM: &str = "b1382140c8e6c1b83d2aa7a1e2f1ea96d049110e9e75f79ea64af63ec0fa5a53";
/// Artex 0.7.3. Everything is named by its checksum, so nobody can give out another one under the same name.
const PARTS: [(&str, &str); 6] = [
    ("COMMIT", "13afe834033e8f46014b60936cf97fd27581476d"),
    ("COMPOSE", "88480684b51f43a7f8ddd7c32241537d4c48abcc7e64f1779cfd68e01072b9d1"),
    ("MAIN", "a9a5ea8c11bc9c6aa82304a7c73915e1f1a1a0934ac78d1eae748e8ac181351a"),
    ("RUNNER", "58af024ea41e2f16ad094bd5abd747d8e3c2a71b8de1cb9083b4bf957b3220d6"),
    ("WORKER", "539e1618d3013fa49a4135ea5a70151ea187363def6b8d8958adcd2c368ecdb8"),
    ("PROXY", "fa55a839cb76a41e389c760224f28a7256f9e5fec97a50250c538c76c2f80e53"),
];
const SETUP: &str = include_str!("setup.sh");
/// Waits for Docker. Artex is allowed to ask the door for models, which it refuses for other addresses at home.
const WAIT: &str = "cd /artex\ni=0\nuntil docker info >/dev/null 2>&1; do i=$((i+1)); [ $i -lt 40 ] || { echo 'Docker did not start.' >&2; exit 1; }; sleep 1; done\ngrep -q ARTEX_LLM_PRIVATE_ENDPOINTS .env || echo ARTEX_LLM_PRIVATE_ENDPOINTS=172.17.0.1:8790 >> .env\ncommand -v python3 >/dev/null || apk add --no-cache -q python3\n";
/// Loads what is missing and starts Artex.
const START: &str = "cd /artex\n. ./.env\n[ -f loaded ] || { docker compose pull -q && docker pull -q \"$ARTEX_WORKER_IMAGE\" && docker pull -q \"$ARTEX_EGRESS_PROXY_IMAGE\" && touch loaded; }\ndocker compose up -d --quiet-pull\n";

/// What is being done, for the page.
pub type Step = Arc<Mutex<&'static str>>;

fn step(now: &Step, text: &'static str) {
    *now.lock().unwrap_or_else(|e| e.into_inner()) = text;
}

/// What stops a setup.
#[derive(Debug, PartialEq)]
pub enum Stop {
    /// Windows has no Linux yet, or not all of it.
    Linux,
    Said(String),
}

impl From<String> for Stop {
    fn from(text: String) -> Self {
        Stop::Said(text)
    }
}

/// The name of its Linux. Another home of Luma's has another one, for its folder is there.
fn name() -> &'static str {
    static NAME: LazyLock<String> = LazyLock::new(|| {
        let sum = hash(hub::home().to_string_lossy().to_lowercase().as_bytes()).map(|sum| hex(&sum)).unwrap_or_default();
        format!("luma-artex-{}", sum.get(..8).unwrap_or("own"))
    });
    &NAME
}

fn place() -> PathBuf {
    hub::home().join("artex")
}

fn wsl(args: &[&str]) -> Command {
    let mut command = of_windows("wsl.exe");
    command.args(args).env("WSL_UTF8", "1");
    command
}

/// The last thing a program said, for the person.
fn last(said: &Output) -> String {
    let text = [&said.stderr, &said.stdout].map(|t| String::from_utf8_lossy(t).replace('\0', ""));
    text.iter().flat_map(|t| t.lines().rev()).map(str::trim).find(|l| !l.is_empty()).unwrap_or("It gave no reason.").chars().take(400).collect()
}

/// Windows lacks what a Linux needs to run. These names are the same in every language.
fn lacks(said: &str) -> bool {
    ["HCS_E_HYPERV_NOT_INSTALLED", "0x80370102", "HCS_E_SERVICE_NOT_AVAILABLE", "WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED", "WSL_E_VIRTUAL_MACHINE_PLATFORM_REQUIRED"].iter().any(|sign| said.contains(sign))
}

/// Runs a script inside. What it needs to know stands at its head.
fn inside(script: &str, most: Duration) -> Result<Output, String> {
    let said = hub::finish_fed(wsl(&["-d", name(), "-u", "root", "--", "sh", "-s"]), script.as_bytes(), most).map_err(|e| format!("Artex's Linux did not answer: {e}"))?;
    if said.status.success() { Ok(said) } else { Err(last(&said)) }
}

/// Whether it was set up on this PC.
pub fn there() -> bool {
    place().join("ready").is_file()
}

/// Adds the Linux part of Windows. Windows asks the person for more rights once, and the PC has to start anew after it.
pub fn add_linux(now: &Step) -> Result<(), String> {
    step(now, "Adding Windows' Linux part. Windows asks you for your OK…");
    let windows = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    let program = PathBuf::from(windows).join(r"System32\wsl.exe");
    match crate::computer::seat::raise(&program, "--install --no-distribution")? {
        // The second one means that it is done and waits for the restart.
        0 | 3010 => Ok(()),
        code => Err(format!("Windows could not add its Linux part (error {code}).")),
    }
}

/// When this PC started, in seconds since 1970, give or take a few.
pub fn started() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    // SAFETY: a plain call.
    now.as_secs().saturating_sub(unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } / 1000)
}

/// Makes the Linux and puts Artex's parts into it. What a broken try left is made anew.
pub fn set_up(now: &Step) -> Result<(), Stop> {
    step(now, "Looking for Windows' Linux part…");
    let most = Duration::from_secs(60);
    if !hub::finish(wsl(&["--version"]), most).is_ok_and(|said| said.status.success()) {
        return Err(Stop::Linux);
    }
    let shut = |e: std::io::Error| format!("Luma cannot write into {}: {e}", place().display());
    remove()?;
    std::fs::create_dir_all(place()).map_err(shut)?;
    step(now, "Loading a small Linux…");
    let packed = place().join("linux.tar.gz");
    let mut curl = of_windows("curl.exe");
    curl.args(["-q", "-sS", "--fail", "--proto", "=https", "--connect-timeout", "20", "--max-time", "300", "--max-filesize", "20000000", "-o"]).arg(&packed).arg(ROOT);
    let said = hub::finish_tied(curl, Duration::from_secs(320)).map_err(|e| e.to_string())?;
    if !said.status.success() {
        return Err(Stop::Said(format!("The small Linux could not be loaded: {}", last(&said))));
    }
    if std::fs::read(&packed).ok().and_then(|data| hash(&data)).is_none_or(|sum| hex(&sum) != ROOT_SUM) {
        return Err(Stop::Said("What was loaded is not the Linux that Luma knows, so it was not used.".into()));
    }
    let (folder, file) = (place().join("linux"), packed.to_string_lossy().into_owned());
    let said = hub::finish(wsl(&["--import", name(), &folder.to_string_lossy(), &file, "--version", "2"]), Duration::from_secs(300)).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&packed);
    if !said.status.success() {
        let all = format!("{}{}", String::from_utf8_lossy(&said.stdout), String::from_utf8_lossy(&said.stderr));
        return Err(if lacks(&all) { Stop::Linux } else { Stop::Said(format!("The small Linux could not be made: {}", last(&said))) });
    }
    step(now, "Adding Docker to it…");
    let known: String = PARTS.iter().map(|(name, value)| format!("{name}={value}\n")).collect();
    inside(&format!("{known}{}", SETUP.replace('\r', "")), Duration::from_secs(600))?;
    // Only after this it no longer sees the drives of Windows.
    let _ = hub::finish(wsl(&["--terminate", name()]), most);
    let blind = inside("! grep -qE ' (9p|drvfs) .*(C:|c:)' /proc/mounts && [ -z \"$(ls -A /mnt/c 2>/dev/null)\" ]\n", most);
    blind.map_err(|_| "The small Linux still sees your drives, so Luma does not use it.".to_string())?;
    Ok(())
}

/// Artex while it runs. Its Linux ends when this does.
pub struct Own {
    child: Child,
    _tied: Job,
}

impl Own {
    fn hold() -> Result<Self, String> {
        let wrong = |e: std::io::Error| format!("Artex's Linux did not start: {e}");
        let child = wsl(&["-d", name(), "-u", "root", "--", "sh", "-c", "rm -f /var/run/docker.pid; exec dockerd --bip 172.17.0.1/16 >/var/log/dockerd.log 2>&1"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(wrong)?;
        let _tied = Job::around(&child).map_err(wrong)?;
        Ok(Self { child, _tied })
    }

    pub fn runs(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

/// Where Artex finds the models of the person's plans. It is an address within its Linux.
pub const DOOR: &str = "http://172.17.0.1:8790/v1";

/// What lets Artex use the person's plans: which ones, and the word that only Artex knows.
#[derive(Clone)]
pub struct Share {
    pub plans: Vec<String>,
    /// Those that have an API key beside them, which stays unused.
    pub keys: Vec<String>,
    pub word: String,
    /// The models that refused. They get nothing until the person allows them again.
    pub refused: Vec<String>,
}

/// What the models of the plans gave Artex.
#[derive(Default)]
pub struct Heard {
    /// The last answer had nothing in it.
    pub empty: bool,
    /// The models that refused since Luma last looked. `plans.mjs` gives them nothing more.
    pub off: Vec<String>,
    /// What they refused, until the history has it.
    pub refused: Vec<Value>,
}

impl Heard {
    /// Takes a line of `plans.mjs`.
    fn take(&mut self, line: &str) {
        self.empty = match line.split_once(' ').unwrap_or((line, "")) {
            ("said", _) => false,
            ("empty", _) => true,
            ("refused", what) => {
                if let Ok(what) = serde_json::from_str::<Value>(what) {
                    self.off.extend(what["model"].as_str().map(String::from));
                    self.refused.push(what);
                }
                false
            }
            _ => return,
        };
    }
}

/// An OMP that answers Artex with the models of the plans, see `plans.mjs`. It ends when this does.
pub struct Plans {
    child: Child,
    heard: Arc<Mutex<Heard>>,
    _tied: Job,
}

impl Plans {
    pub fn start(share: &Share) -> Result<Self, String> {
        let omp = hub::omp().ok_or("OMP is missing. Install it, then try again.")?;
        let (place, package) = (hub::home().join("empty"), hub::package());
        // Without the wall a plan that fails could go over to an API key.
        apikeys::ready(&omp)?;
        let files = std::fs::create_dir_all(&place).and_then(|()| omp::add_ons(&package)).and_then(|()| hub::put(&package.join("refusals.mjs"), include_bytes!("../refusals.mjs"))).and_then(|()| hub::put(&package.join("plans.mjs"), include_bytes!("plans.mjs")));
        files.map_err(|e| format!("The files for your plans cannot be written: {e}"))?;
        inside(&format!("cat > /artex/door.py <<'LUMA_DOOR'\n{}\nLUMA_DOOR\n", include_str!("door.py").replace('\r', "")), Duration::from_secs(30))?;
        let door = wsl(&["-d", name(), "-u", "root", "--", "python3", "-I", "-u", "/artex/door.py", "172.17.0.1", "8790"]);
        let door: Vec<String> = std::iter::once(door.get_program()).chain(door.get_args()).map(|part| part.to_string_lossy().into_owned()).collect();
        let mut command = Command::new(omp);
        command.args(["--mode", "rpc", "--no-session", "--tools", "read", "--only-mcp", "none", "--no-skills", "--no-rules", "--no-context-files", "--no-lsp", "--no-extensions"]);
        for script in ["wall.mjs", "refused.mjs", "plans.mjs"] {
            command.arg("--extension").arg(package.join(script));
        }
        command.env("LUMA_PLANS", share.plans.join(" ")).env("LUMA_NO_KEYS", share.keys.join(" ")).env("LUMA_DOOR", json!(door).to_string()).env("LUMA_DOOR_WORD", &share.word).env("LUMA_REFUSED", json!(share.refused).to_string()).env("PI_AUTO_QA", "0");
        command.current_dir(place).creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        let wrong = |e: std::io::Error| format!("OMP did not start: {e}");
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(wrong)?;
        let _tied = Job::around(&child).map_err(wrong)?;
        let (tell, ready) = std::sync::mpsc::channel();
        let said = child.stderr.take().unwrap();
        let heard = Arc::new(Mutex::new(Heard::default()));
        let hears = heard.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(said).lines().map_while(Result::ok) {
                match line.trim().strip_prefix("luma-plans ") {
                    Some("ready") => drop(tell.send(())),
                    Some(line) => hears.lock().unwrap_or_else(|e| e.into_inner()).take(line),
                    None => {}
                }
            }
        });
        ready.recv_timeout(Duration::from_secs(60)).map_err(|_| "Your plans could not be connected to Artex. Luma tries again by itself.".to_string())?;
        Ok(Self { child, heard, _tied })
    }

    pub fn heard(&self) -> std::sync::MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn runs(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

/// Starts it and waits until it answers. The first time, this loads about 2.3 GB. The plans come before Artex, for a test
/// that goes on needs its model at once.
pub fn start(now: &Step, share: Option<&Share>) -> Result<(Own, Option<Result<Plans, String>>), String> {
    // It may still run from before, if Luma was opened again at once or had ended in the middle.
    if there() {
        let _ = hub::finish(wsl(&["--terminate", name()]), Duration::from_secs(30));
    }
    let from = Instant::now();
    while answers() && from.elapsed() < Duration::from_secs(6) {
        std::thread::sleep(Duration::from_millis(500));
    }
    if answers() {
        return Err("Another program already answers at port 8787 of this PC. Close it first.".into());
    }
    step(now, if there() { "Starting Artex…" } else { "Loading Artex, about 2.3 GB. This takes a few minutes…" });
    let own = Own::hold()?;
    inside(WAIT, Duration::from_secs(300)).map_err(|e| format!("Artex did not start: {e}"))?;
    let plans = share.map(Plans::start);
    inside(START, Duration::from_secs(5400)).map_err(|e| format!("Artex did not start: {e}"))?;
    step(now, "Waiting for Artex…");
    let from = Instant::now();
    while !answers() {
        if from.elapsed() > Duration::from_secs(150) {
            let said = inside("cd /artex && docker compose logs --no-color --no-log-prefix --tail 3 artex 2>&1 | cut -c1-300\n", Duration::from_secs(30));
            return Err(format!("Artex started but does not answer. It says last: {}", said.map(|s| last(&s)).unwrap_or_else(|e| e)));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok((own, plans))
}

fn answers() -> bool {
    let said = Site { address: ADDRESS.into(), token: String::new() }.ask("GET", "/api/health", None);
    said.is_ok_and(|v| v["ok"] == true)
}

/// Gives a fresh Artex the password that Luma made for it.
pub fn claim(password: &str) -> Told<Site> {
    let logs = inside("cd /artex && docker compose logs --no-color --no-log-prefix artex 2>&1 | grep 'Setup token for the' | tail -n 1\n", Duration::from_secs(60)).map_err(Why::Said)?;
    let logs = String::from_utf8_lossy(&logs.stdout);
    let token = logs.split_whitespace().last().filter(|t| t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(|| Why::Said("Artex did not say how to sign in for the first time.".into()))?;
    let site = Site { address: ADDRESS.into(), token: String::new() };
    let said = site.ask("POST", "/api/auth/init", Some(&json!({ "password": password, "setup_token": token })))?;
    let token = said["token"].as_str().filter(|t| !t.is_empty()).ok_or_else(|| Why::Said("Artex did not take the password that Luma made.".into()))?.to_string();
    std::fs::write(place().join("ready"), "").map_err(|e| Why::Said(e.to_string()))?;
    Ok(Site { token, ..site })
}

/// Ends it. Its database gets the time to write everything down.
pub fn stop(own: Option<Own>, now: &Step) {
    step(now, "Stopping Artex…");
    if own.is_some() {
        let _ = inside("cd /artex && docker compose stop -t 15\n", Duration::from_secs(60));
    }
    drop(own);
    let _ = hub::finish(wsl(&["--terminate", name()]), Duration::from_secs(30));
}

/// Ends it without waiting for that.
pub fn let_go() {
    let _ = wsl(&["--terminate", name()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// Takes its Linux away, with all tests and findings in it.
pub fn remove() -> Result<(), String> {
    let _ = std::fs::remove_file(place().join("ready"));
    let known = hub::finish(wsl(&["-l", "-q"]), Duration::from_secs(30)).is_ok_and(|said| String::from_utf8_lossy(&said.stdout).lines().any(|l| l.trim() == name()));
    if known {
        let said = hub::finish(wsl(&["--unregister", name()]), Duration::from_secs(120)).map_err(|e| e.to_string())?;
        if !said.status.success() {
            return Err(format!("Artex's Linux could not be removed: {}", last(&said)));
        }
    }
    match std::fs::remove_dir_all(place()) {
        Err(e) if place().exists() => Err(format!("{} could not be removed: {e}", place().display())),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::Heard;

    #[test]
    fn what_a_model_refused_waits_for_the_history() {
        let mut heard = Heard::default();
        let mut after = |line: &str| {
            heard.take(line);
            (heard.empty, heard.off.len(), heard.refused.len())
        };
        assert_eq!(after(r#"refused {"model":"a/b","reply":"I can't help with that."}"#), (false, 1, 1));
        assert_eq!(after("something new"), (false, 1, 1));
        assert_eq!(after("empty"), (true, 1, 1));
        assert_eq!(after("said"), (false, 1, 1));
        assert_eq!(heard.refused[0]["model"], "a/b");
        assert_eq!(heard.off, ["a/b"]);
    }
}
