// Stands in for Luma's own omp-bridge.mjs in the window's copy of the backend.
// Luma writes the routes into OMP's folder, where every OMP on this computer follows them.
// The window writes them next to itself instead, and hands them to its own chats.
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, linkSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { slugifyProject, syncLumaToOmp as sync } from "./omp-bridge.luma.mjs";
import { keysIn } from "./secrets.mjs";

export * from "./omp-bridge.luma.mjs";
export { redact } from "./secrets.mjs";
export * from "./vaultkit.mjs";

// Luma names an agent's run by its chat's file if that is not called what OMP calls them, with a `slugify` that is gone
// since its 1.2.0. One such file would keep the Swarm and Usage pages from showing anything.
globalThis.slugify ??= slugifyProject;

const home = fileURLToPath(new URL("../../../omp", import.meta.url));

export function syncLumaToOmp({ pluginRoot, mapProvider = (p) => p, ...rest } = {}) {
    // Each look-up may start OMP, and a failing one would be started again for every route.
    const known = {};
    const real = os.homedir;
    os.homedir = () => home;
    try {
        // Without a folder for them it leaves out its rules, skill and MCP entry.
        return sync({ ...rest, mapProvider: (p) => (known[p] ??= mapProvider(p)) });
    } finally {
        os.homedir = real;
    }
}

// What `repairs.json` puts into Luma's scripts.

const plain = (folder) => `${path.resolve(folder).replaceAll("\\", "/").replace(/\/+$/, "").toLowerCase()}/`;

/** The original of a folder that lies in a separate copy, or the folder itself. The same as in `folders.mjs`. */
export function original(folder) {
    if (!folder) return folder;
    const start = path.resolve(folder);
    for (let at = start; at !== path.dirname(at); at = path.dirname(at)) {
        const note = path.join(path.dirname(at), "luma-copy.txt");
        if (existsSync(note)) return path.join(readFileSync(note, "utf8"), path.relative(at, start));
    }
    return folder;
}

/** Whether a folder is still there. One on a drive or a computer that does not answer is taken to be. */
const stands = (folder) => /^[\\/]{2}/.test(folder) || !existsSync(path.parse(path.resolve(folder)).root) || existsSync(folder);

/**
 * The id and the name of the Vault for a folder that no Vault is registered for. Luma names it after the folder, so a
 * second folder of that name would get all that was noted in the first. It gets one of its own, unless the first is gone:
 * then it was most likely moved here.
 */
export function vaultOf(projects, folder) {
    // `memory.mjs` names the home folder so.
    if (folder === "general") return { id: folder, name: folder };
    const at = path.resolve(folder), name = path.basename(at), id = slugifyProject(name);
    const first = String(projects?.[id]?.workspacePath ?? "").trim();
    // A name without Latin letters gives the id of the home folder's Vault.
    const shared = id === "general" && !first && name;
    if (!shared && (!first || plain(at).startsWith(plain(first)) || !stands(first))) return { id, name };
    const sum = createHash("sha256").update(plain(at)).digest("hex").slice(0, 8);
    return { id: `${id.slice(0, 39)}-${sum}`, name: shared ? name : `${name} (${path.basename(path.dirname(at)) || path.parse(at).root})` };
}

/** Writes down where a folder was moved to, or the next one of its name would get its Vault as well. */
export function follow(project, folder) {
    if (!stands(project.workspacePath)) project.workspacePath = folder;
}

/** What OMP keeps of the plan limits, the newest first. It writes over what is there, so their order says nothing. */
export function newestFirst(rows) {
    const at = ({ value }) => {
        try {
            const kept = JSON.parse(value);
            return Number((kept?.value ?? kept)?.fetchedAt) || 0;
        } catch {
            return 0;
        }
    };
    return rows.map((row) => [at(row), row]).sort((a, b) => b[0] - a[0]).map(([, row]) => row);
}

/** The accounts of a provider's plan. An API key beside them has neither an email nor these limits. */
const emails = (accounts, provider) => accounts.filter((a) => a.provider === provider && a.credentialType !== "api_key").map((a) => String(a.email ?? "").toLowerCase());

/** Whether these limits are of an account that is no longer signed in, as far as its email tells. */
export function signedOut(accounts, provider, email) {
    const known = emails(accounts, provider);
    return !!email && known.length > 0 && known.every(Boolean) && !known.includes(String(email).toLowerCase());
}

/** What tells a limit from every other one: two accounts of one provider have the same ones. */
export function limitOf(accounts, provider, email, limit) {
    return [provider, ...(emails(accounts, provider).length > 1 ? [String(email ?? "").toLowerCase()] : []), limit].join("|");
}

