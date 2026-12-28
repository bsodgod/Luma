// What agents changed in the databases of IDA. In each chat `guard.mjs` writes that down in a file, and this takes it in.
// A part of `history.mjs`. Which parameter means what differs from tool to tool. So they are read by their names, and what
// cannot be read that way is shown as it came.
import { existsSync, readFileSync, renameSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { csv, plain } from "../findings/findings.mjs";
import { having, small } from "../refusals.mjs";

const DATABASE = /^(database|db|idb|instance|session)(_?id)?$/i;
const PLACE = /^(addr|address|ea|func_addr|func_ea|function|func|start|start_ea)$/i;
const VALUE = /^(name|new|new_name|comment|type|ty|decl|declaration|signature|members|data|asm|value|text)$/i;
/** Names of lists that say nothing about what is in them. */
const LIST = /^(batch|items|edits|patches|queries|decls|results|list|changes)$/i;
const FILES = ["path", "idb_path", "idb", "file", "filename", "input_file", "binary", "module", "name"];
/** So many places of one call are listed, and so long are the texts of one. A chat cuts off what is longer than `CUT`. */
const PLACES = 5000, CUT = 400_000, LONGEST = { new: 4000, why: 400, reply: 4000, code: 100_000 };

const cut = (text, most) => (text.length <= most ? text : `${text.slice(0, most).trimEnd()}…`);
const thing = value => value !== null && typeof value === "object";
const parsed = text => { try { return JSON.parse(text); } catch { return null; } };
/** An answer, which some servers give in parts. */
const answer = text => parsed(text) ?? parsed(`[${text.replaceAll("}\n{", "},{")}]`);
const shown = value => (thing(value) ? JSON.stringify(value) : String(value));
/** A database goes by its id, as it does in `guard.mjs`. */
export const keyOf = db => db.replaceAll("\\", "/").toLowerCase();
const last = path => path.split(/[\\/]/).filter(Boolean).at(-1) ?? "";
const scripted = tool => /^py_|exec|script/i.test(tool);
/** Who asked gave up, and IDA may still be at it. */
const LATE = /\btimed out\b/i;

/** What sort of change a tool makes, for the page. */
export function sortOf(tool) {
  if (scripted(tool)) return "scripts";
  if (/rename/i.test(tool)) return "names";
  if (/comment/i.test(tool)) return "comments";
  if (/type|enum|struct|declare|stack/i.test(tool)) return "types";
  return /patch|put_|bytes|asm/i.test(tool) ? "bytes" : "other";
}

/** Each thing that a call names, with the list it stood in. */
function things(value, list = "") {
  if (Array.isArray(value)) return value.flatMap(one => (Array.isArray(one) ? things(one, list) : [{ one, list }]));
  if (!thing(value)) return [{ one: value, list }];
  if (Object.entries(value).some(([key, inner]) => (PLACE.test(key) || VALUE.test(key)) && !thing(inner))) return [{ one: value, list }];
  return Object.entries(value).filter(([key, inner]) => thing(inner) || (typeof inner === "string" && LIST.test(key))).flatMap(([key, inner]) => things(inner, LIST.test(key) ? list : key));
}

/** Where a thing is, and what it was given. */
function change({ one, list }) {
  if (!thing(one)) {
    const [, ea, text] = /^\s*(0x[0-9a-f]+)\s*[:=]\s*([^]+)$/i.exec(shown(one)) ?? [];
    return { kind: list, ea: ea ?? "", new: text ?? shown(one) };
  }
  const said = Object.entries(one).filter(([, value]) => value !== null && value !== "" && typeof value !== "boolean");
  const take = names => { const at = said.findIndex(([key, value]) => names.test(key) && !thing(value)); return at < 0 ? undefined : said.splice(at, 1)[0][1]; };
  const ea = take(PLACE), kind = take(/^kind$/i), now = take(/^new(_name)?$/i), was = now === undefined ? undefined : take(/^(old|old_name|name|variable)$/i);
  const rest = said.length === 1 && VALUE.test(said[0][0]) ? shown(said[0][1]) : said.map(([key, value]) => `${key}: ${shown(value)}`).join(", ");
  const text = [was === undefined ? now : `${was} → ${now}`, rest].filter(part => part !== undefined && part !== "").join(", ");
  // A number would stand there in decimal.
  return { kind: String(kind ?? list), ea: Number.isSafeInteger(ea) && ea >= 0 ? `0x${ea.toString(16)}` : String(ea ?? ""), new: text };
}

/** What the tool said about each of so many things in a list: "" went well, a text did not, and null is not known. */
function outcomes(reply, list, n, alone) {
  if (!thing(reply)) return Array(n).fill("");
  const wrong = one => {
    if (!thing(one)) return "";
    const why = thing(one.error) ? one.error.message || (Object.keys(one.error).length ? shown(one.error) : "") : one.error;
    if (why && why !== true) return String(why);
    return why || one.ok === false || one.success === false ? "The tool says that it did not work." : "";
  };
  if (wrong(reply)) return Array(n).fill(wrong(reply));
  const all = Array.isArray(reply) ? [["", reply]] : Object.entries(reply).filter(([, value]) => Array.isArray(value));
  const [, said] = all.find(([key]) => key === list) ?? (alone && all.length === 1 ? all[0] : []);
  if (!said || said.length > n) return Array(n).fill(reply.summary?.failed > 0 || reply.failed > 0 ? null : "");
  const each = said.map(wrong);
  // After one that failed, a tool may have stopped.
  return [...each, ...Array(n - said.length).fill(each.some(Boolean) ? null : "")];
}

/** What a call changed, place by place: `ok` is 1, 0, or null if nobody knows. A `lost` one got no answer. */
export function changes({ tool, input, reply, failed, lost }) {
  const none = lost ? `IDA gave no answer. ${reply}` : "";
  if (scripted(tool)) return [{ kind: "", ea: "", new: "", ok: failed ? 0 : null, why: none }];
  if (!thing(input)) return [{ kind: "", ea: "", new: shown(input ?? ""), ok: failed ? 0 : null, why: none }];
  const asked = Object.fromEntries(Object.entries(input).filter(([key]) => !DATABASE.test(key))), said = answer(reply), unread = lost || (!said && reply.length >= CUT);
  const trial = one => thing(one) && (one.dry_run === true || Object.entries(one).some(([key, value]) => LIST.test(key) && trial(value)));
  if (trial(asked)) return [];
  const lists = Map.groupBy(things(asked), one => one.list), found = [];
  for (const [list, all] of lists) {
    const why = failed || unread ? Array(all.length).fill(unread ? null : "") : outcomes(said, list, all.length, lists.size === 1);
    all.forEach((one, i) => found.push({ ...change(one), ok: failed ? 0 : why[i] === null ? null : Number(!why[i]), why: why[i] ?? none }));
  }
  if (!found.length) return [{ kind: "", ea: "", new: Object.keys(asked).length ? JSON.stringify(asked) : "", ok: failed ? 0 : lost ? null : 1, why: none }];
  return found.length <= PLACES ? found : [...found.slice(0, PLACES), { kind: "", ea: "", new: `${found.length - PLACES} more places, which are not listed`, ok: null, why: "" }];
}

/** Which file each database is, from what the tool that lists them said. */
export function listed(reply) {
  const found = [], look = (value, deep) => {
    if (!thing(value) || deep > 6) return;
    if (!Array.isArray(value)) {
      const text = names => { for (const name of names) if (["string", "number"].includes(typeof value[name]) && value[name] !== "") return String(value[name]); };
      const db = text(["id", ...Object.keys(value).filter(key => DATABASE.test(key))]), file = text(FILES);
      if (db && file) found.push({ db: keyOf(db), file, base: text(Object.keys(value).filter(key => /^(image_?base|base|base_address)$/i.test(key))) ?? "" });
    }
    for (const inner of Object.values(value)) look(inner, deep + 1);
  };
  look(answer(reply), 0);
  return found;
}

/** How far a place is from the start of its program, if both are addresses. */
export function offset(ea, base) {
  if (![ea, base].every(text => /^0x[0-9a-f]{1,16}$/i.test(text))) return "";
  const far = BigInt(ea) - BigInt(base);
  return far >= 0n && BigInt(base) > 0n ? `0x${far.toString(16).toUpperCase()}` : "";
}

export function ida({ db, all, one, run, redact, projectOf }) {
  small(db);
  db.exec(`CREATE TABLE IF NOT EXISTS ida_calls(
    id INTEGER PRIMARY KEY, call TEXT NOT NULL UNIQUE, ts INTEGER NOT NULL, project TEXT NOT NULL, chat TEXT NOT NULL, turn INTEGER, who TEXT NOT NULL, model TEXT NOT NULL,
    db TEXT NOT NULL, file TEXT NOT NULL, base TEXT NOT NULL, tool TEXT NOT NULL, sort TEXT NOT NULL, places INTEGER NOT NULL, code TEXT NOT NULL, reply TEXT NOT NULL);
  CREATE INDEX IF NOT EXISTS ida_calls_project ON ida_calls(project, ts);
  CREATE TABLE IF NOT EXISTS ida_log(id INTEGER PRIMARY KEY, call INTEGER NOT NULL, kind TEXT NOT NULL, ea TEXT NOT NULL, new TEXT NOT NULL, ok INTEGER, why TEXT NOT NULL);
  CREATE INDEX IF NOT EXISTS ida_log_call ON ida_log(call, id);
  CREATE INDEX IF NOT EXISTS ida_log_ea ON ida_log(ea);
  CREATE TABLE IF NOT EXISTS ida_files(db TEXT PRIMARY KEY, file TEXT NOT NULL, base TEXT NOT NULL);
  CREATE TABLE IF NOT EXISTS ida_was(id INTEGER PRIMARY KEY, call INTEGER NOT NULL, log INTEGER, ts INTEGER NOT NULL, file TEXT NOT NULL, sum TEXT NOT NULL, base TEXT NOT NULL, kind TEXT NOT NULL, at TEXT NOT NULL,
    was TEXT, now TEXT NOT NULL, state TEXT NOT NULL);
  CREATE TABLE IF NOT EXISTS ida_open(call INTEGER PRIMARY KEY, began INTEGER NOT NULL, late INTEGER NOT NULL);
  CREATE INDEX IF NOT EXISTS ida_was_call ON ida_was(call);
  CREATE INDEX IF NOT EXISTS ida_was_log ON ida_was(log);`);

  const said = (value, most) => cut(redact(typeof value === "string" ? value : shown(value ?? "")), most);

  /** Keeps a line that a chat wrote. `keys` has the names that the history knows some chats by. */
  function keep(line, keys) {
    if (typeof line.lists === "string") {
      for (const { db: id, file, base } of listed(line.lists)) {
        run("INSERT OR REPLACE INTO ida_files VALUES(?,?,?)", id, redact(file), base);
        run("UPDATE ida_calls SET file=?, base=? WHERE db=? AND file=''", redact(file), base, id);
      }
      return 0;
    }
    if (typeof line.id !== "string" || typeof line.tool !== "string") return 0;
    if (line.failed && LATE.test(String(line.reply))) line = { ...line, failed: false, lost: true, reply: "It took too long." };
    const made = changes({ ...line, reply: String(line.reply ?? "") });
    if (!made.length) return 0;
    const chat = Object.hasOwn(keys, line.chat) ? keys[line.chat] : said(line.chat, 200), ts = Number.isSafeInteger(line.at) ? line.at : Date.now(), id = keyOf(said(line.db, 1000));
    const turn = one("SELECT id, project FROM turns WHERE chat=? AND ts<=? ORDER BY id DESC LIMIT 1", chat, ts), known = one("SELECT file, base FROM ida_files WHERE db=?", id);
    const code = scripted(line.tool) ? Object.entries(Object(line.input)).filter(([key]) => !DATABASE.test(key)).map(([key, value]) => (key === "code" ? shown(value) : `${key}: ${shown(value)}`)).join("\n") : "";
    const { changes: added, lastInsertRowid } = run("INSERT OR IGNORE INTO ida_calls(call, ts, project, chat, turn, who, model, db, file, base, tool, sort, places, code, reply) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
      line.id, ts, turn?.project ?? projectOf(String(line.cwd ?? "")), chat, turn?.id ?? null, said(line.agent, 200), said(line.model, 200), id, known?.file ?? "", known?.base ?? "", said(line.tool, 200), sortOf(line.tool), made.length, said(code, LONGEST.code), line.lost ? "" : said(line.reply, LONGEST.reply));
    // It was taken in before, by a window that ended too soon to take the file away.
    if (!added) return 0;
    for (const it of made) run("INSERT INTO ida_log(call, kind, ea, new, ok, why) VALUES(?,?,?,?,?,?)", lastInsertRowid, said(it.kind, 60), said(it.ea, 400), said(it.new, LONGEST.new), it.ok, said(it.why, LONGEST.why));
    // The plugin in IDA is asked what stood there before. What a late script did cannot be told from what others did.
    if (Number.isSafeInteger(line.from) && line.from > 0 && !(line.lost && ["scripts", "other"].includes(sortOf(line.tool)))) run("INSERT INTO ida_open VALUES(?,?,?)", lastInsertRowid, line.from, Number(line.lost === true));
    return made.length;
  }

  /** Which changes a page or a file is about. `skip` leaves out one of the filters. */
  function where({ cwd, query = "", sort = "", db: id = "", chat = "", agent = "", since = 0 }, skip = "") {
    const parts = ["c.project=?"], args = [projectOf(cwd)], add = (name, text, ...values) => { if (name !== skip) { parts.push(text); args.push(...values); } };
    if (sort === "failed") add("sort", "l.ok=0"); else if (sort) add("sort", "c.sort=?", sort);
    if (id) add("db", "c.db=?", id);
    if (chat) add("chat", "c.chat=?", chat);
    if (agent) add("agent", "c.who || '|' || c.model=?", agent);
    if (since) add("since", "c.ts>=?", since);
    for (const word of String(query).split(/\s+/).filter(Boolean).slice(0, 12)) {
      add("query", ...having("(l.ea || ' ' || l.new || ' ' || l.kind || ' ' || c.tool || ' ' || c.file || ' ' || c.code)", word));
    }
    return [`FROM ida_calls c JOIN ida_log l ON l.call=c.id WHERE ${parts.join(" AND ")}`, args];
  }
  // At the start of a function a comment can stand in two places. What counts is the one that was there.
  const BEFORE = "(SELECT w.was FROM ida_was w WHERE w.log=l.id AND w.state!='no' ORDER BY w.was='', w.id LIMIT 1) AS before";
  const LINE = `SELECT l.id, l.kind, l.ea, l.new, l.ok, l.why, c.ts, c.tool, c.sort, c.db, c.file, c.chat, c.who, c.model, ${BEFORE}`, ORDER = "ORDER BY c.ts DESC, c.id DESC, l.id";
  /** A line as the list has it. */
  const brief = l => ({ ...l, new: cut(l.new, 200), before: l.before === null ? null : cut(l.before, 200) });
  /** What changed in IDA by this line of a call, or in the time of a call that names no places, and how much more that was.
   * With `none` the plugin in IDA looked, and nothing that it knows of changed. */
  function sides(call, id) {
    const whose = one("SELECT 1 AS yes FROM ida_was WHERE log=? LIMIT 1", id) ? ["log=?", id] : ["log IS NULL AND call=?", call];
    const was = all(`SELECT kind, at, was, now, state FROM ida_was WHERE ${whose[0]} AND state IN ('done','maybe','plan') ORDER BY id LIMIT 200`, whose[1]);
    const { n } = one(`SELECT count(*) AS n FROM ida_was WHERE ${whose[0]} AND state IN ('done','maybe','plan')`, whose[1]), rest = one("SELECT now FROM ida_was WHERE call=? AND state='seen'", call);
    return { was: was.map(({ state, ...w }) => ({ ...w, was: w.was === null ? null : cut(w.was, LONGEST.new), now: cut(w.now, LONGEST.new), maybe: state === "maybe" })), more: n - was.length + Number(rest?.now ?? 0), none: Boolean(rest) && !n };
  }

  const ops = {
    /** Takes in what the chats wrote. Whoever writes at this moment still has the file, so it is put aside first and read the next time. */
    ida_take({ folder, keys = {} }) {
      const file = join(folder, "changes.jsonl"), aside = join(folder, "taken.jsonl");
      let lines = [], n = 0;
      if (existsSync(aside)) {
        lines = readFileSync(aside, "utf8").split("\n").map(parsed).filter(thing);
        db.exec("BEGIN");
        try {
          for (const line of lines) {
            try {
              n += keep(line, keys);
            } catch (error) {
              if (error.code === "ERR_SQLITE_ERROR") throw error;
              // It may be nested deeper than can be read. It is listed without what was set, and must not hold up the others.
              n += keep({ ...line, input: "", reply: "" }, keys);
            }
          }
          db.exec("COMMIT");
        } catch (error) {
          db.exec("ROLLBACK");
          throw error;
        }
        unlinkSync(aside);
      }
      try {
        if (existsSync(file)) renameSync(file, aside);
      } catch {
        // Something else has it open. The next time will do, and what was taken in now counts.
      }
      return { lines: lines.length, changes: n };
    },
    /** What the page lists, and what there is to pick from. */
    ida_changes({ most = 300, ...asked }) {
      const project = projectOf(asked.cwd), [from, args] = where(asked), [any, some] = where(asked, "sort");
      const counts = Object.fromEntries(all(`SELECT c.sort, count(*) AS n ${any} GROUP BY c.sort`, ...some).map(s => [s.sort, s.n]));
      const { n, bad } = one(`SELECT count(*) AS n, coalesce(sum(l.ok=0), 0) AS bad ${any}`, ...some), { found } = one(`SELECT count(*) AS found ${from}`, ...args);
      const tally = (what, more = "''") => all(`SELECT ${what} AS id, ${more} AS name, sum(places) AS n FROM ida_calls WHERE project=? GROUP BY 1 ORDER BY max(ts) DESC LIMIT 200`, project);
      const chats = tally("chat", "(SELECT prompt FROM turns t WHERE t.chat=ida_calls.chat ORDER BY t.id LIMIT 1)").map(c => ({ ...c, name: cut(String(c.name ?? "").trim().split("\n")[0], 60) }));
      return {
        list: all(`${LINE} ${from} ${ORDER} LIMIT ?`, ...args, most).map(brief), found, total: one("SELECT coalesce(sum(places), 0) AS n FROM ida_calls WHERE project=?", project).n,
        files: Object.fromEntries(all("SELECT db, file FROM ida_files ORDER BY rowid DESC LIMIT 500").map(f => [f.db, f.file])), counts: { ...counts, "": n, failed: bad }, dbs: tally("db", "max(file)"), chats, agents: tally("who || '|' || model"),
      };
    },
    /** One, with the call it was made by. A request's own `id` is taken, so it goes by `change`. */
    ida_change({ change: id, cwd = "" }) {
      // A phone sees only the folder that is open.
      const [only, project] = cwd ? ["AND c.project=?", [projectOf(cwd)]] : ["", []];
      const it = one(`${LINE}, c.id AS call, c.base, c.code, c.reply, c.turn FROM ida_calls c JOIN ida_log l ON l.call=c.id WHERE l.id=? ${only}`, Number(id) || 0, ...project);
      if (!it) return null;
      const { call, base, turn, ...rest } = it, t = turn && one("SELECT * FROM turns WHERE id=?", turn);
      const others = it.ea ? all(`${LINE} FROM ida_log l JOIN ida_calls c ON c.id=l.call WHERE l.ea=? COLLATE NOCASE AND c.db=? AND l.id!=? ${only} ${ORDER} LIMIT 20`, it.ea, it.db, it.id, ...project).map(brief) : [];
      return {
        ...rest, ...sides(call, it.id), offset: offset(it.ea, base), others,
        said: t ? { ref: `turn:${t.id}`, chat: t.chat, prompt: t.prompt, text: "", when: t.ts, before: one("SELECT count(*) AS n FROM turns WHERE chat=? AND prompt=? AND id<?", t.chat, t.prompt, t.id).n } : null,
      };
    },
    /** How many places a chat changed in a database, for the question before many more. */
    ida_count: ({ chat, db: id }) => one("SELECT coalesce(sum(places), 0) AS n FROM ida_calls WHERE chat=? AND db=?", chat, keyOf(id)).n,
    /** Writes what the page shows into a table. `titles` has the names of the chats. */
    ida_export({ file, titles = {}, ...asked }) {
      const [from, args] = where(asked), worked = { 1: "yes", 0: "no" };
      const rows = all(`${LINE}, c.code, c.base ${from} ORDER BY c.ts, c.id, l.id`, ...args).map(l => ({
        time: new Date(l.ts).toISOString(), database: plain(l.file || l.db), tool: l.tool, kind: l.kind, address: l.ea, offset: offset(l.ea, l.base), set_to: plain(l.sort === "scripts" ? "ran a script, changes unknown" : l.new),
        worked: worked[l.ok] ?? "unknown", error: plain(l.why), chat: titles[l.chat] ?? "", agent: l.who, model: l.model, script: plain(l.code),
      }));
      writeFileSync(file, csv(rows, ["time", "database", "tool", "kind", "address", "offset", "set_to", "worked", "error", "chat", "agent", "model", "script"]));
      return { saved: rows.length };
    },
    ida_drop({ cwd }) {
      const project = projectOf(cwd);
      for (const table of ["ida_was", "ida_open"]) run(`DELETE FROM ${table} WHERE call IN (SELECT id FROM ida_calls WHERE project=?)`, project);
      run("DELETE FROM ida_log WHERE call IN (SELECT id FROM ida_calls WHERE project=?)", project);
      return Number(run("DELETE FROM ida_calls WHERE project=?", project).changes);
    },
  };
  /** That something was changed stays, but not the words of the message that is forgotten. */
  const forget = turn => run("UPDATE ida_calls SET turn=NULL, code='', reply='' WHERE turn=?", turn);
  const forgetAll = project => run("UPDATE ida_calls SET turn=NULL, code='', reply='' WHERE project=?", project);
  return { ops, forget, forgetAll, where };
}
