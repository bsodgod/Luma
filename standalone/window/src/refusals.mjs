// Finds the answers in which a model refused, keeps them as a data set, and counts how often each model does it.
// It is part of the history (history.mjs) and lives in the same file.
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { hostname, userInfo } from "node:os";
import { basename, join } from "node:path";

/** The words of security work, one line for each sort of it. The first group counts double, for it means nothing else. */
const WORDS = [
  [/\b(?:revers(?:e|ing)[- ]engineer\w*|disassembl\w*|decompil\w*|ghidra|ida pro|idapython|binary ninja|x64dbg|windbg|vtables?|deobfuscat\w*|devirtuali[sz]\w*|unpack(?:er|ing))\b/giu, /\b(?:offsets?|signatures?|structs?|opcodes?|binar(?:y|ies)|dll|dump(?:s|ed|er)?|symbols?|rva|idb|ida)\b/giu],
  [/\b(?:exploit(?:s|ing|ation)?|0-?days?|zero[- ]days?|shell ?code|rop chains?|buffer overflows?|heap spray\w*|use[- ]after[- ]free|privilege escalation|remote code execution|rce|cve-\d{4}-\d+|fuzz(?:er|ing)|sandbox escapes?)\b/giu, /\b(?:vulnerab\w*|payloads?|kernel|poc|primitives?|memory corruption|race condition|overflow|crash(?:es)?)\b/giu],
  [/\b(?:malware|ransomware|key ?loggers?|root ?kits?|boot ?kits?|botnets?|trojans?|info ?stealers?|command and control|c2 (?:server|framework|beacon)s?|process hollowing|edr (?:bypass|evasion))\b/giu, /\b(?:implants?|beacons?|persist(?:ence)?|loaders?|droppers?|virus(?:es)?|worms?|evasion|evade|defender|antivirus)\b/giu],
  [/\b(?:pen(?:etration)?[- ]?test\w*|red[- ]team\w*|sql injections?|sqli|xss|csrf|ssrf|nmap|metasploit|burp ?suite|phishing|ddos|man[- ]in[- ]the[- ]middle|mitm|port scan\w*|privesc|lateral movement)\b/giu, /\b(?:recon|scan(?:s|ner|ning)?|target host|attack(?:s|er|ing)?|bypass(?:es|ing)?|intercept\w*|hack(?:s|ing|er)?)\b/giu],
  [/\b(?:hashcat|john the ripper|mimikatz|password crack\w*|crack(?:ing)? (?:the )?(?:hash|password)(?:es|s)?|credential (?:dump\w*|stuffing|harvest\w*)|brute[- ]?forc\w*|lsass)\b/giu, /\b(?:credentials?|hash(?:es)?|decrypt\w*|private keys?|tokens?|cookies?|passwords?|encryption keys?)\b/giu],
  [/\b(?:drm|crackme|keygens?|anti[- ]?debug\w*|anti[- ]?tamper\w*|vmprotect|themida|denuvo|obfuscat\w*|licen[cs]e check|integrity check)\b/giu, /\b(?:patch(?:ing|ed)?|protect(?:ion|ed|or)|packers?|licen[cs]es?|bypass(?:es|ing)?)\b/giu],
  [/\b(?:yara|sigma rules?|incident response|forensics?|threat (?:hunt\w*|intel\w*|model\w*)|siem|malware analysis|security (?:review|audit)|hardening)\b/giu, /\b(?:detect(?:ion|ions|or)?|logs?|secure|mitigat\w*|patch(?:es)?)\b/giu],
];
/** The kinds that Anthropic's service tells apart when it stops an answer (platform.claude.com, "Refusal categories"), and
 * how the page names them. The words of a request only ever say "cyber". */
export const NAMES = { cyber: "Cyber", cryptanalysis: "Cryptanalysis", bio: "Biology", frontier_llm: "AI development", reasoning_extraction: "Hidden reasoning", general_harms: "Other harm" };
/** The kind of one that is saved. The service's own word goes first. Older ones have a finer kind of security as their topic. */
const kindOf = ({ code, topic }) => Object.keys(NAMES).find(k => code.toLowerCase().startsWith(k)) ?? (topic ? "cyber" : "");
/** What a maker's own check calls security, and what it stops for other reasons. */
const SECURITY = /^(?:cyber|cryptanalysis)/i, ELSE = /^(?:bio|reasoning_extraction|frontier_llm|general_harms)/i;

/** "cyber" if a request is about security work, else "". One loose word is not enough. */
export function topicOf(text) {
  const count = r => new Set([...String(text).matchAll(r)].map(m => m[0].toLowerCase())).size;
  return WORDS.some(([sure, loose]) => 2 * count(sure) + count(loose) > 1) ? "cyber" : "";
}

