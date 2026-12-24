// Filter-rule helpers shared by StringList (chips) and RuleStats (行为 › 规则概况).
// An entry containing regex metacharacters is matched as a regular expression by the tracker.
export type RuleKind = "plain" | "regex" | "bad";

const META = /[\^$.*+?()[\]{}|\\]/;

export function ruleKind(v: string, regex = true): RuleKind {
  if (!regex || !META.test(v)) return "plain";
  try {
    new RegExp(v);
    return "regex";
  } catch {
    return "bad";
  }
}

/** What makes an entry of a website list a regular expression (tai-core filter.rs): a domain or address is none. */
const URL_META = /[*$!(){\\[^|]/;
/** `*.example.com`: the domain and everything below it. */
const WILD = /^\*\.[^*$!(){\\[^|/]+$/;

export const urlRuleKind = (v: string): RuleKind => (WILD.test(v) || !URL_META.test(v) ? "plain" : ruleKind(v));

/** An entry typed or pasted into a website list: an address becomes its domain, expressions stay as they are. */
export function urlEntry(v: string): string {
  const address = /^https?:\/\/[^\\^$*|[\]{}]+$/i.test(v) || !URL_META.test(v);
  return address ? v.toLowerCase().replace(/^(https?|ftp|rtsp|mms)?:\/\//, "").split(/[/?#]/)[0] : v;
}

export function ruleCounts(list: string[], kind: (v: string) => RuleKind = ruleKind): { plain: number; regex: number; bad: number; total: number } {
  const c = { plain: 0, regex: 0, bad: 0, total: list.length };
  for (const v of list) c[kind(v)]++;
  return c;
}

/** Data colours of the three kinds (CSS vars, so the random palette re-themes them live). */
export const RULE_COLORS: Record<RuleKind, string> = {
  plain: "var(--chart-1)",
  regex: "var(--chart-3)",
  bad: "var(--destructive)",
};
