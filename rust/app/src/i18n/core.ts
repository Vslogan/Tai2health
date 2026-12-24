// Text templates of the language files: placeholders, plural forms and marks. No imports: the scripts load it too.
//
// Marks: `**bold**`, `[[app or site name]]` and, only for th() and <T>, `((secondary text))`. Marks do not nest.

export type Params = Record<string, string | number>;
export type Table = Record<string, string>;
export type Part = { t: string; c: "" | "b" | "nm" | "m" };

const PLACEHOLDER = /\{(\w+)\}/g;
const MARKS = /\*\*|\[\[|\]\]/g;

/** Put the parameters in; a missing one stays as `{name}`. Where the template has marks, those inside a parameter (a name
 *  like `a**b`) are dropped, or they would be read as the template's. */
export function fill(s: string, p?: Params): string {
  if (!p) return s;
  const marked = s.includes("**") || s.includes("[[");
  return s.replace(PLACEHOLDER, (all, k: string) => {
    const v = p[k];
    if (v === undefined) return all;
    return marked && typeof v === "string" ? v.replace(MARKS, "") : String(v);
  });
}

/** The plural form of `base` for n (`base_one`, `base_other`, …). `{n}` is n unless p has its own (1,234). */
export function plural(tb: Table, rules: Intl.PluralRules, base: string, n: number, p?: Params): string {
  return fill(tb[`${base}_${rules.select(n)}`] ?? tb[`${base}_other`] ?? base, { n, ...p });
}

/** Split at the marks. `((…))` only counts with `dim`: a filled-in name may contain it. */
export function parts(s: string, dim = false): Part[] {
  const re = dim ? /(\*\*.+?\*\*|\[\[.+?\]\]|\(\(.+?\)\)(?!\)))/g : /(\*\*.+?\*\*|\[\[.+?\]\])/g;
  return s
    .split(re)
    .filter(Boolean)
    .map((t): Part => {
      const inner = t.slice(2, -2);
      if (t.length > 4 && t.startsWith("**") && t.endsWith("**")) return { t: inner, c: "b" };
      if (t.length > 4 && t.startsWith("[[") && t.endsWith("]]")) return { t: inner, c: "nm" };
      if (dim && t.length > 4 && t.startsWith("((") && t.endsWith("))")) return { t: inner, c: "m" };
      return { t, c: "" };
    });
}

const ESC: Table = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ESC[c]);

/** HTML for v-html. The template is split before the parameters go in, so a name like `Foo (x86)` cannot end a mark. */
export function html(s: string, p?: Params): string {
  const safe: Params = {};
  for (const [k, v] of Object.entries(p ?? {})) safe[k] = esc(String(v));
  return parts(s, true)
    .map(({ t, c }) => {
      const x = esc(t).replace(PLACEHOLDER, (all, k: string) => String(safe[k] ?? all));
      return c === "b" ? `<b>${x}</b>` : c ? `<span class="${c}">${x}</span>` : x;
    })
    .join("");
}

/** Capital first letter, also behind a leading `**`. A leading `[[name]]` stays as it is. */
export function cap(s: string): string {
  return s.replace(/^(\*\*)?(\p{Ll})/u, (_, mark: string | undefined, c: string) => (mark ?? "") + c.toUpperCase());
}

const ACCENTS: Table = { a: "á", c: "ç", e: "é", i: "í", n: "ñ", o: "ö", u: "ü", y: "ý", A: "Á", C: "Ç", E: "É", I: "Í", N: "Ñ", O: "Ö", U: "Ü", Y: "Ý" };

/** Test language `qps`: accented and about 40 % longer, to spot text that is not translated or does not fit. */
export function pseudo(s: string): string {
  let letters = 0;
  const out = s
    .split(/(\{\w+\}|\*\*|\[\[|\]\]|\(\(|\)\))/)
    .map((t, i) => {
      if (i % 2) return t;
      letters += t.length;
      return t.replace(/[aceinouy]/gi, (c) => ACCENTS[c]);
    })
    .join("");
  return letters ? out + "~".repeat(Math.ceil(letters * 0.4)) : out;
}
