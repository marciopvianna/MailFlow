// Confere a acessibilidade da interface real com o axe-core, no Windows.
// Abre o executável de teste com dados sintéticos num perfil temporário e
// percorre as telas, nos temas e cores. Também confere o foco pelo teclado.
//
//   pnpm --filter mailflow-desktop tauri build --debug --no-bundle
//   npm pack axe-core@4   (fora do repositório; extraia o axe.min.js)
//   node scripts/acessibilidade.mjs target/debug/mailflow-desktop.exe <axe.min.js> [pt,en,es]
//
// Os cliques usam o texto em português, traduzido pelo mesmo dicionário do app.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { en } from '../apps/desktop/src/lib/i18n/en.ts';
import { es } from '../apps/desktop/src/lib/i18n/es.ts';

const [exe, axeFile, languages = 'pt,en,es'] = process.argv.slice(2);
let lang = 'pt';
const t = (key) => (lang === 'pt' ? key : (lang === 'en' ? en : es)[key] ?? key);
const PORT = Number(process.env.PORT ?? 9335);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mailflow-a11y-'));
const app = spawn(path.resolve(exe), [], {
  env: { ...process.env, MAILFLOW_DATA_DIR: dir, MAILFLOW_SEED_MESSAGES: '800', MAILFLOW_SEED_ACCOUNTS: '2', WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
  stdio: 'ignore',
});

let ws, id = 0;
const waiting = new Map();
const send = (method, params = {}) => new Promise((ok, no) => { waiting.set(++id, [ok, no]); ws.send(JSON.stringify({ id, method, params })); });
const js = async (code) => {
  const r = await send('Runtime.evaluate', { expression: `(async()=>{${code}})()`, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description ?? 'erro na página');
  return r.result.value;
};
const click = async (key) => {
  const text = t(key);
  await js(`const e=[...document.querySelectorAll('button')].find(x=>(x.innerText+' '+(x.ariaLabel??'')).includes(${JSON.stringify(text)})&&x.offsetParent&&!x.disabled);if(!e)throw Error('sem '+${JSON.stringify(text)});e.click()`);
  await sleep(450);
};

let failures = 0;
const seen = new Set();
async function axe(screen) {
  // O corpo do e-mail original fica num iframe isolado, fora do alcance daqui.
  const found = await js(`const r=await axe.run(document,{resultTypes:['violations'],runOnly:['wcag2a','wcag2aa','wcag21a','wcag21aa','wcag22aa','best-practice']});return r.violations.map(v=>({id:v.id,impact:v.impact,help:v.help,n:v.nodes.length,where:v.nodes.slice(0,3).map(n=>n.target.join(' ')+' | '+(n.any[0]?.message??n.failureSummary??'').slice(0,160))}))`);
  console.log(`${found.length ? 'FALHA' : 'ok   '} ${lang}: ${screen}`);
  for (const f of found) {
    failures++;
    if (seen.has(f.id + f.where[0])) continue;
    seen.add(f.id + f.where[0]);
    console.log(`      [${f.impact}] ${f.id} (${f.n}): ${f.help}`);
    for (const w of f.where) console.log(`        ${w}`);
  }
}

/**
 * Anda com Tab e confere se cada parada aparece e tem marca de foco. Áreas de
 * texto mostram o cursor, e o divisor da lista muda de cor por um ::after.
 */
async function keyboard(screen, steps) {
  await js(`document.activeElement?.blur();window.__stops=[]`);
  for (let i = 0; i < steps; i++) {
    for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
    await sleep(25);
    await js(`const e=document.activeElement;if(!e||e===document.body)return;const s=getComputedStyle(e),b=e.getBoundingClientRect();const p=e.parentElement?getComputedStyle(e.parentElement):s;__stops.push({w:(e.ariaLabel||e.innerText||e.placeholder||e.id||e.tagName).trim().slice(0,40),visible:b.width>0&&b.height>0&&b.bottom>0&&b.top<innerHeight,mark:(s.outlineStyle!=='none'&&parseFloat(s.outlineWidth)>0)||s.boxShadow!=='none'||p.outlineStyle!=='none'||p.boxShadow!=='none'||e.matches('textarea,[role=separator]')})`);
  }
  const stops = await js('return __stops');
  const bad = stops.filter((s) => !s.visible || !s.mark);
  failures += bad.length;
  console.log(`${bad.length ? 'FALHA' : 'ok   '} ${lang}: teclado, ${screen}: ${new Set(stops.map((s) => s.w)).size} paradas`);
  for (const b of bad.slice(0, 6)) console.log('     ', JSON.stringify(b));
}

try {
  let target;
  for (let i = 0; i < 60 && !target; i++) {
    await sleep(400);
    try { target = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((x) => x.type === 'page'); } catch { /* ainda abrindo */ }
  }
  ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    const w = waiting.get(m.id);
    if (!w) return;
    waiting.delete(m.id);
    if (m.error) w[1](Error(m.error.message)); else w[0](m.result);
  };
  for (let i = 0; i < 40 && !(await js(`return !!document.querySelector('.list .cv')`)); i++) await sleep(300);
  await send('Runtime.evaluate', { expression: fs.readFileSync(axeFile, 'utf8') });

  for (const l of languages.split(',')) {
    // Em português na primeira volta; depois, pelo botão que já se conhece.
    lang = await js(`return document.documentElement.lang.slice(0, 2)`);
    await click('Configurações'); await click('Aparência');
    await js(`const e=document.querySelector('[aria-labelledby=l-lang]');e.value=${JSON.stringify(l)};e.dispatchEvent(new Event('change',{bubbles:true}))`);
    await sleep(500);
    lang = l;
    const now = await js(`return document.documentElement.lang.slice(0, 2)`);
    if (now !== l) throw Error(`idioma ${now}, esperado ${l}`);
    await click('Conversas');
    await axe('Conversas, lista');
    await js(`document.querySelector('.list .cv').click()`); await sleep(700);
    await axe('Conversa aberta');
    await keyboard('Conversa aberta', 45);
    // O botão fica desligado sem conta; aqui só interessa a tela.
    await js(`document.querySelector('.slab .new').disabled=false`);
    await click('Nova conversa'); await axe('Mensagem nova'); await keyboard('Mensagem nova', 25);
    await click('Contatos'); await axe('Contatos');
    await click('Agenda'); await axe('Agenda'); await click('Mês'); await axe('Agenda, mês'); await click('Lista');
    await click('Configurações');
    for (const s of ['Contas', 'Aparência', 'Armazenamento', 'Backup', 'Dispositivos', 'Importar e exportar', 'Privacidade', 'Sobre']) { await click(s); await axe(`Configurações, ${s}`); }
    await keyboard('Configurações', 25);
    // As cores não mudam com o idioma: basta uma passada completa.
    if (lang !== languages.split(',')[0]) continue;
    for (const cores of ['Cobalto e limão', 'Grafite e gelo', 'Pinho e latão']) for (const tema of ['Claro', 'Escuro']) {
      await click('Aparência'); await click(cores); await click(tema); await axe(`${cores} ${tema.toLowerCase()}, Aparência`);
      await click('Conversas'); await js(`document.querySelector('.list .cv')?.click()`); await sleep(500); await axe(`${cores} ${tema.toLowerCase()}, conversa`);
      await click('Agenda'); await axe(`${cores} ${tema.toLowerCase()}, Agenda`);
      await click('Configurações');
    }
  }
} catch (e) {
  failures++;
  console.log('ERRO', e.message);
} finally {
  app.kill();
  await sleep(800);
  fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
}
console.log(failures ? `${failures} problema(s)` : 'Nenhum problema encontrado');
process.exit(failures ? 1 : 0);
