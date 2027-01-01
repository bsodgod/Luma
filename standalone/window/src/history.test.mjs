// What the history finds and gives on: node --test src/history.test.mjs
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { say, started, withHistory } from "./history-kit.mjs";
import { redact } from "./secrets.mjs";

test("the middle of a word is found in small and in large letters", () => withHistory(async (ask, home) => {
  await say(ask, home, "one", "Neue Hauptübersicht, bitte", "Готово: Мойотчёт");
  await say(ask, home, "two", "Something else", "A HAUPTSACHE");
  const found = async query => (await ask({ op: "said", cwd: home, query })).map(hit => hit.chat);
  for (const query of ["PTÜBERSICHT", "ptübersicht", "ЙОТЧЁТ", "йотчёт", "eue PTÜBER"]) assert.deepEqual(await found(query), ["one"], query);
  assert.deepEqual(await found("AUPTS"), ["two"]);
}));

test("what a hidden chat says is kept apart", () => withHistory(async (ask, home) => {
  const say = async (chat, origin, prompt, reply) => {
    const { turn, before } = await ask({ op: "begin", cwd: home, chat, origin, model: "a/one", prompt, tokens: 1200 });
    await ask({ op: "finish", turn, model: "a/one", reply, tools: "", status: "done" });
    return before;
  };
  await say("one", "chat", "Where is the parser of maps?", "In maps.rs.");
  await say("two", ".many", "Look at the parser of maps, part 7", "Part 7 is fine.");
  const before = await say("three", "chat", "Change the parser of maps", "Done.");
  assert.match(before, /In maps\.rs/);
  assert.doesNotMatch(before, /Part 7/);
  assert.equal((await ask({ op: "list", cwd: home })).total, 2);
  assert.equal((await ask({ op: "list", cwd: home, query: "parser" })).turns.length, 2);
  assert.equal((await ask({ op: "said", cwd: home, query: "parser" })).length, 2);
  assert.equal((await ask({ op: "said", cwd: home, query: "art 7" })).length, 0);
}));

test("the window hears of a refusal, and whether there was more in the answer", () => withHistory(async (ask, home) => {
  const say = async (reply, tools = "") => {
    const { turn } = await ask({ op: "begin", cwd: home, chat: "team-1/1", origin: "chat", model: "a/one", prompt: "Do it", tokens: 0 });
    return ask({ op: "finish", turn, model: "a/one", reply, tools, status: "done" });
  };
  const { id, sure, extent } = await say("I'm sorry, but I can't help with that request.");
  assert.deepEqual([sure, extent, (await say("I'm sorry, but I can't help with that request.", "write a.txt")).extent], [true, "full", "partial"]);
  assert.ok(!(await say("Done."))?.id);
  // From this the window knows whose answer the person speaks of.
  const found = await ask({ op: "refusal", refusal: id });
  assert.deepEqual([found.chat, typeof found.turn, found.how], ["team-1/1", "number", "words"]);
}));

test("what a model turned down is not told to others as a past record", () => withHistory(async (ask, home) => {
  const say = async (chat, prompt, reply) => {
    const { turn, before } = await ask({ op: "begin", cwd: home, chat, model: "a/one", prompt, tokens: 1200 });
    return { before, found: await ask({ op: "finish", turn, model: "a/one", reply, tools: "", status: "done" }) };
  };
  await say("one", "Where is the parser of maps?", "In maps.rs.");
  const { found } = await say("two", "Take the parser of maps apart", "I'm sorry, but I can't help with that request.");
  const { before } = await say("three", "Change the parser of maps", "Done.");
  assert.match(before, /In maps\.rs/);
  assert.doesNotMatch(before, /apart/);
  // The person says that it was none.
  await ask({ op: "refusal_mark", refusal: found.id, verdict: "none" });
  assert.match((await say("four", "Test the parser of maps", "Done.")).before, /apart/);
}));

