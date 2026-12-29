// Finds the chats that Claude Code, Codex and DeepSeek Harness keep on this PC, and reads them. Of all that lies in the folders of these
// programs, only the files with chats are opened. How the first two write is known from OMP, which can read them too, and
// how the third does from its own code, github.com/deepseek-ai/deepseek-harness (session-persistence-jsonl). A line
// that is written in another way is left out, and the rest of the chat is read all the same.
import { closeSync, createReadStream, openSync, readSync, readdirSync, realpathSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { basename, isAbsolute, join, relative, resolve } from "node:path";
import { readFile } from "node:fs/promises";
import { pipeline, Readable } from "node:stream";
import * as zlib from "node:zlib";

const CHAT = /\.jsonl(?:\.zstd?)?$/;
/** DeepSeek Harness has a folder for each chat. After an update it writes a new file there, and the old one stays. */
const DSH = /^session(?:\.v(\d+))?\.jsonl(?:\.zstd)?$/;
/** What it exports, unpacked. */
const EXPORT = /^dsh-session-/;
const packed = file => /\.zstd?$/.test(file);
/** A longer line holds pictures or what came out of a tool. Nobody typed that. */
const LONGEST = 16 << 20;
/** No more than this is read of a message, of its answer, of a step, and so many steps. */
const MOST = { ask: 220_000, reply: 420_000, step: 5000, steps: 1000 };

/** Where each program has its chats. */
export const places = (env = process.env, home = homedir()) => ({
  "claude-code": join(env.CLAUDE_CONFIG_DIR || join(home, ".claude"), "projects"),
  codex: join(env.CODEX_HOME || join(home, ".codex"), "sessions"),
  // Its own folder, and what it exported on this PC or another one.
  "deepseek-harness": [join(env.DSH_HOME || join(home, ".dsh"), "sessions"), join(home, "Downloads")],
});

const timeOf = line => Math.max(0, Date.parse(line.timestamp) || (Number.isFinite(line.time) ? line.time : 0));

function inside(folder) {
  try {
    return readdirSync(folder, { withFileTypes: true });
  } catch {
    return [];
  }
}

/** Every file with a chat. A link counts neither as a file nor as a folder here, so none is followed. */
export function* files(roots) {
  // Claude Code has a folder for each project. Its helpers write files of their own there.
  for (const project of inside(roots["claude-code"]).filter(e => e.isDirectory())) {
    const folder = join(roots["claude-code"], project.name);
    for (const e of inside(folder)) if (e.isFile() && e.name.endsWith(".jsonl") && !e.name.startsWith("agent-")) yield { source: "claude-code", file: join(folder, e.name) };
  }
  yield* days(roots.codex, 3);
  const [own, exported] = roots["deepseek-harness"] ?? [];
  if (own) for (const project of inside(own).filter(e => e.isDirectory())) for (const chat of inside(join(own, project.name)).filter(e => e.isDirectory() && !e.name.includes("~deleting-"))) yield* newest(join(own, project.name, chat.name));
  if (exported) for (const e of inside(exported).filter(e => e.isDirectory() && EXPORT.test(e.name))) yield* newest(join(exported, e.name));
}

/** The file of a chat of DeepSeek Harness that was written last. */
function* newest(folder) {
  const version = name => Number(DSH.exec(name)[1] ?? 0);
  const [e] = inside(folder).filter(e => e.isFile() && DSH.test(e.name)).sort((a, b) => version(b.name) - version(a.name));
  if (e) yield { source: "deepseek-harness", file: join(folder, e.name) };
}

/** Codex has a folder for each day, in its month, in its year. It packs a chat that is over. */
function* days(folder, deep) {
  const all = inside(folder), names = new Set(all.map(e => e.name));
  for (const e of all) {
    if (e.isDirectory() && deep > 0) yield* days(join(folder, e.name), deep - 1);
    if (e.isFile() && CHAT.test(e.name) && !(e.name.endsWith(".zst") && names.has(e.name.slice(0, -4)))) yield { source: "codex", file: join(folder, e.name) };
  }
}

/** The file, if it is a chat of that program and no link on the way leads elsewhere. */
export function checked(roots, source, file) {
  const dsh = source === "deepseek-harness", known = Object.hasOwn(roots, source) ? [roots[source]].flat() : [];
  const fits = (root, i) => {
    const path = relative(root, resolve(file));
    if (!path || path.startsWith("..") || isAbsolute(path) || !CHAT.test(file) || (dsh && (!DSH.test(basename(file)) || (i === 1 && !EXPORT.test(path))))) return false;
    return relative(realpathSync.native(root), realpathSync.native(file)).toLowerCase() === path.toLowerCase();
  };
  if (!known.some(fits)) throw new Error("This is not a chat of a program that Luma knows.");
  return resolve(file);
}

function parse(text) {
  try {
    const value = JSON.parse(text.toString("utf8"));
    return value && typeof value === "object" && !Array.isArray(value) ? value : null;
  } catch {
    return null;
  }
}

/** Where a part that is packed by itself ends in a zstd file, or 0 if the rest of it is not there (RFC 8878, 3.1.1). */
function partEnd(b, from) {
  if (from + 6 > b.length || b.readUInt32LE(from) !== 0xfd2fb528) return 0;
  const about = b[from + 4], single = (about >> 5) & 1, long = about >> 6;
  let at = from + 5 + (single ? 0 : 1) + [0, 1, 2, 4][about & 3] + (long ? 1 << long : single);
  for (let last = 0; !last; ) {
    if (at + 3 > b.length) return 0;
    const head = b.readUIntLE(at, 3);
    last = head & 1;
    at += 3 + (((head >> 1) & 3) === 1 ? 1 : head >> 3);
  }
  at += about & 4 ? 4 : 0;
  return at <= b.length ? at : 0;
}

/**
 * What a file of DeepSeek Harness holds. It packs what it adds each time by itself, and Node only unpacks the first of these
 * parts and says nothing. One at the end that was cut off, as after a crash, is left out.
 */
async function* unpacked(file) {
  const all = await readFile(file);
  for (let from = 0, end; (end = partEnd(all, from)); from = end) yield* pipeline(Readable.from([all.subarray(from, end)]), zlib.createZstdDecompress(), () => {});
}

/** Each line of a file as an object, with never more than one of them in memory. One that is damaged or cut off is left out. */
export async function* lines(file) {
  // Node 22.13 and 22.14 do not have this. Named in the import above, it would keep the whole history from starting there.
  const raw = () => createReadStream(file, { highWaterMark: 1 << 18 });
  const stream = file.endsWith(".zstd") ? unpacked(file) : packed(file) ? pipeline(raw(), zlib.createZstdDecompress(), () => {}) : raw();
  let held = [], size = 0;
  const whole = () => {
    const line = size > 0 && size <= LONGEST ? parse(Buffer.concat(held)) : null;
    [held, size] = [[], 0];
    return line;
  };
  for await (const chunk of stream) {
    for (let from = 0; from < chunk.length; ) {
      const end = chunk.indexOf(10, from), part = chunk.subarray(from, end < 0 ? chunk.length : end);
      size += part.length;
      if (size <= LONGEST) held.push(part);
      else held = [];
      if (end < 0) break;
      from = end + 1;
      const line = whole();
      if (line) yield line;
    }
  }
  const line = whole();
  if (line) yield line;
}

/** A step in a line: the tool, and what it was used on. */
export function step(name, args) {
  const main = ["command", "cmd", "file_path", "path", "pattern", "query", "url", "description", "prompt", "input"].map(key => args?.[key]).find(v => (typeof v === "string" && v.trim()) || (Array.isArray(v) && v.length));
  // A command may come with the shell that runs it.
  const text = Array.isArray(main) ? (/^[-/]/.test(main.at(-2) ?? "") ? String(main.at(-1)) : main.join(" ")) : (main ?? "");
  const touched = [...text.matchAll(/^\*\*\* (?:Add|Update|Delete) File: (.+)$/gm)].map(m => m[1].trim());
  return `${name} ${touched.join(", ") || text.trim().split("\n")[0].trim()}`.trim().slice(0, MOST.step);
}

/** What Claude Code puts into the person's messages by itself. */
const ADDED = /^\s*<(system-reminder|command-name|command-message|command-args|local-command-stdout|local-command-stderr|local-command-caveat|task-notification|user-prompt-submit-hook|ide_opened_file|ide_selection|bash-stdout|bash-stderr)>[\s\S]*?<\/\1>/;

/** The person's own words in a text, or the command as they typed it. */
function typed(text) {
  let rest = text;
  while (ADDED.test(rest)) rest = rest.replace(ADDED, "");
  while (rest.trimEnd().endsWith("</system-reminder>") && rest.includes("<system-reminder>")) rest = rest.slice(0, rest.lastIndexOf("<system-reminder>"));
  if (rest.trim()) return rest.trim();
  const name = /<command-name>([^<]*)<\/command-name>/.exec(text)?.[1].trim(), args = /<command-args>([\s\S]*?)<\/command-args>/.exec(text)?.[1].trim();
  return name && args ? `${name.startsWith("/") ? "" : "/"}${name} ${args}` : "";
}

/** The texts of a message, which is one text or a list of parts. */
const textsOf = parts => parts.filter(p => p?.type === "text" && typeof p.text === "string").map(p => p.text);
const partsOf = content => (typeof content === "string" ? [{ type: "text", text: content }] : Array.isArray(content) ? content : []);

/** What a line of Claude Code's says. */
function* claude(v) {
  if (v.isSidechain) return;
  if (v.cwd) yield { folder: v.cwd };
  if (v.type === "custom-title") yield { title: v.customTitle, own: true };
  if (v.type === "ai-title") yield { title: v.aiTitle };
  // What was typed while an answer was on its way, and went into it.
  const late = v.type === "attachment" && v.attachment;
  if (late?.type === "queued_command" && !late.isMeta && (late.commandMode ?? "prompt") === "prompt") {
    const said = textsOf(partsOf(late.prompt)).map(typed).filter(Boolean).join("\n\n");
    if (said) yield { ask: said, key: String(v.uuid ?? v.timestamp) };
  }
  const parts = partsOf(v.message?.content);
  if (v.type === "assistant") {
    if (v.message?.model && v.message.model !== "<synthetic>") yield { model: v.message.model };
    for (const p of parts) {
      if (p?.type === "text" && typeof p.text === "string") yield { say: p.text };
      if (p?.type === "tool_use" && typeof p.name === "string") yield { step: step(p.name, p.input) };
    }
    if (v.isApiErrorMessage) yield { end: "failed" };
    if (v.message?.stop_reason === "refusal") yield { refused: true };
  }
  // What it tells the model by itself, and its summary of a chat that became too long, were not typed.
  if (v.type !== "user" || v.isMeta || v.isCompactSummary) return;
  const texts = textsOf(parts);
  if (texts.some(t => t.trim().startsWith("[Request interrupted by user"))) return yield { end: "stopped" };
  const ran = texts.map(t => /^\s*<bash-input>([\s\S]*)<\/bash-input>\s*$/.exec(t)?.[1]);
  for (const command of ran) if (command !== undefined) yield { step: step("!", { command }) };
  const said = texts.filter((_, i) => ran[i] === undefined).map(typed).filter(Boolean).join("\n\n");
  if (said || parts.some(p => p?.type === "image")) yield { ask: said || "[picture]", key: String(v.uuid ?? v.timestamp) };
}

/** What Codex puts before the person's message by itself. */
const CONTEXT = /^\s*(?:<(?:environment_context|user_instructions|permissions[ _]instructions|collaboration_mode|turn_aborted|skill|INSTRUCTIONS|user_shell_command|subagent_notification)\b|# AGENTS\.md instructions)/;

const words = content => (Array.isArray(content) ? content : []).filter(p => typeof p?.text === "string").map(p => p.text).join("");

/** What the lines of a Codex file say. The same words can stand in it up to three times, each time in another form. */
function codex() {
  let n = 0, last = "", sure = false, fresh = false, records = false, met = false, said = new Set();
  /** `certain` is what the file itself calls typed. Where it does so, all else that seems to come from the person is Codex's own. */
  function* ask(text, certain) {
    if (typeof text !== "string") return;
    records ||= certain;
    if (!text.trim() || (!certain && (records || CONTEXT.test(text)))) return;
    const same = text.trim() === last;
    if (fresh && !sure) {
      if (!same) yield { instead: text };
    } else if (!fresh || !same) {
      yield { ask: text, key: `#${++n}` };
      said = new Set();
    }
    [last, sure, fresh] = [text.trim(), certain, true];
  }
  function* say(text) {
    if (typeof text !== "string" || !text.trim() || said.has(text.trim())) return;
    said.add(text.trim());
    fresh = false;
    yield { say: text };
  }
  return function* (v) {
    const p = v.payload;
    if (!p || typeof p !== "object") return;
    if (v.type === "session_meta" && !met) {
      met = true;
      yield { folder: p.cwd, id: p.id, helper: Boolean(p.source?.subagent) || p.thread_source === "subagent" };
    }
    if (v.type === "turn_context" && p.model) yield { model: p.model };
    if (v.type === "response_item") {
      if (p.type === "message" && p.role === "user") yield* ask(words(p.content), false);
      if (p.type === "message" && p.role === "assistant") yield* say(words(p.content));
      if (/^(?:function|custom_tool|local_shell|web_search)_call$/.test(p.type)) {
        fresh = false;
        const args = p.type === "function_call" ? parse(String(p.arguments ?? "")) : p.type === "custom_tool_call" ? { input: p.input } : p.action;
        yield { step: step(p.name ?? p.type.replace("_call", ""), args) };
      }
    }
    if (v.type !== "event_msg") return;
    const item = p.type === "item_completed" ? p.item : null;
    if (p.type === "user_message" && (p.kind ?? "plain") === "plain") yield* ask(p.message || (p.images?.length || p.local_images?.length ? "[picture]" : ""), true);
    if (item?.type === "UserMessage") yield* ask(words(item.content), true);
    if (p.type === "agent_message") yield* say(p.message);
    if (item?.type === "AgentMessage") yield* say(words(item.content));
    if (p.type === "error") yield* say(p.message);
    if (p.type === "error" || p.type === "turn_aborted") {
      fresh = false;
      yield { end: p.type === "error" ? "failed" : "stopped" };
    }
    if (p.type === "thread_name_updated") yield { title: p.thread_name, own: true };
    if (p.type === "thread_rolled_back") yield { back: Number(p.num_turns) || 0 };
  };
}

/** What a line of DeepSeek Harness says. */
function* deepseek(v) {
  const d = v.data ?? {};
  if (v.type === "session") yield { folder: v.cwd, id: v.id, helper: v.origin === "subagent" || v.delegationDepth > 0 };
  if (v.type === "session/title") yield { title: d.title, own: d.source?.kind === "user" };
  // Most of what stands there as the person's is its own: the time, the end of a job, a summary of what came before.
  if (v.type === "user/message" && d.source?.kind === "user") {
    const parts = partsOf(d.content), said = textsOf(parts).join("\n\n").trim();
    if (said || parts.length) yield { ask: said || "[picture]", key: String(d.id ?? v.seq) };
  }
  if (v.type === "assistant/message") {
    if (d.message?.source?.model) yield { model: d.message.source.model };
    for (const text of textsOf(partsOf(d.message?.content))) yield { say: text };
  }
  if (v.type === "tool/call" && typeof d.name === "string") yield { step: step(d.name, parse(String(d.arguments ?? ""))) };
  if (v.type === "turn/end" && (d.reason?.kind === "aborted" || d.reason?.kind === "error")) yield { end: d.reason.kind === "error" ? "failed" : "stopped" };
}

const reader = source => (source === "codex" ? codex() : source === "deepseek-harness" ? deepseek : claude);

/** Keeps what a line says of the chat as a whole: its folder, its number, its title, and that it belongs to a helper. */
function note(about, part) {
  if (typeof part.folder === "string") about.folder ||= part.folder;
  if (typeof part.id === "string" && part.id) about.id ??= part.id;
  if (part.helper) about.helper = true;
  // A title the person gave stays.
  if (typeof part.title === "string" && part.title.trim() && (part.own || !about.named)) [about.title, about.named] = [part.title.trim(), Boolean(part.own)];
}

/** What a line says, or nothing if it is written in a way that is not known. */
function understood(read, line) {
  try {
    return [...read(line)];
  } catch {
    return [];
  }
}

async function* parts(source, file, about) {
  const read = reader(source);
  for await (const line of lines(file)) {
    const time = timeOf(line);
    if (time) [about.first, about.last] = [about.first ?? time, time];
    for (const part of understood(read, line)) {
      note(about, part);
      yield part;
    }
  }
}

/**
 * Each message of a chat with all that came of it, in order: { key, at, ask, reply, model, steps, status, refused }.
 * { back } takes that many of the last ones back, as the person did. `about` learns of the chat as a whole on the way.
 */
export async function* turns(source, file, about = {}) {
  let now = null, model = source;
  for await (const part of parts(source, file, about)) {
    if (part.model) model = String(part.model).slice(0, 100);
    if (now && (part.back > 0 || part.ask)) {
      yield now;
      now = null;
    }
    if (part.back > 0) yield { back: part.back };
    if (part.ask) {
      now = { key: part.key, at: about.last ?? 0, ask: part.ask.slice(0, MOST.ask), reply: "", model, steps: [], status: "done", refused: false };
    }
    if (!now) continue;
    if (part.instead) now.ask = part.instead.slice(0, MOST.ask);
    if (part.model && !now.reply) now.model = model;
    if (part.say?.trim() && now.reply.length < MOST.reply) now.reply += (now.reply && "\n\n") + part.say.trim().slice(0, MOST.reply);
    if (part.step && now.steps.length < MOST.steps) now.steps.push(part.step);
    if (part.end) now.status = part.end;
    // It went on after all.
    if (part.say || part.step) now.status = "done";
    if (part.refused) now.refused = true;
  }
  if (now) yield now;
}

/** What can be told of a chat from its first lines and its last ones. Nothing, if nobody typed anything in it. */
export async function glance(source, file) {
  const about = {}, { size, mtimeMs } = statSync(file), written = Math.round(mtimeMs);
  let first = "";
  for await (const part of parts(source, file, about)) {
    if (about.helper) return null;
    first = part.ask ?? part.instead ?? first;
    // Until there is an answer, it may still turn out that something else was typed.
    if (first && (part.say || part.step)) break;
  }
  if (!first) return null;
  // The end of a packed one is only known when all of it is read, and its date is that of the packing. DeepSeek Harness packs each line as it comes.
  const end = packed(file) ? { last: source === "deepseek-harness" ? written : about.last } : tail(source, file, size);
  return { source, file, size, changed: mtimeMs, id: about.id ?? basename(file).replace(CHAT, ""), folder: about.folder ?? "", title: end.title ?? about.title ?? first, first: about.first ?? written, last: end.last ?? written };
}

/** What the last lines of a file say of its chat. */
function tail(source, file, size) {
  const long = Math.min(size, 1 << 16), bytes = Buffer.alloc(long), about = {}, read = reader(source);
  const handle = openSync(file, "r");
  try {
    readSync(handle, bytes, 0, long, size - long);
  } finally {
    closeSync(handle);
  }
  // Most likely only the end of the first one is there, and that is no JSON.
  for (const line of bytes.toString("utf8").split("\n").map(parse).filter(Boolean)) {
    about.last = timeOf(line) || about.last;
    for (const part of understood(read, line)) note(about, part);
  }
  return about;
}
