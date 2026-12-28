// Which project a folder belongs to: the history files everything by that. `history.mjs` loads it.
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { access } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join, parse, relative, resolve } from "node:path";

const answers = new Map();
/** Whether a drive or a folder is there. The answer holds for half a minute, and nobody waits longer than 3 seconds for it. */
export function there(path) {
  if (!answers.has(path)) {
    answers.set(path, Promise.race([access(path).then(() => true, () => false), new Promise(done => setTimeout(done, 3000, false).unref())]));
    setTimeout(() => answers.delete(path), 30_000).unref();
  }
  return answers.get(path);
}

const plain = path => resolve(path).toLowerCase();
const rootOf = path => parse(plain(path)).root;
/** The original of a folder that lies in a separate copy, or the folder itself; see `apart.rs`. */
export function original(folder) {
  const start = resolve(folder);
  for (let at = start; at !== dirname(at); at = dirname(at)) {
    const note = join(dirname(at), "luma-copy.txt");
    if (existsSync(note)) return join(readFileSync(note, "utf8"), relative(at, start));
  }
  return start;
}
/** All that lies in a folder begins with this. */
export const inside = folder => (folder.endsWith("\\") ? folder : `${folder}\\`);

/**
 * `known` gives the project a folder had last, or nothing, `all` gives every project there is, and `has` tells whether
 * anything is filed under one. `keep` is told what was found for a folder on a drive that can go away. The drive of Windows
 * itself never does.
 */
export function folders({ known, all, has, keep, asks = there, home = homedir(), own = process.env.SystemRoot ?? home }) {
  const away = new Set(), kept = new Map(), system = rootOf(own);
  const real = path => (existsSync(path) ? realpathSync.native(resolve(path)) : resolve(path));
  const base = real(home).toLowerCase();

  /** The repository a folder is in, else the folder: they share one history. The home folder and a whole drive hold what does
   * not belong together, also if somebody made a repository of them. And what had a history of its own before a folder above
   * became a repository keeps that: one mistaken `git init` would mix what belongs to many, for good. */
  function look(folder) {
    const full = real(original(folder)).toLowerCase(), below = [];
    for (let at = full; at !== base && at !== dirname(at); at = dirname(at)) {
      if (existsSync(join(at, ".git"))) return below.find(has) ?? at;
      below.push(at);
    }
    return full;
  }

  function projectOf(folder) {
    const path = plain(folder), root = rootOf(path);
    if (away.has(root)) return known(path) ?? all().filter(p => p === path || path.startsWith(inside(p))).sort((a, b) => b.length - a.length)[0] ?? path;
    const project = look(folder);
    if (root !== system && kept.get(path) !== project) {
      kept.set(path, project);
      keep(path, project);
    }
    return project;
  }

  return {
    projectOf,
    /** Whether a project is one that holds what does not belong together. */
    loose: project => project === base || project === dirname(project),
    /** Finds out which drives answer, before anything is asked of these paths. One in the network that is off would hold up
     * everybody for twenty seconds each time. */
    async ready(...paths) {
      for (const root of new Set(paths.filter(p => typeof p === "string" && p).map(rootOf))) {
        if (root === system) continue;
        if (await asks(root)) away.delete(root);
        else away.add(root);
      }
    },
    isAway: path => away.has(rootOf(path)),
  };
}
