// What `repairs.json` puts into Luma's scripts for the Vault: one writer at a time, and links by a file's name.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";

let deep = 0;

/**
 * Does something that reads a file and writes it back, while no other chat and no window does. Each of them is a program of
 * its own, and what one wrote between the two would be gone. SQLite holds the lock, for Windows takes that away from a
 * program that ended, however it ended.
 */
export function locked(action, most = 10e3) {
    if (deep) return action();
    const folder = path.resolve(process.env.AI_ORCHESTRATOR_HOME || path.join(homedir(), ".ai-orchestrator"));
    let held;
    try {
        mkdirSync(folder, { recursive: true });
        // Not imported at the top: OMP loads this file too, and does not have it.
        const { DatabaseSync } = process.getBuiltinModule("node:sqlite");
        held = new DatabaseSync(path.join(folder, "writing.lock"));
        held.exec(`PRAGMA busy_timeout = ${most}; BEGIN IMMEDIATE`);
    } catch (error) {
        held?.close();
        held = undefined;
        // 5 is SQLite's "busy". Where there can be no lock at all, it goes on without one.
        if ((error.errcode & 255) === 5) throw new Error("Another chat is writing just now, so nothing was changed. Try again in a moment.");
    }
    deep++;
    try {
        return action();
    } finally {
        deep--;
        held?.close();
    }
}

// Which version of a document this chat knows. Each chat has a program of its own for the Vault's tools.
const began = Date.now(), seen = new Map(), key = (file) => path.resolve(file).toLowerCase();
const sum = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");

/** Whether nobody else changed a document since this chat read it whole, or since it began: then it got the memory. */
export function knows(file) {
    if (!existsSync(file)) return true;
    const had = seen.get(key(file));
    return had === undefined ? statSync(file).mtimeMs < began : had === sum(file);
}

/** The chat has a whole document now. `at` is when that was changed last, if it was read a moment ago. */
export function saw(file, at) {
    if (at === undefined || new Date(statSync(file).mtimeMs).toISOString() === at) seen.set(key(file), sum(file));
}

/** Stops a chat that would write a whole document over what someone else put into it. */
export function mayReplace(file, name) {
    if (!knows(file)) throw new Error(`Nothing was changed. Someone else changed ${name} since this chat last read it. Read all of it with vault_read, then write it with both in it, or change only your part with vault_patch or vault_append.`);
}

