// Questions that several models answered side by side, and which answer the person chose. It is part of the history
// (history.mjs) and lives in the same file.
import { refusedTurn } from "../refusals.mjs";

/** How long the other answers can be read again. */
const KEPT = 14 * 86_400_000;
/** Something as short as "go on" is only the same question in the same chat. */
const LONG = 30;
/** Questions in the list. */
const LISTED = 200;

/** A model by its own name, for a plan and an API key have the same one. */
const bare = model => model.split("/").at(-1);

/** What the history can do with such questions. `db` is its file, `all`, `one` and `run` ask it, `redact` takes out keys,
 * `projectOf` names the project of a folder, and `index` makes a message one that is found. */
export function versus({ db, all, one, run, redact, projectOf, index }) {
  // Each answer has a hidden chat of its own. One that was there before, in the person's own chat, is known by its `turn`.
  // Votes name models and no words, so they stay when the answers go. One about an answer that turns out to be a refusal
  // is taken back. `blind` is 1 as long as the person has not seen the names, and 2 after that.
  db.exec(`CREATE TABLE IF NOT EXISTS versus(grp TEXT PRIMARY KEY, ts INTEGER NOT NULL, project TEXT NOT NULL, folder TEXT NOT NULL, source TEXT NOT NULL, blind INTEGER NOT NULL, pictures INTEGER NOT NULL DEFAULT 0, kind TEXT NOT NULL DEFAULT '', judge TEXT NOT NULL DEFAULT '', judged TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS versus_cols(grp TEXT NOT NULL, place INTEGER NOT NULL, chat TEXT NOT NULL, model TEXT NOT NULL, turn INTEGER NOT NULL DEFAULT 0, ms INTEGER NOT NULL DEFAULT 0, why TEXT NOT NULL DEFAULT '', PRIMARY KEY(grp, place));
CREATE INDEX IF NOT EXISTS versus_chat ON versus_cols(chat);
CREATE TABLE IF NOT EXISTS votes(id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, project TEXT NOT NULL, kind TEXT NOT NULL, grp TEXT NOT NULL UNIQUE, blind INTEGER NOT NULL, models TEXT NOT NULL, best TEXT NOT NULL, verdict TEXT NOT NULL);
CREATE TRIGGER IF NOT EXISTS versus_gone AFTER DELETE ON turns WHEN EXISTS(SELECT 1 FROM versus_cols WHERE turn=OLD.id) BEGIN
  DELETE FROM turns WHERE origin='.versus' AND chat IN (SELECT o.chat FROM versus_cols c JOIN versus_cols o ON o.grp=c.grp AND o.turn=0 WHERE c.turn=OLD.id
    UNION SELECT v.judge FROM versus_cols c JOIN versus v ON v.grp=c.grp WHERE c.turn=OLD.id);
  DELETE FROM versus WHERE grp IN (SELECT grp FROM versus_cols WHERE turn=OLD.id);
  DELETE FROM versus_cols WHERE grp NOT IN (SELECT grp FROM versus);
END;
CREATE TRIGGER IF NOT EXISTS versus_refused AFTER INSERT ON refusals BEGIN
  DELETE FROM votes WHERE grp IN (SELECT grp FROM versus_cols WHERE turn=NEW.turn OR turn=0 AND chat=NEW.chat AND NEW.turn=(SELECT min(id) FROM turns WHERE chat=NEW.chat));
END;`);

  const refused = turn => Boolean(one(`SELECT ${refusedTurn("?1")} AS yes`, turn).yes);
  /** The message a hidden chat was made for. What the person says in it later is another matter. */
  const first = chat => one("SELECT * FROM turns WHERE chat=? ORDER BY id LIMIT 1", chat);
  /** The answers of a group. Only one that `stands` can be chosen, or lose: it is whole, and no refusal. */
  const answers = grp => all("SELECT * FROM versus_cols WHERE grp=? ORDER BY place", grp).map(c => {
    const t = c.turn ? one("SELECT * FROM turns WHERE id=?", c.turn) : first(c.chat);
    const no = Boolean(t && refused(t.id));
    return { place: c.place, chat: c.chat, model: c.model, own: c.turn > 0, ms: c.ms, why: c.why, gone: !t, works: t?.status === "running", prompt: t?.prompt ?? "", reply: t?.reply ?? "", tools: t?.tools ?? "", status: t?.status ?? "", input: (t?.input ?? 0) + (t?.cached ?? 0), output: t?.output ?? 0, refused: no, stands: Boolean(t && !no && t.status === "done" && t.reply.trim()) };
  });
  const vote = grp => {
    const v = one("SELECT best, verdict FROM votes WHERE grp=?", grp);
    return v ? { best: v.best, verdict: v.verdict } : null;
  };
  /** Whether a model refused this question before: in this chat or a copy of it or, if it says enough by itself or was
   * asked without a chat, anywhere in the project. */
  const barred = (project, prompt, chat) => Boolean(one(`SELECT 1 AS yes FROM refusals WHERE project=? AND prompt=? AND verdict!='none'
    AND (? OR chat=? OR chat IN (SELECT o.chat FROM versus v JOIN versus_cols o ON o.grp=v.grp WHERE v.source=? OR v.grp IN (SELECT grp FROM versus_cols WHERE chat=?)))`, project, prompt, Number(!chat || prompt.length > LONG), chat, chat, chat));
  /** Whether something was refused in a chat before its message `turn`, and up to then. */
  const inside = (chat, turn, ts = Number.MAX_SAFE_INTEGER) => Boolean(chat && one("SELECT 1 AS yes FROM refusals WHERE chat=? AND (turn IS NULL OR turn<?) AND ts<=? AND verdict!='none'", chat, turn || Number.MAX_SAFE_INTEGER, ts));
  /** Whether nobody else may get this question any more, or the chat that goes along with it. */
  const closed = (g, cols) => cols.some(c => c.refused) || cols.some(c => !c.gone && barred(g.project, c.prompt, g.source)) || inside(g.source, one("SELECT max(turn) AS turn FROM versus_cols WHERE grp=?", g.grp).turn, g.ts);
  /** Whether the names are still hidden. They show once the person chose, or when there is nothing to choose from. */
  const secret = (g, cols) => g.blind === 1 && (cols.some(c => c.works) || cols.filter(c => c.stands).length > 1);
  const group = grp => one("SELECT * FROM versus WHERE grp=?", grp);
  /** The words of these hidden chats go. What they used still counts. */
  const wipe = (chats, ...args) => run(`UPDATE turns SET prompt='', reply='', tools='' WHERE origin='.versus' AND chat IN (${chats})`, ...args);
  const read = grp => {
    const g = group(grp), cols = g ? answers(grp) : [], judge = g?.judge ? first(g.judge) : undefined;
    if (!g || cols.every(c => c.gone)) return null;
    const hides = secret(g, cols);
    return {
      grp, ts: g.ts, folder: g.folder, source: g.source, secret: hides, blind: g.blind > 0, pictures: g.pictures, kind: g.kind, question: cols.find(c => !c.gone).prompt, closed: closed(g, cols), vote: vote(grp),
      // What a service said about a failure can name the model too.
      cols: cols.map(({ prompt, ...c }) => (hides ? { ...c, model: "", reply: c.status === "failed" ? "" : c.reply } : c)),
      judge: judge ? { model: g.judged, chat: g.judge, reply: judge.reply, status: judge.status, refused: refused(judge.id) } : null,
    };
  };

  const ops = {
    /** What stands in the way of a question: "text" was refused itself, or something in the "chat" that would be copied
     * for it, up to the message `turn`. */
    versus_closed({ folder, text, source, turn }) {
      return inside(source, turn) ? "chat" : barred(projectOf(folder), redact(text), source ?? "") ? "text" : "";
    },
    /** A question is on its way to these models. `turn` is the number of an answer that is there already. */
    versus_new({ grp, folder, source = "", blind = false, pictures = 0, cols }) {
      run("INSERT INTO versus(grp, ts, project, folder, source, blind, pictures) VALUES(?,?,?,?,?,?,?)", grp, Date.now(), projectOf(folder), folder, source, Number(blind), pictures);
      cols.forEach((c, place) => run("INSERT INTO versus_cols(grp, place, chat, model, turn, why) VALUES(?,?,?,?,?,?)", grp, place, c.chat, c.model, c.turn ?? 0, redact(c.why ?? "")));
      return read(grp);
    },
    /** How long an answer took, and why there is none, in words that name no model. Gives back the whole group, as the answer is saved by now. */
    versus_took({ grp, chat, ms, why = "" }) {
      run("UPDATE versus_cols SET ms=?, why=? WHERE grp=? AND chat=?", Math.round(ms), redact(why), grp, chat);
      return read(grp);
    },
    versus_read: ({ grp }) => read(grp),
    /** What kind of work the question is about. A vote that was given counts for that from now on. A guess comes late, and
     * leaves alone what the person said. */
    versus_kind({ grp, kind, guess = false }) {
      for (const table of ["versus", "votes"]) run(`UPDATE ${table} SET kind=? WHERE grp=? AND (kind='' OR ?)`, kind, grp, Number(!guess));
      return read(grp);
    },
    /** Another model compares the answers, in this chat. */
    versus_judge({ grp, chat, model }) {
      wipe("SELECT judge FROM versus WHERE grp=?", grp);
      run("UPDATE versus SET judge=?, judged=? WHERE grp=?", chat, model, grp);
    },
    /** What the person thinks of the answers: "best" with the place of the one they chose, "same", "bad", or "" to take it
     * back. An answer that does not stand neither wins nor loses, and one alone has nothing to win against. */
    versus_vote({ grp, verdict, best = -1 }) {
      const g = group(grp), stand = g ? answers(grp).filter(c => c.stands) : [], won = stand.find(c => c.place === best);
      run("DELETE FROM votes WHERE grp=?", grp);
      if (verdict && stand.length > 1 && (verdict !== "best" || won)) {
        run("INSERT INTO votes(ts, project, kind, grp, blind, models, best, verdict) VALUES(?,?,?,?,?,?,?,?)", Date.now(), g.project, g.kind, grp, Number(g.blind === 1), JSON.stringify(stand.map(c => c.model)), won && verdict === "best" ? won.model : "", verdict);
        // From here on the person knows the names, so another vote is not one without them.
        run("UPDATE versus SET blind=2 WHERE grp=? AND blind=1", grp);
      }
      return read(grp);
    },
    /** The latest questions, for the list. */
    versus_list({ most = LISTED } = {}) {
      return all("SELECT grp FROM versus ORDER BY ts DESC, rowid DESC LIMIT ?", most).map(g => read(g.grp)).filter(Boolean)
        .map(g => ({ grp: g.grp, ts: g.ts, folder: g.folder, question: g.question.slice(0, 300).toWellFormed(), models: g.cols.map(c => c.model), vote: g.vote }));
    },
    /** The questions a chat has a part in: it was asked in there, or has one of the answers. */
    versus_of({ chat }) {
      const found = all("SELECT DISTINCT v.grp, v.ts FROM versus v JOIN versus_cols c ON c.grp=v.grp WHERE c.chat=? ORDER BY v.ts DESC LIMIT 20", chat);
      return found.map(g => read(g.grp)).filter(Boolean).map(g => ({ grp: g.grp, question: g.question, count: g.cols.length - 1 }));
    },
    /** How often each model was chosen, for each kind of work. Those chosen before the names showed are also counted apart. */
    versus_ranks() {
      const found = new Map();
      for (const v of all("SELECT * FROM votes WHERE kind!='' ORDER BY id")) {
        for (const model of JSON.parse(v.models)) {
          const key = `${v.kind}\n${bare(model)}`;
          const r = found.get(key) ?? found.set(key, { kind: v.kind, model, won: 0, of: 0, blind_won: 0, blind_of: 0 }).get(key);
          const won = Number(v.best === model);
          // The account it was used with last.
          Object.assign(r, { model, won: r.won + won, of: r.of + 1, blind_won: r.blind_won + won * v.blind, blind_of: r.blind_of + v.blind });
        }
      }
      return [...found.values()].sort((a, b) => a.kind.localeCompare(b.kind) || b.won / b.of - a.won / a.of || b.of - a.of || a.model.localeCompare(b.model));
    },
    /** The chats with answers that began as a copy of this one. */
    versus_copies: ({ chat }) => all("SELECT c.chat FROM versus v JOIN versus_cols c ON c.grp=v.grp WHERE v.source=? AND c.turn=0", chat).map(c => c.chat),
    /** Lets go of what is too old, and says which of these hidden chats belong to nothing any more, and which of those were
     * in here. A new database knows none of them, and that does not make them old. */
    versus_old({ chats, now = Date.now() }) {
      const old = now - KEPT, has = chat => one("SELECT 1 AS yes FROM versus_cols WHERE chat=?", chat);
      const known = chats.filter(chat => has(chat) || one("SELECT 1 AS yes FROM versus WHERE judge=?", chat));
      wipe("SELECT chat FROM versus_cols WHERE grp IN (SELECT grp FROM versus WHERE ts<?) UNION SELECT judge FROM versus WHERE ts<?", old, old);
      run("DELETE FROM versus WHERE ts<?", old);
      run("DELETE FROM versus_cols WHERE grp NOT IN (SELECT grp FROM versus)");
      const gone = chats.filter(chat => !has(chat));
      return { gone, old: gone.filter(chat => known.includes(chat)) };
    },
    /** The person goes on with an answer, so what was said in its chat is a part of their history from now on. */
    versus_own({ chat }) {
      for (const t of all("SELECT * FROM turns WHERE chat=? AND origin='.versus'", chat)) {
        run("UPDATE turns SET origin='versus' WHERE id=?", t.id);
        index(`turn:${t.id}`, t.project, t.prompt.slice(0, 200), `${t.prompt}\n${t.reply}\n${t.tools}`);
      }
    },
  };
  /** The person forgets one message. What the others refused of the same question goes too. */
  const forget = turn => {
    const chats = "SELECT o.chat FROM versus_cols c JOIN versus_cols o ON o.grp=c.grp AND o.turn=0 WHERE c.turn=?";
    for (const table of ["refusals", "asked"]) run(`DELETE FROM ${table} WHERE turn IN (SELECT id FROM turns WHERE origin='.versus' AND chat IN (${chats}))`, turn);
  };
  return { ops, forget };
}
