// Adds up what the answers in the history took: by day, and by who or what used it.
// It is a part of the history (history.mjs) and lives in the same file.
import { realpathSync } from "node:fs";

/** Chats brought in from other programs used nothing here. */
const ELSEWHERE = ["claude-code", "codex", "deepseek-harness"];
/** So many are listed, and the rest are one. */
const MOST = 10;

const bare = model => model.split("/").at(-1);

/** What an answer is counted under, or null where it does not belong. */
const KINDS = {
  model: r => bare(r.model),
  account: r => r.seller ?? "",
  folder: r => r.project,
  // What a feature asked in hidden chats stands under the feature, as ".its-id".
  chat: r => (r.origin === "swarm" ? null : r.origin.startsWith(".") ? r.origin : r.chat),
  swarm: r => (r.origin === "swarm" ? r.chat.split("/")[0] : null),
};

/** When each bar of the chart begins, by the clock here, where a day has 23 or 25 hours twice a year. */
export function marks(span, first, now) {
  const at = new Date(now), midnight = back => new Date(at.getFullYear(), at.getMonth(), at.getDate() - back);
  if (span === "today") {
    const from = midnight(0).getTime(), hours = Math.round((midnight(-1).getTime() - from) / 3_600_000);
    return { step: "hour", from: Array.from({ length: hours }, (_, i) => from + i * 3_600_000) };
  }
  let day = midnight(span === "month" ? 29 : 6), step = "day";
  if (span === "all" && first < day.getTime()) {
    day = new Date(first);
    const length = (now - first) / 86_400_000;
    step = length <= 45 ? "day" : length <= 400 ? "week" : "month";
    // A week begins on Monday.
    const back = step === "week" ? (day.getDay() + 6) % 7 : step === "month" ? day.getDate() - 1 : 0;
    day = new Date(day.getFullYear(), day.getMonth(), day.getDate() - back);
  }
  const from = [];
  while (day.getTime() <= now) {
    from.push(day.getTime());
    day = new Date(day.getFullYear(), day.getMonth() + (step === "month"), day.getDate() + { day: 1, week: 7, month: 0 }[step]);
  }
  return { step, from };
}

/** What a bar is called, and the short form that stands under it. */
function named(step, week, at) {
  const say = how => new Date(at).toLocaleString("en-US", how);
  const day = say({ month: "short", day: "numeric" });
  return {
    hour: () => [`${say({ hour: "2-digit", hourCycle: "h23" })}:00`, say({ hour: "2-digit", hourCycle: "h23" })],
    day: () => [say({ weekday: "short", month: "short", day: "numeric" }), week ? say({ weekday: "short" }) : day],
    week: () => [`Week of ${day}`, day],
    month: () => [say({ month: "long", year: "numeric" }), say({ month: "short" })],
  }[step]();
}

const nothing = () => ({ answers: 0, input: 0, cached: 0, output: 0, by: {} });
/** What a plan's limits go by most: read anew and written. What is read again from the cache stands beside it. */
const weight = sum => sum.input + sum.output;

function add(sum, r) {
  sum.answers += r.answers ?? 1;
  for (const what of ["input", "cached", "output"]) sum[what] += r[what];
  for (const [model, n] of Object.entries(r.by ?? { [bare(r.model)]: weight(r) })) sum.by[model] = (sum.by[model] ?? 0) + n;
  return sum;
}

