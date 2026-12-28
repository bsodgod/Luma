// Which places in programs have a name here: findings, and what chats named in IDA. `goto/spots.rs` finds them in a text.
// A part of `history.mjs`. Addresses stay text, for JSON's numbers are too small for 64 bits.

/** So many of each are given, the newest ones. */
const MOST = 3000;
/** A name of a program and nothing else, for a change can have more behind it. */
const NAME = /^[A-Za-z_?$@~][\w$?@~:]{3,199}$/;
/** An address, or IDA's own name for one. */
const PLACE = /^(?:0x[0-9a-f]{1,16}|sub_[0-9a-f]{4,16})$/i;
/** The file of a database, if anybody knows it. Without that nobody could say which program is meant. */
const fileOf = ({ db, file }) => file || (/[\\/]/.test(db) ? db : "");
/** What lies inside a function has no place of its own. */
const INSIDE = /local|stack|var|param|arg/i;

export function places({ all, projectOf }) {
  /** This project's own, and what other projects know about the same programs. */
  const SEEN = "(project=? OR key IN (SELECT key FROM findings WHERE project=?))";

  const ops = {
    goto_known({ cwd }) {
      const project = projectOf(cwd);
      // A field has its offset in a structure where others have their place.
      const findings = all(`SELECT id, name, program, build, rva, base_known FROM findings WHERE ${SEEN} AND rva!='' AND status!='wrong' AND kind!='field' ORDER BY updated DESC, id DESC LIMIT ${MOST}`, project, project);
      const set = new Map();
      for (const { ea, name, kind, db, base, ...one } of all(`SELECT l.ea, l.new AS name, l.kind, c.db, c.file, c.base FROM ida_calls c JOIN ida_log l ON l.call=c.id WHERE c.project=? AND c.sort='names' AND l.ok=1 AND l.ea!='' ORDER BY c.ts DESC, c.id DESC, l.id DESC LIMIT ${MOST * 3}`, project)) {
        const key = `${db} ${ea.toLowerCase()}`, file = fileOf({ db, ...one });
        if (file && set.size < MOST && PLACE.test(ea) && !INSIDE.test(kind) && !set.has(key)) set.set(key, { name, ea, file, base });
      }
      // An agent of a swarm is there by its place in it and not as a chat.
      const chats = all(`SELECT chat, db, max(file) AS file, max(base) AS base FROM ida_calls WHERE project=? AND instr(chat, '/')=0 GROUP BY chat, db ORDER BY max(ts) DESC LIMIT ${MOST / 10}`, project);
      return { findings, changes: [...set.values()].filter(c => NAME.test(c.name)), chats: chats.map(({ chat, base, ...one }) => ({ chat, file: fileOf(one), base })).filter(c => c.file) };
    },
  };
  return { ops };
}