const wait = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

/**
 * One of Luma's settings files, or null if there is none. Luma takes one that it cannot read for a missing one, begins
 * anew and writes over it. So that is tried again for half a second, and then nothing is done at all.
 */
export function readWhole(file) {
    for (let left = 5; ; left--) {
        try {
            const kept = JSON.parse(readFileSync(file, "utf8").replace(/^\uFEFF/, ""));
            if (kept && typeof kept === "object" && !Array.isArray(kept)) return kept;
        } catch (error) {
            if (error.code === "ENOENT") return null;
        }
        if (!left) throw new Error(`${path.basename(file)} cannot be read just now, so nothing was changed. Try again in a moment.`);
        wait(100);
    }
}

// What a change to a document began with, by its file.
let began = null;
const CHANGED = Symbol("changed meanwhile"), bytesOf = (file) => existsSync(file) ? readFileSync(file) : Buffer.alloc(0);

/**
 * Does something that reads a document and writes it back. Other programs, such as Obsidian, save the same files and know
 * nothing of Luma's lock. If one did so meanwhile, this begins again with what is there now.
 */
export function settled(action) {
    const outer = began;
    try {
        for (let left = 20; ; left--) {
            began = new Map();
            try {
                return action();
            } catch (error) {
                if (error !== CHANGED) throw error;
                if (!left) throw new Error("Another program keeps changing this document, so nothing was changed. Try again in a moment.");
                wait(25);
            }
        }
    } finally {
        began = outer;
    }
}

/** Puts a finished file in the place of the old one, also when another program holds that for a moment. */
export function swap(from, to, rename = renameSync) {
    for (const ms of [50, 200, 0]) {
        try {
            const had = began?.get(path.resolve(to));
            if (had && !had.equals(bytesOf(to))) {
                rmSync(from, { force: true });
                throw CHANGED;
            }
            if (!had?.length) return rename(from, to);
            // The other program can save between that look and this. So the old file keeps a second name until that is known.
            const old = `${from}.old`;
            try {
                linkSync(to, old);
            } catch {
                // Not every drive can do that.
                return rename(from, to);
            }
            try {
                rename(from, to);
                if (!readFileSync(old).equals(had)) {
                    renameSync(old, to);
                    throw CHANGED;
                }
            } finally {
                rmSync(old, { force: true });
            }
            return;
        } catch (error) {
            const held = ["EPERM", "EACCES", "EBUSY"].includes(error.code);
            if (held && ms) {
                wait(ms);
                continue;
            }
            rmSync(from, { force: true });
            throw held ? new Error(`Another program is using ${path.basename(to)}, so it was not changed. Try again in a moment.`) : error;
        }
    }
}

/**
 * What another program's JSON file holds, inside of `settled`; null if it is damaged. One that is not there yet counts as
 * well, for the other program may be the first to make it.
 */
export function jsonOf(file) {
    const at = path.resolve(file);
    for (let left = 5; ; left--) {
        // Read while it is being written, it is only half there.
        began?.delete(at);
        if (!existsSync(file)) {
            began?.set(at, Buffer.alloc(0));
            return {};
        }
        try {
            return JSON.parse(textOf(file).replace(/^\uFEFF/, ""));
        } catch {
            if (!left) return null;
        }
        wait(100);
    }
}

/** What Windows' old code page has where Latin-1 has nothing. Node's own decoder for it leaves these signs out. */
const SIGNS = "\u20AC\x81\u201A\u0192\u201E\u2026\u2020\u2021\u02C6\u2030\u0160\u2039\u0152\x8D\u017D\x8F\x90\u2018\u2019\u201C\u201D\u2022\u2013\u2014\u02DC\u2122\u0161\u203A\u0153\x9D\u017E\u0178";

/**
 * Stops a chat that would put a key or a password into a document or take one out. It sees none of them, so it could not
 * put back what it takes out. Nothing is blanked instead: from a document that would be gone for good, and nobody told.
 */
export function keepKeys(file, next) {
    const had = existsSync(file) ? keysIn(textOf(file)) : [], has = keysIn(next);
    if (has.some((key) => !had.includes(key))) throw new Error("Nothing was changed. This holds a key or a password, and chats put none into the Vault. Leave it out, and tell the person that they can add it on the page Vault.");
    if (had.some((key) => !has.includes(key))) throw new Error("Nothing was changed. The document holds a key or a password, which you see as [secret removed], and this would take it out. Change only what stands around it with vault_patch, or tell the person that they can do this on the page Vault.");
}

