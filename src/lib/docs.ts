// The guides in docs/, built into the app, and search over them. Nothing is fetched.
//
// Search forgives typos and unfinished words, treats "stopped" like "stop", and knows the other
// words a roaster might use for the same thing. It is not a language model: add to SAME when a
// question does not find its answer.
import MiniSearch from "minisearch";
import { marked, type Token, type Tokens } from "marked";

export type Doc = { id: string; title: string; tokens: Token[] };

/** The text under one heading, which is what a search result leads to. */
export type Section = {
  id: string;
  doc: string;
  /** `null` for the text before the first heading. */
  anchor: string | null;
  level: number;
  title: string;
  /** The headings it sits under, outermost first. */
  trail: string[];
  lines: string[];
};

export type Hit = { section: Section; snippet: { text: string; match: boolean }[] };

const FIRST = "profiles";

export function slug(heading: string) {
  return heading.toLowerCase().replace(/[^\p{L}\p{N}\s-]/gu, "").trim().replace(/\s+/g, "-");
}

/** The words of some Markdown, without the markup. */
export function plain(tokens: Token[] | undefined): string {
  return (tokens ?? []).map((t) => (t.type === "br" ? " " : "tokens" in t && t.tokens ? plain(t.tokens) : "text" in t ? (t.text as string) : "")).join("");
}

function lines(token: Token): string[] {
  switch (token.type) {
    case "paragraph":
    case "blockquote":
      return [plain((token as Tokens.Paragraph).tokens)];
    case "list":
      return (token as Tokens.List).items.map((item) => plain(item.tokens));
    case "table":
      return (token as Tokens.Table).rows.map((row) => row.map((cell) => plain(cell.tokens)).join(" · "));
    case "code":
      return [(token as Tokens.Code).text];
    default:
      return [];
  }
}

const files = import.meta.glob<string>("../../docs/*.md", { query: "?raw", import: "default", eager: true });

export const DOCS: Doc[] = Object.entries(files)
  .map(([path, text]) => {
    const id = path.split("/").pop()!.replace(/\.md$/, "");
    const tokens = marked.lexer(text);
    const heading = tokens.find((t): t is Tokens.Heading => t.type === "heading" && t.depth === 1);
    return { id, title: heading ? plain(heading.tokens) : id, tokens };
  })
  .sort((a, b) => Number(b.id === FIRST) - Number(a.id === FIRST) || a.title.localeCompare(b.title));

function sections(doc: Doc): Section[] {
  const top: Section = { id: doc.id, doc: doc.id, anchor: null, level: 1, title: doc.title, trail: [], lines: [] };
  const out = [top];
  const path: Section[] = [top];
  for (const token of doc.tokens) {
    if (token.type === "heading" && (token as Tokens.Heading).depth > 1) {
      const { depth, tokens } = token as Tokens.Heading;
      const title = plain(tokens);
      while (path.length > 1 && path[path.length - 1].level >= depth) path.pop();
      const anchor = slug(title);
      const section = { id: `${doc.id}#${anchor}`, doc: doc.id, anchor, level: depth, title, trail: path.map((s) => s.title), lines: [] };
      out.push(section);
      path.push(section);
    } else {
      path[path.length - 1].lines.push(...lines(token).map((l) => l.replace(/\s+/g, " ").trim()).filter(Boolean));
    }
  }
  return out;
}

export const SECTIONS: Section[] = DOCS.flatMap(sections);

const STOP = new Set(
  ("a an and any are as at be been but by can could did do does for from get got had has have how i if in into is it its me my " +
    "of on or our should so some than that the their them then there these they this those to us was we what when where which " +
    "who why will with would you your happens happen").split(" "),
);

/** Enough to match "paused", "pauses" and "pausing" with "pause". */
function stem(word: string) {
  let w = word.replace(/^(..+)ie[sd]$/, "$1y");
  if (w.length > 3 && w.endsWith("s") && !w.endsWith("ss")) w = w.slice(0, -1);
  if (w.length > 4 && /(ing|ed)$/.test(w)) w = w.replace(/(ing|ed)$/, "").replace(/([bdgmnprt])\1$/, "$1");
  else if (w.length > 5 && w.endsWith("ion")) w = w.slice(0, -3);
  if (w.length > 3 && w.endsWith("e")) w = w.slice(0, -1);
  return w;
}

