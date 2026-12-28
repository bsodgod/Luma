// What ran by itself: when, why and how it ended. It is part of the history (history.mjs) and lives in the same file.

/** So many runs are listed, so many of each job whatever the others did, so many older ones at once, and so many are kept.
 * jobs/page.rs goes by the first three. */
const LISTED = 100, OF_EACH = 20, OLDER = 50, KEPT = 2000;

/** What the history can do with jobs. `db` is its file, `all`, `one` and `run` ask it, and `redact` takes out keys. */
export function jobs({ db, all, one, run, redact }) {
  // `chat` is the chat or the swarm it worked in, and `planned` the time that was set for it. A run that never began, such as
  // one that was missed, is there too: it says why.
  db.exec(`CREATE TABLE IF NOT EXISTS job_runs(id INTEGER PRIMARY KEY, job TEXT NOT NULL, name TEXT NOT NULL, planned INTEGER NOT NULL, started INTEGER NOT NULL, ended INTEGER,
  why TEXT NOT NULL DEFAULT '', state TEXT NOT NULL, chat TEXT NOT NULL DEFAULT '', tokens INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS job_runs_job ON job_runs(job, id);`);
  // Only one window uses this file, so nothing from before it started is still at work.
  run("UPDATE job_runs SET state='stopped', why='Luma was closed while it worked.', ended=coalesce(ended, started) WHERE state='working'");

  const line = text => String(text ?? "").split("\n").map(l => l.replace(/^[#>*\-\s]+/, "").trim()).find(Boolean)?.slice(0, 200) ?? "";
  const spent = like => one("SELECT coalesce(sum(input + output), 0) AS n FROM turns WHERE chat LIKE ? ESCAPE '\\'", like).n;
  const named = text => text.replace(/[_%\\]/g, "\\$&");
  /** The answer of a run, if it went on in a chat. */
  const answer = r => one("SELECT reply FROM turns WHERE chat=? AND ts>=? AND ts<=? ORDER BY id DESC LIMIT 1", r.chat, r.started - 1000, r.ended ?? Date.now())?.reply ?? "";
  /** A run as it is listed: with the first line of its answer. */
  const listed = r => ({ ...r, said: r.state === "done" ? line(answer(r)) : "" });

  const ops = {
    /** Notes how a run stands. */
    job_put({ run: r }) {
      run(`INSERT INTO job_runs(id, job, name, planned, started, ended, why, state, chat, tokens) VALUES(?,?,?,?,?,?,?,?,?,?)
        ON CONFLICT(id) DO UPDATE SET ended=excluded.ended, why=excluded.why, state=excluded.state, chat=excluded.chat, tokens=excluded.tokens`,
        r.id, r.job, redact(r.name), r.planned, r.started, r.ended ?? null, redact(r.why), r.state, r.chat ?? "", r.tokens ?? 0);
      run("DELETE FROM job_runs WHERE id <= (SELECT id FROM job_runs ORDER BY id DESC LIMIT 1 OFFSET ?)", KEPT);
      return ops.job_runs();
    },
    /** The latest runs, the newest first, each with the first line of its answer. */
    job_runs: () => all(`SELECT * FROM job_runs WHERE id IN (SELECT id FROM job_runs ORDER BY id DESC LIMIT ?)
      OR id IN (SELECT id FROM (SELECT id, row_number() OVER (PARTITION BY job ORDER BY id DESC) AS place FROM job_runs) WHERE place<=?) ORDER BY id DESC`, LISTED, OF_EACH).map(listed),
    /** The runs from before one of them, of one job if it is named. */
    job_older: ({ before, job }) => all("SELECT * FROM job_runs WHERE id<?1 AND (?2 IS NULL OR job=?2) ORDER BY id DESC LIMIT ?3", before, job ?? null, OLDER).map(listed),
    /** The folder that a chat worked in, and its last model. Nothing is known of a chat that said nothing. */
    job_place: ({ chat }) => one("SELECT project, model FROM turns WHERE chat=? ORDER BY id DESC LIMIT 1", chat) ?? {},
    /** The last answer of a job that had something to tell. */
    job_last({ job }) {
      const r = one("SELECT * FROM job_runs WHERE job=? AND state='done' AND chat!='' ORDER BY id DESC LIMIT 1", job);
      return r ? answer(r) : "";
    },
    /** Those of these chats that no run of a job and no item of a list leads to. */
    chats_free: ({ chats }) => chats.filter(chat => !one("SELECT 1 AS yes FROM job_runs WHERE chat=?1 UNION SELECT 1 FROM rows_many WHERE chat=?1", chat)),
    /** Whether an answer was refused, and what it used. */
    job_over({ turn }) {
      const t = one("SELECT status, input + output AS tokens FROM turns WHERE id=?", turn);
      const refusal = t && one("SELECT sure, extent FROM refusals WHERE turn=? AND verdict!='none'", turn);
      const all = Boolean(refusal?.sure) && (refusal.extent === "full" || t.status === "failed");
      return { refused: all, partly: Boolean(refusal) && !all, tokens: t?.tokens ?? 0 };
    },
    /** The same for a swarm. What a model of it refused is a part of its work, unless it was the lead at the end. What only
     * reads like a refusal counts once the person said that it is one. */
    job_swarm_over: ({ swarm }) => ({ refused: ops.job_over({ turn: one("SELECT max(id) AS id FROM turns WHERE chat=?", `${swarm}/0`).id }).refused, partly: Boolean(one("SELECT 1 AS yes FROM refusals WHERE chat LIKE ? ESCAPE '\\' AND verdict!='none' AND (sure=1 OR verdict!='')", `${named(swarm)}/%`)), tokens: spent(`${named(swarm)}/%`) }),
  };
  return { ops };
}
