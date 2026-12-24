#!/usr/bin/env node
// Check the language files (rust/app/locales) and that no text for the user is left in the code. CI runs it.
//
//   node rust/scripts/check-i18n.mjs                   check; exit code 1 when something is wrong
//   node rust/scripts/check-i18n.mjs --fix             sort the keys of the language files first
//   node rust/scripts/check-i18n.mjs --list <path>     print the texts still in the code under a path (part of a file name)
//   node rust/scripts/check-i18n.mjs --write-baseline  store how many are left per file; refused when a number grows
//
// i18n-baseline.json: texts per file not moved to the language files yet, may only shrink.
// i18n-allow.json: texts that stay in the code, { file: { text: reason } }.

import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const RUST = join(HERE, '..');
const APP = join(RUST, 'app');
const LOCALES = join(APP, 'locales');
const BASELINE = join(HERE, 'i18n-baseline.json');
const ALLOW = join(HERE, 'i18n-allow.json');

const req = createRequire(join(APP, 'package.json'));
const ts = req('typescript');
const sfc = req('vue/compiler-sfc');

const args = process.argv.slice(2);
const problems = [];
const bad = (msg) => problems.push(msg);
const readJson = (f) => JSON.parse(readFileSync(f, 'utf8'));
const byCode = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

// ------------------------------------------------------------------ language files

const codes = readdirSync(LOCALES).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5));
const tables = {};
for (const code of codes) {
  const path = join(LOCALES, `${code}.json`);
  const text = readFileSync(path, 'utf8');
  const table = JSON.parse(text);
  const sorted = Object.fromEntries(Object.entries(table).sort(([a], [b]) => byCode(a, b)));
  const want = `${JSON.stringify(sorted, null, 2)}\n`;
  // Also catches duplicate keys: parsing keeps only the last one.
  if (text.replaceAll('\r\n', '\n') !== want) {
    if (args.includes('--fix')) writeFileSync(path, want);
    else bad(`${code}.json: keys not sorted, a duplicate key or other formatting. Run: node rust/scripts/check-i18n.mjs --fix`);
  }
  tables[code] = sorted;
}
const zh = tables['zh-CN'];
const en = tables.en;

const PLURAL = /_(zero|one|two|few|many|other)$/;
const isPlural = (tb, k) => PLURAL.test(k) && `${k.replace(PLURAL, '')}_other` in tb;
const base = (tb, k) => (isPlural(tb, k) ? k.replace(PLURAL, '') : k);
const placeholders = (s) => [...new Set([...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]))].sort();
const marks = (s) => ['**', '[[', '((', '))', ']]'].map((m) => s.split(m).length - 1).join(' ');
/** Order and choice of the parts differ by language here: the placeholders only have to be known ones. */
const FREE = /^(date|clock|num|period)\.|^ins\.gap\.|^vs\.rare$/;

const zhBases = new Map(Object.keys(zh).map((k) => [base(zh, k), k]));
for (const code of codes) {
  const tb = tables[code];
  const forms = new Intl.PluralRules(code).resolvedOptions().pluralCategories;
  const bases = new Set(Object.keys(tb).map((k) => base(tb, k)));
  const missing = [...zhBases.keys()].filter((k) => !bases.has(k));
  if (code === 'en') for (const k of missing) bad(`en.json: no ${k}`);
  else if (code !== 'zh-CN') console.log(`${code}: ${Math.round((1 - missing.length / zhBases.size) * 100)} % translated`);
  for (const [k, s] of Object.entries(tb)) {
    const b = base(tb, k);
    const ref = zh[zhBases.get(b)];
    if (ref === undefined) {
      bad(`${code}.json: ${k} is not in zh-CN.json`);
      continue;
    }
    if (!s.trim()) bad(`${code}.json: ${k} is empty`);
    if (isPlural(tb, k)) for (const f of forms) if (!(`${b}_${f}` in tb)) bad(`${code}.json: ${b} has no form _${f}`);
    // The form for exactly one may write the number out ("the day before").
    const mine = placeholders(s);
    const theirs = placeholders(ref);
    if (FREE.test(k)) continue;
    const drop = (v) => (k.endsWith('_one') ? v.filter((x) => x !== 'n') : v);
    if (drop(mine).join() !== drop(theirs).join()) bad(`${code}.json: ${k} has {${mine}}, Chinese has {${theirs}}`);
    if (marks(s) !== marks(ref)) bad(`${code}.json: ${k} has other marks (** [[ (( than Chinese`);
  }
}

