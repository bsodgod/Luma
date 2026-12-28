// Which models are used up, so that a new agent begins with the one that takes over. Each chat, each agent of "+ Run agent"
// and the window tell the others by way of one file; `spent.rs` is the window's side of it. As an add-on of OMP this looks
// after the helpers of a chat.
import { readFileSync, renameSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const file = () => join(process.env.AI_ORCHESTRATOR_HOME || join(homedir(), ".ai-orchestrator"), "spent.json");
const SOON = 15 * 60e3, LONGEST = 35 * 864e5;

/** By "provider/model": `until` when, and `at` when that was said. `plan` is what a plan's own figures say. */
function all() {
  try {
    return JSON.parse(readFileSync(file(), "utf8")) ?? {};
  } catch {
    return {};
  }
}

/** Until when a model takes nothing more, or 0. A time that is too far was misread. */
export function until(model, now = Date.now()) {
  const at = Number(all()[model]?.until) || 0;
  return at > now && at < now + LONGEST ? at : 0;
}

export const clock = ms => new Date(ms).toLocaleString([], { ...(new Date(ms).toDateString() === new Date().toDateString() ? {} : { month: "short", day: "numeric" }), hour: "2-digit", minute: "2-digit", hour12: false });

/** In how many seconds a limit ends, by the words of who set it, or nothing. The same as `back_in` in `board/wait.rs`. */
export function backIn(text) {
  const long = { d: 86400, day: 86400, days: 86400, h: 3600, hr: 3600, hrs: 3600, hour: 3600, hours: 3600, m: 60, min: 60, mins: 60, minute: 60, minutes: 60, s: 1, sec: 1, secs: 1, second: 1, seconds: 1 };
  for (const [, words] of text.toLowerCase().matchAll(/(?:reset|again|retry|available)[a-z]*\s*(?:in|after) [~ ]*(?:about )?((?:\d+(?:\.\d+)?\s*[a-z]+[, ]*(?:and )?)+)/g)) {
    let sum = 0;
    for (const [, n, unit] of words.matchAll(/(\d+(?:\.\d+)?)\s*([a-z]+)/g)) {
      if (!long[unit]) break;
      sum += n * long[unit];
    }
    if (sum >= 1 && sum < 400 * 86400) return Math.floor(sum);
  }
}

/** Notes what became of a try: a model that is used up is left alone until it is back, or for 15 minutes if it does not say. One that answers is there again. */
export function learn(model, limit, said = "", now = Date.now()) {
  const had = all(), next = Object.fromEntries(Object.entries(had).filter(([name, one]) => one?.until > now && name !== model));
  if (limit) next[model] = { until: Math.max(now + (backIn(said) * 1000 || SOON), had[model]?.plan ? had[model].until : 0), at: now };
  else if (!(model in had)) return;
  try {
    const part = `${file()}.${process.pid}.part`;
    writeFileSync(part, JSON.stringify(next));
    renameSync(part, file());
  } catch {
    // Then the next one tries it too, as before.
  }
}

const bare = model => String(model).replace(/:(off|minimal|low|medium|high|xhigh|max|auto|inherit)$/, "");

/** The models that a helper is to get instead, if the first of those it has is used up and another one is not. */
export function instead(models = [], now = Date.now()) {
  const back = until(bare(models[0]), now), left = models.filter(model => !until(bare(model), now));
  return back && left.length ? { model: left, note: `${bare(models[0]).split("/").at(-1)} is used up until ${clock(back)}` } : undefined;
}

export default function (pi) {
  pi.on("before_subagent_spawn", event => instead(event.patterns));
  // OMP only goes on with another model at a limit; see `safe.yml`.
  pi.on("retry_fallback_applied", event => learn(bare(event.from), true, String(event.reason ?? "")));
}