/** The text of a document, whatever wrote it. Read as UTF-8 only, an old file would lose its umlauts at the next save. */
export function textOf(file) {
    let bytes = readFileSync(file);
    // Many programs empty a file before they write it.
    for (let left = 10; began && !bytes.length && left && Date.now() - statSync(file).mtimeMs < 1000; left--) wait(25), bytes = readFileSync(file);
    // What it read first counts, for that is what it changes.
    if (began && !began.has(path.resolve(file))) began.set(path.resolve(file), bytes);
    const as = (kind) => new TextDecoder(kind).decode(bytes);
    if (bytes[0] === 0xff && bytes[1] === 0xfe) return as("utf-16le");
    if (bytes[0] === 0xfe && bytes[1] === 0xff) return as("utf-16be");
    // Without a mark, plain letters in UTF-16 have a zero beside each.
    const zeros = [0, 0];
    bytes.forEach((b, i) => { if (!b) zeros[i % 2]++; });
    if (zeros[1] > bytes.length / 4 && !zeros[0]) return as("utf-16le");
    if (zeros[0] > bytes.length / 4 && !zeros[1]) return as("utf-16be");
    const whole = bytes.toString("utf8");
    if (!whole.includes("\uFFFD")) return whole;
    // Line by line, for a program may have added old text to a new file.
    const out = [];
    for (let at = 0; at < bytes.length;) {
        const end = bytes.indexOf(10, at) + 1 || bytes.length, line = bytes.subarray(at, end);
        try {
            out.push(new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(line));
        } catch {
            out.push(line.toString("latin1").replace(/[\x80-\x9F]/g, (c) => SIGNS[c.charCodeAt(0) - 128]));
        }
        at = end;
    }
    return out.join("");
}

/** Copies a document into the Vault, as UTF-8. */
export function copyText(from, to) {
    const text = textOf(from);
    if (text === readFileSync(from, "utf8")) copyFileSync(from, to);
    else writeFileSync(to, text);
}

/** Whether a [[link]] can hold this path. */
export const linkable = (file) => !/[#^|[\]]/.test(file);

/** A renamed document whose title was its old name gets the new one, in its properties and as its first big heading. */
export function retitle(text, old, now) {
    const same = (said) => said.trim().replace(/^(["'])(.*)\1$/, "$2").trim() === old;
    const lines = text.split("\n"), end = /^\uFEFF?---\s*$/.test(lines[0]) ? lines.findIndex((l, i) => i && /^(---|\.\.\.)\s*$/.test(l)) : 0;
    if (end < 0) return text;
    const change = (i, found) => { if (found && same(found[2])) lines[i] = `${found[1]}${now}${lines[i].endsWith("\r") ? "\r" : ""}`; };
    for (let i = 1; i < end; i++) change(i, /^(title\s*:\s+)(.*)$/.exec(lines[i].trimEnd()));
    const head = lines.findIndex((l, i) => i >= end && /^ {0,3}(#[ \t]|```|~~~)/.test(l));
    if (head >= 0) change(head, /^( {0,3}#[ \t]+)(.+?)(?:[ \t]+#+)?$/.exec(lines[head].trimEnd()));
    return lines.join("\n");
}

/** When OMP was asked for its models. Everything else waits for that, so after a slow answer it is asked again only in five minutes. */
export const askedAt = (began) => Date.now() + (Date.now() - began > 5e3 ? 255e3 : 0);

let units = { at: 0, list: [] };

/** The disassembler's open databases, asked for every 20 seconds at most: each time starts OMP. */
export function unitsOf(read, fresh) {
    if (fresh || Date.now() - units.at > 2e4) units = { at: Date.now(), list: read() };
    return units.list;
}

/** Has it asked for anew. */
export const forget = () => { units.at = 0; };

/** The newest runs: `most` of Luma's own, which it keeps anyway, and 40 of OMP's helpers, so that these push none out. */
export function newestRuns(runs, most) {
    const left = { own: most, helpers: Math.min(most, 40) };
    return runs.filter((r) => left[String(r.id).startsWith("omp-") ? "helpers" : "own"]-- > 0);
}

/** A run with all that the worker kept beside its record: the whole answer and the whole prompt. */
export function wholeRun(run, file) {
    const beside = (kind, short) => {
        try {
            return readFileSync(file.replace(/\.json$/, `.${kind}.txt`), "utf8") || short;
        } catch {
            return short;
        }
    };
    return { ...run, outputTail: beside("answer", run.outputTail), prompt: beside("prompt", run.prompt) };
}
