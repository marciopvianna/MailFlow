import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { en } from './i18n/en';
import { es } from './i18n/es';
import { count, known, lang, marker, setLanguage, systemLang, t } from './i18n.svelte';
import { agendaDay, dayName, fileSize, listTime, timeHM } from './format';
import { recurrenceText } from './calendar';

const ROOT = join(__dirname, '../../../..');
const files = (dir: string, ext: RegExp): string[] =>
  readdirSync(join(ROOT, dir), { recursive: true, encoding: 'utf8' })
    .filter((f) => ext.test(f))
    .map((f) => join(ROOT, dir, f));
const vars = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort();

afterEach(() => setLanguage('pt'));

describe('traduções', () => {
  it('têm as mesmas chaves e variáveis nos três idiomas', () => {
    expect(Object.keys(es)).toEqual(Object.keys(en));
    for (const [k, v] of Object.entries(en)) {
      expect(vars(v), k).toEqual(vars(k));
      expect(vars(es[k as keyof typeof en]), k).toEqual(vars(k));
      expect(v.trim() && es[k as keyof typeof en].trim(), k).toBeTruthy();
    }
  });

  it('cobrem as mensagens de erro do backend', () => {
    const missing = new Set<string>();
    const need = (s: string) => Object.hasOwn(en, s) || missing.add(s);
    // Sem comentários, sem testes e sem os textos que já nascem traduzidos.
    const code = (f: string) =>
      readFileSync(f, 'utf8')
        .replace(/#\[cfg\(test\)\]\s*mod tests[\s\S]*$/, '')
        .replace(/^\s*\/\/.*$/gm, '')
        .replace(/\btr\(\s*"[\s\S]*?\)/g, '')
        .replace(/(eprintln!|fatal|expect|\.context)\(\s*(&format!\()?"[^"]*"/g, '');
    for (const f of files('apps/desktop/src-tauri/src', /\.rs$/))
      for (const m of code(f).matchAll(/"((?:[^"\\{}<]|\\\n\s*)+\.)"/g)) if (/^\p{Lu}.* /u.test(m[1])) need(m[1].replace(/\\\n\s*/g, ''));
    for (const c of ['core', 'mail', 'engine', 'vault'])
      for (const f of files(`crates/mailflow-${c}/src`, /\.rs$/)) for (const m of code(f).matchAll(/#\[error\("([^"{]+)"\)\]/g)) need(m[1]);
    for (const c of ['core', 'mail', 'engine', 'storage'])
      for (const f of files(`crates/mailflow-${c}/src`, /\.rs$/).filter((f) => !/synthetic|profile|[\\/]bin[\\/]/.test(f)))
        for (const m of code(f).matchAll(/(?:InvalidInput|bad)\(\s*"([^"{]+)"/g)) need(m[1]);
    expect([...missing]).toEqual([]);
  });

  it('não deixam texto que ninguém usa', () => {
    const src = [...files('apps/desktop/src', /(?<!\.test)\.(svelte|ts)$/).filter((f) => !/i18n[\\/](en|es)\.ts$/.test(f)), ...files('apps/desktop/src-tauri/src', /\.rs$/), ...files('crates', /\.rs$/)]
      .map((f) => readFileSync(f, 'utf8').replace(/\\\n\s*/g, ''))
      .join('\n');
    const quoted = (k: string) => k.replaceAll('\\', '\\\\').replaceAll('\n', '\\n');
    const unused = Object.keys(en).filter((k) => !src.includes(`'${quoted(k).replaceAll("'", "\\'")}'`) && !src.includes(`"${quoted(k)}"`));
    expect(unused).toEqual([]);
  });
});

describe('idioma em uso', () => {
  it('segue o sistema e cai no inglês quando não há tradução', () => {
    expect(systemLang(['pt-PT', 'en-US'])).toBe('pt');
    expect(systemLang(['es-AR'])).toBe('es');
    expect(systemLang(['de-DE', 'en-GB'])).toBe('en');
    expect(systemLang(['ja-JP'])).toBe('en');
  });

  it('troca os textos sem reiniciar', async () => {
    expect(t('Salvar')).toBe('Salvar');
    await setLanguage('en');
    expect(lang()).toBe('en');
    expect(t('Salvar')).toBe('Save');
    expect(count(1, '1 mensagem', '{n} mensagens')).toBe('1 message');
    expect(count(1234, '1 mensagem', '{n} mensagens')).toBe('1,234 messages');
    await setLanguage('es');
    expect(t('Movida para {name}.', { name: 'Obra $1' })).toBe('Movida a Obra $1.');
  });

  it('traduz o que vem do backend e mostra o que não conhece', async () => {
    await setLanguage('en');
    expect(known('Banco indisponível.')).toBe('Database unavailable.');
    expect(known('entrada inválida: nome da pasta vazio')).toBe('Invalid input: empty folder name');
    expect(known('mensagem nunca vista')).toBe('mensagem nunca vista');
    expect(known('constructor')).toBe('constructor');
    // Um assunto igual a um texto da tela continua como veio.
    expect(marker('Com anexos')).toBe('Com anexos');
    expect(marker('(sem assunto)')).toBe('(no subject)');
  });

  it('escreve datas e tamanhos no formato do idioma', async () => {
    const now = new Date(2026, 11, 18, 15, 0);
    const at = (d: Date) => d.getTime() / 1000;
    const friday = new Date(2026, 11, 18, 9, 5);
    await setLanguage('en');
    expect(dayName(friday, now)).toBe('Friday, December 18');
    expect(agendaDay(friday, now)).toBe('Today, Friday, December 18');
    expect(timeHM(at(friday)).replace(/\s/g, ' ')).toBe('9:05 AM');
    expect(listTime(at(new Date(2026, 11, 14, 9, 0)), now)).toBe('Mon');
    expect(fileSize(2.4 * 1024 ** 2)).toBe('2.4 MB');
    expect(recurrenceText('Toda semana, de seg a sex, até 31/01/2027')).toBe('Every week, Mon–Fri, until 1/31/2027');
    await setLanguage('es');
    expect(dayName(friday, now)).toBe('Viernes, 18 de diciembre');
    expect(agendaDay(friday, now)).toBe('Hoy, viernes, 18 de diciembre');
    expect(recurrenceText('A cada 2 semanas, seg, sex, 5 vezes')).toBe('Cada 2 semanas, lun, vie, 5 veces');
  });
});
