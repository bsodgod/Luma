// What the history tells about the answer to a program that came in by a door. `history.mjs` loads it.

/** `one` asks the history's file for one line. */
export const doors = ({ one }) => ({
  ops: {
    /** How an answer ended, what it said, and whether it was a refusal. */
    door({ turn }) {
      const t = one("SELECT status, reply FROM turns WHERE id=?", turn);
      const refusal = t && one("SELECT sure, extent FROM refusals WHERE turn=? AND verdict!='none'", turn);
      return t ? { ...t, refusal: refusal ? { sure: Boolean(refusal.sure), extent: refusal.extent } : null } : null;
    },
    /** Whether one of a swarm's models refused something. What only reads like it counts once the person said that it is one. */
    door_swarm: ({ swarm }) => Boolean(one("SELECT 1 FROM refusals WHERE chat LIKE ? ESCAPE '\\' AND verdict!='none' AND (sure=1 OR verdict!='')", `${swarm.replace(/[_%\\]/g, "\\$&")}/%`)),
  },
});