// ------------------------------------------------------------------ texts in the code

const HAN = /[\p{Script=Han}\u3000-\u303f\uff00-\uffef]/u;
const ENGLISH = /[A-Za-z]{2,}/;
const TEXT_ATTRS = /^(title|placeholder|aria-label|label|description)$/;
const TEXT_PROPS = /^(label|title|description|placeholder|text|message|ok)$/;
const TEXT_ARGS = { toast: 1, toastUndo: 1, confirm: 2, prompt: 2 };

/** file -> [{ line, text }] */
const found = new Map();
/** Every string of the code that could be a key, and the prefixes of keys built with a template. */
const strings = new Set();
const prefixes = new Set();
const add = (file, line, text) => {
  const v = text.replace(/\s+/g, ' ').trim();
  if (v) (found.get(file) ?? found.set(file, []).get(file)).push({ line, text: v });
};

/** Is this literal shown as text? For English, which looks like any other string. */
function shown(n) {
  const p = n.parent;
  if (!p) return false;
  if (ts.isPropertyAssignment(p) && p.initializer === n) return TEXT_PROPS.test(p.name.getText().replace(/['"]/g, ''));
  if (ts.isCallExpression(p) && ts.isIdentifier(p.expression)) return p.arguments.indexOf(n) < (TEXT_ARGS[p.expression.text] ?? 0) && p.arguments.includes(n);
  if (ts.isConditionalExpression(p) && p.condition !== n) return shown(p);
  return false;
}

/** `textual`: the whole expression is shown (interpolation, a bound title=). */
function scanTs(code, file, line0, textual = false) {
  const src = ts.createSourceFile('x.ts', code, ts.ScriptTarget.Latest, true);
  const line = (n) => line0 + src.getLineAndCharacterOfPosition(n.getStart()).line;
  const direct = (n) => {
    for (let p = n.parent; p; p = p.parent) {
      if (ts.isExpressionStatement(p)) return true;
      if (!ts.isParenthesizedExpression(p) && !(ts.isConditionalExpression(p) && p.condition !== n)) return false;
    }
    return false;
  };
  const visit = (n) => {
    if (ts.isImportDeclaration(n) || ts.isExportDeclaration(n)) return;
    if (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n)) {
      strings.add(n.text);
      const isKey = n.text in zh || `${n.text}_other` in zh;
      if (HAN.test(n.text) || (!isKey && ENGLISH.test(n.text) && (shown(n) || (textual && direct(n))))) add(file, line(n), n.text);
    } else if (ts.isTemplateExpression(n)) {
      const text = [n.head.text, ...n.templateSpans.map((s) => s.literal.text)].join('{}');
      if (/^\w+\.[\w.]*$/.test(n.head.text)) prefixes.add(n.head.text);
      if (HAN.test(text)) add(file, line(n), text);
    } else if (ts.isRegularExpressionLiteral(n) && HAN.test(n.text)) add(file, line(n), n.text);
    ts.forEachChild(n, visit);
  };
  visit(src);
}

function scanTemplate(node, file, line0) {
  const line = (n) => line0 + n.loc.start.line - 1;
  // compiler-dom node types: 2 text, 5 interpolation, 6 attribute, 7 directive
  if (node.type === 2 && (HAN.test(node.content) || ENGLISH.test(node.content))) add(file, line(node), node.content);
  if (node.type === 5) scanTs(`(${node.content.content})`, file, line(node), true);
  for (const p of node.props ?? []) {
    if (p.type === 6 && p.value) {
      strings.add(p.value.content);
      if (HAN.test(p.value.content) || (TEXT_ATTRS.test(p.name) && ENGLISH.test(p.value.content))) add(file, line(p), p.value.content);
    }
    if (p.type === 7 && p.exp) {
      const code = p.exp.content;
      // v-for and v-slot are no expressions; an @event may hold statements.
      if (p.name === 'for') scanTs(`(${code.replace(/^[\s\S]*?\s(?:in|of)\s/, '')})`, file, line(p));
      else if (p.name !== 'slot') scanTs(p.name === 'on' ? code : `(${code})`, file, line(p), p.name === 'bind' && TEXT_ATTRS.test(p.arg?.content ?? ''));
    }
  }
  for (const c of node.children ?? []) scanTemplate(c, file, line0);
}

function* walk(dir, ext) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) yield* walk(p, ext);
    else if (ext.test(e.name) && !/gallery/i.test(e.name)) yield p;
  }
}
const rel = (p) => relative(RUST, p).replaceAll('\\', '/');

