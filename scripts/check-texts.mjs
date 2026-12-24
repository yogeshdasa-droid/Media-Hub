// Los textos de la interfaz tienen que estar en los dos idiomas y con los mismos huecos ({{count}}, {{title}}…).
import { readFileSync } from "node:fs";

const read = (lang) => JSON.parse(readFileSync(new URL(`../src/i18n/locales/${lang}.json`, import.meta.url), "utf8"));
const flat = (node, path = "") =>
  Object.entries(node).flatMap(([k, v]) => (typeof v === "string" ? [[path + k, v]] : flat(v, `${path}${k}.`)));
const holes = (text) => [...new Set(text.match(/\{\{\s*\w+/g) ?? [])].map((h) => h.replace(/\W/g, "")).sort().join(", ");

const [en, es] = ["en", "es"].map((lang) => new Map(flat(read(lang))));
const problems = [];
for (const [key, text] of en) {
  if (!es.has(key)) problems.push(`falta en es.json: ${key}`);
  else if (holes(text) !== holes(es.get(key))) problems.push(`huecos distintos en ${key}: «${holes(text)}» y «${holes(es.get(key))}»`);
}
for (const key of es.keys()) if (!en.has(key)) problems.push(`falta en en.json: ${key}`);

for (const p of problems) console.error(p);
if (problems.length) process.exit(1);
console.log(`Textos: ${en.size} en los dos idiomas`);