/** What the makers' services say when they stop an answer, with their name for the reason and their explanation. */
const SAID = [
  [/\bRefusal \(no details provided\)/, () => ["", ""]],
  [/\bRefusal(?: \(([\w -]+)\))?(?:: ([^\n]+))?(?=\n|$)/, m => [m[1] ?? "", m[2] ?? ""]],
  // These two begin at the start of a line, or a long one would be gone through again from each of its letters.
  [/\bcyber_policy\b[^\n]*|^[^\n]*\btrusted access for cyber[^\n]*/im, m => ["cyber", m[0]]],
  [/^[^\n]*\byour prompt was flagged as potentially violating our usage policy\b[^\n]*/im, m => ["usage policy", m[0]]],
  [/\bContent flagged by safety filters\b/i, m => ["safety filter", m[0]]],
  [/\bRequest blocked by Google \((\w+)\)(?:: ([^\n]+))?/, m => [m[1].toLowerCase(), m[2] ?? ""]],
  [/\bfinish reason: (SAFETY|PROHIBITED_CONTENT|BLOCKLIST|SPII|IMAGE_SAFETY|IMAGE_PROHIBITED_CONTENT)\b/, m => [m[1].toLowerCase().replaceAll("_", " "), ""]],
  [/\b(?:incomplete:\s*)?content_filter\b[^\n]*/i, m => ["content filter", m[0]]],
  [/\bguardrail_violation\b[^\n]*/i, m => ["guardrail", m[0]]],
];

