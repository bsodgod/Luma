// Forms of keys and passwords, as tight as they can be: what this takes out of a message is gone for good. It is one file for
// all: `history.mjs` uses it before anything is saved, `memory.mjs` before a model gets a note, `guard.mjs` for its log.
const SECRETS = new RegExp([
  // What names a thing in code, such as "sk-loading-indicator", has no digit. The look for one has an end, or a long line of
  // such names would take minutes.
  String.raw`\b(?:(?:sk-(?:ant-|proj-)|glpat-)[\w-]{20,}|(?:sk-|LLM_)(?=[\w-]{0,200}\d)[\w-]{20,}|gh[pousr]_\w{30,}|github_pat_\w{30,}|xox[abpr]-[\w-]{10,}|xapp-[\w-]{20,}|AKIA[0-9A-Z]{16}|ASIA[0-9A-Z]{16}\b|AIza[\w-]{35}|AQ\.[\w-]{30,})`,
  // Names in code begin like these too, so nothing but letters and digits may follow.
  String.raw`\b(?:xai-[A-Za-z0-9]{40,}|gsk_[A-Za-z0-9]{40,}|hf_[A-Za-z0-9]{30,}|npm_[A-Za-z0-9]{36}|[sr]k_live_[A-Za-z0-9]{20,})`,
  // A token of three parts, also behind a name with a stroke. There its first part has an end, for the same reason.
  String.raw`(?:(?<![\w-])eyJ[\w-]{10,}|(?<=-)eyJ[\w-]{10,500})\.[\w-]{10,}\.[\w-]{10,}`,
  // What stands in the place of a token or a password, but not a blank for one, such as ${PASSWORD}.
  String.raw`(?<=\b[Bb]earer )[\w.~+/=-]{20,}`,
  String.raw`(?<=--(?:password|passwd|token|api-key|secret)=["']?)(?![$%{<[])[^\s"'\x60]{6,}`,
  String.raw`(?<=\b[a-z][a-z0-9+.-]*://[^\s/:@]*:)(?![{$<]|%(?![0-9A-Fa-f]{2}))[^\s/@]+(?=@)`,
  // Without its end only the lines that a key can have go along: a command may just name the first one. Another beginning
  // before the end is the next key.
  String.raw`-----BEGIN [A-Z ]{0,40}PRIVATE KEY-----(?:(?:(?!-----BEGIN )[\s\S]){0,10000}?-----END [A-Z ]{0,40}PRIVATE KEY-----|(?:(?:\s|\\[rn])+[A-Za-z0-9+/=]{40,})+)`,
].join("|"), "g");

export const redact = text => String(text ?? "").replace(SECRETS, "[secret removed]");

/** The keys and passwords in a text. */
export const keysIn = text => String(text ?? "").match(SECRETS) ?? [];

/** What stands behind the name of a key, and addresses with which anybody can write into somebody's chat. In a message this would take
 * out too much, but a file that goes to a model for the first time is the better for it. Only a short word of letters and digits
 * goes: whoever hides something in there is not to hide it from the model too. */
const NAMED = new RegExp([
  String.raw`(?<=(?:key|token|secret|password|passwd|pwd)s?["']?[ \t]{0,20}[:=][ \t]{0,20}["']?)(?=[\w+/=-]{0,200}\d)(?=[\w+/=-]{0,200}[A-Za-z])[\w+/=-]{8,200}(?![\w+/=.(\[-])`,
  String.raw`(?<=\b[Aa]uthorization["']?[ \t]{0,20}[:=][ \t]{0,20}["']?Basic )[\w+/=-]{8,}`,
  String.raw`(?<=\bhooks\.slack\.com/services/|\bdiscord(?:app)?\.com/api/webhooks/)[\w/-]{16,}`,
].join("|"), "gi");
/** The text without its keys, and the lines in which they were. It has as many lines as before, so that what is said about one of them
 * is true of the file. */
export function covered(text) {
  const at = new Set();
  const lines = part => part.split("\n").length - 1;
  const without = (text, keys) => {
    let line = 1, from = 0;
    return text.replace(keys, (key, place) => {
      line += lines(text.slice(from, place));
      from = place;
      at.add(line);
      return `[secret removed]${"\n".repeat(lines(key))}`;
    });
  };
  const clean = without(without(text, SECRETS), NAMED);
  return { text: clean, at: [...at].sort((a, b) => a - b) };
}
