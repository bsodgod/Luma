// node --test src/permits.test.mjs
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { holdsKeys, keyFiles, list, looksIn, onlyLooks, withoutKeys } from "./permits.mjs";

const work = mkdtempSync(join(tmpdir(), "luma-permits-"));
after(() => rmSync(work, { recursive: true, force: true }));
mkdirSync(join(work, "sub"));
for (const file of [".env", "notes.txt", "sub/prod.pem"]) writeFileSync(join(work, file), "made-up");

const found = (toolName, input, asks = false) => keyFiles({ toolName, input }, work, asks).length;

test("names that hold keys", () => {
  for (const name of [".env", ".ENV", ".env.local", ".env.production", "prod.env", ".env.", ".env ", "a.pem", "A.PEM", "server.key", "id_rsa", "id_ed25519", "id_rsa.old", "x.pfx", "x.kdbx", ".netrc", "_netrc", ".git-credentials", "auth.json", "secrets.json"]) assert.ok(holdsKeys(name), name);
  for (const name of ["env", ".envoy", "environment.ts", ".env.example", ".env.sample", "id_rsa.pub", "keys.md", "monkey", "key.rs", "package.json", "id_list.txt"]) assert.ok(!holdsKeys(name), name);
});

test("a key file is found however its path is written", () => {
  const back = ["sub", "..", ".env"].join("\\");
  for (const path of [".env", ".ENV", "./.env", back, join(work, ".env"), ".env:1-20", ".env::$DATA", ".env.", '".env"', "notes.txt;.env", "notes.txt, .env", "%2Eenv", `file:///${work}/.env`, "sub/prod.pem:raw"]) assert.equal(found("read", { path }), 1, path);
  for (const path of ["notes.txt", "sub", ".", "https://example.org/.env", ""]) assert.equal(found("read", { path }), 0, path);
  assert.equal(found("grep", { pattern: "x", paths: ["notes.txt", ".env"] }), 1);
  assert.equal(found("mcp__files_open", { deep: [{ file_path: ".env" }] }), 1);
  assert.equal(found("edit", { input: "*** Update File: .env\n+a" }), 1);
});

test("a link to a key file is one", () => {
  symlinkSync(join(work, "sub"), join(work, "link"), "junction");
  assert.equal(found("read", { path: join("link", "prod.pem") }), 1);
});

test("a link with a harmless name is one too", { skip: !linked() }, () => assert.equal(found("read", { path: "plain.txt" }), 1));

/** Windows lets only some people make links to files. */
function linked() {
  try {
    symlinkSync(join(work, ".env"), join(work, "plain.txt"), "file");
    return true;
  } catch {
    return false;
  }
}

test("what the person is asked about anyway is asked about once", () => {
  assert.deepEqual([found("edit", { path: ".env" }, true), found("edit", { path: ".env" }), found("read", { path: ".env" }, true)], [0, 1, 1]);
  assert.deepEqual([found("write", { path: ".env" }), found("write", { path: "new.env" })], [1, 0]);
  assert.equal(found("bash", { command: "cat .env", path: ".env" }), 0);
});

test("another computer is not looked at", () => {
  const away = ["", "", "nowhere.invalid", "share", "a.pem"].join("\\"), from = Date.now();
  assert.equal(found("read", { path: away }), 1);
  assert.ok(Date.now() - from < 1000);
});

test("a search leaves out what stands in key files", () => {
  const text = "# .env\n*1|TOKEN=made-up\n\n# notes.txt\n*1|made-up\n\n# sub/\n## prod.pem (2 matches)\n*1|made-up\n## b.txt\n*2|made-up";
  const cut = withoutKeys(text, work, () => false);
  assert.ok(!cut.includes("TOKEN") && cut.match(/left out/g).length === 2 && cut.includes("# notes.txt\n*1|made-up") && cut.includes("## b.txt\n*2|made-up"));
  assert.equal(withoutKeys(text, work, () => true), text);
  assert.equal(withoutKeys("No matches", work, () => false), "No matches");
  // OMP marks a file that can be changed.
  const tagged = "# sub/\n## prod.pem#7BA0\n*1:made-up\n## .env.example#4E36\n*1:made-up";
  assert.equal(withoutKeys(tagged, work, () => false), "# sub/\n## prod.pem#7BA0\n(left out: this file may hold keys)\n## .env.example#4E36\n*1:made-up");
  assert.equal(withoutKeys(tagged, work, (file) => file.endsWith("prod.pem")), tagged);
});

test("only the tools on the list look, by their server", () => {
  const file = join(work, "looks.json"), tool = (mcpServerName, mcpToolName) => ({ mcpServerName, mcpToolName, name: "mcp__any" });
  assert.ok(!onlyLooks(tool("ida", "find"), looksIn(file)));
  writeFileSync(file, JSON.stringify({ looks: { ida: ["find"] } }));
  assert.deepEqual([tool("ida", "find"), tool("ida", "Find"), tool("other", "find"), tool("ida", "rename"), tool("toString", "length"), { name: "find" }, undefined].map((one) => onlyLooks(one, looksIn(file))), [true, false, false, false, false, false, false]);
  for (const bad of ["{", "[]", "null", '{"looks":null}', '{"looks":{"ida":"find"}}', '{"looks":{"ida":true}}']) {
    writeFileSync(file, bad);
    assert.ok(!onlyLooks(tool("ida", "find"), looksIn(file)), bad);
  }
});

test("the window hears of the servers' tools, but not of Luma's own", () => {
  const all = list([{ name: "read" }, { name: "mcp__luma_x", mcpServerName: "luma", mcpToolName: "x" }, { name: "mcp__a_b", mcpServerName: "a", mcpToolName: "b", description: `${"long ".repeat(60)}\nmore`, parameters: {}, mcpReadOnlyHint: true }]);
  assert.deepEqual(Object.keys(all), ["a"]);
  assert.ok(all.a[0].name === "b" && all.a[0].omp === "mcp__a_b" && all.a[0].says && all.a[0].about.length === 160 && all.a[0].about.endsWith("…") && all.a[0].size > 300);
});
