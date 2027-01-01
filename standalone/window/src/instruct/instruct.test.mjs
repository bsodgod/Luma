import assert from "node:assert/strict"; import { test } from "node:test";
import { bare, words } from "./instruct.mjs";
const kept = { all: "Be short.", some: [{ models: ["anthropic/claude-haiku-4-5", "x/glm"], text: "Explain more." }, { models: ["x/empty"], text: "  " }, { models: ["y/GLM"], text: "Use tables." }, { models: [], text: "Nobody." }] };
test("a model gets the words for all, and its own after them", () => {
    const said = words(kept, "claude-haiku-4-5"); assert.ok(said.indexOf("Be short.") < said.indexOf("Explain more.") && said.includes("this counts"));
    const other = words(kept, "gpt-5"); assert.ok(other.includes("Be short.") && !other.includes("Explain") && !other.includes("For your model"));
    assert.ok(!words(kept, "empty").includes("For your model"));
});
test("one text goes to several models, and a model can have several texts", () => {
    const glm = words(kept, "glm"), haiku = words(kept, "claude-haiku-4-5");
    assert.ok(glm.includes("Explain more.") && glm.includes("Use tables.") && haiku.includes("Explain more.") && !haiku.includes("Use tables.") && !glm.includes("Nobody"));
});
test("a model is the same one on every account", () => { assert.equal(bare("openrouter/anthropic/Claude-X"), "claude-x"); assert.equal(bare(undefined), ""); });
test("its own words stand alone where there are none for all", () => { const said = words({ some: kept.some }, "claude-haiku-4-5"); assert.ok(said.includes("Explain more.") && !said.includes("this counts")); });
test("nothing is said where nothing is written, or the file makes no sense", () => { for (const none of [{}, null, [], { all: " \n" }, { all: 5, some: "x" }, { some: [null, {}, { models: "m", text: "a" }] }]) assert.equal(words(none, "m"), ""); });
test("helpers get them only if the person wants that, and keep to the form of their task", () => {
    assert.match(words(kept, "m", true), /keep to that form/); assert.equal(words({ ...kept, helpers: false }, "m", true), ""); assert.ok(words({ ...kept, helpers: false }, "m"));
});
test("a text without end is cut", () => assert.ok(words({ all: "a".repeat(1e6) }, "m").length < 17000));