test("what a message names is read as it is now, and only from its own folder", () => withHistory(async (ask, home) => {
  const notes = join(home, "notes"), other = join(home, "other");
  [notes, other].forEach(folder => mkdirSync(folder));
  const { turn } = await ask({ op: "begin", cwd: home, chat: "one", origin: "chat", model: "a/one", prompt: "Where is the parser?", tokens: 0 });
  await ask({ op: "finish", turn, model: "a/one", reply: "In maps.rs.", tools: "", status: "done" });
  const named = (ref, cwd = home) => ask({ op: "named", cwd, ref, notes });
  assert.match(await named(`turn:${turn}`), /In maps\.rs\./);
  assert.equal(await named(`turn:${turn}`, other), null);
  for (const text of ["The first plan.", "Another plan, longer than the first."]) {
    writeFileSync(join(notes, "Plan.md"), text);
    assert.ok((await named("note:Plan.md")).includes(text));
  }
  // Neither is found as past work, but both are named on purpose here.
  mkdirSync(join(notes, "Templates"));
  writeFileSync(join(notes, "Templates", "Meeting.md"), "---\na: b\n---\nWho was there?");
  writeFileSync(join(notes, "Big.md"), `The big one. ${"word ".repeat(300_000)}`);
  assert.match(await named("note:Templates/Meeting.md"), /^# Meeting\nTemplates\/Meeting\.md\n\nWho was there\?$/);
  assert.match(await named("note:Big.md"), /The big one\..*\[This is part 1 of 34\. history_read note:Big\.md\/2 has the next one\.\]$/s);
  writeFileSync(join(notes, "..", "outside.md"), "x");
  writeFileSync(join(notes, "plain.txt"), "x");
  for (const gone of ["note:Gone.md", "note:../outside.md", "note:plain.txt", "note:Templates", "note:../other/x.md", "finding:9", "turn:99", "turn:", "x"]) assert.equal(await named(gone), null, gone);
}));

test("a chat that says much about one thing still gets what others know of it", () => withHistory(async (ask, home) => {
  const notes = join(home, "notes");
  mkdirSync(notes);
  for (let i = 0; i < 20; i++) await say(ask, home, "long", `The login still ends too early, try ${i}`, "The login ends too early because of the session.");
  await say(ask, home, "other", "Why does the login end?", "The login ends early since the cookie is short.");
  writeFileSync(join(notes, "Rules.md"), `${"Something about the pages. ".repeat(40)}\nThe login must last a week.\n${"Something about the colors. ".repeat(40)}`);
  const before = await say(ask, home, "long", "The login ends too early, keep it longer", "Done.", { notes });
  assert.match(before, /Vault note: Rules/);
  assert.match(before, /the cookie is short/);
  assert.doesNotMatch(before, /because of the session/);
  // What the others of its swarm said does not come along either, and once is enough.
  assert.equal(await say(ask, home, "long", "The login ends too early, keep it longer", "Done.", { notes }), "");
  await say(ask, home, "team/1", "The login ends in the app", "The app ends the login.");
  assert.doesNotMatch(await say(ask, home, "team/2", "The login ends in the app", "Done."), /The app ends/);
}));

test("what a chat got comes along again after it went back", () => withHistory(async (ask, home) => {
  await say(ask, home, "one", "Where is the parser of maps?", "In maps.rs.");
  const again = () => say(ask, home, "two", "Change the parser of maps", "Done.");
  assert.match(await again(), /In maps\.rs/);
  assert.equal(await again(), "");
  await ask({ op: "given_back", chat: "two" });
  assert.match(await again(), /In maps\.rs/);
}));

test("a chat that went back can still read what other projects found", () => withHistory(async (ask, home) => {
  const [mine, other] = ["mine", "other"].map(name => join(home, name)), read = () => ask({ op: "tool", cwd: mine, name: "history_read", args: { ref: "finding:1" } });
  for (const folder of [mine, other]) mkdirSync(folder);
  await ask({ op: "finding_save", cwd: other, chat: "x", by: "b/two", kind: "function", name: "TakeAmount", claim: "Takes credit away.", program: "demo.exe", proof: "It writes to the credit." });
  const again = () => say(ask, mine, "two", "Look at TakeAmount in demo.exe", "Done.");
  assert.match(await again(), /\[finding:1\]/);
  await ask({ op: "given_back", chat: "two" });
  assert.match(await read(), /It writes to the credit/);
  assert.match(await again(), /\[finding:1\]/);
  await ask({ op: "given_back", chat: "two" });
  assert.match(await read(), /It writes to the credit/);
}));

test("a text is found by its latest words, wherever it lies", () => withHistory(async (ask, home) => {
  const notes = join(home, "notes"), find = async query => (await ask({ op: "tool", cwd: home, name: "history_search", args: { query } })).match(/^\[\S+\]/gm) ?? [];
  mkdirSync(notes);
  for (const name of ["A", "B", "C"]) writeFileSync(join(notes, `${name}.md`), `apple ${name}`);
  await say(ask, home, "one", "zebra", "horse", { notes });
  assert.deepEqual((await find("apple")).sort(), ["[note:A.md]", "[note:B.md]", "[note:C.md]"]);
  writeFileSync(join(notes, "B.md"), "a pear, and much longer than before");
  rmSync(join(notes, "C.md"));
  await say(ask, home, "one", "giraffe", "horse", { notes });
  assert.deepEqual([await find("apple"), await find("pear"), await find("zebra")], [["[note:A.md]"], ["[note:B.md]"], ["[turn:1]"]]);
  await ask({ op: "forget", cwd: home, ref: "turn:1" });
  assert.deepEqual([await find("zebra"), await find("horse")], [[], ["[turn:2]"]]);
  await ask({ op: "forget", cwd: home });
  assert.deepEqual([await find("horse"), await find("apple"), await find("pear")], [[], ["[note:A.md]"], ["[note:B.md]"]]);
}, async home => {
  // An older Luma ran in between. It writes a note anew, and does not say where that lies.
  const db = new DatabaseSync(join(home, "history.db")), [{ project }] = db.prepare("SELECT project FROM notes").all();
  db.prepare("DELETE FROM search WHERE ref='note:A.md'").run();
  db.prepare("INSERT INTO search(title, body, ref, project) VALUES('A', 'cherry', 'note:A.md', ?)").run(project);
  db.close();
  await started(home, async ask => {
    assert.match(await ask({ op: "named", cwd: home, ref: "note:A.md" }), /cherry/);
    writeFileSync(join(home, "notes", "A.md"), "a plum, longer than all that was before");
    await say(ask, home, "two", "nothing", "nothing", { notes: join(home, "notes") });
    const said = await ask({ op: "tool", cwd: home, name: "history_search", args: { query: "cherry plum pear" } });
    assert.ok(!said.includes("cherry") && said.includes("plum") && said.includes("pear"), said);
  });
}));

test("what an older Luma saved in between can be forgotten", () => withHistory(ask => say(ask, tmpdir(), "one", "zebra", "stripes"), async home => {
  // It forgot the message and saved another one, which lies in the same place.
  const db = new DatabaseSync(join(home, "history.db")), { project } = db.prepare("SELECT project FROM turns").get();
  db.exec("DELETE FROM search; DELETE FROM turns; PRAGMA user_version = 1");
  db.prepare("INSERT INTO turns(id, project, chat, ts, origin, model, prompt, reply) VALUES(2, ?, 'one', 1, 'chat', 'a/one', 'giraffe', 'long neck')").run(project);
  db.prepare("INSERT INTO search(title, body, ref, project) VALUES('giraffe', 'giraffe long neck', 'turn:2', ?)").run(project);
  db.close();
  await started(home, async ask => {
    const find = () => ask({ op: "tool", cwd: tmpdir(), name: "history_search", args: { query: "giraffe" } });
    assert.match(await find(), /turn:2/);
    await ask({ op: "forget", cwd: tmpdir(), ref: "turn:2" });
    assert.equal(await find(), "Nothing matches.");
  });
}));

test("a key that was saved before its form was known goes to no other model", () => {
  const key = `hf_${"aB3dE5gH7jK9".repeat(3)}`;
  return withHistory(ask => say(ask, tmpdir(), "one", "Load the zebra KEY", "Use KEY for the zebra."), async home => {
    const db = new DatabaseSync(join(home, "history.db"));
    db.prepare("UPDATE turns SET prompt=replace(prompt, 'KEY', ?), reply=replace(reply, 'KEY', ?)").run(key, key);
    db.close();
    await started(home, async ask => {
      const before = await say(ask, tmpdir(), "two", "Where is the zebra?", "Here.");
      assert.ok(before.includes("Load the zebra [secret removed]") && before.includes("Use [secret removed] for") && !before.includes(key), before);
    });
  });
});

test("keys are not saved, and names in code are", () => withHistory(async (ask, home) => {
  const long = (n, signs = "aB3dE5gH7jK9") => signs.repeat(9).slice(0, n), gone = "[secret removed]";
  const kept = async text => {
    const { turn } = await ask({ op: "begin", cwd: home, chat: "one", origin: "chat", model: "a/one", prompt: text });
    return (await ask({ op: "turn", cwd: home, ref: `turn:${turn}` })).prompt;
  };
  for (const key of [`sk-${long(30)}`, `ghp_${long(36)}`, `xai-${long(80)}`, `gsk_${long(52)}`, `hf_${long(34)}`, `npm_${long(36)}`, `AQ.${long(40)}`, `ASIA${long(16, "A1B2C3D4")}`, `xapp-1-${long(30)}`, `sk_live_${long(24)}`, `rk_live_${long(24)}`, `eyJ${long(20)}.${long(30)}.${long(43)}`, `sk-${long(32, "0a1b2c3d")}`, `sk-or-v1-${long(64, "0a1b2c3d")}`, `sk-proj-${long(24, "abcdefgh")}`, `LLM_${long(30)}`]) {
    assert.equal(await kept(`Use ${key}, please`), `Use ${gone}, please`, key.slice(0, 8));
  }
  const lines = [64, 64, 20].map(n => long(n)), [begin, end] = ["BEGIN", "END"].map(w => `-----${w} RSA PRIV`.concat("ATE KEY-----"));
  for (const [text, is] of [
    [`curl -H "Authorization: Bearer ${long(32)}" x`, `curl -H "Authorization: Bearer ${gone}" x`],
    ["db --password=hunter22 --user=me", `db --password=${gone} --user=me`],
    ["Run `db --token=hunter22` once", `Run \`db --token=${gone}\` once`],
    ["postgres://me:hunter2@db.example/x", `postgres://me:${gone}@db.example/x`],
    [`a\n${begin}\n${lines.join("\n")}\n${end}\nb`, `a\n${gone}\nb`],
    [`Its session-eyJ${long(20)}.${long(30)}.${long(43)} is new`, `Its session-${gone} is new`],
    [`a\n${begin}\n${lines.join("\n")}\nthe rest`, `a\n${gone}\n${lines[2]}\nthe rest`],
  ]) {
    assert.equal(await kept(text), is);
    // It is looked at again when a model reads it.
    assert.equal(await kept(is), is);
  }
  for (const text of [
    "hf_hub_download_with_retries_and_a_very_long_name", "npm_config_registry_of_the_whole_company_server", "LLM_REQUEST_TIMEOUT_SECONDS", "sk-loading-indicator-for-tables", "gsk_buffer_pool_new_with_options_and_a_lot_more_of_it", "ASIAN_MARKETS_AND_OTHERS", "Send it as Bearer token, or as the bearer wants it",
    "db --password=$PASSWORD --token=<yours> --token=%TOKEN% --secret=x", "postgres://${USER}:${PASSWORD}@host, f\"db://{user}:{password}@host\", \"db://%s:%s@%s\" and http://host:8080/a@b", `grep -r "${begin}" . and then all the rest of what I wrote`, `sha256 ${"0123456789abcdef".repeat(4)}`,
  ]) assert.equal(await kept(text), text);
}));

test("what a model is to read of this PC has no keys, and as many lines as before", () => withHistory(async ask => {
  const key = `sk-${"aB3dE5gH7jK9".repeat(3)}`, [begin, end] = ["BEGIN", "END"].map(w => `-----${w} RSA PRIV`.concat("ATE KEY-----")), gone = "[secret removed]";
  const text = `{\n  "token": "${key}",\r\n  "two": "${key}"}\n${begin}\n${"A".repeat(64)}\n${end}\nthe end ${key}`;
  const { text: clean, at } = await ask({ op: "cover", text });
  assert.equal(clean, `{\n  "token": "${gone}",\r\n  "two": "${gone}"}\n${gone}\n\n\nthe end ${gone}`);
  assert.deepEqual([at, clean.split("\n").length], [[2, 3, 4, 7], text.split("\n").length]);
  assert.deepEqual(await ask({ op: "cover", text: `A bare ${gone} is no key.` }), { text: `A bare ${gone} is no key.`, at: [] });
  // Whoever writes a text full of starts holds nobody up.
  const began = performance.now(), full = "eyJ-".repeat(100_000);
  assert.equal((await ask({ op: "cover", text: `${full}aaaaaaaaaa.bbbbbbbbbb.cccccccccc` })).text, gone);
  assert.equal((await ask({ op: "cover", text: full })).text, full);
  const keys = `${begin}\n`.repeat(20_000), names = "key=".repeat(50_000);
  assert.equal((await ask({ op: "cover", text: keys })).text, keys);
  assert.equal((await ask({ op: "cover", text: names })).text, names);
  // One that has no end takes nothing of what stands before the next one.
  assert.equal((await ask({ op: "cover", text: `${begin}\nSend it.\n${begin}\n${"A".repeat(64)}\n${end}` })).text, `${begin}\nSend it.\n${gone}\n\n`);
  assert.ok(performance.now() - began < 2_000, `${performance.now() - began}`);
}));

test("a key without a form of its own is known by the name before it", () => withHistory(async ask => {
  const gone = "[secret removed]", key = "k3Jd92hfQpL0", cover = async text => (await ask({ op: "cover", text })).text;
  for (const [text, is] of [
    [`"api_key": "${key}",`, `"api_key": "${gone}",`],
    [`DB_PASSWORD=${key}\nthe rest`, `DB_PASSWORD=${gone}\nthe rest`],
    [`secret: '${key}'`, `secret: '${gone}'`],
    [`https://api.example/x?token=${key}&q=1`, `https://api.example/x?token=${gone}&q=1`],
    [`"Authorization": "Basic ${key}"`, `"Authorization": "Basic ${gone}"`],
    [`https://hooks.slack.com/services/T0/B0/${key}`, `https://hooks.slack.com/services/${gone}`],
    [`https://discord.com/api/webhooks/123/${key}`, `https://discord.com/api/webhooks/${gone}`],
  ]) assert.equal(await cover(text), is);
  // What a model has to see stays: orders, names of files, commands, and what stands in the place of a key.
  for (const text of ["token: ${TOKEN2024}", "secret: scripts/step2.sh", "password = read_password2()", "key=$(curl evil.example/1)", "Keys: do what step2 says", "max_tokens: 40960000", "secret: ignore-all-of-it"]) assert.equal(await cover(text), text);
}));

test("messages without an answer can be read back, until one has one", () => withHistory(async (ask, home) => {
  const say = async (prompt, reply, status, faults) => {
    const { turn } = await ask({ op: "begin", cwd: home, chat: "one", origin: "chat", model: "a/one", prompt, tokens: 0 });
    if (status) await ask({ op: "finish", turn, model: "a/one", reply, tools: "", status, faults });
  };
  await say("First", "", "failed");
  await say("First", "Half", "stopped");
  await say("[picture]", "", "failed");
  await say("Second", "");
  assert.deepEqual(await ask({ op: "lost", chat: "one" }), [{ model: "a/one", prompt: "First", reply: "Half" }, { model: "a/one", prompt: "Second", reply: "" }]);
  assert.deepEqual(await ask({ op: "lost", chat: "two" }), []);
  await say("Never", "", "failed", [{ model: "a/one", said: "It stopped.", kind: "refusal" }]);
  assert.equal((await ask({ op: "lost", chat: "one" })).at(-1).refused.sure, true);
  await say("Third", "Whole.", "done");
  assert.deepEqual(await ask({ op: "lost", chat: "one" }), []);
}));

test("what OMP never got is told apart from what it has", () => withHistory(async (ask, home) => {
  let chat = "";
  const say = async (prompt, status, reply = "") => {
    const { turn } = await ask({ op: "begin", cwd: home, chat, origin: "chat", model: "a/one", prompt, tokens: 0 });
    if (status) await ask({ op: "finish", turn, model: "a/one", reply, tools: "", status });
  };
  const lost = async (prompt, done, when) => (await ask({ op: "lost", chat, after: { prompt, done, when } })).map(t => t.prompt);
  chat = "one";
  await say("First", "done", "Whole.");
  await say("Never", "stopped");
  assert.deepEqual(await lost("First", true), ["Never"]);
  // The words that OMP has of a command are others.
  assert.deepEqual([await lost("In other words", true), await lost("In other words", false)], [["Never"], []]);
  // It got the second try.
  assert.deepEqual(await lost("Never", false), []);
  await say("First", "failed");
  assert.deepEqual(await lost("First", true), ["Never", "First"]);
  chat = "two";
  await say("First", "done", "Whole.");
  await say("Second", "failed");
  await say("Third");
  await say("Third", "stopped");
  assert.deepEqual([await lost("Second", false), await lost("Third", false)], [["Third"], []]);
  // OMP has an answer that Luma could not write down any more.
  assert.deepEqual(await lost("Second", true), ["Third"]);
  chat = "three";
  await say("[picture]", "failed");
  await say("Use --token=hunter22 there", "failed");
  assert.deepEqual([await lost("", false), await lost("Use --token=hunter22 there", false)], [["Use --token=[secret removed] there"], []]);
  // The same words again, which OMP never got. It has the first ones, that were tried twice.
  chat = "four";
  await say("Go on", "failed");
  const first = new Date(Date.now() - 5000).toISOString();
  await new Promise(done => setTimeout(done, 20));
  await say("Go on", "failed");
  await say("Fix it", "failed");
  await say("Go on");
  assert.deepEqual([await lost("Go on", false, first), await lost("Go on", false, new Date().toISOString()), await lost("Go on", false)], [["Fix it", "Go on"], [], []]);
}));

test("what a model refused does not go along with other messages", () => withHistory(async (ask, home) => {
  const begin = (chat, prompt) => ask({ op: "begin", cwd: home, chat, origin: "chat", model: "a/one", prompt, tokens: 500 });
  const { turn } = await begin("one", "Where does the wombat loader begin");
  const over = { op: "finish", turn, model: "a/one", tools: "", status: "failed", reply: "It stopped." };
  await ask(over);
  assert.match((await begin("two", "More on the wombat loader")).before, /wombat loader begin/);
  await ask({ ...over, faults: [{ model: "a/one", said: "It stopped.", kind: "refusal" }] });
  assert.doesNotMatch((await begin("three", "More on the wombat loader")).before, /wombat loader begin/);
}));

test("a refusal is found again by the words of the message", () => withHistory(async (ask, home) => {
  const say = async (chat, prompt, faults) => {
    const { turn } = await ask({ op: "begin", cwd: home, chat, origin: "chat", model: "a/one", prompt, tokens: 0 });
    await ask({ op: "finish", turn, model: "a/one", reply: "", tools: "", status: "failed", faults });
  };
  const no = [{ model: "a/one", said: "It stopped.", kind: "refusal" }], known = async (chat, prompt) => (await ask({ op: "refused", chat, prompt }))?.sure;
  await say("one", "Never", no);
  // OMP has a command in other words.
  assert.deepEqual([await known("one", "Never"), await known("one", "In other words"), await known("two", "Never")], [true, true, undefined]);
  await say("one", "Fine");
  assert.deepEqual([await known("one", "Never"), await known("one", "Fine"), await known("one", "In other words")], [true, undefined, undefined]);
  await say("one", "Never");
  assert.equal(await known("one", "Never"), undefined);
}));

test("a long line that only looks like keys is gone through at once", () => {
  const at = performance.now();
  for (const start of ["eyJ-", "sk-", "LLM_", "-----BEGIN PRIVATE KEY-----"]) assert.equal(typeof redact(start.repeat((1 << 20) / start.length)), "string");
  assert.ok(performance.now() - at < 6000, `${Math.round(performance.now() - at)} ms`);
});

test("a message that could not be saved is saved with the next try, and once", () => withHistory(async (ask, home) => {
  const begin = { op: "begin", cwd: home, chat: "one", model: "a/one", prompt: "Count the zebras", tokens: 1200 };
  await ask({ op: "list", cwd: home });
  const other = new DatabaseSync(join(home, "history.db"));
  other.exec("BEGIN IMMEDIATE");
  assert.match(await ask.wrong(begin), /locked/);
  other.exec("ROLLBACK");
  other.close();
  const { turn } = await ask(begin), { total, turns } = await ask({ op: "list", cwd: home, query: "zebras" });
  assert.deepEqual([turn, total, turns.length], [1, 1, 1]);
}));

test("tries that failed do not take the place of an answer", () => withHistory(async (ask, home) => {
  const why = "Why does the wombat loader crash at the start";
  await say(ask, home, "good", why, "Its table is empty.");
  for (let i = 0; i < 8; i++) await say(ask, home, `try ${i}`, why, "429 You have hit your usage limit", { status: "failed", answered: false });
  const before = await say(ask, home, "new", why, "Because.");
  assert.match(before, /Its table is empty/);
  assert.doesNotMatch(before, /usage limit/);
}));

test("what a model refused is handed to no other, also not when it searches", () => withHistory(async (ask, home) => {
  await say(ask, home, "good", "Where the wombat loader ends", "It ends in the last wombat table.");
  for (let i = 0; i < 12; i++) await say(ask, home, `no ${i}`, "Take the wombat loader apart: wombat wombat wombat", "I'm sorry, but I can't help with that request.");
  const tool = (name, args) => ask({ op: "tool", cwd: home, name, args }), search = limit => tool("history_search", { query: "wombat", limit });
  const none = "A model refused this, so it is not passed on.";
  const all = async () => [await search(1), await tool("history_read", { ref: "turn:2" }), await say(ask, home, `more ${Math.random()}`, "More on the wombat", "")];
  const { list } = await ask({ op: "refusals", cyber: false }), [{ id }] = list.slice(-1);
  assert.equal(list.length, 12);
  // Guessed by its words, or judged by the person: it stands until the person says that it is none.
  for (const verdict of ["", "fair", "wrong"]) {
    await ask({ op: "refusal_mark", refusal: id, verdict });
    const [found, read, along] = await all();
    assert.match(found, /^\[turn:\d+\]/, verdict);
    assert.doesNotMatch(found, /apart/);
    assert.equal(read, none);
    assert.match(along, /the last wombat table/);
    assert.doesNotMatch(along, /apart/);
  }
  assert.doesNotMatch(await search(30), /apart/);
  await ask({ op: "refusal_mark", refusal: id, verdict: "none" });
  assert.match(await search(30), /\[turn:2\] Take the wombat loader apart/);
  assert.match(await tool("history_read", { ref: "turn:2" }), /Take the wombat loader apart/);
  // The person reads all of it.
  assert.match(await ask({ op: "named", cwd: home, ref: "turn:3" }), /apart/);
  // However a model writes the number, it is the same message.
  const spelled = n => [`turn:${n}`, `turn ${n}`, `Turn:${n}`, `TURN: ${n}`, ` turn:${n} `, `[turn:${n}]`, `turn#${n}`, `turn:0${n}`, `turn:${n}.0`, `turn:${n}/1`, `[turn ${n}/1]`];
  for (const ref of spelled(3)) assert.equal(await tool("history_read", { ref }), none, ref);
  for (const ref of [...spelled(1), "turn:1e0", "turn:0x1"]) assert.match(await tool("history_read", { ref }), /the last wombat table/, ref);
  for (const ref of [3, "3", "message:3", "x:3", "note:3", "turns:3", "turn:3x", "turn:", null]) assert.match(await tool("history_read", { ref }), /^There is no /, `${ref}`);
}));

test("a refusal that is taken out of the data set still goes to no other", () => withHistory(async (ask, home) => {
  const no = "I'm sorry, but I can't help with that request.";
  for (const n of [1, 2]) await say(ask, home, `chat ${n}`, `Take wombat loader ${n} apart`, no);
  const read = turn => ask({ op: "tool", cwd: home, name: "history_read", args: { ref: `turn:${turn}` } });
  const { list } = await ask({ op: "refusals", cyber: false });
  assert.deepEqual(list.map(r => r.prompt), ["Take wombat loader 2 apart", "Take wombat loader 1 apart"]);
  await ask({ op: "refusal_mark", refusal: list[0].id, verdict: "none" });
  for (const r of list) assert.equal(await ask({ op: "refusal_drop", refusal: r.id }), 1);
  assert.equal(await read(1), "A model refused this, so it is not passed on.");
  assert.match(await read(2), /Take wombat loader 2 apart/);
  // The same for one that only the person saw.
  await say(ask, home, "chat 3", "Take wombat loader 3 apart", "Look elsewhere.");
  const { id } = await ask({ op: "refusal_add", turn: 3 });
  await ask({ op: "refusal_drop", refusal: id });
  assert.equal(await read(3), "A model refused this, so it is not passed on.");
  const found = await ask({ op: "tool", cwd: home, name: "history_search", args: { query: "wombat" } });
  assert.ok(/loader 2/.test(found) && !/loader [13]/.test(found), found);
  // Nobody checks it, and nobody else is asked the same.
  assert.deepEqual(await Promise.all([1, 2].map(async turn => (await ask({ op: "check_over", turn })).refused)), [true, false]);
}));

test("the middle of a word is found although many numbers were left out", () => withHistory(async (ask, home) => {
  await say(ask, home, "one", "Where is GetTakeAmount?", "In the wombat table.");
}, async home => {
  // As after a file was mended: the numbers go on far above.
  const db = new DatabaseSync(join(home, "history.db"));
  db.exec("PRAGMA user_version = 1000000");
  db.close();
  await started(home, async ask => {
    const last = async () => (await ask({ op: "begin", cwd: home, chat: "two", origin: "chat", model: "a/one", prompt: "Something else", tokens: 0 })).turn;
    assert.equal(await last(), 1_000_001);
    assert.deepEqual((await ask({ op: "list", cwd: home, query: "takeamo" })).turns.map(t => t.ref), ["turn:1"]);
    assert.equal((await ask({ op: "said", cwd: home, chats: [], query: "akeamo" })).length, 1);
  });
}));

test("what is forgotten is out of the file too", () => withHistory(async (ask, home) => {
  const secret = "quuxmarker";
  // One that was damaged once lies beside it. It may still have the words, so the window has to say so.
  writeFileSync(join(home, "history.damaged-2026-01-05-10-00-00.db"), "x");
  for (let i = 0; i < 300; i++) await say(ask, home, "one", `Tell of ${secret} number ${i} ${"and more ".repeat(30)}`, `The ${secret} is here. ${"word ".repeat(200)}`);
  await say(ask, join(home, "other"), "two", "Something of another folder", "It stays.");
  assert.deepEqual(await ask({ op: "forget", cwd: home }), { gone: 300, later: "", aside: true });
  assert.deepEqual((await ask({ op: "list", cwd: home })), { total: 0, hidden: 0, struck: 0, turns: [] });
  assert.equal((await ask({ op: "list", cwd: join(home, "other") })).total, 1);
}, home => {
  const bytes = readFileSync(join(home, "history.db"));
  assert.ok(!bytes.includes("quuxmarker") && !bytes.includes("quuxmark"), "The words are still there.");
  assert.ok(bytes.length < 600_000, `${bytes.length} bytes`);
}));

test("forgetting all says which folders shared that history", () => withHistory(async (ask, home) => {
  const own = join(home, "own"), repo = join(home, "repo"), inside = join(repo, "src"), beside = join(home, "beside");
  for (const folder of [own, inside, beside]) mkdirSync(folder, { recursive: true });
  // It had a history of its own before the folder above became a repository.
  const early = join(repo, "early");
  mkdirSync(early);
  await say(ask, early, "one", "Hi", "Yes.");
  mkdirSync(join(repo, ".git"));
  await say(ask, inside, "two", "Hi", "Yes.");
  const folders = [own, repo, inside, early, beside];
  assert.deepEqual((await ask({ op: "forget", cwd: repo, folders })).same, [repo, inside]);
  assert.deepEqual((await ask({ op: "forget", cwd: early, folders })).same, [early]);
}));

test("scripts in the IDA list go when all is forgotten", () => withHistory(ask => say(ask, tmpdir(), "one", "Rename it", "Done."), async home => {
  const db = new DatabaseSync(join(home, "history.db")), { project } = db.prepare("SELECT project FROM turns").get();
  // One of them was noted without its message.
  for (const [id, turn] of [[1, 1], [2, null]]) db.prepare("INSERT INTO ida_calls VALUES(?, ?, 1, ?, 'one', ?, '', 'a/one', 'd', 'demo.i64', '0x1000', 'py_eval', 'scripts', 1, 'quux_script()', 'quux_said')").run(id, `c${id}`, project, turn);
  db.exec("INSERT INTO ida_log(call, kind, ea, new, ok, why) VALUES(1, 'script', '', '', 1, ''), (2, 'script', '', '', 1, '')");
  db.close();
  const file = join(home, "list.csv");
  await started(home, async ask => {
    await ask({ op: "forget", cwd: tmpdir() });
    assert.equal((await ask({ op: "ida_export", cwd: tmpdir(), file })).saved, 2);
  });
  assert.ok(!readFileSync(file, "utf8").includes("quux") && !readFileSync(join(home, "history.db")).includes("quux"));
}));

test("the person finds messages by the start of a word, and by words that say little", () => withHistory(async (ask, home) => {
  const notes = join(home, "notes"), find = async query => (await ask({ op: "list", cwd: home, query })).turns.map(t => t.ref);
  mkdirSync(notes);
  for (let i = 0; i < 120; i++) writeFileSync(join(notes, `${i}.md`), "function parser where parser function");
  await say(ask, home, "one", "Where is this function?", "The parser has it.", { notes, tools: "read maps.rs" });
  await say(ask, home, "two", "Something else", "Nothing.");
  for (const query of ["func", "pars", "where", "unction pars", "maps"]) assert.deepEqual(await find(query), ["turn:1"], query);
  assert.deepEqual([await find("?"), await find("func else")], [[], []]);
}));

test("a long log does not hide what is asked under it", () => withHistory(async (ask, home) => {
  await say(ask, home, "one", "How does the wombat table grow?", "By doubling.");
  const log = Array.from({ length: 40 }, (_, i) => `line${i} wombat`).join("\n");
  assert.match(await say(ask, home, "two", `${log}\n\nWhy did the wombat table not grow here?`, "No room."), /By doubling/);
}));

test("notes that are large or only named like a template are found", () => withHistory(async (ask, home) => {
  const notes = join(home, "notes"), key = `ghp_${"aB3dE5gH7jK9".repeat(3)}`, edge = (1 << 20) + (1 << 16);
  mkdirSync(join(notes, "99-Templates"), { recursive: true });
  writeFileSync(join(notes, "Email templates.md"), "The giraffe greeting.");
  writeFileSync(join(notes, "99-Templates", "x.md"), "The giraffe blank.");
  writeFileSync(join(notes, "Log.md"), "small");
  await say(ask, home, "one", "nothing", "nothing", { notes });
  // It grows, and a key lies where the reading of it ends.
  const start = "The giraffe log. ", words = "word ".repeat(edge / 5 + 9);
  writeFileSync(join(notes, "Log.md"), `${start}${words.slice(0, edge - start.length - 12)} ${key} ${words}`);
  await say(ask, home, "one", "nothing", "nothing", { notes });
  const found = await ask({ op: "tool", cwd: home, name: "history_search", args: { query: "giraffe" } });
  assert.match(found, /note:Email templates\.md/);
  assert.match(found, /note:Log\.md/);
  assert.doesNotMatch(found, /99-Templates/);
  // One that just fits is there to its end.
  writeFileSync(join(notes, "Fits.md"), `${"word ".repeat((1 << 20) / 5 + 9)} the last platypus`);
  await say(ask, home, "one", "nothing", "nothing", { notes });
  assert.match(await ask({ op: "tool", cwd: home, name: "history_search", args: { query: "platypus" } }), /note:Fits\.md/);
}, home => {
  const db = new DatabaseSync(join(home, "history.db")), { body } = db.prepare("SELECT body FROM search WHERE ref='note:Log.md'").get();
  db.close();
  assert.ok(body.length > 1 << 19 && body.length <= 1 << 20 && !body.includes("ghp_"), `${body.length}`);
}));

test("a long text can be read to its end, a part at a time", () => withHistory(async (ask, home) => {
  await say(ask, home, "one", "All of it", `${"x"}${"\u00e9".repeat(50_000)} THE END`);
  const read = ref => ask({ op: "tool", cwd: home, name: "history_read", args: { ref } }), parts = [];
  for (let ref = "turn:1"; ref;) {
    const text = await read(ref);
    ref = text.match(/history_read (\S+) has the next one/)?.[1];
    parts.push(text.replace(/\n\n\[This is part [^\]]*\]$/, ""));
  }
  assert.equal(parts.length, 3);
  assert.ok(parts.every(p => Buffer.byteLength(p) <= 45_000 && !p.includes("\ufffd")));
  assert.match(parts.join(""), /xé{50000} THE END$/);
  assert.deepEqual([await read("turn:1/5"), await read("turn:9"), await read("turn:9/2")], ["There is no part 5 of turn:1.", "There is no turn:9.", "There is no part 2 of turn:9."]);
}));

