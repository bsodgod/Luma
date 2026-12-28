// Files what was saved under another project, after a folder got another name or place. `history.mjs` loads it.
import { existsSync } from "node:fs";
import { basename, dirname, resolve } from "node:path";
import { inside } from "./folders.mjs";

/** The tables that name a project, each with the column that tells which chat a row is of. A list and an old chat are the
 * folder's own. */
const TABLES = { turns: "chat", findings: "chat", refusals: "chat", ida_calls: "chat", versus: "source", votes: "(SELECT source FROM versus v WHERE v.grp=votes.grp)", jobs_many: "", brought_chats: "", folders: "" };
/** Those that also keep the folder as the window writes it. The Shelf knows only that. */
const WRITTEN = ["jobs_many", "versus", "brought_chats"];

/** The agents of a swarm have names that begin with that of its chat. */
const of = column => `substr(${column}, 1, instr(${column} || '/', '/') - 1) IN (SELECT value FROM json_each(?))`;

/** `all` and `run` ask the history's file, `together` does things at once, and `projectOf` names the project of a folder. */
export function mover({ all, run, together, projectOf }) {
  /** All projects that something is filed under, or those below one. */
  const projects = above => all(Object.keys(TABLES).map(t => `SELECT project FROM ${t}`).join(" UNION ")).map(r => r.project).filter(p => !above || p !== above && p.startsWith(inside(above)));

  /** Files all of the project `from` under another one, or only what these chats made. */
  function refile(from, project, chats = null) {
    if (from === project) return;
    const made = column => (chats ? [`AND ${of(column)}`, [JSON.stringify(chats)]] : ["", []]);
    together(() => {
      // Notes are read again where they are now.
      if (!chats) {
        run("DELETE FROM search WHERE rowid IN (SELECT at FROM places WHERE project=? AND ref LIKE 'note:%')", from);
        run("DELETE FROM places WHERE project=? AND ref LIKE 'note:%'", from);
        run("DELETE FROM notes WHERE project=?", from);
      }
      const [only, whose] = made("chat"), texts = `project=? AND ref LIKE 'turn:%' AND CAST(substr(ref, 6) AS INTEGER) IN (SELECT id FROM turns WHERE project=? ${only})`;
      run(`UPDATE search SET project=? WHERE rowid IN (SELECT at FROM places WHERE ${texts})`, project, from, from, ...whose);
      run(`UPDATE OR REPLACE places SET project=? WHERE ${texts}`, project, from, from, ...whose);
      for (const [table, chat] of Object.entries(TABLES)) {
        const [only, values] = made(chat);
        if (chat || !chats) run(`UPDATE ${table} SET project=? WHERE project=? ${only}`, project, from, ...values);
      }
      // What the person struck goes with what it is about.
      const its = "(ref IN (SELECT 'turn:' || id FROM turns WHERE project=?1) OR ref IN (SELECT 'brought:' || b.id FROM brought b JOIN brought_chats c ON c.chat=b.chat WHERE c.project=?1))";
      run(`UPDATE OR REPLACE struck SET project=?1 WHERE project=?2 ${chats ? `AND ${its}` : ""}`, project, from);
    });
  }

  return {
    projects,
    refile,
    /** The person says that the folder `from` of these chats is the one at `to` now. If it is not there any more (`gone`), all
     * that was filed under it goes there, and what lies below it too, as far as that is there. If its drive is only away
     * (`isAway`), other folders on it may come back, so none of them is touched. If it was a part of a project that is still
     * there, what its chats made goes along, and what is the folder's own. */
    moved({ from, to, chats }, gone, isAway) {
      const here = resolve(from).toLowerCase(), project = projectOf(to);
      const old = all("SELECT DISTINCT project FROM turns WHERE chat IN (SELECT value FROM json_each(?))", JSON.stringify(chats)).map(t => t.project);
      together(() => {
        for (const one of new Set([...old, here])) {
          const dead = gone(one), whole = dead || one === here && isAway(one);
          // A folder in it can still have its name. Then it is one above that has another.
          let [was, is] = [resolve(from), resolve(to)];
          while (whole && was.length > one.length && basename(was).toLowerCase() === basename(is).toLowerCase()) [was, is] = [dirname(was), dirname(is)];
          const start = inside(was).toLowerCase(), put = [is.replace(/\\$/, ""), was.replace(/\\$/, "").length + 1];
          /** What lies in the folder that moved, or only what is of that one itself. */
          const lies = column => (whole ? [`substr(small(${column}) || '\\', 1, ?)=?`, start.length, start] : [`small(${column})=?`, here]);
          const [folder, ...values] = lies("folder"), [place, ...places] = dead ? lies("project") : ["small(project)=?", here];
          const goes = (from, project) => {
            if (whole) refile(from, project);
            else {
              // A list names no chat, and an old chat is none that the window knows. What was refused in one goes with it.
              const own = all(`SELECT chat FROM brought_chats WHERE project=? AND ${folder}`, from, ...values).map(c => c.chat);
              for (const table of ["jobs_many", "brought_chats"]) run(`UPDATE ${table} SET project=? WHERE project=? AND ${folder}`, project, from, ...values);
              refile(from, project, [...chats, ...own]);
            }
            for (const table of WRITTEN) run(`UPDATE ${table} SET folder=? || substr(folder, ?) WHERE project=? AND ${folder}`, ...put, project, ...values);
          };
          if (dead && was.length === one.length) {
            for (const below of projects(one)) {
              const there = inside(is).toLowerCase() + below.slice(inside(one).length);
              if (existsSync(there)) goes(below, there);
            }
          }
          goes(one, project);
          run(`UPDATE shelf SET project=? || substr(project, ?) WHERE ${place}`, ...put, ...places);
        }
      });
    },
  };
}
