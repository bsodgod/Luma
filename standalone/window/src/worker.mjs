// The agents of "+ Run agent" are run by the original's run-worker.mjs. The window's copy of that script differs in the
// lines that `worker.json` names, and those lines ask this file, which lies beside the copy.
import { readFileSync, readdirSync, statSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { judge } from "../../../../refusals.mjs";
import { redact } from "../../../../secrets.mjs";
import { clock, learn, until } from "../../../../spent.mjs";

export { redact };

const name = one => `${one.provider}/${one.model}`;
/** Notes what became of a try. */
export const heard = (one, limit, said) => learn(name(one), limit, said);

/**
 * What OMP gets along for an agent that may do this, as in a chat. `omp.rs` writes it. Without it no agent may run. Of the
 * programs that agents were started for, it may look into the one that its own prompt names.
 */
export function given(may, prompt = "") {
  try {
    const { opens = [], ...all } = JSON.parse(readFileSync(new URL(`${may}.json`, import.meta.url), "utf8"));
    const path = opens.find(one => prompt.includes(`\`${one}\``));
    return path ? { ...all, env: { ...all.env, LUMA_OPENS: path } } : all;
  } catch {
    return null;
  }
}

/** The agent's prompt from its file, which from then on has no keys and passwords. */
export function taken(file) {
  const prompt = readFileSync(file, "utf8"), clean = redact(prompt);
  try {
    if (clean !== prompt) writeFileSync(file, clean);
  } catch {}
  return prompt;
}

/** Why a message failed. OMP adds where it put the request down, which is of no use to the person. */
export const reason = last => (last?.errorMessage ?? "").split("\n").filter(line => !line.startsWith("raw-http-request")).join("\n").trim();

/** What to say if the model's service refused, or null. `last` is the message that failed. The history looks for the same signs. */
export function refusal(last) {
  if (!last) return null;
  const { type: kind, category, explanation } = last.stopDetails ?? {}, said = reason(last);
  if (!judge({ status: "failed", faults: [{ said, kind, category, explanation }] })) return null;
  return `A safety check of the model's maker stopped this. No other model is asked.\n\n${said}`.trim();
}

/**
 * The models to try, in this order. `omp.rs` names for each provider those that may take over from it: what is paid by use
 * never follows a plan. One that is used up comes after the one that takes over, and `skipped` says so.
 */
export function chainOf(models, may, now = Date.now()) {
  const allowed = list => list.filter((m, i) => !i || may?.next?.[list[0].provider]?.includes(m.provider));
  const all = allowed(models), back = one => until(name(one), now);
  if (all.length < 2 || !back(all[0]) || back(all[1])) return all;
  return Object.assign(allowed([all[1], all[0]]), { skipped: { ...all[0], why: `${all[0].model} is used up until ${clock(back(all[0]))}, so ${all[1].model} does it` } });
}

/**
 * Keeps all that an agent said beside the run's record, which has only the end of its last message, because the window reads
 * all records again and again. `last` is what the script takes for the answer: its last message, or why it failed. All of it
 * comes without keys and passwords.
 */
export function keep(record, said = [], last) {
  const parts = last === undefined ? said : last.startsWith(said.at(-1) ?? "") ? [...said.slice(0, -1), last] : [...said, last];
  const text = parts.join("\n\n").trim(), most = 200_000;
  if (text.length <= 4000 && parts.length < 2) return;
  try {
    writeFileSync(record.replace(/\.json$/, ".answer.txt"), text.length > most ? `[The start is missing]\n\n${text.slice(-most)}` : text);
  } catch {}
}

/** Keeps the newest 80 ended runs of each folder, 400 in all. What lies beside a record goes with it. */
export function tidy(dir) {
  const names = readdirSync(dir), at = name => join(dir, name), seen = new Map();
  const read = name => {
    try {
      const { status, project } = JSON.parse(readFileSync(at(name), "utf8"));
      return status === "running" ? [] : [{ name, project, ended: statSync(at(name)).mtimeMs }];
    } catch {
      return [];
    }
  };
  const drop = name => { try { unlinkSync(at(name)); } catch {} };
  let all = 0;
  for (const { name, project } of names.filter(n => /^run-.*\.json$/.test(n)).flatMap(read).sort((a, b) => b.ended - a.ended)) {
    seen.set(project, (seen.get(project) ?? 0) + 1);
    if (seen.get(project) <= 80 && ++all <= 400) continue;
    for (const kind of [".json", ".prompt.txt", ".answer.txt"]) drop(name.replace(/\.json$/, kind));
  }
  // The prompt is written before the record, so a young one without a record is just starting.
  for (const name of names) {
    const own = /^(run-.*)\.(prompt|answer)\.txt$/.exec(name);
    try {
      if (own && !names.includes(`${own[1]}.json`) && Date.now() - statSync(at(name)).mtimeMs > 36e5) drop(name);
    } catch {}
  }
}
