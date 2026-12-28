// What Luma puts into IDA for the person: what stood there before, what was set, and what is not known yet. It is written
// down before anything is written into IDA, so that it can be put back, also after a crash. For the changes of agents the
// plugin in IDA tells what stood there before, and that is kept beside them. A part of `history.mjs`.
// It also keeps agents away meanwhile. Addresses stay text, for JSON's numbers are too small for 64 bits.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, unlinkSync, writeFileSync } from "node:fs";
import { uptime } from "node:os";
import { dirname, join } from "node:path";
import { buildOf } from "../findings/findings.mjs";
import { keyOf } from "../idalog/ida.mjs";

/** The hold that `guard.mjs` looks for, and after how many seconds without a sign of life one is out of date there. */
const NAME = createHash("sha256").update("luma").digest("hex").slice(0, 16), KEPT = 600;
/** Whoever holds a file for a moment longer than this is not just writing it. */
const WRITING = 10_000;
const ended = pid => { try { process.kill(pid, 0); return false; } catch (error) { return error.code === "ESRCH"; } };

/** Luma's turn to change databases, in the same files in which agents take theirs. See `hand` in `guard.mjs`. */
export function hold(folder) {
  const all = () => readdirSync(folder).map(file => file.match(/^([0-9a-f]{16})\.(\d+)\.lock$/)).filter(Boolean).map(([file, name, n]) => ({ file, name, n: Number(n) })).sort((a, b) => b.n - a.n);
  /** The next word of Luma's own. Nobody else writes under this name, so the highest number is the last one here. */
  const say = who => {
    const old = all().filter(it => it.name === NAME), path = join(folder, `${NAME}.${(old[0]?.n ?? 0) + 1}.lock`);
    try { writeFileSync(path, JSON.stringify(who), { flag: "wx" }); } catch (error) { try { unlinkSync(path); } catch { /* It is not there. */ } throw error; }
    for (const { file } of old) try { unlinkSync(join(folder, file)); } catch { /* Next time. */ }
  };
  const mine = db => ({ id: "luma", pid: process.pid, up: uptime(), chat: "you", agent: "", db });
  /** The agents that change something now. Who that is cannot be read while the file is being written. */
  const agents = () => {
    if (!existsSync(folder)) return [];
    const seen = new Set([NAME]);
    return all().filter(it => !seen.has(it.name) && seen.add(it.name)).map(({ file }) => {
      try { return JSON.parse(readFileSync(join(folder, file), "utf8")); } catch { /* Below. */ }
      try { return Date.now() - statSync(join(folder, file)).mtimeMs < WRITING ? { pid: process.pid, up: uptime(), chat: "", agent: "", db: "" } : { free: true }; } catch { return { free: true }; }
    }).filter(who => !who.free && !ended(who.pid) && uptime() - who.up < KEPT && uptime() - who.up > -5);
  };
  return {
    agents,
    /** Says that it is Luma's turn, and then looks. An agent does it the same way round, so one of them always sees the other.
     * Gives back who is in the way. */
    take(db, other = () => false) {
      mkdirSync(folder, { recursive: true });
      say(mine(db));
      const who = agents().find(it => !other(it.db));
      if (who) this.free();
      return who ?? null;
    },
    again: db => say(mine(db)),
    /** Nothing may keep this from ending. Where that cannot be said, because the disk is full, the words before it go. */
    free() {
      const own = existsSync(folder) ? all().filter(it => it.name === NAME) : [];
      if (own.length) try { say({ free: true }); } catch { for (const { file } of own) try { unlinkSync(join(folder, file)); } catch { /* It is out of date after a while. */ } }
    },
  };
}

/** Whether both name the same database, as `same_file` in `goto/spots.rs` has it. A name without its folder never does. */
export function sameFile(a, b) {
  const [x, y] = [a, b].map(path => path.replace(/\.(?:i64|idb)$/i, "").replaceAll("\\", "/").toLowerCase());
  return x.includes("/") && x === y;
}

