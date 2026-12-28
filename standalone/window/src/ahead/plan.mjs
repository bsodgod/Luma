// Goes along with every chat, and does something only where the person wants to see the plan first. That nothing is changed
// then is not held here: such a chat has no tool to change anything with, and `guard.mjs` blocks the rest. This is what the
// model is told, and the end of its questions.
const MOST = 3;

const RULES = `# Plan first

The person wants to see a plan before anything is changed. Until they press "Do it" you can only look: read files, search, search the web, and use tools that only look. You have no tool that changes a file, runs a command or starts an agent. Do not try, and do not ask for one.

If the last message only asks something, and nothing has to be changed or run for it, answer it as always, without a plan.

Otherwise:
1. Look until you know what has to be done and where. Do not guess what you can read.
2. Ask with \`ask\` only what looking cannot tell you and what would change the plan. At most ${MOST} questions in all, in one form.
3. Call \`show_plan\` once: 3 to 10 steps, fewer only if there is really less to do. Then end your answer. Do not write the plan into the answer too.

The person does not read code. Each step is one plain sentence in the language of their message: what you will do, and what is different after it. No step for looking, for what is done already, or for telling them about it. Name the files a step changes or makes, as paths from the folder. Under \`unsure\` goes what you could not find out, what may go wrong, and what cannot be undone.

They may change steps, leave some out and comment on them. What they send back is what counts, not what you planned.

Their yes is the button "Do it" under the plan, and only that ends this. If they say yes in words instead, answer in one sentence that they should press "Do it", and do not show the plan again.`;

/** How many things a call of `ask` asks: its controls by name, as those of one choice share theirs. */
export function questions(input) {
    if (Array.isArray(input?.questions)) return Math.max(1, input.questions.length);
    // From one "<" to the next, for a search over a long text without any ">" would never end.
    const fields = String(input?.html ?? "").split("<").filter((tag) => /^(?:input|select|textarea|card)\b/i.test(tag)).map((tag) => tag.split(">", 1)[0]);
    const asked = fields.filter((tag) => !/\btype\s*=\s*["']?(?:hidden|submit|button|reset)\b/i.test(tag));
    return Math.max(1, new Set(asked.map((tag) => /\bname\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i.exec(tag)?.slice(1).find(Boolean) ?? tag)).size);
}

export default function (pi) {
    if (process.env.LUMA_PLANS !== "1") return;
    let asked = 0;
    pi.on("before_agent_start", (event) => {
        asked = 0;
        return { systemPrompt: [...event.systemPrompt, RULES] };
    });
    pi.on("tool_call", (event) => {
        if (event.toolName !== "ask") return;
        const all = asked + questions(event.input);
        if (all > MOST) return { block: true, reason: `At most ${MOST} questions before a plan, and this would make ${all}. Ask only what matters most, or put it under what you are unsure of.` };
        asked = all;
    });
}
