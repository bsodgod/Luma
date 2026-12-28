import { existsSync, readFileSync, realpathSync } from "node:fs";
import { homedir } from "node:os";
import { resolve } from "node:path";

// Two small rules of `guard.mjs`: which files hold keys, and which tools of MCP servers only look.

/** What some tools ask about by themselves, where the person wants to be asked. */
const ASKED = ["edit", "write", "ast_edit", "lsp"];
/** What does not name a file by a path of its own: a command or a script can still reach one. */
const NAMELESS = /^(bash|eval|task|todo|ask|web_search|browser|computer|mcp__luma_.*)$/;
const PATH = /^(paths?|files?|file_?paths?|file_?names?|program|uri|source|destination)$/i;
const KEYS = [/^id_[^.]*$/, /^id_(rsa|dsa|ecdsa|ed25519)\b(?!.*\.pub$)/, /\.(env|pem|key|pfx|p12|ppk|kdbx)$/, /^(\.credentials\.json|\.git-credentials|[._]netrc|\.pgpass|\.pypirc|auth\.json|secrets\.json)$/];

/** Whether a file of this name usually holds keys. An example of one does not. */
export function holdsKeys(name) {
    const plain = name.toLowerCase().replace(/[. ]+$/, "");
    return KEYS.some((kind) => kind.test(plain)) || (/^\.env(?!oy)/.test(plain) && !/\.(example|sample|template|dist)$/.test(plain));
}

const decoded = (text) => text.replace(/%([0-9a-f]{2})/gi, (_, code) => String.fromCharCode(parseInt(code, 16))).replace(/^file:\/*(?=[a-z]:)/i, "");

/** Every way to read a text as paths: whole, as a list, and without what stands behind a colon, such as lines or a stream. */
function readings(text) {
    const parts = [text, ...text.split(/[;,]/), ...text.split(/[;,\s]/)].map((part) => decoded(part.replace(/^[\s"']+|[\s"']+$/g, "")));
    const all = parts.filter((part) => part && !/^https?:/i.test(part)).flatMap((part) => part.split(":").map((_, i, cut) => cut.slice(0, cut.length - i).join(":")));
    return [...new Set(all)];
}

/** The paths a call names, whatever the tool. An edit has them in the lines that begin a file. */
function named({ toolName, input }) {
    if (NAMELESS.test(toolName)) return [];
    const all = [], add = (value) => typeof value === "string" && all.push(value);
    const walk = (value) => {
        if (!value || typeof value !== "object") return;
        for (const [key, one] of Object.entries(value)) {
            if (Array.isArray(value) || !PATH.test(key)) walk(one);
            else for (const path of [one].flat()) add(path);
        }
    };
    walk(input);
    if (toolName === "edit") for (const [, path] of String(input?.input ?? "").matchAll(/^(?:@@:open|\*\*\* (?:Add|Update|Delete) File:|\*\*\* Move to:|#)[ \t]+(.+)$/gm)) add(path.trim());
    return all;
}

/** Whether a path is on another computer. Looking there would already connect to it. */
const away = (path) => /^[\\/]{2}/.test(path);

/** Where a path really leads, past links and short names. */
export function real(path) {
    if (away(path)) return path;
    try { return realpathSync.native(path); } catch { return path; }
}

const last = (path) => path.split(/[\\/:]/).at(-1);

/** The key files a call names. `asks`: its tool asks the person anyway. */
export function keyFiles(event, cwd, asks) {
    if (asks && ASKED.includes(event.toolName)) return [];
    const found = new Map();
    for (const text of named(event)) for (const path of readings(text)) {
        const full = resolve(cwd, path), leads = real(full);
        if (!holdsKeys(last(path)) && !holdsKeys(last(leads))) continue;
        // A new file holds no keys yet, and a list of files is not a file.
        if ((event.toolName === "write" || /[;,]/.test(path)) && !away(full) && !existsSync(full)) continue;
        found.set(leads.toLowerCase(), leads);
    }
    return [...found.values()];
}

/** The folders on this computer that a search goes through: the chat's own, and those that its paths name. */
export function searched(event, cwd) {
    const all = [...named(event), ...(event.toolName === "glob" ? [event.input?.pattern].flat() : [])].filter((text) => typeof text === "string");
    // What stands for any name is looked for in the folder before it.
    const folder = (path) => (/[*?[{]/.test(path) ? path.replace(/[^\\/]*[*?[{][^]*$/, "") : path).replace(/^~(?=$|[\\/])/, homedir());
    return [...new Set([cwd, ...all.flatMap(readings).map(folder).filter((path) => !away(path)).map((path) => resolve(cwd, path)).filter((path) => existsSync(path))])];
}

const OUT = "(left out: this file may hold keys)";

/** What a search found, without what stands in key files. It names each file in a heading, `# folder/` and `## file`. More can stand behind the name: `file#1A2B` for one that can be changed, and `file (2 matches)`. */
export function withoutKeys(text, cwd, allowed) {
    const folders = [];
    let hides = false;
    return text.split("\n").flatMap((line) => {
        const [, marks, said] = /^(#+) (.+)$/.exec(line) ?? [];
        if (!marks) return hides && line.trim() ? [] : [line];
        const name = said.replace(/ \(.*\)$/, "").replace(/#[0-9A-F]{4}$/, "");
        folders.length = Math.max(marks.length - 1, 0);
        const path = [...folders, name].join("");
        if (name.endsWith("/")) folders.push(name);
        hides = holdsKeys(last(name)) && !allowed(real(resolve(cwd, path)).toLowerCase());
        return hides ? [line, OUT] : [line];
    }).join("\n");
}

/** Which tools of MCP servers the person lets look around unasked, by server. The window writes the list, and it is read for each call, so that a change counts at once. `which`: another list there, of the same form. */
export function looksIn(file, which = "looks") {
    try { return JSON.parse(readFileSync(file, "utf8"))[which] ?? {}; } catch { return {}; }
}

/** Whether a tool is on that list. */
export function onlyLooks(tool, looks) {
    const of = tool?.mcpServerName && Object.hasOwn(looks, tool.mcpServerName) && looks[tool.mcpServerName];
    return Array.isArray(of) && of.includes(tool.mcpToolName);
}

/** What the window shows of the MCP servers' tools. `size`: what the tool takes of each request. */
export function list(tools) {
    const servers = {};
    for (const tool of tools) {
        if (!tool.mcpServerName || tool.mcpServerName === "luma") continue;
        const about = String(tool.description ?? "").trim().split("\n")[0].replace(/^(.{159}).{2,}$/, "$1…"), size = JSON.stringify([tool.name, tool.description, tool.parameters]).length;
        (servers[tool.mcpServerName] ??= []).push({ name: tool.mcpToolName, omp: tool.name, about, says: tool.mcpReadOnlyHint === true, size });
    }
    return servers;
}
