// What the person struck of all that models are told from before: it is out of date, and what is true now, or it is never to
// be used. A chat that was told the old text hears that once. `history.mjs` loads it.

/** So long is what the person says is true now. */
const MOST = 500;
const REF = /^(?:(?:turn|brought|finding):\d+|note:.+\.md)$/s;
const NAMES = { "claude-code": "Claude Code", codex: "Codex", "deepseek-harness": "DeepSeek Harness" };

/** What a chat was told, without the marks that `given` has: that it went back, how a finding stood, and when it was struck. */
const bare = ref => ref.replace(/^back:/, "").replace(/\/(?:\d{13}|checked|wrong)$/, "");
const number = ref => Number(ref.slice(ref.indexOf(":") + 1));
const line = text => text.trim().split("\n")[0].slice(0, 160);

/**
 * `all`, `one` and `run` ask the history's file. `turnOf` and `noteOf` give a message and a note of a project, `asked` what
 * the person says in a message, `barred` whether a model refused it, and `judge` changes a finding.
 */
export function knew({ db, all, one, run, redact, day, asked, turnOf, noteOf, projectOf, barred, judge }) {
  // Without words in `now` it is never to be used.
  db.exec(`CREATE TABLE IF NOT EXISTS struck(project TEXT NOT NULL, ref TEXT NOT NULL, now TEXT NOT NULL, ts INTEGER NOT NULL, PRIMARY KEY(project, ref));
CREATE TRIGGER IF NOT EXISTS struck_gone AFTER DELETE ON turns BEGIN DELETE FROM struck WHERE project=old.project AND ref='turn:' || old.id; END;`);

  const changed = (project, ref) => one("SELECT changed FROM notes WHERE project=? AND path=?", project, ref.slice(5))?.changed ?? 0;
  /** What the person said about a note holds until the note itself is changed. */
  const holds = r => !r.now || !r.ref.startsWith("note:") || changed(r.project, r.ref) <= r.ts;
  const row = (project, ref) => {
    const r = one("SELECT * FROM struck WHERE project=? AND ref=?", project, ref);
    return r && holds(r) ? r : undefined;
  };
  const rows = project => all("SELECT * FROM struck WHERE project=? ORDER BY ts DESC", project).filter(holds);
  const oldOf = (project, ref) => one("SELECT b.*, c.title, c.source FROM brought b JOIN brought_chats c ON c.chat=b.chat WHERE b.id=? AND c.project=?", number(ref), project);
  const findingOf = ref => one("SELECT * FROM findings WHERE id=?", number(ref));
  const marks = chat => all("SELECT ref FROM given WHERE chat=?", chat).map(g => g.ref);
  const wrote = (chat, ref) => ref.startsWith("turn:") && Boolean(one("SELECT 1 AS yes FROM turns WHERE id=? AND chat=?", number(ref), chat));

  /** What models get in place of it. */
  const instead = r => (r.now ? `Out of date, says the person. True now: ${r.now}` : "The person does not want this used any more.");

  /** What of it a model may read as its name. An old chat's words may be forbidden to models by now. */
  function head(project, ref) {
    if (ref.startsWith("note:")) return `Vault note: ${noteOf(project, ref)?.title ?? ref.slice(5)}`;
    if (ref.startsWith("brought:")) {
      const b = oldOf(project, ref);
      return b && `An old chat of ${day(b.ts)}`;
    }
    const t = turnOf(project, ref);
    return t && !barred(t.id) ? `${day(t.ts)} asked: ${asked(redact(t.prompt)).slice(0, 200)}` : "";
  }

  /** All that the person struck of what this chat was told or wrote itself, the newest first. */
  function corrections(project, chat) {
    const had = new Set(marks(chat).map(bare)), out = [];
    for (const r of rows(project)) {
      const name = (had.has(r.ref) || wrote(chat, r.ref)) && head(project, r.ref);
      if (name) out.push({ ref: r.ref, head: name, text: instead(r), never: !r.now, ts: r.ts });
    }
    for (const ref of had) {
      const f = ref.startsWith("finding:") && findingOf(ref);
      // By this name the findings tell of it too, so nobody hears it twice.
      if (f && f.status === "wrong" && f.judge === "you") out.push({ ref: `${ref}/wrong`, head: `Finding: ${f.name}`, text: `Wrong, says the person${f.why ? `: ${f.why.slice(0, 400)}` : "."}`, never: false, ts: f.updated });
    }
    return out.sort((a, b) => b.ts - a.ts);
  }

  /** One as the person sees it. `had` is what the chat was told. */
  function look(project, ref, had = []) {
    const told = r => had.includes(`${ref}/${r}`), id = number(ref);
    const same = t => one("SELECT count(*) AS before FROM turns WHERE chat=? AND prompt=? AND id<?", t.chat, t.prompt, t.id).before;
    if (ref.startsWith("finding:")) {
      const f = findingOf(ref), no = f?.status === "wrong" && f.judge === "you";
      return f ? { ref, kind: "finding", title: f.name, model: f.by, when: f.updated, state: f.status, finding: f.id, struck: no ? { now: f.why, ts: f.updated, heard: told("wrong") } : null, warned: !no && told("wrong") } : { ref, kind: "finding", gone: true };
    }
    const r = row(project, ref), struck = r ? { now: r.now, ts: r.ts, heard: told(r.ts) } : null;
    const more = { ref, struck, warned: !r && had.some(mark => mark !== ref && bare(mark) === ref && !mark.startsWith("back:")) };
    if (ref.startsWith("note:")) {
      const note = noteOf(project, ref);
      return { ...more, kind: "note", title: note?.title ?? ref.slice(5), when: Math.round(changed(project, ref)), path: ref.slice(5), gone: !note };
    }
    if (ref.startsWith("brought:")) {
      const b = oldOf(project, ref);
      return b ? { ...more, kind: "old", title: line(b.prompt), model: b.model, when: b.ts, place: NAMES[b.source] ?? "", said: { ref, chat: b.chat, prompt: b.prompt, before: 0, when: b.ts } } : { ...more, kind: "old", gone: true };
    }
    const t = turnOf(project, ref);
    return t ? { ...more, kind: "turn", title: line(asked(t.prompt)), model: t.model, when: t.ts, said: { ref: `turn:${id}`, chat: t.chat, prompt: t.prompt, before: same(t), when: t.ts } } : { ...more, kind: "turn", gone: true };
  }

  /** The person was just shown that this is in the chat's conversation, so the chat has to hear what became of it. */
  function note(chat, ref) {
    if (chat && !wrote(chat, ref) && !marks(chat).some(mark => bare(mark) === ref)) run("INSERT OR IGNORE INTO given VALUES(?,?)", chat, ref);
  }

  const known = ref => {
    if (!REF.test(ref)) throw new Error("There is no such thing in the history.");
    return ref;
  };

  const ops = {
    /** These things as they are now, for the chat that was told them. */
    knew_look({ cwd, chat = "", refs }) {
      const project = projectOf(cwd), had = chat ? marks(chat) : [], list = refs.slice(0, 60).map(ref => look(project, known(ref), had));
      for (const { ref, struck } of list) if (struck) note(chat, ref);
      return list;
    },
    /** `now` is what is true in its place. Without words it is never to be used, and with nothing it may be used again. */
    knew_strike({ cwd, chat = "", ref, now }) {
      const project = projectOf(cwd), text = now === null ? null : redact(String(now)).replace(/\s+/g, " ").trim();
      if (look(project, known(ref)).gone && text !== null) throw new Error("It is not there any more.");
      if (text && text.length > MOST) throw new Error(`That has ${text.length} characters. The most is ${MOST}.`);
      if (ref.startsWith("finding:")) {
        if (text === "") throw new Error("Say why it is wrong.");
        judge({ cwd, finding: number(ref), status: text === null ? "guess" : "wrong", why: text ?? "" });
      } else if (text === null) run("DELETE FROM struck WHERE project=? AND ref=?", project, ref);
      else {
        // Chats hear a new sentence by its time, so two never have the same one.
        const before = one("SELECT ts FROM struck WHERE project=? AND ref=?", project, ref)?.ts ?? 0;
        run("INSERT OR REPLACE INTO struck VALUES(?,?,?,?)", project, ref, text, Math.max(Date.now(), before + 1));
      }
      if (text !== null) note(chat, ref);
      return look(project, ref, chat ? marks(chat) : []);
    },
    /** All that is struck in a folder. */
    knew_all: ({ cwd }) => rows(projectOf(cwd)).slice(0, 200).map(r => look(r.project, r.ref)),
  };
  return { ops, row, instead, corrections, count: project => rows(project).length };
}
