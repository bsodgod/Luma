// What the history tells about an answer to another program: node --test src/doors.test.mjs
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { doors } from "./doors.mjs";

test("it says how an answer ended, and whether it was a refusal", () => {
  const db = new DatabaseSync(":memory:");
  db.exec("CREATE TABLE turns(id INTEGER, status TEXT, reply TEXT); CREATE TABLE refusals(turn INTEGER, sure INTEGER, extent TEXT, verdict TEXT, chat TEXT)");
  db.exec("INSERT INTO turns VALUES (1,'done','Four.'),(2,'failed',''),(3,'done','I will not.')");
  // The person said of the last one that it was none.
  db.exec("INSERT INTO refusals VALUES (2,1,'full','','team-a/0'),(3,0,'full','none','team-b/1'),(5,0,'full','','team-c/1'),(6,0,'full','fair','team-d/1')");
  const { door, door_swarm } = doors({ one: (sql, ...values) => db.prepare(sql).get(...values) }).ops;
  assert.deepEqual(door({ turn: 1 }), { status: "done", reply: "Four.", refusal: null });
  assert.deepEqual(door({ turn: 2 }).refusal, { sure: true, extent: "full" });
  assert.equal(door({ turn: 3 }).refusal, null);
  assert.equal(door({ turn: 4 }), null);
  assert.deepEqual(["team-a", "team-b", "team-", "team_a", "team-c", "team-d"].map(swarm => door_swarm({ swarm })), [true, false, false, false, false, true]);
});
