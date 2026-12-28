// For the tests of the history: it runs as the window runs it, with a file and a home of its own.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

/** Runs `work` with a history in a folder of its own. `after` looks at the file once it is closed. */
export async function withHistory(work, after = () => {}) {
  const home = mkdtempSync(join(realpathSync.native(tmpdir()), "luma-history-"));
  try {
    await started(home, work);
    await after(home);
  } finally {
    rmSync(home, { recursive: true, force: true });
  }
}

/** Runs it on the file that lies in `home`. `ask` gives what it answers, `ask.wrong` why it does not, and `told` holds what
 * it said by itself. `kill` ends it at once. `person` is the home folder of the person. */
export async function started(home, work, { person = home, quiet = "60000" } = {}) {
  const env = { ...process.env, USERPROFILE: person, HOME: person, CLAUDE_CONFIG_DIR: join(person, ".claude"), CODEX_HOME: join(person, ".codex") };
  const history = spawn(process.execPath, [fileURLToPath(new URL("history.mjs", import.meta.url)), join(home, "history.db"), quiet], { stdio: ["pipe", "pipe", "ignore"], env });
  // Not "exit": what it said last can still be on its way then.
  const waiting = [], told = [], ended = new Promise(done => history.once("close", done));
  createInterface({ input: history.stdout }).on("line", line => {
    const answer = JSON.parse(line);
    if ("ok" in answer) waiting.shift()(answer);
    else told.push(answer);
  });
  ended.then(() => waiting.splice(0).forEach(done => done({ ok: false, error: "It ended." })));
  history.stdin.on("error", () => {});
  const send = op => new Promise(done => {
    waiting.push(done);
    history.stdin.write(`${JSON.stringify(op)}\n`);
  });
  const ask = async op => {
    const { ok, data, error } = await send(op);
    assert.ok(ok, error);
    return data;
  };
  ask.wrong = async op => {
    const { ok, error } = await send(op);
    assert.ok(!ok, "It worked.");
    return error;
  };
  try {
    await work(ask, home, told, ended, () => history.kill());
  } finally {
    history.stdin.end();
    const late = setTimeout(() => history.kill(), 5000);
    await ended;
    clearTimeout(late);
  }
}

/** A message with its answer. Gives what came along with it. */
export async function say(ask, cwd, chat, prompt, reply, { status = "done", tools = "", faults, answered, ...more } = {}) {
  const { turn, before } = await ask({ op: "begin", cwd, chat, origin: "chat", model: "a/one", prompt, tokens: 1200, ...more });
  await ask({ op: "finish", turn, model: "a/one", reply, tools, status, faults, answered });
  return before;
}
