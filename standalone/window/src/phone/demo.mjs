// The phone's page with a made-up PC behind it, to look at in a browser: node src/phone/demo.mjs [port]
// The files are read anew each time the page is loaded.
import { randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";

const file = name => readFileSync(new URL(name, import.meta.url)), door = () => String(file("door.rs"));
const parts = kind => [...door().matchAll(new RegExp(`^    include_str!\\("(page/[\\w-]+\\.${kind})"\\)`, "gm"))].map(([, name]) => file(name)).join("\n");
const CLAUDE = "#e0805a", GPT = "#4cc2a0", GEMINI = "#6f9bf5", GROK = "#c9ced6";

const ask = { key: "k-allow", allow: true, text: "npm test -- --watch=false", options: ["Allow", "Deny"], fills: false, skip: "", parts: [], fields: [], says: "I want to run the tests once more.", about: ["Runs in the folder harbor."] };
const form = { key: "k-form", allow: false, text: "", options: [], fills: true, skip: "Stop instead", says: "", about: [], parts: [{ text: "Two ways fit here." }, { field: 0 }, { field: 1 }], fields: [
  { kind: "choice", label: "Where do the pictures go?", many: false, other: true, options: [{ label: "Beside the notes", on: true }, { label: "Into one folder", on: false }] }, { kind: "text", label: "Anything else?", value: "", hint: "", long: true }] };
const chat = (id, title, folder, model, color, more) => ({ id, title, folder, folder_id: folder, model, color, pinned: false, swarm: false, state: "", doing: "", steps: "", ...more });
const chats = [
  chat("login", "Fix the login on slow networks", "harbor", "claude-haiku-4-5", CLAUDE, { state: "asks" }),
  chat("parser", "Rewrite the parser without recursion", "reef", "gpt-5.6-luna", GPT, { state: "works", doing: "Editing src/lexer.rs", steps: "4 of 7" }),
  chat("tide", "Tide tables: read the old format", "harbor", "gemini-3-flash", GEMINI, { state: "works", doing: "Reading tables/1998.csv" }),
  chat("release", "Notes for the next release", "reef", "claude-haiku-4-5", CLAUDE, { pinned: true, state: "done" }),
  chat("map", "Draw the harbour map faster", "harbor", "gpt-5.6-luna", GPT, { new: true, state: "done" }),
  chat("old", "Why does the build need so long?", "reef", "grok-5-fast", GROK, { state: "failed" }),
  ...["Move the settings into one file", "A list of all ports with their depth", "Weather from two services at once", "Names for the new screens", "Clean up the test data", "Which crates can go?", "Ship log: search by date", "Errors with umlauts in file names"].map((t, i) => chat("c" + i, t, i % 2 ? "harbor" : "reef", ["claude-haiku-4-5", "gpt-5.6-luna", "gemini-3-flash"][i % 3], [CLAUDE, GPT, GEMINI][i % 3], {})),
  chat("aside", "Move to the new server", "harbor", "claude-haiku-4-5", CLAUDE, { state: "aside", until: "Back tomorrow at 9:00" }),
];
const modes = [["read", "Read only", "It can look, but change nothing"], ["ask", "Ask first", "It asks before it changes or runs something"], ["work", "Work freely", "It works in this folder without asking"]].map(([id, name, about]) => ({ id, name, about }));
const efforts = [["auto", "Auto", "The model decides"], ["low", "Low", "Quick"], ["medium", "Medium", "In between"], ["high", "High", "Thorough"]].map(([id, name, about]) => ({ id, name, about }));
const fast = { on: false, asks: false, about: "It answers faster, and uses more of your plan." };
const list = () => ({ chats, older: [{ folder_id: "reef", folder: "reef", n: 42 }], teams: 1, asks: 1, rings: [], wrong: "", loaded: true, version: "0.2.1", resume: null,
  start: { folders: [{ id: "harbor", name: "harbor" }, { id: "reef", name: "reef" }], folder: "harbor", model: "claude/claude-haiku-4-5", name: "claude-haiku-4-5", paid: false, color: CLAUDE, effort: "auto", efforts, fast, mode: "ask", modes, why: "" },
  limits: [["Claude 5 Hour", "5 Hour", 62, "in 2 h 10 min", CLAUDE], ["Claude 7 Day", "7 Day", 31, "in 4 days", CLAUDE], ["Claude 7 Day (Fable)", "7 Day", 12, "in 4 days", CLAUDE, ["Claude 7 Day", "Fable"]], ["ChatGPT", "5 hours", 18, "in 3 h", GPT], ["Gemini", "1 day", 91, "in 7 h", GEMINI]].map(([label, window, used, resets, color, of]) => ({ label, window, used, resets, color, of, whole: !of })) });
const models = [["Claude", CLAUDE, ["claude-haiku-4-5", "claude-sonnet-5-6", "claude-opus-5-6"]], ["ChatGPT", GPT, ["gpt-5.6-luna", "gpt-5.6-sol"]], ["Gemini", GEMINI, ["gemini-3-flash", "gemini-3-pro"]], ["Grok", GROK, ["grok-5-fast"]]]
  .map(([name, color, all]) => ({ name, paid: false, first: `${name.toLowerCase()}/${all[0]}`, models: all.map(m => ({ id: `${name.toLowerCase()}/${m}`, name: m, title: m, color, sees: true, fast })) }));

const REPLY = "The login waits for **two** answers and gives up after 3 seconds. On a slow line the second one comes later, so it fails although the password was right.\n\nWhat I changed:\n\n- One time limit for both, 15 seconds\n- The button shows that it is still at work\n- A second press does nothing meanwhile\n\n```rust\nlet answer = timeout(Duration::from_secs(15), both).await?;\nif answer.is_err() { return Err(Login::Slow); }\n```\n\n| Line | Before | Now |\n| --- | --- | --- |\n| 4G | 1.1 s | 1.1 s |\n| Edge | fails | 9.4 s |\n";
const said = (model, color, more) => ({ me: "", pictures: 0, model, color, reply: "", steps: "", did: 0, files: null, ran: null, knew: 0, crew: [], skills: "", used: "", notes: [], ask: null, rest: 0, error: "", why: "", end: "", live: false, ...more });
const files = { n: 3, plus: 48, minus: 17, key: "f", can_undo: true, back: 0 };
const head = c => ({ id: c.id, title: c.title, folder: c.folder, pinned: c.pinned, swarm: "", who: "", model: "x/" + c.model, name: c.model, paid: false, color: c.color, effort: "medium", efforts, fast, mode: "ask", mode_name: "Ask first", modes, plans: false, plan: null,
  running: ["works", "asks"].includes(c.state), loading: false, shortening: false, clearing: false, by_use: false, cost: "", why: "", notice: "", full: 38, given: [], waiting: [], paused: false, aside: null, side: true, left: 0, ways: null,
  todo: c.state === "works" ? { line: "4 of 7: Write the new lexer", about: "The model keeps this list.", can: ["Pause", "Delete"], all: ["Read the old one", "List its odd cases", "Write tests for them", "Write the new lexer", "Join both", "Measure", "Clean up"].map((text, i) => ({ text, step: i < 3 ? "done" : i === 3 ? "now" : "open" })) } : null });
const talk = c => [
  said(c.model, c.color, { me: "The login fails on slow networks, although the password is right. Find out why and mend it.", reply: REPLY, steps: "Read 6 files, ran 2 commands", did: 8, files, used: "12k in, 1.8k out" }),
  said(c.model, c.color, { me: "Good. Does anything else use that time limit?", reply: "Yes, two places: the weather and the ship log. Both have only one answer to wait for, so 3 seconds are fine there.", steps: "Read 2 files", did: 2, used: "2.1k in, 90 out" }),
  ...(c.state === "asks" ? [said(c.model, c.color, { me: "Then add a test for it.", reply: "The test makes the second answer slow and expects no error.", steps: "Wrote 1 file", did: 1, ask, live: true })] : c.state === "works" ? [said(c.model, c.color, { me: "Go on with the rest.", reply: "The lexer goes over the text once now. I am writing", steps: "Read 4 files, edited 2", did: 6, live: true })] : c.state === "failed" ? [said(c.model, c.color, { me: "Try it again.", why: "Your plan is used up for now.", error: "429 usage limit" })] : []),
];
const agents = [["Lead", "claude-haiku-4-5", CLAUDE, "running", "Reading the results"], ["Old format", "gpt-5.6-luna", GPT, "done", ""], ["New format", "gemini-3-flash", GEMINI, "running", "Editing tide.rs"], ["Tests", "claude-haiku-4-5", CLAUDE, "waiting", ""]].map(([title, model, color, state, doing], who) => ({ who, title, model, color, state, doing, took: 74, watch: { said: [] }, ways: [], with: [], behind: 0, task: "Reads what the others found and puts it together.", tokens: "18k", reply: state === "done" ? "The old format has **three** kinds of lines." : "", chat: "tide" }));
const watch = { said: [], clashes: [], notes: [], noted: 0, tell: { title: "Tell all", about: "What should they know?", yes: "Tell them" } };
const team = { id: "t1", goal: "Read tide tables of every year since 1950, also the ones with the old format, and show gaps", folder: "harbor", line: "1 of 4 done", agents, active: true, done: 1, size: 4, at: Date.now() - 9e5 };
const pages = {
  work: () => ({ groups: [
    { name: "Needs you", rows: [{ id: "login", title: chats[0].title, folder: "harbor", line: "", color: CLAUDE, at: Date.now() - 12e4, later: true, asks: { chat: "login", ask, rest: 0, who: "" } }, { id: "pics", title: "Sort the pictures", folder: "reef", line: "", color: GPT, at: Date.now() - 6e5, later: true, asks: { chat: "pics", ask: form, rest: 0, who: "" } }] },
    { name: "Working", rows: chats.filter(c => c.state === "works").map(c => ({ id: c.id, title: c.title, folder: c.folder, line: c.doing, color: c.color, at: Date.now() - 4e5 })) }, { name: "Done", over: true, all: true, rows: [{ id: "map", title: chats[4].title, folder: "harbor", line: "", color: GPT, at: Date.now() - 3e6 }] }] }),
  swarm: () => ({ start: { why: "", folders: [{ id: "harbor", name: "harbor" }], folder: "harbor", leads: [{ id: "l", name: "Claude", model: "claude-haiku-4-5" }], lead: "l", modes, mode: "work", sizes: [2, 4, 6, 8], size: 4, many: "", plan_first: [6, 8], ask: "" }, teams: [team, { ...team, id: "t2", active: false, goal: "Compare the three search libraries on our own logs", agents: agents.map(a => ({ ...a, state: "done" })), line: "4 agents", at: Date.now() - 9e7 }], runs: [] }),
  "team/t1": () => ({ ...team, watch, bar: null, error: "", story: "", over: false, plan: null }),
  vault: () => ({ project: "harbor", projects: [{ id: "harbor", name: "harbor", notes: 5 }, { id: "reef", name: "reef", notes: 12 }], folders: [{ id: "d", name: "Decisions" }], templates: [{ id: "t", name: "Empty" }], docs: ["How the login works", "Formats of the tide tables", "Decision: one time limit", "Ports and their depth", "What the old server did"].map((title, i) => ({ path: `d/${i}.md`, title, tags: [["login"], ["tide"], ["login", "decision"], ["ports"], ["server"]][i], folder_name: ["Notes", "Notes", "Decisions", "Notes", "Decisions"][i], at: Date.now() - i * 2e7 })) }),
  settings: () => ({ groups: [{ name: "Agents", items: [{ key: "a", kind: "switch", title: "Models write into the Vault", about: "What they learn about a project stays for the next ones.", value: true }, { key: "b", kind: "choice", title: "Agents at once", about: "More of them use up your plans faster.", value: "4", all: [{ id: "2", name: "2" }, { id: "4", name: "4" }] }] }, { name: "Luma", items: [{ key: "c", kind: "switch", title: "Keep the PC awake", about: "While something runs.", value: false }] }] }),
  instruct: () => ({ all: { id: "0", text: "Keep answers short, with the result first.", names: [], note: "About 11 tokens with each message. Saved.", at: "1" }, some: [{ id: "1", text: "Say plainly what you did not check.", names: ["claude-haiku-4-5", "gpt-5.6-luna"], note: "", at: "1" }], helpers: true }),
  providers: () => ({ accounts: [{ name: "Claude", color: CLAUDE, kind: "Plan", ready: true, about: "Max", models: 6 }, { name: "ChatGPT", color: GPT, kind: "Plan", ready: true, about: "Plus", models: 4 }] }),
  notes: () => ({ scopes: [{ id: "all", name: "Everywhere" }], notes: [{ id: "n", title: "Write short answers", on: true, scope_name: "Everywhere", at: Date.now() - 1e8 }] }),
};
const does = {
  "notify.look": () => ({ wants: "off", same: false, key: "", by: "", trouble: "" }), "run.look": () => ({}),
  "instruct.read": ({ id }) => ({ id, text: id === "0" ? "Keep answers short, with the result first." : "Say plainly what you did not check.", models: id === "0" ? [] : ["claude/claude-haiku-4-5", "chatgpt/gpt-5.6-luna"], at: "1" }),
  "chat.models": () => ({ groups: models }), "chat.steps": () => ({ steps: [{ title: "Read src/login.rs", state: "done" }, { title: "Ran a command", state: "done", raw: "cargo test login", said: "3 passed" }] }),
  "chat.files": () => ({ files: [["src/login.rs", 31, 12], ["src/net/wait.rs", 9, 5], ["tests/slow.rs", 8, 0]].map(([path, plus, minus]) => ({ path, plus, minus })) }), "chat.diff": () => ({ text: "@@ -12,4 +12,5 @@ fn enter\n let both = join(a, b);\n-let answer = timeout(3, both);\n+let answer = timeout(15, both);\n+button.waits(true);\n answer" }),
  "chat.find": () => ({ found: [], chats: [] }), "work.choices": () => ({ all: [{ id: "1h", name: "In an hour" }, { id: "t", name: "Tomorrow at 9:00" }] }), "work.later": () => ({ said: "Back tomorrow at 9:00", away: true }), "vault.read": () => ({ title: "How the login works", path: "d/0.md", text: REPLY, whole: REPLY, at: 1, tags: ["login"], links: [], back: [], words: 120 }),
};

const wait = ms => new Promise(done => setTimeout(done, ms));
createServer(async (q, a) => {
  const url = new URL(q.url, "http://x"), json = (body, status = 200) => a.writeHead(status, { "Content-Type": "application/json" }).end(JSON.stringify(body));
  let body = ""; for await (const part of q) body += part;
  if (url.pathname === "/") {
    const once = randomBytes(16).toString("hex"), rules = door().match(/let rules = format!\("([^"]+)"\)/)[1].replaceAll("{once}", once);
    const page = String(file("page/page.html")).replace("{looks}", () => parts("css")).replace("{script}", () => parts("js")).replaceAll("{once}", once).replace("{version}", "0.2.1");
    return a.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "Content-Security-Policy": rules }).end(page);
  }
  if (/^\/icon(-512)?\.png$/.test(url.pathname)) return a.writeHead(200, { "Content-Type": "image/png" }).end(file(url.pathname.slice(1)));
  if (url.pathname === "/sw.js") return a.writeHead(200, { "Content-Type": "text/javascript" }).end(file("page/sw.js"));
  if (url.pathname === "/manifest.json") return json({ name: "Luma" });
  await wait(60);
  if (url.pathname === "/api/me") return json({ wants: "off" });
  if (url.pathname === "/api/do") { const one = JSON.parse(body); return json(does[one.do]?.(one) ?? {}); }
  if (url.pathname !== "/api/events") return json({});
  a.writeHead(200, { "Content-Type": "text/event-stream" });
  const tell = (name, data) => a.write(`event: ${name}\ndata: ${JSON.stringify(data)}\n\n`), beats = setInterval(() => tell("beat", 1), 9000);
  a.on("close", () => { clearInterval(beats); clearInterval(types); });
  let types;
  tell("list", list());
  const page = url.searchParams.get("page"), id = url.searchParams.get("chat");
  if (page) tell("page", pages[page]?.() ?? {});
  if (id) {
    const c = chats.find(c => c.id === id) ?? chats[0], all = talk(c), say = () => { tell("chat", { ...head(c), count: all.length }); all.forEach((m, i) => tell("say", { i, ...m })); tell("end", 1); };
    say();
    if (c.state === "works") { const words = " the part that joins both, then I measure it against the old one on the long files.".split(/(?= )/); let n = 0; types = setInterval(() => { if (n < words.length) { all.at(-1).reply += words[n++]; say(); } }, 250); }
  }
}).listen(+(process.argv[2] ?? 4780), "127.0.0.1", function () { console.log(`http://127.0.0.1:${this.address().port}`); });
