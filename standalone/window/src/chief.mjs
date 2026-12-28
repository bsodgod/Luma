// What the history tells a chief about a chat that is not open now. `history.mjs` loads it.

/** `one` asks the history's file for one line. */
export const chief = ({ one }) => ({
  ops: {
    /** The answer a message got, or without one the last answer in a chat. */
    chief: ({ chat, turn }) => {
      // Nothing of it was saved, and the answer before it is another one.
      if (turn === 0) return null;
      const t = turn ? one("SELECT status, reply FROM turns WHERE id=?", turn) : one("SELECT status, reply FROM turns WHERE chat=? AND status!='running' ORDER BY id DESC LIMIT 1", chat);
      return t ?? null;
    },
  },
});
