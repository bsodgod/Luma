/* What an answer really ran, and the person's own command to try it. */

/** `who` names the chat or the swarm. */
const ranCard = (r, who) => {
  const t = r.try;
  const run = t?.key && button("quiet", () => sure("Run this on your PC?", t.command, "Run it", () => act("ran.try", { ...who, key: t.key }), "main"), "Try it");
  // The last lines are the ones that matter.
  const lines = t?.lines && h("pre", "ida-text", t.lines);
  if (lines) requestAnimationFrame(() => { lines.scrollTop = lines.scrollHeight; });
  const stop = t?.stop && button("quiet", () => press(stop, () => act("ran.stop", who)), "Stop");
  return h("div", "files",
    r.warn && h("div", "small wait", r.warn), r.text && h("div", "small", r.text),
    t?.last && h("div", "small", t.last), lines,
    (run || stop) && h("div", "quiets", run, stop));
};

{
  const team = SCREENS.team.draw;
  SCREENS.team.draw = d => {
    const all = team(d);
    if (d.ran) all.splice(-1, 0, ranCard(d.ran, { swarm: d.id }));
    return all;
  };
}
