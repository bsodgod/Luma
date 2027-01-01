// Gives each model what the person wrote for it under Settings, Instructions: the words for every model, and those for
// some that it is among. It is looked up anew with each message, so a change counts at once, and so does another model in the same chat.
import { readFileSync } from "node:fs";
import { join } from "node:path";

/** The same in `mod.rs`. */
const MOST = 16000;
const FILE = join(import.meta.dirname, "../../../instruct.json");

/** A model by its name alone, for it is the same one whatever account it runs on. */
export const bare = (model) => String(model ?? "").split("/").at(-1).toLowerCase();
const text = (value) => (typeof value === "string" ? value.trim().slice(0, MOST) : "");

/** What a model is told, or nothing. `helper`: it does a part of something for another model. */
export function words(kept, model, helper = false) {
    if (helper && kept?.helpers === false) return "";
    const mine = (one) => Array.isArray(one?.models) && one.models.some((name) => bare(name) === bare(model));
    const all = text(kept?.all), own = (Array.isArray(kept?.some) ? kept.some : []).filter(mine).map((one) => text(one.text)).filter(Boolean).join("\n\n");
    if (!all && !own) return "";
    const parts = ["# The person's instructions", "The person wrote this in Luma's settings. Follow it in every answer, without mentioning it.", all];
    if (own) parts.push(all ? "## For your model only\n\nWhere this says something else than the words above, this counts." : "", own);
    if (helper) parts.push("If your task asks for an answer in a certain form, keep to that form.");
    return parts.filter(Boolean).join("\n\n");
}

export default function (pi) {
    const who = process.env.LUMA_INSTRUCT;
    // Luma's own small helpers, such as one that judges a plugin, answer a program and not the person.
    if (who === "0") return;
    pi.on("before_agent_start", (event, ctx) => {
        let kept;
        try {
            kept = JSON.parse(readFileSync(FILE, "utf8"));
        } catch {
            return;
        }
        // Who says nothing is an agent from "+ Run agent".
        const said = words(kept, ctx.model?.id, who !== "1" || ctx.agent?.kind !== "main");
        return said ? { systemPrompt: [...event.systemPrompt, said] } : undefined;
    });
}
