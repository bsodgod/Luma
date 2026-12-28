// What the history tells a chief: node --test src/chief.test.mjs
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { chief } from "./chief.mjs";

test("it gives the answer to one message, or the last of a chat", () => {
  const db = new DatabaseSync(":memory:");
  db.exec("CREATE TABLE turns(id INTEGER, chat TEXT, status TEXT, reply TEXT)");
  db.exec("INSERT INTO turns VALUES (1,'a','done','One.'),(2,'a','done','Two.'),(3,'a','running',''),(4,'b','failed','Oh.')");
  const said = chief({ one: (sql, ...values) => db.prepare(sql).get(...values) }).ops.chief;
  assert.equal(said({ chat: "a", turn: 1 }).reply, "One.");
  assert.equal(said({ chat: "a" }).reply, "Two.");
  assert.deepEqual({ ...said({ chat: "b", turn: null }) }, { status: "failed", reply: "Oh." });
  assert.equal(said({ chat: "c" }), null);
  // What could not be saved is not the last one that was.
  assert.equal(said({ chat: "a", turn: 0 }), null);
});