/** What the history can say of use. `db` is its file, `all`, `one` and `run` ask it. */
export function usage({ db, all, one, run }) {
  // With all that is asked for in the index, the long texts between it are never read.
  db.exec(`CREATE TABLE IF NOT EXISTS sold(turn INTEGER PRIMARY KEY, seller TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS turns_used ON turns(ts, status, origin, project, chat, model, input, cached, output);
DELETE FROM sold WHERE turn NOT IN (SELECT id FROM turns);`);
  const other = ELSEWHERE.map(o => `'${o}'`).join(",");

  // The disk is only asked once, and a share not at all: one that is away would hold up every message for long.
  const written = new Map();
  const real = folder => {
    if (!written.has(folder)) {
      let name = folder;
      try {
        if (!folder.startsWith("\\\\")) name = realpathSync.native(folder);
      } catch {}
      written.set(folder, name);
    }
    return written.get(folder);
  };
  const begins = text => text.trim().split("\n")[0].slice(0, 120);
  /** What it is called if the window does not know it, and what of it can still be read if it is gone. */
  const NAMES = {
    folder: key => ({ name: real(key) }),
    chat: key => {
      if (key.startsWith(".")) return {};
      const [first, last] = ["ASC", "DESC"].map(way => one(`SELECT id, project, prompt FROM turns WHERE chat=? ORDER BY id ${way} LIMIT 1`, key));
      return first ? { name: begins(first.prompt), ref: `turn:${last.id}`, project: real(last.project) } : {};
    },
    swarm: key => ({ name: begins(one("SELECT prompt FROM turns WHERE chat>=? AND chat<? ORDER BY id LIMIT 1", `${key}/`, `${key}0`)?.prompt ?? "") }),
  };

  const ops = {
    /** All that was used since the start of a span: "today", "week", "month" or "all". With `only`, what one model or account took. */
    usage({ span = "week", only, now = Date.now() }) {
      const { first } = one(`SELECT min(ts) AS first FROM turns WHERE origin NOT IN (${other})`);
      const { step, from } = marks(span, first ?? now, now);
      const mine = r => !only || KINDS[only.by](r) === only.key;
      const rows = all(`SELECT t.ts, t.project, t.chat, t.origin, t.model, t.input, t.cached, t.output, coalesce(s.seller, CASE WHEN instr(t.model, '/') THEN substr(t.model, 1, instr(t.model, '/') - 1) END) AS seller
        FROM turns t LEFT JOIN sold s ON s.turn=t.id WHERE t.ts>=? AND t.status!='running' AND t.origin NOT IN (${other})`, from[0]).filter(mine);
      const total = nothing(), bars = from.map(at => { const [name, short] = named(step, from.length === 7, at); return { name, short, ...nothing() }; }), groups = Object.fromEntries(Object.keys(KINDS).map(kind => [kind, new Map()]));
      for (const r of rows) {
        add(total, r);
        let [low, high] = [0, from.length - 1];
        while (low < high) {
          const middle = (low + high + 1) >> 1;
          if (from[middle] <= r.ts) low = middle;
          else high = middle - 1;
        }
        add(bars[low], r);
        for (const kind in KINDS) {
          const key = KINDS[kind](r), group = groups[kind];
          if (key !== null) add(group.get(key) ?? group.set(key, nothing()).get(key), r);
        }
      }
      const listed = kind => {
        const list = [...groups[kind]].sort(([, a], [, b]) => weight(b) - weight(a) || b.answers - a.answers);
        const rest = list.slice(MOST);
        return { list: list.slice(0, MOST).map(([key, sum]) => ({ key, ...sum, ...NAMES[kind]?.(key) })), more: rest.length, rest: rest.reduce((sum, [, one]) => add(sum, one), nothing()) };
      };
      // One that is only guessed counts once the person says that it is one.
      const refused = all(`SELECT project, chat, origin, model, provider AS seller FROM refusals WHERE ts>=? AND verdict!='none' AND (sure=1 OR verdict!='') AND origin NOT IN (${other})`, from[0]).filter(mine);
      // No number is given out twice, so one that is missing was deleted.
      const { there, last } = one("SELECT count(*) AS there, max(coalesce(max(id), 0), (SELECT user_version FROM pragma_user_version)) AS last FROM turns");
      return { step, bars, total, refused: refused.length, deleted: last > there, groups: Object.fromEntries(Object.keys(KINDS).map(kind => [kind, listed(kind)])) };
    },
    /** Which account an answer came from. The history itself only keeps the model's name. */
    usage_sold({ turn, seller }) {
      run("INSERT OR REPLACE INTO sold VALUES(?,?)", turn, String(seller).slice(0, 80));
    },
  };
  return { ops };
}
