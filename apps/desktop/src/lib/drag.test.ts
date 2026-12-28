import { expect, test } from 'vitest';
import { leftRow, swipeEnough } from './drag.svelte';

test('só vale depois de um terço da linha, no máximo 120 px', () => {
  expect(swipeEnough(-99, 300)).toBe(false);
  expect(swipeEnough(-100, 300)).toBe(true);
  expect(swipeEnough(119, 900)).toBe(false);
  expect(swipeEnough(120, 900)).toBe(true);
});

test('o mouse fora da linha arrasta para uma pasta, não exclui', () => {
  const row = { left: 220, right: 560, top: 100, bottom: 168 };
  expect(leftRow(230, 130, row)).toBe(false);
  expect(leftRow(230, 175, row)).toBe(false);
  expect(leftRow(219, 130, row)).toBe(true);
  expect(leftRow(300, 200, row)).toBe(true);
});