const UI = join(APP, 'src');
for (const path of walk(UI, /\.(ts|vue)$/)) {
  const code = readFileSync(path, 'utf8');
  if (path.endsWith('.ts')) {
    scanTs(code, rel(path), 1);
    continue;
  }
  const { descriptor: d } = sfc.parse(code);
  for (const b of [d.script, d.scriptSetup]) if (b) scanTs(b.content, rel(path), b.loc.start.line);
  if (d.template) scanTemplate(d.template.ast, rel(path), 1);
}

// Rust: string literals outside comments and test modules.
const rustKeys = new Set();
const rustErrors = new Set();
function scanRust(code, file) {
  const n = code.length;
  let i = 0;
  let line = 1;
  let depth = 0;
  let testAt = -1; // brace depth at which a #[cfg(test)] item began
  let pendingTest = false;
  let before = ''; // code since the last statement, for tr("…") and coded(_, "…")
  const skip = (to) => {
    for (; i < to; i++) if (code[i] === '\n') line++;
  };
  while (i < n) {
    const c = code[i];
    if (code.startsWith('//', i)) {
      const e = code.indexOf('\n', i);
      skip(e < 0 ? n : e);
    } else if (code.startsWith('/*', i)) {
      const e = code.indexOf('*/', i + 2);
      skip(e < 0 ? n : e + 2);
    } else if (code.startsWith('#[cfg(test)]', i)) {
      pendingTest = true;
      skip(i + 12);
    } else if (/^b?r#*"/.test(code.slice(i, i + 8)) && !/\w/.test(code[i - 1] ?? '')) {
      const open = /^b?r(#*)"/.exec(code.slice(i, i + 8));
      const start = i + open[0].length;
      const e = code.indexOf(`"${open[1]}`, start);
      literal(code.slice(start, e < 0 ? n : e));
      skip((e < 0 ? n : e) + 1 + open[1].length);
    } else if (c === '"') {
      let e = i + 1;
      while (e < n && code[e] !== '"') e += code[e] === '\\' ? 2 : 1;
      literal(code.slice(i + 1, e));
      skip(e + 1);
    } else if (c === "'" && /^'(\\.[^']*|[^'\\])'/u.test(code.slice(i, i + 12))) {
      const m = /^'(\\.[^']*|[^'\\])'/u.exec(code.slice(i, i + 12));
      literal(m[1]);
      skip(i + m[0].length);
    } else {
      if (c === '{') {
        if (pendingTest && testAt < 0) testAt = depth;
        pendingTest = false;
        depth++;
      } else if (c === '}') {
        depth--;
        if (depth === testAt) testAt = -1;
      } else if (c === ';') {
        pendingTest = false; // a #[cfg(test)] use or static
      }
      before = c === ';' || c === '{' || c === '}' ? '' : before + c;
      skip(i + 1);
    }
  }
  function literal(text) {
    if (testAt < 0 && !pendingTest) {
      if (/\btr[fn]?\(\s*$/.test(before) || /^(rs|dur|live)\.[\w.]+$/.test(text)) rustKeys.add(text);
      if (/\b(coded|errcode::json)\((?:[^()]*,)?\s*$/.test(before)) rustErrors.add(text);
      if (HAN.test(text)) add(file, line, text);
    }
    before += '§'; // so that the second argument of coded() is not taken for the first
  }
}
const CORE = join(RUST, 'crates/tai-core/src');
const SHELL = join(APP, 'src-tauri/src');
for (const dir of [CORE, SHELL]) for (const path of walk(dir, /\.rs$/)) scanRust(readFileSync(path, 'utf8'), rel(path));

// ------------------------------------------------------------------ keys against the code

const errCodes = new Set();
for (const e of rustErrors) if (/^[a-z]+[A-Z]\w*$|^(busy|empty|damaged|failed|sandbox)$/.test(e)) errCodes.add(e);
for (const e of errCodes) if (!(`err.${e}` in zh)) bad(`error code ${e} has no text: err.${e}`);
for (const k of rustKeys) {
  if (!(k in zh) && !(`${k}_other` in zh)) bad(`Rust uses ${k}, which is not in the language files`);
  if (!/^(rs|dur|live)\./.test(k)) bad(`Rust uses ${k}: only rs.* dur.* live.* are read there`);
}
for (const b of zhBases.keys()) {
  const used = strings.has(b) || rustKeys.has(b) || [...prefixes].some((p) => b.startsWith(p)) || (b.startsWith('err.') && (errCodes.has(b.slice(4)) || strings.has(b.slice(4))));
  if (!used) bad(`unused key ${b}`);
}

const listed = [...readFileSync(join(CORE, 'i18n.rs'), 'utf8').matchAll(/^\s+code: "([\w-]+)"/gm)].map((m) => m[1]).sort();
if (listed.join() !== [...codes].sort().join()) bad(`LANGS in tai-core/src/i18n.rs has ${listed}, app/locales has ${codes}`);

// ------------------------------------------------------------------ baseline

const allow = existsSync(ALLOW) ? readJson(ALLOW) : {};
for (const [file, list] of found) {
  const ok = allow[file] ?? {};
  const left = list.filter((x) => !(x.text in ok));
  if (left.length) found.set(file, left);
  else found.delete(file);
}
for (const [file, ok] of Object.entries(allow)) for (const [text, why] of Object.entries(ok)) if (!why) bad(`i18n-allow.json: ${file}: "${text}" has no reason`);

const at = args.indexOf('--list');
if (at >= 0) {
  const want = (args[at + 1] ?? '').replaceAll('\\', '/');
  for (const [file, list] of [...found].sort(([a], [b]) => byCode(a, b))) if (file.includes(want)) for (const x of list) console.log(`${file}:${x.line}  ${x.text}`);
  process.exit(0);
}

const old = existsSync(BASELINE) ? readJson(BASELINE) : {};
if (args.includes('--write-baseline')) {
  const next = Object.fromEntries([...found].map(([f, l]) => [f, l.length]).sort(([a], [b]) => byCode(a, b)));
  const grown = existsSync(BASELINE) ? Object.keys(next).filter((f) => next[f] > (old[f] ?? 0)) : [];
  if (grown.length) {
    for (const f of grown) console.error(`${f}: ${old[f] ?? 0} -> ${next[f]}`);
    console.error('The baseline may only shrink: move the new texts to the language files.');
    process.exit(1);
  }
  writeFileSync(BASELINE, `${JSON.stringify(next, null, 2)}\n`);
} else {
  for (const [file, list] of found) {
    const max = old[file] ?? 0;
    if (list.length <= max) continue;
    bad(`${file}: ${list.length} texts in the code, ${max} allowed. See: node rust/scripts/check-i18n.mjs --list ${file}`);
    if (list.length - max <= 5 || !max) for (const x of list.slice(0, 5)) bad(`    line ${x.line}: ${x.text}`);
  }
  for (const [file, max] of Object.entries(old)) {
    const now = found.get(file)?.length ?? 0;
    if (now < max) bad(`${file}: ${now} texts left, the baseline still says ${max}. Run: node rust/scripts/check-i18n.mjs --write-baseline`);
  }
}

const left = [...found.values()].reduce((s, l) => s + l.length, 0);
if (problems.length) {
  for (const p of problems) console.error(p);
  console.error(`\n${problems.length} problem(s)`);
  process.exit(1);
}
console.log(`i18n ok: ${zhBases.size} texts in ${codes.join(', ')}; ${left} still in the code (${found.size} files)`);
