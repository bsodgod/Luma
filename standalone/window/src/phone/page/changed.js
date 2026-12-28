
/* What a swarm changed in its folder, and the way back. */

{
  const team = SCREENS.team.draw;
  SCREENS.team.draw = d => {
    const all = team(d);
    // Between the result and the agents. A swarm at work is not through yet, and one that only reads changes nothing.
    if (!d.gone && !d.active && d.mode_name !== "Read only") all.splice(-1, 0, h("div", "files", button("sum", () => open("changed", { id: d.id }), icon("files", 18), h("span", "", "Changed files"), icon("next", 14))));
    return all;
  };
}

const changedName = path => path.split(/[\\/]/).pop();
const changedBack = (d, again) => button("quiet", () => sure(again ? "Undo that?" : "Undo these changes?", again ? "The files become what the swarm had made of them." : "The files become what they were before the swarm. What was changed since stays as it is." + (d.unclear ? ` ${many(d.unclear, "file")} marked unclear ${d.unclear === 1 ? "was" : "were"} changed by a command, or by you.` : ""), again ? "Undo that" : "Undo", async () => {
  const said = await act("changed.undo", { id: d.id, key: d.key, again });
  if (said.left?.length) tell(`Not put back: ${said.left.join("; ")}`, true); else tell(`Put back ${many(said.back, "file")}`);
}), icon("undo", 16), again ? "Undo that" : "Undo all");

/** What was done in a copy goes into the folder, or is lost. */
const changedCopy = d => h("div", "quiets",
  d.n > 0 && button("quiet", () => sure("Apply these changes?", "They go into the folder on your PC. You can undo that. What you changed there at the same place stays, and is named.", "Apply", async () => {
    const said = await act("changed.bring", { id: d.id, key: d.key });
    if (said.left?.length) tell(`Not applied: ${said.left.join("; ")}`, true); else tell(`Applied ${many(said.applied, "file")}`);
  }), icon("check", 16), "Apply all"),
  button("quiet", () => sure("Discard these changes?", "They are deleted with the copy, and nothing brings them back. The folder stays as it is.", "Discard", () => act("changed.discard", { id: d.id, key: d.key }).then(() => tell("Discarded"))), icon("close", 16), "Discard"));

const changedLines = (d, f) => sheet(changedName(f.path), async body => {
  put(body, none("Loading…"));
  try {
    const said = await act("changed.diff", { id: d.id, key: d.key, path: f.path });
    if (said.not || !said.text) return fill(body, none(said.not || "There is nothing to show."));
    const lines = said.text.split("\n"), first = lines.findIndex(l => l.startsWith("@@")), box = make("div", "diff");
    for (const l of lines.slice(Math.max(first, 0))) box.append(l.startsWith("@@") ? make("div", "gap", l.replace(/^@@ -\d+(?:,\d+)? \+(\d+).*?@@ ?/, "Line $1  ")) : make("div", l[0] === "+" ? "plus" : l[0] === "-" ? "minus" : "", l || " "));
    fill(body, h("p", "small", f.path), h("div", "wide", box), said.cut && h("p", "small", "It is longer than this. The rest is on the PC."));
  } catch (e) { fill(body, none(e.message)); }
}, { full: true });

SCREENS.changed = {
  tab: "swarm", live: a => `changed/${a.id}`,
  top: () => ({ title: "Changed files", about: live?.n ? live.sum : "", back: true }),
  draw: d => {
    if (d.gone) return none("This swarm is no longer in the list.");
    const gaps = (d.gaps ?? []).map(gap => h("p", "small", gap));
    if (!d.files) return [d.none && none(d.none), gaps];
    return [
      d.copy ? !d.off && changedCopy(d) : d.n > 0 && !d.off && h("div", "quiets", changedBack(d, false)),
      d.files.map(f => line(() => changedLines(d, f), changedName(f.path), [f.path.includes("/") && f.path, f.by].filter(Boolean).join(" · "), { end: h("span", "ends", f.state && h("small", f.state, f.state), signs(f.plus, f.minus)) })),
      d.n > d.files.length && h("p", "small end", `${d.n - d.files.length} more are on the PC.`),
      d.back > 0 && [h("p", "small", `${many(d.back, "file")} put back`), !d.off && h("div", "quiets", changedBack(d, true))],
      d.off && h("p", "small", d.off), gaps, h("p", "small", d.until),
    ];
  },
};
