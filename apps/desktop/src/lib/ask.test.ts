import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';
import { linkHost, shortUrl } from './maillink';

it('nenhuma tela usa o confirm do navegador, que o Tauri troca por um sempre "sim"', () => {
  const bad = readdirSync('src', { recursive: true, encoding: 'utf8' })
    .filter((f) => /\.(svelte|ts)$/.test(f) && !/ask(\.test)?\.ts$/.test(f))
    .filter((f) => /(?<![\w.])(confirm|alert|prompt)\(/.test(readFileSync(join('src', f), 'utf8')));
  expect(bad).toEqual([]);
});

it('a pergunta mostra o site de verdade', () => {
  expect(linkHost('https://banco.example@mau.example/entrar')).toBe('mau.example');
  expect(linkHost('https://bаnco.example/')).toMatch(/^xn--/); // "а" cirílico
  expect(shortUrl('https://x.example/' + 'a'.repeat(300))).toHaveLength(161);
});
