// The release notes of GitHub for the update dialog: the part in the language of the page, and the little Markdown they
// are written in as data. Nothing of it ever becomes HTML.

export interface Inline { t: string; b?: boolean; code?: boolean; url?: string }
/** `sub`: belongs to the list item above it. */
export interface Block { kind: "h" | "li" | "p"; sub: boolean; text: Inline[] }

const ENGLISH = /in english$/i;
const DOWNLOAD = /^(下载|download)/i;

/** Bold, `code` and links; anything else stays as it is written. */
function inline(s: string, b = false): Inline[] {
  const out: Inline[] = [];
  const add = (x: Inline) => x.t && out.push(b ? { ...x, b } : x);
  let at = 0;
  for (const m of s.matchAll(/\*\*(.+?)\*\*|`([^`]+)`|!?\[([^\]]*)\]\((https?:\/\/(?:[^\s()]|\([^\s()]*\))+)\)/g)) {
    add({ t: s.slice(at, m.index) });
    at = m.index + m[0].length;
    if (m[1] !== undefined) out.push(...inline(m[1], true));
    else if (m[2] !== undefined) add({ t: m[2], code: true });
    else if (!m[0].startsWith("!")) add({ t: m[3] || m[4], url: m[4] });
  }
  add({ t: s.slice(at) });
  return out;
}

function blocks(lines: string[]): Block[] {
  const out: Block[] = [];
  for (const raw of lines) {
    const line = raw.replace(/^(\s*)> ?/, "$1").trimEnd();
    const text = line.trimStart();
    if (!text || /^([-*_])(\s*\1){2,}$/.test(text)) continue;
    const sub = line !== text;
    const h = /^#{3,6}\s+(.*)/.exec(text);
    const li = /^(?:[-*+]|\d+[.)])\s+(.*)/.exec(text);
    out.push({ kind: h ? "h" : li ? "li" : "p", sub: sub && !h, text: inline(h?.[1] ?? li?.[1] ?? text) });
  }
  return out;
}

/** What the dialog shows of the notes `md`. Tai writes them in both languages, with a heading for each part; the vote or
 *  other words before the first heading and the download list are for the page on GitHub. */
export function releaseNotes(md: string, lang: string): Block[] {
  const parts: { title: string; lines: string[] }[] = [{ title: "", lines: [] }];
  for (const line of md.replace(/<!--[\s\S]*?-->/g, "").split(/\r?\n/)) {
    const h = /^##?\s+(.*?)\s*$/.exec(line);
    if (h) parts.push({ title: h[1], lines: [] });
    else parts[parts.length - 1].lines.push(line);
  }
  const named = parts.filter((p) => p.title && !DOWNLOAD.test(p.title));
  const english = named.filter((p) => ENGLISH.test(p.title));
  // One part, whose heading would only say in English that it is in English.
  if (!lang.startsWith("zh") && english.length) return english.flatMap((p) => blocks(p.lines));
  const rest = named.filter((p) => !english.includes(p));
  return [rest, named, parts].find((l) => l.length)!.flatMap((p) => {
    const b = blocks(p.lines);
    return p.title && b.length ? [{ kind: "h" as const, sub: false, text: inline(p.title) }, ...b] : b;
  });
}
