/* The list of what the person asked in a chat. In the window it stands at the right edge, see trail.rs. */

const askedAt = () => says.flatMap((m, i) => m.me.trim() || m.pictures ? [i] : []);
/** A message in a line: its first one that is neither quoted nor the fence of a piece of code. */
const firstLine = words => { const all = own(words).split("\n").map(l => l.trim()).filter(Boolean); return all.find(l => !l.startsWith("```")) ?? all[0] ?? "A picture"; };
const trailMenu = next => { const n = askedAt().length; return n > 0 && menuLine("chat", "What you asked", next(trailSheet), many(n, "message")); };
const trailSheet = () => {
  const { body } = sheet("What you asked", body => body.append(...askedAt().map(i => line(() => shut(() => leadTo(i)), firstLine(says[i].me)))), { full: true });
  // Before it was open it had no height.
  body.scrollTop = body.scrollHeight;
};
const leadTo = i => {
  const box = shown[i]?.box;
  if (!box) return;
  box.scrollIntoView({ block: "start" });
  box.classList.add("spot"); setTimeout(() => box.classList.remove("spot"), 2500);
};
