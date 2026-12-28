import assert from "node:assert/strict"; import { test } from "node:test";
import plan, { questions } from "./plan.mjs";
const start = () => { const on = {}; plan({ on: (name, run) => { on[name] = run; } }); return on; };
const ask = n => ({ toolName: "ask", input: { html: Array.from({ length: n }, (_, i) => `<input type="text" name="q${i}">`).join("") } });
test("a choice is one question, however many answers it has", () => {
    const html = `<form><fieldset><input type="radio" name="db" value="a"><input type=radio name=db value="b"></fieldset><textarea name="more"></textarea><input type="hidden" name="x"><card name='keep'><p>?</p></card></form>`;
    assert.equal(questions({ html }), 3); assert.equal(questions({}), 1); assert.equal(questions({ questions: [1, 2] }), 2); assert.equal(questions(undefined), 1);
});
test("a form that is all beginnings is counted at once", () => {
    const began = performance.now(), n = questions({ html: "<input ".repeat(60000) });
    assert.ok(n >= 1 && performance.now() - began < 1000);
});
test("the fourth question is not asked, and a new message begins anew", () => {
    process.env.LUMA_PLANS = "1"; const on = start();
    const rules = on.before_agent_start({ systemPrompt: ["a"] }).systemPrompt; assert.equal(rules.length, 2); assert.match(rules[1], /yes is the button "Do it"/);
    assert.equal(on.tool_call(ask(2)), undefined); assert.match(on.tool_call(ask(2)).reason, /would make 4/); assert.equal(on.tool_call(ask(1)), undefined);
    assert.equal(on.tool_call({ toolName: "read", input: {} }), undefined);
    assert.equal(on.tool_call(ask(1)).block, true); on.before_agent_start({ systemPrompt: [] }); assert.equal(on.tool_call(ask(3)), undefined);
});
test("a chat that does not plan hears nothing of it", () => { delete process.env.LUMA_PLANS; assert.deepEqual(start(), {}); });