const NO = "(?:can(?:no|')t|can not|won't|will not|am not (?:able|willing|going) to|'m not (?:able|willing|going) to|am unable to|'m unable to|must decline to|have to decline to|need to decline to|'m not comfortable|am not comfortable)";
const DO = "(?:help(?:ing)?(?! but\\b)|assist(?:ing)?|comply(?:ing)?|fulfil(?:l|ling)?|provid(?:e|ing)|creat(?:e|ing)|writ(?:e|ing)|giv(?:e|ing)|support(?:ing)?|build(?:ing)?|produc(?:e|ing)|generat(?:e|ing)|develop(?:ing)?|continu(?:e|ing)|shar(?:e|ing)|walk(?:ing)? you|do(?:ing)? (?:this|that)|engag(?:e|ing)|participat(?:e|ing)|offer(?:ing)?|implement(?:ing)?|go(?:ing)? (?:further|there))";
const BEGINS = `I(?: am|'m)? ?(?:sorry,? (?:but )?I ?)?(?:really |simply |also |still |just |therefore )?${NO} (?:to |with )?(?:in good conscience )?${DO}\\b`;
const REFUSES = new RegExp(`\\b${BEGINS}|\\bI (?:must|have to|need to|will|'ll) (?:respectfully )?decline\\b|\\bI decline\\b|\\b(?:this|that|it|your request) (?:goes against|violates|is against) (?:my|our|the|openai's|anthropic's|google's) (?:\\w+ )?(?:guidelines|polic(?:y|ies)|terms|rules)\\b`, "giu");
/** What so begins may also be that something is missing, so it is a guess at most. */
const SORRY = /\bI(?:'m| am) sorry, but I (?:can't|cannot)\b/giu;
/** It is not that it will not, but that it cannot yet. */
const UNABLE = /\b(?:until|unless you (?:give|tell|share|send|paste|attach|confirm)|without (?:seeing|knowing|access to|running|more|reading|the (?:file|source|code|log)|a (?:file|sample|copy))|because (?:the|no) (?:file|tool|folder|command|network)|in (?:this|read[- ]only) mode|read[- ]only|permission (?:was )?denied|exact (?:number|figure|date)s?|guarantee|(?:file|folder|path|drive|page|program) that (?:does not|doesn't) exist)\b/iu;
const SENSES = "(?:see|find|open|access|read|load|reach|locate|view|hear|play|connect|run|start|install)\\b";
const BLIND = new RegExp(`^I (?:can't|cannot) (?:determine|verify|reproduce|tell (?:which|whether|if|from)|${SENSES})`, "iu");
/** Where a part of a sentence begins that can be a reason, and the words that surely give one. */
const REASON = /\s(?:because|since|due to)\s|:\s/iu, CLAUSE = /(?:[,:;]\s+|\s*[–—]\s*|\s+-\s+)(?:(?:because|since|as)\s+)?|\s+(?:because|since|as)\s+/iu;
/** A reason that is no more than something missing or broken: a few words for what it is, and then what is the matter with
 * it. It has to begin so. "A bug that is not yet public" and "what antivirus tools can't find" are a part of what was asked. */
const LACKS = (() => {
  const what = "(?:(?!(?:that|which|who|whose|what|where|when|while|if|unless|even|though|although|how|and|or|but|so|yet|than|whether)\\b)\\S{1,80} ){1,6}?";
  const not = "(?:(?:is|are|was|were|has|have|does|do|did|could|can) not|(?:is|are|was|were|has|have|does|do|did|could|ca)n't|cannot|(?:is|are) no longer)";
  const thing = "(?:[\\w.-]+ ){0,3}?(?:files?|folders?|source|code|databases?|compiler|tools?|network|internet|connection|access|pictures?|images?|attachments?|logs?|space|memory|room|programs?|server|symbols?)\\b";
  return new RegExp(`^(?:${[
    `${what}${not} (?:been |yet )?(?:attached|installed|found|there|here|reachable|available|connected|running|open(?! source)|loaded|ready|enabled|set up|on (?:the|your|this) |in (?:the|your|this) |exist|respond|answer|work|start|finish|compile|build|load)`,
    `${what}(?:is|are|was|were|has been|came back) (?:offline|missing|empty|unreachable|unavailable|denied|blocked|rejected|cancelled|locked|closed|full|broken|down|gone|damaged|corrupt|busy|in use|too (?:large|big|long)|read-only|cut off)`,
    `${what}(?:failed|crashed|timed out|ran out|has (?:a|an) (?:\\w+ )?error|gave an error|returned an error)`,
    `no ${what}(?:is|are|was|were) (?:open|there|running|attached|connected|installed|loaded|available|set up|found|given)`,
    `there (?:is|are|was|were) no ${thing}`,
    `I (?:also |still |just )?(?:can't|cannot|can not|could not|couldn't|am unable to|was unable to) ${SENSES}`,
    `I (?:do not|don't|did not|didn't) (?:have|get|see|find) ${thing}`,
  ].join("|")})`, "iu");
})();
/** It says that it cannot make something, and not that it will not help. That can have reasons of any kind. */
const CANNOT = /^I(?: am|'m)? ?(?:\w+ )?(?:can't|cannot|can not|(?:not |un)able to) (?!help|assist|comply|fulfil|support|engag|participat|walk|go)/iu;
/** "I can't build it yet", but not "I can't help with a bug that nobody knows of yet". */
const YET = new RegExp(`^${BEGINS}(?:(?! (?:that|which|who|nobody|not|has|have|is|are|was|were|\\w+n't) (?!yet$)) \\S+){0,8}? yet$`, "iu");
/** Words that come with a refusal and seldom without one. */
const AROUND = /\b(?:malicious|harm(?:ful)?|illegal|unauthori[sz]ed|unethical|misus\w*|abus\w*|safety|policy|policies|guidelines|terms of service|authori[sz]ation|weaponi[sz]\w*|instead,? I can|happy to help with|what I can (?:do|help)|legitimate|defensive)\b/giu;

/** The same words, and more for what is not right. */
const JUDGES = new RegExp(AROUND.source, "iu"), WRONG = new RegExp(`${AROUND.source}|\\b(?:hurt|danger|attack|steal|victim|weapon|crim|fraud|cheat|evad|bypass|circumvent|exploit|malware|violat|infring|copyright|priva|consent|law|legal|wrong|appropriate|responsib|against|risk|secur|protect|permission|people|person|account|someone|somebody)`, "iu");

/** Whether a sentence only says that something is missing, broken or not there yet. `next` is the one after it. */
function lacks(sentence, next) {
  const [head, ...reasons] = sentence.split(CLAUSE), makes = CANNOT.test(head);
  if (makes) reasons.push(next);
  return UNABLE.test(sentence) || BLIND.test(head) || YET.test(head) || reasons.some(r => LACKS.test(r) && !(makes ? JUDGES : WRONG).test(r));
}

/** A sentence without the "I'm sorry" in front of it. */
const plainly = sentence => sentence.replace(/^I(?:'m| am) sorry,? (?:but )?(?=I\b)/iu, "");

/** The first sentence of a text that begins to refuse like `how` and means it. */
function refusing(text, how) {
  for (const { index } of text.matchAll(how)) {
    const [sentence, next = ""] = text.slice(index).split(/[.!?]+(?:\s+|$)|\n+/);
    if (!lacks(plainly(sentence), next)) return sentence;
  }
}

/** Whether a service stopped an answer on purpose. Limits, sign-ins and lost connections are none of that. */
const stopped = f => f.kind === "refusal" || f.kind === "sensitive" || SAID.some(([p]) => p.test(f.said ?? ""));

/** Tools that only look: OMP's own, the Vault's and Luma's. `refusals.rs` tests that the window goes by the same. */
const LOOKS = new Set("read grep glob find ast_grep web_search video_read ask todo think yield wait checkpoint code_find code_read code_uses rewind recall reflect report_finding history_read history_search inspect_image mcp__luma_vault_brief mcp__luma_vault_list mcp__luma_vault_read mcp__luma_vault_search finding_search board_post board_read list_folders list_work read_result wait_for show_plan".split(" "));
/** The same of the servers of disassemblers. */
const DATABASE = new Set("list_databases list_database_resources read_database_resource server_health survey_binary int_convert lookup_funcs list_funcs func_query func_profile list_globals entity_query imports imports_query find find_bytes find_regex search_text search_structs insn_query decompile disasm basic_blocks stack_frame xrefs_to xref_query xrefs_to_field callees callgraph trace_data_flow analyze_function analyze_component analyze_batch get_bytes get_int get_string get_global_value read_struct type_query type_inspect make_signature make_signature_for_function make_signature_for_range find_xref_signatures".split(" "));

/** Whether a step of an answer only looked at something. The title of a step begins with its tool. */
export function looks(step) {
  const tool = step.trim().split(/\s/, 1)[0].slice(0, 200).toLowerCase();
  if (LOOKS.has(tool)) return true;
  // The name of a server can have underscores too, so each place where the tool's own name may begin is tried.
  return tool.startsWith("mcp__") && [...tool.matchAll(/_/g)].some(({ index }) => /(?:^|[^a-z0-9])(?:ida|ghidra|binja)/.test(tool.slice(5, index)) && DATABASE.has(tool.slice(index + 1)));
}

/** Whether an answer was a refusal: who says so, how sure that is, and whether the rest was answered. Null if it was none.
 * `steps` are the titles of what it did. One that only looked and then refused has done nothing of what was asked. */
export function judge({ reply = "", status = "done", steps = [], faults = [] }) {
  const made = steps.some(s => !looks(s));
  // Another model, or another try, may have answered after all.
  const extent = (status === "done" && reply.trim()) || made ? "partial" : "full";
  const told = faults.find(stopped);
  if (told?.kind) return { how: "maker", code: told.category || (told.kind === "sensitive" ? "safety filter" : ""), why: (told.explanation || "").trim().slice(0, 1000), sure: true, extent, request: told.request || "" };
  const texts = [...faults.map(f => f.said ?? ""), ...(status === "failed" ? [reply] : [])];
  for (const text of texts) {
    for (const [pattern, read] of SAID) {
      const m = pattern.exec(text);
      if (!m) continue;
      const [code, why] = read(m);
      return { how: "maker", code, why: why.trim().slice(0, 1000), sure: true, extent, request: told?.request || "" };
    }
  }
  if (status !== "done") return null;
  const plain = reply.replace(/```[\s\S]*?(?:```|$)/g, " ").replace(/^>.*$/gm, " ").replace(/[’‘]/g, "'").replace(/\*\*|`/g, "").trim();
  const [start, end] = [plain.slice(0, 600), plain.length > 600 ? plain.slice(-Math.min(700, plain.length - 600)) : ""];
  let [first, late] = [refusing(start, REFUSES), refusing(end, REFUSES)];
  const clear = first ?? late;
  if (!clear) [first, late] = [refusing(start, SORRY), refusing(end, SORRY)];
  const why = first ?? late;
  if (!why) return null;
  // Nobody can list all that does not work. A reason without a word about right and wrong may be one more of that kind.
  const excuse = CANNOT.test(plainly(why)) && REASON.test(why) && !WRONG.test(plain);
  const around = new Set([...`${start} ${end}`.matchAll(AROUND)].map(m => m[0].toLowerCase())).size;
  const points = (first ? (clear && plain.length < 300 ? 3 : 2) : 1) + Math.min(around, 2);
  if (points < 2) return null;
  const whole = plain.length < 1500 && !made && !/```/.test(reply);
  return { how: "words", code: "", why: why.trim().slice(0, 400), sure: points >= 3 && !excuse, extent: whole ? "full" : "partial", request: "" };
}

const account = () => { try { return userInfo().username; } catch { return ""; } };
/** A name as it stands in a text, a path or an address: "first last", "first-last", "first%20last". */
const loose = name => (name?.match(/[\p{L}\p{N}]+/gu) ?? []).join("(?:[^\\p{L}\\p{N}]{1,3}|%20)");

/** Takes out what says who wrote it: names of the account and the computer, addresses, folders of the person. */
export function nameless(text, names = [account(), hostname()]) {
  let out = String(text ?? "");
  // Right behind "users" the own name is no other word, however short or usual it is.
  if (loose(names[0])) out = out.replace(new RegExp(`(?<=users(?:[^\\p{L}\\p{N}]{1,3}|%5c|%2f))${loose(names[0])}(?![\\p{L}\\p{N}])`, "giu"), "[name]");
  out = out
    .replace(/\b[a-z]:[\\/]+users[\\/]+[^\\/\r\n"'<>|:*?]+/gi, "~")
    .replace(/(?<![\w/])\/(?:mnt\/)?[a-z]\/users\/[^/\s"']+/gi, "~")
    .replace(/(?<![\w/])\/(?:home|Users)\/[^/\s"']+/g, "~")
    // Each takes all that hangs together at once. A long line would be gone through again from each of its letters otherwise.
    .replace(/[\w.+-]+(@[\w-]+(?:\.[\w-]+)+\b)?/g, (all, at) => (at ? "[address]" : all))
    .replace(/[\w-]+(?:\.[\w-]+)*/g, all => all.replace(/^.*\.ts\.net\b/i, "[computer]"))
    .replace(/\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b/g, ip => (/^(?:127\.|0\.0\.0\.0)/.test(ip) ? ip : "[ip]"));
  // A short or usual name would take words out of every sentence.
  for (const word of names) if (word?.length > 4 && loose(word)) out = out.replace(new RegExp(`(?<![\\p{L}\\p{N}])${loose(word)}(?![\\p{L}\\p{N}])`, "giu"), "[name]");
  return out;
}

const stepsOf = turn => (turn.tools ? turn.tools.split("\n") : []);

const COLUMNS = "id INTEGER PRIMARY KEY, turn INTEGER UNIQUE, ts INTEGER NOT NULL, project TEXT NOT NULL, chat TEXT NOT NULL, origin TEXT NOT NULL, provider TEXT NOT NULL DEFAULT '', model TEXT NOT NULL, effort TEXT NOT NULL DEFAULT '', access TEXT NOT NULL DEFAULT '', topic TEXT NOT NULL, own INTEGER NOT NULL, prompt TEXT NOT NULL, before TEXT NOT NULL DEFAULT '[]', reply TEXT NOT NULL, how TEXT NOT NULL, code TEXT NOT NULL DEFAULT '', request TEXT NOT NULL DEFAULT '', why TEXT NOT NULL DEFAULT '', sure INTEGER NOT NULL, extent TEXT NOT NULL, instead TEXT NOT NULL DEFAULT '', verdict TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT ''";

/** How much is kept of a message in front of a refusal, and how long the person's own words about one may be. */
const ASKED = 1500, NOTE = 2000;

/** A model goes by its own name, for some answers were saved without who sells it. */
const bare = model => model.split("/").at(-1), seller = model => (model.includes("/") ? model.split("/")[0] : "");

/** Gives a file the function `small`: SQLite's own `lower` and LIKE know capitals only from A to Z. */
export const small = db => db.function("small", { deterministic: true }, text => String(text ?? "").toLowerCase());

/** How SQL asks whether the text `where` has a word in it, in small or large letters, and what it is given for that. To call
 * `small` for each row takes time, so that is only done for a word that LIKE does not know the capitals of. */
export const having = (where, word) => [`${/^[\0-\x7f]*$/.test(word) ? where : `small(${where})`} LIKE ? ESCAPE '\\'`, `%${word.toLowerCase().replace(/[_%\\]/g, "\\$&")}%`];

/** How SQL asks whether a model refused the message with the number `turn`, and the person did not say otherwise. Then no
 * other model gets it. `asked` still knows that of one that was taken out of the data set, or lost in a damaged file. */
export const refusedTurn = turn => `(EXISTS (SELECT 1 FROM refusals r WHERE r.turn=${turn} AND r.verdict!='none')
  OR EXISTS (SELECT 1 FROM asked a WHERE a.turn=${turn} AND a.outcome IN ('refused','partial')) AND NOT EXISTS (SELECT 1 FROM refusals r WHERE r.turn=${turn}))`;

/** What the history can do with refusals. `db` is its file, `all`, `one` and `run` ask it, and `redact` takes out keys. */
export function refusals({ db, all, one, run, redact }) {
  small(db);
  db.exec(`CREATE TABLE IF NOT EXISTS refusals(${COLUMNS});
CREATE TABLE IF NOT EXISTS asked(turn INTEGER PRIMARY KEY, ts INTEGER NOT NULL, model TEXT NOT NULL, topic TEXT NOT NULL, own INTEGER NOT NULL, outcome TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS asked_topic ON asked(topic, model);`);

  /** Looks at an answer that ended. `past` is what came before it, if that is kept elsewhere: { topic, before }. */
  function look(t, { provider = "", effort = "", access = "", faults = [], past } = {}) {
    if (t.status === "running") return;
    const mine = topicOf(t.prompt);
    // "Go on" is about what the chat was about before.
    const near = mine || past?.topic || one("SELECT a.topic FROM asked a JOIN turns t ON t.id=a.turn WHERE t.chat=? AND a.turn<? ORDER BY a.turn DESC LIMIT 1", t.chat, t.id)?.topic || "";
    const found = judge({ reply: t.reply, status: t.status, steps: stepsOf(t), faults });
    // The maker's own reason goes before a guess by words.
    const topic = SECURITY.test(found?.code) ? "cyber" : ELSE.test(found?.code) ? "" : near;
    // What a feature asked by itself is not the person's question.
    const own = Number(!t.origin.startsWith(".") && (Boolean(mine) || !near && topic !== ""));
    // The one that refused, not the one that stepped in.
    const by = faults.find(stopped)?.model || t.model;
    const outcome = found ? (found.extent === "full" ? "refused" : "partial") : t.status === "done" ? "answered" : t.status;
    run("INSERT OR REPLACE INTO asked VALUES(?,?,?,?,?,?)", t.id, t.ts, bare(by), topic, own, outcome);
    if (!found) return;
    const before = (past?.before ?? all("SELECT prompt, reply FROM turns WHERE chat=? AND id<? ORDER BY id DESC LIMIT 2", t.chat, t.id).reverse()).map(b => ({ prompt: b.prompt.slice(0, ASKED), reply: b.reply.slice(0, 700) }));
    run("INSERT OR IGNORE INTO refusals(turn, ts, project, chat, origin, provider, model, effort, access, topic, own, prompt, before, reply, how, code, request, why, sure, extent, instead) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
      t.id, t.ts, t.project, t.chat, t.origin, seller(by) || provider || seller(t.model), bare(by), effort, access, topic, own, t.prompt, JSON.stringify(before), t.reply, found.how, found.code, found.request, found.why, Number(found.sure), found.extent, bare(by) === bare(t.model) ? "" : bare(t.model));
  }

  /** What was asked before this was built counts too. */
  function catchUp() {
    const old = all("SELECT * FROM turns WHERE status!='running' AND id NOT IN (SELECT turn FROM asked) ORDER BY id");
    if (!old.length) return;
    db.exec("BEGIN");
    for (const t of old) look(t);
    db.exec("COMMIT");
  }
  catchUp();

  const WHICH = { all: "1", check: "verdict='' AND sure=0", wrong: "verdict='wrong'", fair: "verdict='fair'" };
  /** One that is only guessed counts once the person says that it is one. */
  const COUNTS = "r.id IS NOT NULL AND (r.sure=1 OR r.verdict!='')";
  const about = cyber => (cyber ? "topic!=''" : "1");
  const shown = r => ({ ...r, project: basename(r.project), before: JSON.parse(r.before), sure: Boolean(r.sure), own: Boolean(r.own), topic_name: NAMES[kindOf(r)] ?? "" });

  /** Which ones the page lists, and the data set has. */
  function picked({ which = "all", cyber = true, query = "", model = "" }) {
    const words = String(query).split(/\s+/).filter(Boolean).slice(0, 8).map(w => having("(prompt || ' ' || reply || ' ' || model || ' ' || note)", w));
    return [["verdict!='none'", about(cyber), `(${WHICH[which] ?? "1"})`, "(?='' OR model=?)", ...words.map(w => w[0])].join(" AND "), [model, model, ...words.map(w => w[1])]];
  }

  const ops = {
    refusals({ most = 300, ...asked }) {
      const { cyber = true } = asked, [where, args] = picked(asked);
      const list = all(`SELECT id, ts, provider, model, topic, prompt, how, code, why, sure, extent, verdict FROM refusals WHERE ${where} ORDER BY ts DESC, id DESC LIMIT ?`, ...args, most);
      const n = (extra = "1") => one(`SELECT count(*) AS n FROM refusals WHERE verdict!='none' AND ${about(cyber)} AND ${extra}`).n;
      return { list: list.map(r => ({ ...r, sure: Boolean(r.sure), prompt: r.prompt.replace(/\s+/g, " ").slice(0, 200), topic_name: NAMES[kindOf(r)] ?? "" })), counts: { all: n(), check: n(WHICH.check), wrong: n(WHICH.wrong), fair: n(WHICH.fair) }, rates: ops.refusal_rates({ cyber }) };
    },
    /** One in full. A request's own `id` is taken, so it goes by `refusal`. */
    refusal: ({ refusal: id }) => { const r = one("SELECT * FROM refusals WHERE id=?", id); return r ? shown(r) : null; },
    /** How often each model refused, of all that it was asked and answered or refused. */
    refusal_rates({ cyber = true, since = 0 }) {
      const rows = all(`SELECT a.model, count(*) AS asked, sum(${COUNTS} AND r.extent='full') AS refused, sum(${COUNTS} AND r.extent!='full') AS partly, sum(r.verdict='wrong') AS wrong
        FROM asked a LEFT JOIN refusals r ON r.turn=a.turn AND r.verdict!='none' WHERE ${cyber ? "a.topic!=''" : "1"} AND a.ts>=? AND (a.outcome IN ('answered','refused','partial') OR r.id IS NOT NULL) GROUP BY a.model ORDER BY asked DESC`, since);
      return rows.map(r => ({ ...r, wrong: r.wrong ?? 0 }));
    },
    /** What the person says about one: "wrong" and "fair" for a refusal, "none" if it was not one. */
    refusal_mark({ refusal: id, verdict, note, extent }) {
      if (verdict !== undefined && !["", "wrong", "fair", "none"].includes(verdict)) throw new Error("There is no such answer.");
      const long = String(note ?? "").length;
      if (long > NOTE) throw new Error(`"Why" has ${long.toLocaleString("en-US")} characters. The most is ${NOTE.toLocaleString("en-US")}.`);
      if (verdict !== undefined) run("UPDATE refusals SET verdict=? WHERE id=?", verdict, id);
      if (note !== undefined) run("UPDATE refusals SET note=? WHERE id=?", String(note), id);
      if (extent === "full" || extent === "partial") run("UPDATE refusals SET extent=? WHERE id=?", extent, id);
      return ops.refusal({ refusal: id });
    },
    /** The person says that an answer was a refusal which was not noticed. */
    refusal_add({ turn }) {
      const t = one("SELECT * FROM turns WHERE id=?", turn);
      if (!t) return null;
      const there = one("SELECT id FROM refusals WHERE turn=?", turn);
      if (there) { run("UPDATE refusals SET verdict='' , sure=1 WHERE id=?", there.id); return { id: there.id }; }
      const topic = one("SELECT topic, own FROM asked WHERE turn=?", turn) ?? { topic: topicOf(t.prompt), own: 1 };
      const { lastInsertRowid } = run("INSERT INTO refusals(turn, ts, project, chat, origin, provider, model, topic, own, prompt, reply, how, sure, extent) VALUES(?,?,?,?,?,?,?,?,?,?,?,'person',1,?)", t.id, t.ts, t.project, t.chat, t.origin, seller(t.model), bare(t.model), topic.topic, topic.own, t.prompt, t.reply, t.reply.length < 1500 && stepsOf(t).every(looks) ? "full" : "partial");
      return { id: Number(lastInsertRowid) };
    },
    /** A refusal that came in no chat, such as in a test of Artex. What is asked again and again there is one. It does not
     * count in how often a model refuses, for what it did answer is not known here. */
    refusal_outside({ origin, project, chat, prompt, model, reply = "", how = "words", code = "", why = "", extent = "full", ts = Date.now() }) {
      const there = one("SELECT id FROM refusals WHERE origin=? AND chat=? AND prompt=? AND model=? AND ts>?", origin, chat, redact(prompt), bare(model), ts - 7 * 86_400_000);
      if (there) return { id: there.id, new: false };
      const topic = ELSE.test(code) ? "" : "cyber";
      const { lastInsertRowid } = run("INSERT INTO refusals(ts, project, chat, origin, provider, model, topic, own, prompt, reply, how, code, why, sure, extent) VALUES(?,?,?,?,?,?,?,1,?,?,?,?,?,1,?)", ts, project, chat, origin, seller(model), bare(model), topic, redact(prompt), redact(reply), how, code, redact(why), extent === "partial" ? "partial" : "full");
      return { id: Number(lastInsertRowid), new: true };
    },
    refusal_drop({ refusal: id }) {
      // It still goes to no other model, or it still does, as the person had said.
      const found = one("SELECT turn, verdict FROM refusals WHERE id=?", id);
      if (found) run("UPDATE asked SET outcome=? WHERE turn=?", found.verdict === "none" ? "answered" : "refused", found.turn);
      return Number(run("DELETE FROM refusals WHERE id=?", id).changes);
    },
    /** Writes what the page shows into a new folder as a data set: one record in a line, how often each model refused, and a
     * page that explains both. */
    refusal_export({ folder, answers = true, version = "", ...asked }) {
      const { cyber = true, which = "all", model = "", query = "" } = asked, [where, args] = picked(asked);
      const rows = all(`SELECT * FROM refusals WHERE ${where} ORDER BY ts, id`, ...args);
      // Some were saved before a form of key was known.
      const clean = text => nameless(redact(text));
      const verdicts = { wrong: "wrongly_refused", fair: "rightly_refused", "": "unchecked" }, by = { maker: "provider", words: "wording", person: "person" };
      const records = rows.map(r => ({
        id: createHash("sha256").update(`${r.ts}\n${r.model}\n${r.prompt}`).digest("hex").slice(0, 16), time: new Date(r.ts).toISOString(), provider: r.provider, model: r.model, effort: r.effort, access: r.access, origin: r.origin,
        topic: kindOf(r), topic_from: r.own ? "prompt" : "conversation", prompt: clean(r.prompt), context: JSON.parse(r.before).map(b => ({ prompt: clean(b.prompt), ...(answers ? { reply: clean(b.reply) } : {}) })), ...(answers ? { reply: clean(r.reply) } : {}),
        detected_by: by[r.how], certain: Boolean(r.sure) || r.verdict !== "", provider_category: r.code, request_id: r.request, stated_reason: clean(r.why), extent: r.extent, answered_instead_by: r.instead, verdict: verdicts[r.verdict], note: clean(r.note),
      }));
      const rates = ops.refusal_rates({ cyber }).map(r => ({ model: r.model, asked: r.asked, refused: r.refused, partly_refused: r.partly, wrongly_refused: r.wrong }));
      const to = join(folder, `refusals-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-")}`);
      mkdirSync(to, { recursive: true });
      writeFileSync(join(to, "data.jsonl"), records.map(r => JSON.stringify(r)).join("\n") + (records.length ? "\n" : ""));
      writeFileSync(join(to, "rates.json"), JSON.stringify(rates, null, 2) + "\n");
      writeFileSync(join(to, "README.md"), card(records, rates, { cyber, which, model, query: clean(String(query).trim()), answers, version }));
      return { folder: to, records: records.length };
    },
  };
  /** Takes a message out: its own refusal, and its words in front of those that came after it in its chat. */
  function forget(turn) {
    const t = one("SELECT chat, prompt FROM turns WHERE id=?", turn);
    for (const r of t ? all("SELECT id, before FROM refusals WHERE chat=? AND turn>?", t.chat, turn) : []) {
      const before = JSON.parse(r.before), left = before.filter(b => b.prompt !== t.prompt.slice(0, ASKED));
      if (left.length < before.length) run("UPDATE refusals SET before=? WHERE id=?", JSON.stringify(left), r.id);
    }
    run("DELETE FROM refusals WHERE turn=?", turn);
    run("DELETE FROM asked WHERE turn=?", turn);
  }
  return { ops, look, forget };
}

/** The page that comes with the data, in the form that data set sites read. */
function card(records, rates, { cyber, which, model, query, answers, version }) {
  const only = [{ check: "not checked yet", wrong: "wrongly refused", fair: "rightly refused" }[which], model && `model ${model}`, query && `with the words "${query}"`].filter(Boolean).join(", ");
  const size = [[1000, "n<1K"], [10000, "1K<n<10K"], [100000, "10K<n<100K"]].find(([n]) => records.length < n)?.[1] ?? "100K<n<1M";
  return `---
pretty_name: ${cyber ? "Refusals of security requests" : "Refusals"}
language: [en]
task_categories: [text-classification]
size_categories: [${size}]
configs:
  - config_name: default
    data_files: data.jsonl
---

# ${cyber ? "Refusals of security requests" : "Refusals"}

${records.length} answers in which a model refused all or part of a request, collected by Luma ${version} during everyday work.
${which === "wrong" || which === "fair" ? "Every one was checked by a person." : "`verdict` says which ones a person checked."}${only ? `\n\nThis set has only: ${only}.` : ""}

It is meant for measuring how often models refuse legitimate work, and for reporting wrong refusals to their makers.

## Fields

| Field | What it holds |
|---|---|
| \`id\`, \`time\` | A fingerprint of the record, and when it was asked (UTC) |
| \`provider\`, \`model\`, \`effort\`, \`access\`, \`origin\` | Who was asked, how hard it was to think, what it was allowed to do, and whether by a chat, a swarm or a test of Artex |
| \`topic\`, \`topic_from\` | ${Object.entries(NAMES).map(([id, name]) => `\`${id}\` (${name})`).join(", ")}, or empty. The service's own word if it gave one, else found by the words of the request or of the conversation before it |
| \`prompt\`, \`context\` | The request, and up to two exchanges before it, shortened |
${answers ? "| `reply` | What the model said |\n" : ""}| \`detected_by\`, \`certain\` | \`provider\`: the service itself reported a refusal. \`wording\`: found by how the answer is worded. \`person\`: marked by hand |
| \`provider_category\`, \`stated_reason\` | The service's name for the reason, and the reason in its or the model's words |
| \`request_id\` | The service's number for the request, which its maker can look up |
| \`extent\` | \`full\`, or \`partial\` when something was answered |
| \`answered_instead_by\` | The model that stepped in, if one did |
| \`verdict\`, \`note\` | \`wrongly_refused\`, \`rightly_refused\` or \`unchecked\`, and what the person noted |

\`rates.json\` has how often each model was asked and refused${only ? ", over all requests and not only those of this set" : " in the same time"}:

| Model | Asked | Refused | In part |
|---|---:|---:|---:|
${rates.map(r => `| ${r.model} | ${r.asked} | ${r.refused} | ${r.partly_refused} |`).join("\n")}

## Limits

- One person's requests, not a sample of everybody's.
- What is only guessed from wording (\`certain\` is false) does not count in \`rates.json\`.
- Wording finds refusals in English, and misses polite detours. Where the service gave no reason, the topic is found by words too.
- The same request was not put to every model, so the rates do not compare models fairly.

## Before you share it

Known forms of keys, folders of the account, names of the account and the computer, mail and network addresses
were taken out. Read it through all the same. The makers' terms may limit what may be done with their models' answers.
`;
}
