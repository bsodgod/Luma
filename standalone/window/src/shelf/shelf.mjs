// What answers made to look at: pictures, tables, charts and files. It is part of the history (history.mjs) and lives in
// the same file. The pictures themselves lie in the folder `shelf` beside it, named by their check sum.

import { having, small } from "../refusals.mjs";

const DAY = 86_400_000;
/** How long something stays that has no star, and how much all other copies of pictures may take. */
const KEPT = 30 * DAY, ROOM = 1 << 30;
/** Rows of a table that go along with a list. A chart needs all of its numbers. */
const FEW = 20;

const PICKS = { pictures: "kind='picture'", tables: "kind IN ('table', 'bars', 'line')", files: "kind='file'", starred: "star=1" };

/** What the history can do with it. `db` is its file, `all`, `one` and `run` ask it, and `redact` takes out keys. */
export function shelf({ db, all, one, run, redact }) {
  small(db);
  // `call` is the tool use that made it, so that the answer finds it again. `made` is 0 for a picture that a model only
  // looked at, and for an older version of something: that shows under its answer, but not on the page.
  db.exec(`CREATE TABLE IF NOT EXISTS shelf(id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, project TEXT NOT NULL, chat TEXT NOT NULL, turn INTEGER NOT NULL, call TEXT NOT NULL, model TEXT NOT NULL,
  kind TEXT NOT NULL, name TEXT NOT NULL, path TEXT NOT NULL DEFAULT '', hash TEXT NOT NULL DEFAULT '', data TEXT NOT NULL DEFAULT '', size INTEGER NOT NULL DEFAULT 0, star INTEGER NOT NULL DEFAULT 0, made INTEGER NOT NULL DEFAULT 1);
CREATE INDEX IF NOT EXISTS shelf_chat ON shelf(chat, id);
DROP TRIGGER IF EXISTS shelf_gone;
CREATE TRIGGER shelf_gone AFTER DELETE ON turns BEGIN DELETE FROM shelf WHERE turn=OLD.id AND star=0; END;`);

  const read = (row, whole) => {
    const { data, ...item } = row, table = data ? JSON.parse(data) : null;
    if (table && !whole && row.kind === "table") table.rows = table.rows.slice(0, FEW);
    return { ...item, star: Boolean(row.star), made: Boolean(row.made), columns: table?.columns ?? [], rows: table?.rows ?? [], total: table?.total ?? 0 };
  };
  const listed = "(made=1 OR star=1)";

  const ops = {
    /** An answer ended, and this came with it. A newer version takes the place of the older one, with its star. But a star on
     * a picture is for how that one looks, so it stays beside another picture that has its file now. A file that was only
     * changed (`fresh` is false) is of interest if it lay on the shelf before. */
    shelf_add({ chat, project, turn, model, items, now = Date.now() }) {
      for (const i of items) {
        const same = i.made ? all(`SELECT id, star FROM shelf WHERE ${listed} AND kind=? AND (hash!='' AND hash=? OR path!='' AND path=? AND project=? AND NOT (star=1 AND hash!=''))`, i.kind, i.hash ?? "", i.path ?? "", project) : [];
        if (i.kind === "file" && !i.fresh && !same.length) continue;
        for (const old of same) run("UPDATE shelf SET made=0, star=0 WHERE id=?", old.id);
        const data = i.columns?.length ? JSON.stringify({ columns: i.columns.map(redact), rows: i.rows.map(r => r.map(redact)), total: i.rows.length }) : "";
        run("INSERT INTO shelf(ts, project, chat, turn, call, model, kind, name, path, hash, data, size, star, made) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
          now, project, chat, turn, i.call, model, i.kind, redact(i.name), redact(i.path ?? ""), i.hash ?? "", data, i.size ?? 0, Number(same.some(s => s.star)), Number(i.made));
      }
      return ops.shelf_of({ chat });
    },
    /** All that came with the answers of a chat. */
    shelf_of: ({ chat }) => all("SELECT * FROM shelf WHERE chat=? ORDER BY id", chat).map(i => read(i)),
    /** What lies on the shelf, the newest first. `pick` is one of `PICKS`, or nothing for all. */
    shelf_list({ pick = "", query = "", most = 60 }) {
      const has = query.split(/\s+/).filter(Boolean).slice(0, 8).map(w => having("(name || ' ' || path || ' ' || project || ' ' || model)", w)), words = has.map(h => h[1]);
      const where = [listed, PICKS[pick], ...has.map(h => h[0])].filter(Boolean).join(" AND ");
      const { found } = one(`SELECT count(*) AS found FROM shelf WHERE ${where}`, ...words), { total } = one(`SELECT count(*) AS total FROM shelf WHERE ${listed}`);
      return { total, found, items: all(`SELECT * FROM shelf WHERE ${where} ORDER BY id DESC LIMIT ?`, ...words, most).map(i => read(i)) };
    },
    /** One thing with all its rows. `id` is the number of the question itself, so the thing is `item`. */
    shelf_read({ item }) {
      const row = one("SELECT * FROM shelf WHERE id=?", item);
      return row ? read(row, true) : null;
    },
    shelf_star: ({ item, on }) => void run("UPDATE shelf SET star=? WHERE id=?", Number(on), item),
    /** It goes from the shelf. The copy of a picture goes when the shelf is tidied, and a file of the person's stays where it is. */
    shelf_drop: ({ item }) => void run("DELETE FROM shelf WHERE id=?", item),
    /** The message it came with, in the form that a search gives. */
    shelf_place({ item }) {
      const t = one("SELECT t.* FROM turns t JOIN shelf s ON s.turn=t.id WHERE s.id=?", item);
      return t ? { ref: `turn:${t.id}`, chat: t.chat, prompt: t.prompt, before: one("SELECT count(*) AS n FROM turns WHERE chat=? AND prompt=? AND id<?", t.chat, t.prompt, t.id).n, text: "", when: t.ts } : null;
    },
    /** Lets go of what is too old or too much. What has a star stays, and takes no room from the others. `files` are the
     * copies that are there, each with its size. Gives back those that nothing needs any more. */
    shelf_tidy({ files, now = Date.now(), room = ROOM }) {
      run("DELETE FROM shelf WHERE star=0 AND ts<?", now - KEPT);
      const sizes = new Map(files.map(f => [f.name, f.size]));
      let used = 0;
      const seen = new Set();
      for (const { hash, star } of all("SELECT hash, max(star) AS star FROM shelf WHERE hash!='' GROUP BY hash ORDER BY max(id) DESC")) {
        if (!star) used += sizes.get(hash) ?? 0;
        if (star || used <= room) seen.add(hash);
        else run("DELETE FROM shelf WHERE hash=?", hash);
      }
      return files.map(f => f.name).filter(name => !seen.has(name));
    },
  };
  return { ops };
}