const WIKI = /\[\[[^[\]\r\n]+\]\]/g, ADDRESS = /\b[a-z][\w+.-]*:\/\/[^\s)>\]]+/gi;
const LINK = /(!?\[[^\]\r\n]*\]\()(<[^<>\r\n]*>|[^()\s<>]+(?:\([^()\s]*\)[^()\s]*)*)(?:\s+(?:"[^"]*"|'[^']*'))?\s*\)/g;
// Not one that begins at a drive or at "/": that is a file elsewhere.
const NAME = /(?<![\p{L}\p{N}_.~:/\\-])((?:[\p{L}\p{N}_.-]+[\\/])*[\p{L}\p{N}_.-]*[\p{L}\p{N}_-]\.md)(?!\.?[\p{L}\p{N}_-])/giu;
const folderOf = (file) => (file.includes("/") ? file.slice(0, file.lastIndexOf("/")) : "");
const posix = path.posix, bare = (file) => posix.basename(file).toLowerCase();

/** The links `[text](file.md)` in a line, and the names of files in it. `masked` is the line without its `code`. */
function inLine(text, masked) {
    const out = [];
    const blank = (from, found) => from.slice(0, found.index) + " ".repeat(found[0].length) + from.slice(found.index + found[0].length);
    let rest = text;
    for (const found of masked.matchAll(WIKI)) rest = blank(rest, found);
    for (const found of masked.matchAll(LINK)) {
        rest = blank(rest, found);
        const angled = found[2][0] === "<", said = angled ? found[2].slice(1, -1) : found[2], cut = said.indexOf("#");
        let target = cut < 0 ? said : said.slice(0, cut);
        if (/^([a-z][\w+.-]*:|[\\/])/i.test(target)) continue;
        try { target = decodeURIComponent(target); } catch { /* A "%" that is only a "%". */ }
        if (/\.md$/i.test(target)) out.push({ link: true, angled, target, heading: cut < 0 ? "" : said.slice(cut + 1), start: found.index + found[1].length, length: found[2].length });
    }
    for (const found of rest.matchAll(ADDRESS)) rest = blank(rest, found);
    for (const found of rest.matchAll(NAME)) out.push({ link: false, target: found[1], heading: "", start: found.index, length: found[1].length });
    return out;
}

/** The document that a link or a name in one of `folder` means, if there is one. */
function meant({ link, target }, folder, byPath, resolve) {
    const said = target.replaceAll("\\", "/"), near = posix.normalize(posix.join(folder, said));
    // Every project has files of these names, and they are seldom the Vault's.
    if (!link && /^(readme|index)\.md$/i.test(said)) return null;
    if (byPath.has(near)) return near;
    const hit = resolve(posix.normalize(said).replace(/^(\.\.\/)+/, ""));
    // It also finds documents by their title.
    return hit && bare(hit) === bare(said) ? hit : null;
}

/** All of them in a document, by line. */
export function fileLinks(lines, mask) {
    const out = [];
    for (const { text, line, inCode } of lines) if (!inCode && /\.md/i.test(text)) for (const one of inLine(text, mask(text))) out.push({ ...one, line });
    return out;
}

/** Those of a document that lead to another one, each other one once, and none that a [[link]] leads to already. */
export function files(note, byPath, resolve) {
    const had = new Set([note.path, ...note.outgoingRaw.map((one) => resolve(one.target))]), out = [];
    for (const one of note.outgoingFiles) {
        const resolvedPath = meant(one, note.folder, byPath, resolve);
        if (!resolvedPath || had.has(resolvedPath)) continue;
        had.add(resolvedPath);
        out.push({ target: one.target, heading: one.heading, alias: "", line: one.line, resolvedPath });
    }
    return out;
}

/** Whether a document leads to another one in any of these ways, also where a [[link]] does so too. */
export const leads = (note, name, { byPath, resolve }) => note.outgoingFiles.some((one) => meant(one, note.folder, byPath, resolve) === name);

/** The text of a document in which links and names follow one that was moved, which may be the document itself. */
export function relink({ text, changed }, walk, mask, { own, ownNow, from, to, byPath, resolve }) {
    const all = text.split("\n"), folder = folderOf(own), now = folderOf(ownNow);
    for (const { text: line, line: number, inCode } of walk(text)) {
        if (inCode || !/\.md/i.test(line)) continue;
        let next = line;
        for (const one of inLine(line, mask(line)).sort((a, b) => b.start - a.start)) {
            const hit = meant(one, folder, byPath, resolve);
            if (!hit || (hit !== from && !(one.link && folder !== now))) continue;
            const goal = hit === from ? to : hit, whole = /[\\/]/.test(one.target);
            let said = one.link ? posix.relative(now, goal) : whole ? goal : posix.basename(goal);
            if (one.link) {
                if (!one.angled) said = encodeURI(said).replace(/[()#?]/g, (c) => `%${c.charCodeAt(0).toString(16)}`);
                said += one.heading && `#${one.heading}`;
                if (one.angled) said = `<${said}>`;
            }
            if (said === line.slice(one.start, one.start + one.length)) continue;
            next = next.slice(0, one.start) + said + next.slice(one.start + one.length);
            changed++;
        }
        if (next !== line) all[number - 1] = (number === 1 && all[0][0] === "\uFEFF" ? "\uFEFF" : "") + next + (all[number - 1].endsWith("\r") ? "\r" : "");
    }
    return { text: all.join("\n"), changed };
}

const COMMON = new Set("about after before from into note notes that this through with when what which session summary".split(" "));
/** What a document is about: the words of its title, and names out of programs. */
function terms(note, raw) {
    const words = (note.title.toLowerCase().match(/[\p{L}\p{N}_]{4,}/gu) ?? []).filter((word) => !COMMON.has(word));
    return new Set([...words, ...(raw.slice(0, 5e4).match(/\b0x[0-9a-fA-F]{5,}\b|\b[A-Za-z]\w*(?:_\w+|[a-z][A-Z]\w*)/g) ?? []).map((word) => word.toLowerCase())]);
}

/** What a chat is told after it wrote a document that leads to no other one, if some are about the same. */
export function hint({ notes, raws, byPath }, name) {
    const own = byPath.get(name);
    if (!own?.folder || own.folder.startsWith("03-Sessions") || own.links.some((one) => one.resolvedPath)) return "";
    // Of a very large Vault only the newest.
    const some = notes.filter((n) => n !== own && !n.path.startsWith("03-Sessions/")).sort((a, b) => (a.updatedAt < b.updatedAt ? 1 : -1)).slice(0, 1000);
    const mine = terms(own, raws.get(name)), all = some.map((n) => [n, terms(n, raws.get(n.path))]), often = new Map();
    for (const [, theirs] of all) for (const word of theirs) if (mine.has(word)) often.set(word, (often.get(word) ?? 0) + 1);
    const near = all.map(([n, theirs]) => [n.path, [...theirs].reduce((points, word) => points + (often.has(word) ? Math.log((all.length + 1) / often.get(word)) : 0), 0)]);
    const best = near.filter(([, points]) => points > 1).sort((a, b) => b[1] - a[1]).slice(0, 5).map(([file]) => `[[${file.replace(/\.md$/i, "")}]]`);
    return best.length ? `\nIt links to no other document. These may be about the same: ${best.join(", ")}. Link those that are, under "## Related".` : "";
}