/** An address as this looks it up, or "" for what is none. */
const placed = ea => (/^0x[0-9a-f]{1,16}$/i.test(ea) ? `0x${BigInt(ea).toString(16)}` : "");
/** What lies inside a function has no name of the database's. */
const INSIDE = /local|stack|var|param|arg/i;
/** What these put back belongs to whoever set it first. */
const BACK = ["undo", "take back"];
/** What a change of Luma's own is called on the page. */
const SAID = { name: "name", type: "function", bytes: "bytes" };
/** What Luma says about the places that it did not come to. See `NOT_WRITTEN` in `mod.rs`. */
const REST = "It was not written.";
const KEY = "It looks like it holds a key, so it was left out.";
const cut = (text, most) => (text.length <= most ? text : `${text.slice(0, most).trimEnd()}…`);

/** The sorts of changes on the page, with what they are in IDA. */
const KINDS = { names: ["name"], comments: ["cmt", "rcmt", "fcmt", "rfcmt"], types: ["type"], bytes: ["bytes"] };
const sortOf = kind => Object.keys(KINDS).find(sort => KINDS[sort].includes(kind)) ?? "types";
/** A call that names no places. */
const wide = sort => sort === "scripts" || sort === "other";
/** So many places are kept of a call, and so many are taken back at once. Whoever is not answered for a day is not asked about again. */
const MOST = 5000, DAY = 86_400_000;
/** IDA's own mark on a name is not a part of it. */
const bare = text => String(text ?? "").replace(/^auto /, "");
const number = text => {
  const hex = /^0x([0-9a-f]+)$/i.exec(text) ?? /^(?:sub|loc|off|unk|byte|word|dword|qword)_([0-9a-f]+)$/i.exec(text);
  return hex ? BigInt(`0x${hex[1]}`) : null;
};
const flat = text => bare(text).replace(/\r\n/g, "\n").trim();
const same = (a, b) => flat(a) === flat(b);
/** Whether this text of a call stands there now. A very long one is kept without its end. */
const stands = (text, now) => same(text, now) || (text.length > 3000 && text.endsWith("…") && flat(now).startsWith(flat(text.slice(0, -1))));

/**
 * What of all that changed in IDA belongs to this call: [{ ...change, log, state }]. `rows` are the call's lines in ida_log.
 * A script names no places, so all that changed in its time is its, unless somebody else was at work then.
 */
export function joined(call, rows, changes) {
  const inTime = changes.filter(it => !it.person && it.t >= call.began && it.t <= call.ts);
  if (wide(call.sort)) {
    const state = new Set(inTime.map(it => it.turn)).size > 1 ? "maybe" : "done";
    return call.late ? [] : inTime.map(it => ({ ...it, log: null, state }));
  }
  // A name is there only once in a database. So it is found also where the tool was given an address inside the function.
  const names = new Map(rows.filter(row => !INSIDE.test(row.kind)).map(row => [bare(row.new.split(" → ").at(-1)).trim(), row]));
  const placed = rows.map(row => ({ row, ea: number(row.ea) })), at = Map.groupBy(placed, it => it.ea), unplaced = at.get(null) ?? [];
  return inTime.filter(it => KINDS[call.sort].includes(it.kind)).flatMap(it => {
    const from = BigInt(it.at), end = it.kind === "type" && it.end ? BigInt(it.end) : from + BigInt(it.kind === "bytes" ? it.now.length / 2 : 1);
    const set = ({ row }) => (call.tool.includes("append") ? it.now.trimEnd().endsWith(row.new.trimEnd()) : stands(row.new, it.now));
    // A place that was given by a name has no number here. Its words have to do.
    const found = it.kind === "name" ? { row: names.get(bare(it.now).trim()) }
      : sortOf(it.kind) === "comments" ? [...(at.get(from) ?? []), ...unplaced].find(set)
      : placed.find(({ ea }) => ea !== null && ea >= from && ea < end);
    return found?.row ? [{ ...it, log: found.row.id, state: "done" }] : [];
  });
}