const SAME = [
  "connection disconnect bluetooth usb unplug lost lose dropout link offline",
  "heat heater burner power flame",
  "air airflow fan",
  "drum rotation rpm",
  "target setpoint sv",
  "stop cancel abort takeover manual pause override interrupt",
  "charge load",
  "start begin trigger detect",
  "auto automatic controller pid",
  "roaster machine kaleido hardware device",
  "save copy create make record duplicate",
  "test tested try verify verified simulator simulate",
  "safety safe limit danger fire",
  "crack fc",
  "drop finish end eject",
  "ror rise rate",
  "file json format store folder",
  "code source",
  "edit change adjust",
].map((group) => group.split(" "));

function sameAs(word: string): string[] {
  const s = stem(word);
  return SAME.filter((g) => g.some((w) => stem(w) === s)).flatMap((g) => g.filter((w) => stem(w) !== s));
}

// Each paragraph, bullet and table row is searched by itself, so that the one that answers is
// found however long its section is. A section with no text is still found by its heading.
const PASSAGES = SECTIONS.flatMap((section) => (section.lines.length ? section.lines : [""]).map((text) => ({ section, text })));

/** Sample files and commands are there to be read once found, and rarely answer a question. */
const CODE = new Set(DOCS.flatMap((d) => d.tokens.filter((t) => t.type === "code").map((t) => lines(t)[0].replace(/\s+/g, " ").trim())));

/** "Take over" is one idea, which its two words are not. */
const phrases = (text: string) => text.replace(/\btak(e|es|en|ing) over\b|\btook over\b/gi, "$& takeover");

const index = new MiniSearch<{ id: number; title: string; trail: string; text: string }>({
  fields: ["title", "trail", "text"],
  processTerm: (term) => {
    const word = term.toLowerCase();
    return STOP.has(word) ? null : stem(word);
  },
  searchOptions: { boost: { title: 2, trail: 1.2 } },
});
index.addAll(PASSAGES.map(({ section, text }, id) => ({ id, title: section.title, trail: section.trail.join(" "), text: phrases(text) })));

const words = (text: string) => text.split(/([\p{L}\p{N}]+)/u);
const SNIPPET = 160;

/** The passage, cut down around the first matching word, with the matching words marked. */
function snippet(passage: string, terms: Set<string>): Hit["snippet"] {
  const parts = words(passage);
  const first = parts.findIndex((p) => terms.has(stem(p.toLowerCase())));
  const before = parts.slice(0, Math.max(first, 0)).join("").length;
  const from = before > SNIPPET / 2 ? passage.indexOf(" ", before - SNIPPET / 3) + 1 : 0;
  const text = passage.slice(from, from + SNIPPET);
  const shown = `${from ? "…" : ""}${text}${from + SNIPPET < passage.length ? "…" : ""}`;
  return words(shown).filter(Boolean).map((part) => ({ text: part, match: terms.has(stem(part.toLowerCase())) }));
}

export function search(query: string, limit = 8): Hit[] {
  const asked = phrases(query).toLowerCase().split(/[^\p{L}\p{N}]+/u).filter((w) => w && !STOP.has(w));
  const totals = new Map<number, { score: number; found: number; terms: Set<string> }>();
  for (const word of asked) {
    // A passage counts each word asked for once, by its best match.
    const best = new Map<number, { score: number; terms: string[] }>();
    const add = (results: ReturnType<typeof index.search>, weight: number) => {
      for (const r of results) {
        const had = best.get(r.id);
        best.set(r.id, { score: Math.max(had?.score ?? 0, r.score * weight), terms: [...(had?.terms ?? []), ...r.terms] });
      }
    };
    // An unfinished word is likelier than a misspelt one.
    add(index.search(word, { prefix: word.length >= 3, fuzzy: word.length >= 4 ? 0.25 : false, weights: { prefix: 0.8, fuzzy: 0.2 } }), 1);
    for (const other of sameAs(word)) add(index.search(other), 0.5);
    for (const [id, match] of best) {
      const total = totals.get(id) ?? { score: 0, found: 0, terms: new Set<string>() };
      total.score += match.score;
      total.found += 1;
      match.terms.forEach((t) => total.terms.add(t));
      totals.set(id, total);
    }
  }
  // Passages that answer more of the question come first; a section is as good as its best one.
  const ranked = [...totals]
    .map(([id, t]) => ({ ...PASSAGES[id], score: t.score * (t.found / asked.length) ** 2 * (CODE.has(PASSAGES[id].text) ? 0.4 : 1), terms: t.terms }))
    .sort((a, b) => b.score - a.score);
  const hits = new Map<string, Hit>();
  for (const r of ranked) {
    if (!hits.has(r.section.id)) hits.set(r.section.id, { section: r.section, snippet: snippet(r.text, r.terms) });
  }
  return [...hits.values()].slice(0, limit);
}
