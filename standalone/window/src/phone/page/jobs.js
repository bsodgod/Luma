/* What Luma does by itself: which jobs there are, how they stand, and what ran. They are written on the PC. */

ICONS.jobs = "M4 6h16v5M4 6v14h6M4 10h9M8 3.500V7M16 3.500V7M17 13a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM17 15v2.200l1.500 .8";
MORE.push(["jobs", "Jobs", "jobs", "What runs at set times, at night or on a change"]);
const jobsAbout = job => [job.when, job.access, job.pays && "paid by use", job.swarm && "swarm", job.folder].filter(Boolean).join(", ");
const jobsRow = job => {
  const about = jobsAbout(job);
  const said = (job.tone || job.works || job.waits) && job.line && h("span", "state " + (job.tone === "failed" ? "failed" : ""), job.line);
  const one = line(() => jobsSheet(job.id), job.name, said ? h("span", "", said, job.tone === "failed" ? "" : `, ${about}`) : about, { color: job.color, live: job.works });
  return h("div", "row-switch" + (job.on ? "" : " off"), one, toggle(`${job.name} on or off`, job.on, on => act("jobs.on", { id: job.id, on })));
};
const jobsSheet = id => sheet("Job", (body, one) => {
  one.redraw = () => {
    const job = (live?.jobs ?? []).find(j => j.id === id);
    if (!job) return fill(body, none("This job was removed."));
    const stops = job.works || job.waits;
    const run = button("main", () => press(run, () => act(stops ? "jobs.stop" : "jobs.run", { id }), !stops ? "It starts as soon as it can" : job.works ? "It stops" : "It does not run now"), stops ? "Stop" : "Run now");
    run.disabled = !stops && !job.may;
    fill(body, h("p", "", h("b", "", job.name)), h("p", "soft", jobsAbout(job)), job.line && h("p", job.tone === "failed" ? "bad" : "soft", job.line),
      run.disabled && h("p", "small", "It runs any command without asking. Run it on the PC, or allow full access from a phone there, under Settings."), h("div", "buttons", run));
  };
  one.redraw();
});
SCREENS.jobs = {
  tab: "more", live: () => "jobs",
  top: () => ({ title: "Jobs", back: true }),
  draw: d => {
    const jobs = d.jobs ?? [], of = night => jobs.filter(j => j.night === night).map(jobsRow);
    const runs = (d.runs ?? []).map(r => line(r.chat && (() => open(r.swarm ? "team" : "chat", { id: r.chat })), r.name, [r.tone !== "asks" && r.state, r.line].filter(Boolean).join(": ") || (r.tone === "done" ? "Done" : when(r.at)), { end: h("span", "state " + r.tone, r.tone === "asks" ? r.state : when(r.at)) }));
    if (!jobs.length && !runs.length) return none("No job is set. They are written on the PC, on the page Jobs.");
    return [part("", of(false)), part("Night list", of(true).length && h("p", "small", d.night), of(true)), part("Runs", runs)];
  },
};