/** Where one place goes back to. `all` is everything known of it, oldest first; `mine` says which of that is taken back. */
export function chain(all, mine) {
  const last = all.findLastIndex(mine);
  if (last < 0) return null;
  let first = last;
  while (first > 0 && mine(all[first - 1]) && same(all[first].was, all[first - 1].now)) first--;
  return { now: all[last].now, back: all[first].was, later: all.slice(last + 1).at(-1) ?? null, over: all.slice(0, first).some(mine) };
}

export function hand({ db, file, all, one, run, redact, projectOf, where }) {
  const turn = hold(join(dirname(file), "ida")), SORTS = Object.keys(KINDS), OF = "SELECT id FROM ida_calls WHERE call IN (?,?,?,?)", calls = go => SORTS.map(sort => `${go}:${sort}`);
  /** The database that Luma writes into now. */
  let held = "";
  const leave = () => { held = ""; turn.free(); };
  /** Does all of it or nothing. If the disk is full SQLite has gone back already, and says so when it is told to. */
  const whole = work => {
    db.exec("BEGIN");
    try { const came = work(); db.exec("COMMIT"); return came; } catch (error) { try { db.exec("ROLLBACK"); } catch { /* It has. */ } throw error; }
  };

  /** The file of a database, as far as an agent asked IDA for that. */
  const fileOf = (id, known) => known || one("SELECT file FROM ida_files WHERE db=?", id)?.file || (/[\\/]/.test(id) ? id : "");
  /** Whether what an agent holds is known to be another database than this one. */
  const other = database => id => { const path = fileOf(id, ""); return path !== "" && !sameFile(path, database); };

  /** Writes down what is about to be set, and gives the ids of it, without one for what is left out. */
  function planned({ cwd, go, tool, chat = "you", database, sum, base, places }) {
    const known = all("SELECT db, file FROM ida_files ORDER BY rowid DESC").find(f => sameFile(f.file, database))?.db ?? keyOf(database), now = Date.now(), made = {};
    const call = sort => (made[sort] ??= Number(run("INSERT INTO ida_calls(call, ts, project, chat, who, model, db, file, base, tool, sort, places, code, reply) VALUES(?,?,?,?,'You','',?,?,?,?,?,?,'','')",
      `${go}:${sort}`, now, projectOf(cwd), chat, known, database, base, tool, sort, places.filter(p => sortOf(p.kind) === sort).length).lastInsertRowid));
    return places.map(({ kind, ea, was, new: set }) => {
      const of = call(sortOf(kind)), secret = [was, set].some(text => redact(text) !== text);
      const log = run("INSERT INTO ida_log(call, kind, ea, new, ok, why) VALUES(?,?,?,?,?,?)", of, SAID[kind] ?? "comment", ea, redact(set).replace(/^auto /, ""), secret ? 0 : null, secret ? KEY : "").lastInsertRowid;
      const { lastInsertRowid } = run("INSERT INTO ida_was(call, log, ts, file, sum, base, kind, at, was, now, state) VALUES(?,?,?,?,?,?,?,?,?,?,?)", of, log, now, database, sum, base, kind, ea, secret ? null : was, secret ? "" : set, secret ? "no" : "plan");
      return secret ? null : Number(lastInsertRowid);
    });
  }

  /** Writes what the plugin in IDA saw beside the calls that did it. */
  function past(id, { file: database, sum, base, since, lost, changes }) {
    const call = one("SELECT o.began, o.late, c.id, c.ts, c.sort, c.tool, c.file, c.base FROM ida_open o JOIN ida_calls c ON c.id=o.call WHERE o.call=?", id);
    if (!call) return 0;
    const knows = changes && !lost && call.began >= since, rows = knows ? all("SELECT id, kind, ea, new, ok FROM ida_log WHERE call=? ORDER BY id", id) : [];
    const found = knows ? joined({ ...call, ts: call.late ? Infinity : call.ts }, rows, changes) : [];
    for (const it of found.slice(0, MOST)) {
      // The type of data is no declaration of a function, and it cannot be put back.
      const kind = it.kind === "type" && !it.end ? "data" : it.kind, secret = [it.was, it.now].some(text => redact(text) !== text);
      run("INSERT INTO ida_was(call, log, ts, file, sum, base, kind, at, was, now, state) VALUES(?,?,?,?,?,?,?,?,?,?,?)", id, it.log, it.t, database, sum, base, kind, it.at, secret ? null : it.was, redact(it.now), it.state);
    }
    // What stands there now counts more than what the tool said of it.
    for (const log of new Set(found.map(it => it.log))) if (log !== null) run("UPDATE ida_log SET ok=1 WHERE id=?", log);
    const rest = Math.max(0, found.length - MOST);
    if (knows && (rest || wide(call.sort) && !found.length)) run("INSERT INTO ida_was(call, log, ts, file, sum, base, kind, at, was, now, state) VALUES(?,NULL,?,?,?,?,'','',NULL,?,'seen')", id, call.ts, database, sum, base, String(rest));
    if (found.length) run("UPDATE ida_calls SET base=CASE base WHEN '' THEN ? ELSE base END, file=CASE file WHEN '' THEN ? ELSE file END WHERE id=?", base, database, id);
    // What came too late may still come, but not in an IDA that was started since.
    if (found.length || !call.late || changes && call.began < since) run("DELETE FROM ida_open WHERE call=?", id);
    return found.length;
  }

  /** The changes that are to be taken back, by the filters of the page, by one of them, or by one and all after it. */
  function picked({ only = 0, after = 0, ...filters }) {
    const [from, args] = where(filters), first = after ? one("SELECT c.ts, c.id FROM ida_log l JOIN ida_calls c ON c.id=l.call WHERE l.id=?", after) : null;
    const more = only ? ["AND l.id=?", only] : first ? ["AND (c.ts, c.id, l.id) >= (?,?,?)", first.ts, first.id, after] : after ? ["AND 0"] : [""];
    return all(`SELECT l.id, l.call, l.ok ${from} ${more[0]}`, ...args, ...more.slice(1));
  }
  const WAS = "SELECT w.id, w.call, w.log, w.ts, w.file, w.sum, w.base, w.kind, w.at, w.was, w.now, w.state, c.chat, c.who, c.ts AS set_at FROM ida_was w JOIN ida_calls c ON c.id=w.call WHERE w.state IN ('done','maybe')";
  const program = w => `${w.file.toLowerCase()}|${w.sum}|${w.base}`;
  /** The place where one thing is, for all that is known of it. The comments of one address go together below. */
  const spot = w => `${w.kind} ${placed(w.at)}`;
  /** One entry of the list: what is to be put back at a place, and who set it. */
  function entry(ever, mine) {
    const it = chain(ever, mine), last = ever.findLast(mine), { later } = it;
    return { ea: last.at, sets: [{ kind: last.kind, was: it.now, new: it.back }], chat: last.chat, who: last.who, when: last.set_at, later: later && { chat: later.chat, who: later.who, now: bare(later.now) }, over: it.over, maybe: ever.some(w => mine(w) && w.state === "maybe"), log: last.log };
  }

  const ops = {
    /** The findings with these numbers, whole. A field has its offset in a structure where others have their place. */
    hand_findings: ({ ids }) => all("SELECT f.* FROM json_each(?) j JOIN findings f ON f.id=j.value ORDER BY j.key", JSON.stringify(ids)).map(f => ({
      name: f.name, claim: f.claim, kind: f.kind, status: f.status, doubt: f.doubt !== "", program: f.program, version: buildOf(f.build).version, sum: buildOf(f.build).sum, rva: f.rva && f.kind !== "field" ? `0x${BigInt(`0x${f.rva}`).toString(16)}` : "", base: f.base_known === 1,
    })),
    /** Which names and comments agents and Luma set in this database, in whatever folder that was. */
    hand_known({ database }) {
      const ids = all("SELECT id, db, file FROM ida_calls WHERE sort IN ('names','comments')").filter(c => sameFile(fileOf(c.db, c.file), database)).map(c => c.id), names = {}, comments = {};
      const lines = all(`SELECT l.ea, l.new, l.kind, c.sort, c.chat, w.now FROM ida_log l JOIN ida_calls c ON c.id=l.call LEFT JOIN ida_was w ON w.log=l.id
        WHERE l.ok=1 AND l.call IN (SELECT value FROM json_each(?)) AND c.tool NOT IN (SELECT value FROM json_each(?)) ORDER BY l.id`, JSON.stringify(ids), JSON.stringify(BACK));
      for (const l of lines) {
        const by = l.chat === "you" ? "you" : "agent", ea = placed(l.ea), text = l.now ?? l.new;
        // Who sets again what stands there already has not given it.
        if (l.sort === "comments") { if (ea && comments[ea]?.text !== text) comments[ea] = { by, text }; continue; }
        // Some tools are told the old name and the new one. A name is there only once in a database.
        const name = text.split(" → ").at(-1), old = names[name];
        if (!INSIDE.test(l.kind) && !(old?.by === "you" && (!ea || old.ea === ea))) names[name] = { by, ea };
      }
      return { names, comments };
    },
    /** The agent that changes this database now, or one that cannot be told. */
    hand_agents({ database }) {
      const who = turn.agents().find(it => !other(database)(it.db));
      return who ? { chat: who.chat, agent: who.agent, db: who.db, known: fileOf(who.db, "") !== "" } : null;
    },
    /** Takes the turn and writes down what Luma is about to do, or says who is in the way. The ids are those of `places`,
     * without one for what is left out. */
    hand_plan(asked) {
      if (held) throw new Error("Something is being put into IDA already.");
      if (turn.take(asked.database, other(asked.database))) return { held: true };
      held = asked.database;
      try { return { ids: whole(() => planned(asked)) }; } catch (error) { leave(); throw error; }
    },
    /** What came of some of them: `done`, with what stands there now, or `no` and why. Only the first word about one counts.
     * With `end` the turn is over, whether that could be written down or not. */
    hand_done({ marks, end = false }) {
      try {
        whole(() => {
          for (const [id, state, now, why] of marks) {
            const it = one("SELECT log FROM ida_was WHERE id=? AND state='plan'", id);
            if (!it) continue;
            run("UPDATE ida_was SET state=?, now=CASE WHEN ?='done' THEN ? ELSE now END WHERE id=?", state, state, redact(now), id);
            run("UPDATE ida_log SET ok=?, why=? WHERE id=?", Number(state === "done"), cut(redact(why), 400), it.log);
          }
        });
        if (held && !end) try { turn.again(held); } catch { /* What was said last counts for some minutes more. */ }
        return marks.length;
      } finally {
        if (end) leave();
      }
    },
    /** What nobody knows of whether it is in IDA, by the go it belongs to. */
    hand_open() {
      const all_ = all("SELECT w.id, w.kind, w.at AS ea, w.was, w.now AS new, w.file AS database, w.sum, w.base, c.call FROM ida_was w JOIN ida_calls c ON c.id=w.call WHERE w.state='plan' ORDER BY w.id LIMIT 20000");
      return [...Map.groupBy(all_, w => w.call.split(":")[0])].map(([go, some]) => ({ go, database: some[0].database, sum: some[0].sum, base: some[0].base, places: some.map(({ id, kind, ea, was, new: set }) => ({ id, kind, ea, was, new: set })) }));
    },
    /** How a go went: how many names and comments are in, how many are not known, to how many it did not come, and what is to
     * be said about others. */
    hand_said({ go }) {
      const lines = all(`SELECT w.kind, w.at AS ea, w.state, l.new, l.why FROM ida_was w JOIN ida_log l ON l.id=w.log WHERE w.call IN (${OF}) ORDER BY w.id`, ...calls(go));
      const n = (state, sort) => lines.filter(l => l.state === state && (!sort || sortOf(l.kind) === sort)).length, short = ({ kind, ea, new: set, why, state }) => ({ kind: sortOf(kind), ea, new: cut(set, 200), why, done: state === "done" });
      return { names: n("done", "names"), comments: n("done", "comments"), others: n("done", "types") + n("done", "bytes"), places: new Set(lines.filter(l => l.state === "done").map(l => `${sortOf(l.kind)} ${l.ea}`)).size, open: n("plan"), rest: lines.filter(l => l.why === REST).length, left: lines.filter(l => l.why && l.why !== REST).map(short) };
    },
    /** What a go set, as places the other way round, the last one first. */
    hand_go: ({ go }) => all(`SELECT kind, at AS ea, now AS was, was AS new FROM ida_was WHERE state='done' AND was IS NOT NULL AND call IN (${OF}) ORDER BY id DESC`, ...calls(go)),
    /** The calls that the plugin in IDA was not asked about yet. A `late` one got no answer in time. */
    hand_wait() {
      run("DELETE FROM ida_open WHERE began<?", Date.now() - DAY);
      return all("SELECT o.call AS id, o.began, o.late, c.ts, c.db, c.file, c.sort FROM ida_open o JOIN ida_calls c ON c.id=o.call ORDER BY o.call LIMIT 2000").map(({ db: id, file: known, sort, ...c }) => ({ ...c, late: c.late === 1, wide: wide(sort), file: fileOf(id, known) }));
    },
    /** What the plugin said about the time of these calls, or that nobody could be asked: then there are no `changes`. */
    hand_past: ({ calls: ids, ...said }) => whole(() => ids.reduce((n, id) => n + past(id, said), 0)),
    /** What can be taken back of what was asked for, in one database, and what cannot. The newest comes first. */
    hand_back({ file: want = "", ...asked }) {
      const lines = picked(asked), logs = new Set(lines.map(l => l.id)), ids = new Set(lines.map(l => l.call)), mine = w => (w.log === null ? ids.has(w.call) : logs.has(w.log));
      const own = all(`${WAS} AND w.call IN (SELECT value FROM json_each(?)) ORDER BY w.ts DESC, w.id DESC`, JSON.stringify([...ids])).filter(mine);
      const files = [...Map.groupBy(own, program)].map(([id, some]) => ({ id, file: some[0].file, sum: some[0].sum, base: some[0].base, n: new Set(some.map(spot)).size })), it = files.find(f => f.id === want) ?? files[0];
      const known = new Set(own.map(w => w.log)), seen = new Set([...own.filter(w => w.log === null), ...all("SELECT call FROM ida_was WHERE state='seen'")].map(w => w.call));
      // Of what the tool itself said no to there is nothing to take back.
      let unknown = lines.filter(l => l.ok !== 0 && !known.has(l.id) && !seen.has(l.call)).length;
      if (!it) return { files, places: [], unknown, cut: 0 };
      const ever = Map.groupBy(all(`${WAS} AND w.sum=? AND w.base=? ORDER BY w.ts, w.id`, it.sum, it.base).filter(w => program(w) === it.id), spot), found = [];
      for (const key of new Set(own.filter(w => program(w) === it.id).map(spot))) {
        const place = entry(ever.get(key), mine);
        // A key stood there, and Luma has not kept it.
        if (place.sets[0].new === null) unknown++; else found.push(place);
      }
      // At the start of a function the same comment stands in two places. For the person it is one.
      const places = [], notes = new Map();
      for (const p of found) {
        const key = sortOf(p.sets[0].kind) === "comments" ? `${p.ea} ${p.log} ${p.sets[0].was}` : "", first = key && notes.get(key);
        if (first) { first.sets.push(...p.sets); first.later ??= p.later; continue; }
        if (key) notes.set(key, p);
        places.push(p);
      }
      return { files, ...it, places: places.slice(0, MOST).map(({ log, ...p }) => p), cut: Math.max(0, places.length - MOST), unknown };
    },
  };
  return { ops };
}
