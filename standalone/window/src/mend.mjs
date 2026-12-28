// Keeps the history's file in order: saves what can still be read out of a damaged one, and takes out for good what was
// deleted. `history.mjs` loads it.
import { closeSync, existsSync, openSync, readSync, readdirSync, renameSync, rmSync, statSync, statfsSync, truncateSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { DatabaseSync } from "node:sqlite";

/** All that belongs to a file of SQLite. Without the file itself the others mean nothing, so its name is changed first. */
const ENDINGS = ["", "-wal", "-shm", "-journal"];
/** What the new file is called until all is in it. */
const NEW = ".new";
/** The numbers of messages go on this far above the highest one known, for chats, Undo and swarms name messages by them. */
const APART = 10_000, UNKNOWN = 1_000_000;
/** What the person hears of, by its table. */
const TOLD = [["turns WHERE origin NOT LIKE '.%'", "message"], ["brought_chats", "old chat"], ["findings", "finding"], ["jobs_many", "list"]];
/** The indexes of words. They hold what was deleted until they are put together anew. */
const WORDS = ["search", "brought_words", "finding_words"];
/** What is not taken over: the indexes are made anew, notes are read again, and `mended` is this file's own. */
const LEFT = /^sqlite_|_(?:data|idx|content|docsize|config)$|^(?:places|notes|mended)$/;
/** So much of the disk stays free while the file is written anew. */
const SPARE = 200 * 2 ** 20;

const FULL = "The file with your saved messages is damaged, and the disk is too full to save what can still be read. Make room, then press Start again.";
const HELD = "The file with your saved messages is damaged, and another program holds it, so Luma cannot save what can still be read. Close that program, then press Start again.";

/** SQLite calls the file malformed (11), or no database (26). That it is locked (5) or the disk is full (13) is no damage. */
export const damaged = error => [11, 26].includes(error?.errcode & 255);

/** The words of such an error are for the person as they are. */
const told = words => Object.assign(new Error(words), { told: true });
const named = text => `"${text.replaceAll('"', '""')}"`;
const count = (n, what) => `${n.toLocaleString("en-US")} ${what}${n === 1 ? "" : "s"}`;
const listed = parts => (parts.length > 1 ? `${parts.slice(0, -1).join(", ")} and ${parts.at(-1)}` : parts[0]);
const remove = (file, endings = ENDINGS) => endings.forEach(end => rmSync(file + end, { force: true }));
const sizeOf = file => ENDINGS.reduce((sum, end) => sum + (statSync(file + end, { throwIfNoEntry: false })?.size ?? 0), 0);
/** How many bytes the disk of a file has left. */
export const room = file => {
  const { bavail, bsize } = statfsSync(dirname(file), { bigint: true });
  return Number(bavail * bsize);
};

/** Gives a file another name with all that belongs to it, or changes nothing. */
function rename(from, to) {
  const done = [];
  try {
    for (const end of ENDINGS.filter(end => existsSync(from + end))) {
      renameSync(from + end, to + end);
      done.push(end);
    }
  } catch (error) {
    for (const end of done) renameSync(to + end, from + end);
    throw error;
  }
}

/** SQLite reads nothing at all of a file that is shorter than its first page says. So what was cut off comes back empty,
 * unless that number is a part of the damage: then there is no room for so much. */
function lengthen(file, free) {
  const head = Buffer.alloc(100), at = openSync(file, "r");
  try {
    readSync(at, head, 0, 100, 0);
  } finally {
    closeSync(at);
  }
  if (head.toString("latin1", 0, 15) !== "SQLite format 3") return;
  // 65536 does not fit in there.
  const page = head.readUInt16BE(16) === 1 ? 65536 : head.readUInt16BE(16), whole = page * head.readUInt32BE(28);
  const { size } = statSync(file);
  if (size < whole && whole - size < free) truncateSync(file, whole);
}

/** Gives each row of a table that can be read to `take`, some of them twice. `key` is for a table that has no numbers. */
function rows(db, table, key, take) {
  let first, last;
  /** Goes on until a row cannot be read, and says whether there was none of those. */
  const read = (sql, ...args) => {
    first = last = undefined;
    let all;
    for (;;) {
      let next;
      try {
        all ??= db.prepare(sql).iterate(...args);
        next = all.next();
      } catch {
        return false;
      }
      if (next.done) return true;
      last = next.value.at_;
      first ??= last;
      take(next.value);
    }
  };
  if (key) return void (read(`SELECT * FROM ${named(table)}`) || read(`SELECT * FROM ${named(table)} ORDER BY ${key.map(k => `${named(k)} DESC`).join(", ")}`));
  const from = `SELECT rowid AS at_, * FROM ${named(table)}`;
  if (read(`${from} ORDER BY rowid DESC`)) return;
  // All after the last damaged place is here now. The rest comes from the front, past each other place.
  const most = last ?? Number.MAX_SAFE_INTEGER;
  for (let at = 0, step = 1; at < most;) {
    const well = read(`${from} WHERE rowid>=? AND rowid<? ORDER BY rowid`, at, most), [start, end] = [first, last];
    // The step before this one may have been too long.
    if (start !== undefined && step > 1) read(`${from} WHERE rowid<? ORDER BY rowid DESC`, start);
    if (well) return;
    step = end === undefined ? step * 2 : 1;
    at = (end ?? at) + step;
  }
}

/** Writes all that can be read of the file `from` into the new file `to`, and the words for the person with it. `name` is what
 * the damaged one will be called. */
function save(from, to, name) {
  const old = new DatabaseSync(from, { readOnly: true, defensive: false }), now = new DatabaseSync(to);
  try {
    // Without this SQLite reads nothing at all if one line in its list of tables is damaged. Newer versions of Node allow it only if they are told so above.
    old.exec("PRAGMA writable_schema = ON");
    const tables = [], ask = sql => { try { return Number(Object.values(old.prepare(sql).get())[0]); } catch { return 0; } };
    rows(old, "sqlite_master", null, t => tables.push(t));
    now.exec("BEGIN");
    const kept = tables.filter(t => t.type === "table" && /^CREATE TABLE/i.test(t.sql) && !LEFT.test(t.name));
    for (const { name, sql } of new Map(kept.map(t => [t.name, t])).values()) {
      now.exec(sql);
      const key = /WITHOUT\s+ROWID\s*$/i.test(sql) ? now.prepare("SELECT name FROM pragma_table_info(?) WHERE pk>0 ORDER BY pk").all(name).map(c => c.name) : null;
      let put;
      rows(old, name, key, ({ at_: at, ...row }) => {
        const all = at === undefined ? row : { rowid: at, ...row };
        put ??= now.prepare(`INSERT OR IGNORE INTO ${named(name)}(${Object.keys(all).map(c => (c === "rowid" ? c : named(c))).join(", ")}) VALUES(${Object.keys(all).map(() => "?").join(", ")})`);
        put.run(...Object.values(all));
      });
    }
    const has = table => now.prepare("SELECT 1 AS yes FROM sqlite_master WHERE name=?").get(table.split(" ")[0]);
    const highest = [["turns", "id"], ["refusals", "turn"], ["asked", "turn"]].filter(([table]) => has(table)).map(([table, column]) => now.prepare(`SELECT max(${column}) AS n FROM ${table}`).get().n ?? 0);
    // Nobody has a billion messages: such a number is a part of the damage.
    const last = Math.max(0, ...[ask("PRAGMA user_version"), ...highest].filter(n => n < 1e9));
    const saved = TOLD.map(([table, what]) => [has(table) ? now.prepare(`SELECT count(*) AS n FROM ${table}`).get().n : 0, what]), some = saved.filter(([n]) => n > 0).map(([n, what]) => count(n, what));
    now.exec("CREATE TABLE mended(say TEXT NOT NULL)");
    now.prepare("INSERT INTO mended VALUES(?)").run(words(saved[0][0] > 0, some, name));
    now.exec(`PRAGMA user_version = ${last > 0 ? last + APART : UNKNOWN}; COMMIT`);
  } finally {
    old.close();
    now.close();
  }
}

/** What the person hears of it: whether there are messages, `some` of what was saved, and the damaged file's name. */
function words(messages, some, name) {
  const where = `The damaged file is kept as ${name}. Settings shows it under “OMP and Vault”.`;
  if (messages) return `The file with your saved messages was damaged. Luma saved what could still be read: ${listed(some)}. ${where}`;
  if (some.length) return `The file with your saved messages was damaged, and none of the messages in it could be read. Your chats are still there. Luma saved the rest: ${listed(some)}. ${where}`;
  return `The file with your saved messages was damaged, and nothing in it could be read, so Luma began a new one. Your chats are still there. ${where}`;
}

/** The damaged files that lie beside this one. */
export const asides = file => readdirSync(dirname(file)).filter(name => name.startsWith(`${basename(file, ".db")}.damaged-`) && name.endsWith(".db"));

/** Ends what `mend` began, if Luma ended in the middle of it. The damaged file has another name only once the new one is
 * whole. Before the file is opened. */
export function settle(file) {
  if (existsSync(file) || !existsSync(file + NEW)) return remove(file + NEW);
  // This belonged to the damaged one, and SQLite would take it for a part of the new one.
  remove(file, ENDINGS.slice(1));
  rename(file + NEW, file);
}

/** Sets a damaged file aside and puts a new one in its place, with all that can still be read. Nothing is deleted, and until
 * all is in the new one, nothing changes. Its table `mended` has the words for the person. What this throws is for the
 * person too, if it says so (`told`). */
export function mend(file, free = room(file)) {
  if (free < sizeOf(file) * 1.2) throw told(FULL);
  const day = new Date().toLocaleString("sv-SE").replace(/\D+/g, "-"), taken = name => existsSync(join(dirname(file), name));
  let name = `${basename(file, ".db")}.damaged-${day}.db`;
  for (let n = 2; taken(name); n++) name = `${basename(file, ".db")}.damaged-${day}-${n}.db`;
  const aside = join(dirname(file), name);
  remove(file + NEW);
  lengthen(file, free);
  try {
    save(file, file + NEW, name);
  } catch (error) {
    remove(file + NEW);
    throw (error.errcode & 255) === 13 ? told(FULL) : error;
  }
  try {
    rename(file, aside);
    try {
      renameSync(file + NEW, file);
    } catch (error) {
      rename(aside, file);
      throw error;
    }
    // To read it made these, if they are empty.
    if (!statSync(`${aside}-wal`, { throwIfNoEntry: false })?.size) remove(aside, ENDINGS.slice(1));
  } catch (error) {
    console.error(error);
    remove(file + NEW);
    throw told(HELD);
  }
}

/** Notes that something was deleted whose words are still in the file. It goes with what deletes them, so it is not lost. */
export const untidy = run => run("INSERT OR REPLACE INTO brought_rules VALUES('shrink', 1)");

/** Takes what was deleted out of the file for good, which makes it small too. `free` gives how much room there is. Gives why
 * that has to wait for a later start: the disk is "full", or another program "held" the file. */
export function tidy({ db, run, free }) {
  try {
    const there = db.prepare("SELECT name FROM sqlite_master WHERE name IN (SELECT value FROM json_each(?))").all(JSON.stringify(WORDS));
    for (const { name } of there) db.exec(`INSERT INTO ${name}(${name}) VALUES('optimize')`);
    const { bytes } = db.prepare("SELECT (page_count - freelist_count) * page_size AS bytes FROM pragma_page_count, pragma_freelist_count, pragma_page_size").get();
    if (free() < 2 * bytes + SPARE) return "full";
    db.exec("VACUUM");
    // Until then the words are still in the file itself.
    if (db.prepare("PRAGMA wal_checkpoint(TRUNCATE)").get().busy) return "held";
    run("DELETE FROM brought_rules WHERE name='shrink'");
    return "";
  } catch (error) {
    console.error(error);
    return (error.errcode & 255) === 13 ? "full" : "held";
  }
}
