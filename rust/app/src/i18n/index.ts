// UI language. Texts live in app/locales/<code>.json (the core reads the same files, see tai-core/src/i18n.rs).
//   t("key", { name })   one text        tn("base", n)   the plural form for n        th("key", p)   HTML for v-html
// All three read `lang`, so templates and computed values follow a change of language; module constants do not.
import { shallowRef, type ShallowRef } from "vue";
import zh from "../../locales/zh-CN.json";
import { logError } from "../lib/errlog";
import { fill, html, plural, pseudo, type Params, type Table } from "./core";

type AnyKey = keyof typeof zh & string;
export type PluralKey = AnyKey extends infer K ? (K extends `${infer B}_other` ? B : never) : never;
export type Key = Exclude<AnyKey, `${string}_other`>;
export type { Params };

/** Chinese is bundled: the first screen does not wait for a file. */
const ZH: Table = zh;
const zhRules = new Intl.PluralRules("zh-CN");
const files = import.meta.glob<Table>(["../../locales/*.json", "!../../locales/zh-CN.json"], { import: "default" });

export const lang: ShallowRef<string> = shallowRef("zh-CN");
/** The languages to choose from, as the shell lists them. */
export const langs: ShallowRef<{ code: string; name: string }[]> = shallowRef([]);

let table = ZH;
let rules = zhRules;

/** `lang` for Intl and the page: `qps` is a dressed-up English. */
const locale = (code: string) => (code === "qps" ? "en" : code);
export const intlLocale = () => locale(lang.value);

async function load(code: string): Promise<Table> {
  if (code === "zh-CN") return ZH;
  const file = (c: string) => {
    const f = files[`../../locales/${c}.json`];
    if (!f) throw new Error(`no language file for ${c}`);
    return f();
  };
  const en = await file("en");
  if (code === "en") return en;
  if (code === "qps") return Object.fromEntries(Object.entries(en).map(([k, v]) => [k, pseudo(v)]));
  // What a third language has not translated yet shows in English.
  return { ...en, ...(await file(code)) };
}

let calls = 0;
/** Switch the language; the last call wins. On an error the old one stays. */
export async function setLang(code: string): Promise<void> {
  const mine = ++calls;
  try {
    const next = await load(code);
    if (mine !== calls) return;
    table = next;
    rules = new Intl.PluralRules(locale(code));
    lang.value = code;
    document.documentElement.lang = locale(code);
  } catch (e) {
    logError("language", e);
  }
}

/** The template of a key, for <T>. */
export function template(k: string): string {
  void lang.value;
  return table[k] ?? ZH[k] ?? k;
}

export function t(k: Key, p?: Params): string {
  return fill(template(k), p);
}

export function tn(k: PluralKey, n: number, p?: Params): string {
  void lang.value;
  return `${k}_other` in table ? plural(table, rules, k, n, p) : plural(ZH, zhRules, k, n, p);
}

export function th(k: Key, p?: Params): string {
  return html(template(k), p);
}
