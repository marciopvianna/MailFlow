// Confere a documentação nos dois idiomas: cada arquivo tem o par, os links
// relativos existem e a estrutura (títulos, tabelas, código, listas) é a mesma.
//   node scripts/docs-idiomas.mjs
import fs from 'node:fs';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '..');
const read = (f) => fs.readFileSync(path.join(root, f), 'utf8');
const list = (dir) =>
  fs.readdirSync(path.join(root, dir), { recursive: true }).map((f) => `${dir}/${f.replaceAll('\\', '/')}`).filter((f) => f.endsWith('.md'));

// Só aponta para o endereço novo; links de versões já publicadas passam por ele.
const ALONE = new Set(['docs/TESTES_PENDENTES.md']);
const ptOf = (f) => (f.startsWith('docs/') ? f.replace('docs/', 'docs/pt-BR/') : f.replace('.md', '.pt-BR.md'));

const en = ['README.md', 'CHANGELOG.md', 'CLAUDE.md', ...list('docs').filter((f) => !f.startsWith('docs/pt-BR/') && !ALONE.has(f))];
const pt = ['README.pt-BR.md', 'CHANGELOG.pt-BR.md', 'CLAUDE.pt-BR.md', ...list('docs/pt-BR')];
const problems = [];

for (const f of pt) if (!en.some((e) => ptOf(e) === f)) problems.push(`${f}: falta o arquivo em inglês`);

const shape = (text) => {
  const out = { titulos: '', tabelas: 0, codigo: 0, itens: 0 };
  let code = false;
  for (const line of text.split('\n')) {
    if (line.startsWith('```')) { code = !code; out.codigo++; }
    else if (code) continue;
    else if (/^#+ /.test(line)) out.titulos += line.indexOf(' ');
    else if (line.startsWith('|')) out.tabelas++;
    else if (/^\s*(-|\d+\.) /.test(line)) out.itens++;
  }
  return out;
};
for (const f of en) {
  if (!fs.existsSync(path.join(root, ptOf(f)))) { problems.push(`${f}: falta ${ptOf(f)}`); continue; }
  const [a, b] = [shape(read(f)), shape(read(ptOf(f)))];
  for (const k of Object.keys(a)) if (a[k] !== b[k]) problems.push(`${f}: ${k} diferem (${a[k]} em inglês, ${b[k]} em português)`);
}

for (const f of [...en, ...pt, ...ALONE]) {
  for (const m of read(f).matchAll(/\]\(([^)\s]+)\)|(?:href|src)="([^"]+)"/g)) {
    const url = m[1] ?? m[2];
    if (/^(https?:|mailto:|#)/.test(url)) continue;
    if (!fs.existsSync(path.resolve(root, path.dirname(f), decodeURI(url.split('#')[0])))) problems.push(`${f}: link quebrado ${url}`);
  }
}

for (const p of problems) console.error(p);
console.log(`${en.length} documentos em cada idioma, ${problems.length} problemas`);
process.exit(problems.length ? 1 : 0);