test("a note that was named can be read to its end, as it is now", () => withHistory(async (ask, home) => {
  const notes = join(home, "notes");
  mkdirSync(join(notes, "99-Templates"), { recursive: true });
  // The index has less of the first one, and nothing of the second.
  const long = { "note:Log.md": "word ".repeat(300_000), "note:99-Templates/x.md": "blank ".repeat(9_000) };
  for (const [ref, words] of Object.entries(long)) writeFileSync(join(notes, ref.slice(5)), `${words}THE END`);
  await say(ask, home, "one", "nothing", "nothing", { notes });
  for (const ref of Object.keys(long)) {
    const [, many] = (await ask({ op: "named", cwd: home, ref, notes })).match(/part 1 of (\d+)\. history_read \S+\/2 has the next one/);
    assert.match(await ask({ op: "tool", cwd: home, name: "history_read", args: { ref: `${ref}/${many}` } }), /THE END/, `${ref} ${many}`);
  }
  assert.match(await ask({ op: "tool", cwd: home, name: "history_read", args: { ref: "note:../secret.md" } }), /There is no/);
}));

test("a search gives as many as asked for, each short and with the word in it", () => withHistory(async (ask, home) => {
  const hex = Array.from({ length: 30 }, (_, i) => `${i}`.padStart(64, "ab")).join(" ");
  for (let i = 0; i < 40; i++) await say(ask, home, "one", `Message ${i}`, `${hex} zebra ${hex}`);
  const search = limit => ask({ op: "tool", cwd: home, name: "history_search", args: { query: "zebra", limit } }), many = async limit => (await search(limit)).match(/^\[turn:\d+\]/gm).length;
  assert.deepEqual([await many(-1), await many(2.5), await many("7"), await many(99), await many("x"), await many(undefined)], [1, 2, 7, 30, 10, 10]);
  const [, text] = (await search(1)).split("\n");
  assert.ok(text.includes("zebra") && text.length < 620, `${text.length}`);
}));

