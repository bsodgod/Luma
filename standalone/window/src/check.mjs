// What other models found when they checked an answer. It is part of the history (history.mjs) and lives in the same file.
import { refusedTurn } from "./refusals.mjs";

/** Texts are compared without their spaces, for OMP and the history end their lines in different ways. */
const tight = text => String(text ?? "").replace(/\s+/g, "");

/** What the history can do with checks. `db` is its file, `all`, `one` and `run` ask it, and `redact` takes out keys. */
export function checks({ db, all, one, run, redact }) {
  // `chat` is the hidden one the checker works in, and `turn` the answer it looks at, of which it did not get all if that
  // was too `long`. An answer that is forgotten takes its checks along, for they repeat its words.
  db.exec(`CREATE TABLE IF NOT EXISTS checks(chat TEXT PRIMARY KEY, turn INTEGER NOT NULL, ts INTEGER NOT NULL, model TEXT NOT NULL, state TEXT NOT NULL, long INTEGER NOT NULL DEFAULT 0, lines TEXT NOT NULL DEFAULT '[]');
CREATE INDEX IF NOT EXISTS checks_turn ON checks(turn);
CREATE TRIGGER IF NOT EXISTS checks_gone AFTER DELETE ON turns BEGIN
  DELETE FROM turns WHERE chat IN (SELECT chat FROM checks WHERE turn=OLD.id);
  DELETE FROM checks WHERE turn=OLD.id;
END;`);

  const refused = turn => Boolean(one(`SELECT ${refusedTurn("?1")} AS yes`, turn).yes);
  /** Whether nobody else may get this answer: it is a refusal, or its question was refused before, also by a checker or a model that was asked the same.
   * Something as short as "go on" is only the same question in the same chat. The few refusals are gone through, not the
   * many messages, for every message waits until this file has answered. */
  const closed = turn => refused(turn) || Boolean(one(`SELECT 1 AS yes FROM turns t JOIN refusals f ON f.turn=t.id OR f.project=t.project AND f.prompt=t.prompt AND (f.chat=t.chat OR length(t.prompt)>30)
    OR f.chat IN (SELECT chat FROM checks WHERE turn=t.id AND state='refused')
    OR f.prompt=t.prompt AND f.chat IN (SELECT o.chat FROM versus_cols c JOIN versus_cols o ON o.grp=c.grp WHERE c.turn=t.id OR c.turn=0 AND c.chat=t.chat) WHERE t.id=? AND f.verdict!='none'`, turn));
  /** What a checker wrote, both times if it had to be asked again. */
  const wrote = chat => all("SELECT reply FROM turns WHERE chat=? ORDER BY id", chat).map(t => t.reply?.trim()).filter(Boolean).join("\n\n");
  const start = text => (text.length > 4000 ? `${text.slice(0, 4000).toWellFormed()}…` : text);
  /** The latest check of an answer that came to an end. */
  const latest = turn => {
    const c = one("SELECT * FROM checks WHERE turn=? AND state!='running' ORDER BY ts DESC, rowid DESC LIMIT 1", turn);
    return c ? { chat: c.chat, model: c.model, state: c.state, long: Boolean(c.long), lines: JSON.parse(c.lines), text: c.state === "text" ? start(wrote(c.chat)) : "" } : null;
  };

  const ops = {
    /** The answers on screen, each with its number here, whether nobody else may get it, and how its last check ended.
     * Their order is all a chat knows of them, and the person may have gone back in it, so they are matched from the end. */
    check_here({ chat, said }) {
      const turns = all("SELECT id, prompt, reply FROM turns WHERE chat=? ORDER BY id DESC", chat).map(t => ({ id: t.id, prompt: tight(t.prompt), reply: tight(t.reply) }));
      let from = 0;
      return said.map(m => ({ prompt: tight(redact(m.prompt)), reply: tight(redact(m.reply)) })).reverse().map(m => {
        const same = turns.filter(t => t.prompt === m.prompt), left = turns.slice(from).filter(t => t.prompt === m.prompt);
        // The same words may have been sent twice, and one of the answers may be a refusal. So a guess is not enough.
        const turn = left.find(t => t.reply.startsWith(m.reply)) ?? (same.length === 1 ? left[0] : undefined);
        if (!turn) return null;
        from = turns.indexOf(turn) + 1;
        return { turn: turn.id, closed: closed(turn.id), check: latest(turn.id) };
      }).reverse();
    },
    /** What a checker gets to see of an answer, and of the lines it changed. */
    check_give({ turn, changed = "" }) {
      const t = one("SELECT prompt, reply, tools FROM turns WHERE id=? AND status='done'", turn);
      return t && !closed(turn) ? { question: t.prompt, answer: t.reply, steps: t.tools, changed: redact(changed) } : null;
    },
    /** Whether one of these answers was a refusal, and whether nobody else may get one of them. `text` is about them, and
     * comes back without keys. Of one that could not be saved (0) nobody knows whether it was refused. */
    check_over: ({ turn, turns = [turn], text = "" }) => ({ refused: turns.some(refused) || (turns.includes(0) ? null : false), closed: turns.some(closed), text: redact(text) }),
    /** Notes how a check stands. Its answer may have been forgotten meanwhile. */
    check_keep({ chat, turn, model, state, long = false, lines = [] }) {
      const clean = lines.map(line => Object.fromEntries(Object.entries(line).map(([key, value]) => [key, redact(value)])));
      run("INSERT INTO checks SELECT ?,id,?,?,?,?,? FROM turns WHERE id=? ON CONFLICT(chat) DO UPDATE SET state=excluded.state, lines=excluded.lines", chat, Date.now(), model, state, Number(long), JSON.stringify(clean), turn);
      return latest(turn);
    },
    /** A check in full: what was sent, what the checker did, and what it wrote. */
    check_read({ chat }) {
      const c = one("SELECT * FROM checks WHERE chat=?", chat), turns = all("SELECT prompt, tools FROM turns WHERE chat=? ORDER BY id", chat);
      return c && turns.length ? { model: c.model, ts: c.ts, lines: JSON.parse(c.lines), sent: turns[0].prompt, steps: turns.map(t => t.tools).filter(Boolean).join("\n"), reply: wrote(chat) } : null;
    },
  };
  /** The person forgets one message. What its checkers refused goes too, as it does for the message itself. */
  const forget = turn => { for (const table of ["refusals", "asked"]) run(`DELETE FROM ${table} WHERE turn IN (SELECT id FROM turns WHERE chat IN (SELECT chat FROM checks WHERE turn=?))`, turn); };
  return { ops, forget };
}