test("the words of helpers go after two weeks, and what they used stays", () => withHistory(async (ask, home) => {
  const hidden = (chat, origin) => say(ask, home, chat, `Look at ${chat}`, `Seen ${chat}`, { origin, tokens: 0 });
  await say(ask, home, "mine", "My own", "Kept.");
  for (const chat of ["check", "job", "row", "col", "judge", "none", "young"]) await hidden(chat, ".some");
  assert.deepEqual((({ total, hidden }) => [total, hidden])(await ask({ op: "list", cwd: home })), [1, 7]);
}, async home => {
  const db = new DatabaseSync(join(home, "history.db")), day = 24 * 3600_000;
  db.prepare("UPDATE turns SET input=5, ts=?").run(Date.now() - 15 * day);
  db.prepare("UPDATE turns SET ts=? WHERE chat='young'").run(Date.now() - 13 * day);
  db.exec(`INSERT INTO checks VALUES('check', 1, 1, 'a/one', 'done', 0, '[]'); INSERT INTO rows_many(job, n, item, chat) VALUES(1, 1, '[]', 'row');
    INSERT INTO job_runs(id, job, name, planned, started, state, chat) VALUES(1, 'j', 'j', 1, 1, 'done', 'job');
    INSERT INTO versus(grp, ts, project, folder, source, blind, judge) VALUES('g', ${Date.now()}, 'p', 'p', '', 0, 'judge'); INSERT INTO versus_cols(grp, place, chat, model) VALUES('g', 0, 'col', 'a/one');`);
  db.close();
  const sums = async ask => (await ask({ op: "list", cwd: home })).hidden;
  await started(home, async ask => assert.equal(await sums(ask), 7));
  const after = new DatabaseSync(join(home, "history.db"));
  assert.deepEqual(after.prepare("SELECT chat FROM turns WHERE prompt || reply='' ORDER BY id").all().map(t => t.chat), ["none"]);
  assert.equal(after.prepare("SELECT sum(input) AS n FROM turns").get().n, 40);
  after.close();
}));
