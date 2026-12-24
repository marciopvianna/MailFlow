/// <reference types="node" />
// Contraste WCAG 2.x dos tokens reais (packages/design-system/tokens.css),
// em cada paleta, nos temas claro e escuro. Texto: 4,5:1 (AA). Componentes e gráficos: 3:1
// (critério 1.4.11). Falha se alguém mudar um token e quebrar um par.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

type RGB = [number, number, number];
type Theme = 'light' | 'dark';

const css = readFileSync(
  fileURLToPath(new URL('../../../../packages/design-system/tokens.css', import.meta.url)),
  'utf8',
);

const PALETTES = ['cobalt', 'graphite', 'pine'] as const;
type Palette = (typeof PALETTES)[number];

/** Valor bruto de cada custom property, por paleta. */
const tokens = new Map<Palette, Map<string, string>>(PALETTES.map((p) => [p, new Map()]));
for (const block of css.matchAll(/^([^\n{}]*)\{([^}]*--mf-slab[^}]*)\}/gm)) {
  const palette = PALETTES.find((p) => block[1].includes(`"${p}"`));
  if (!palette) throw new Error(`bloco de cores sem paleta: ${block[1]}`);
  for (const m of block[2].matchAll(/(--mf-[\w-]+)\s*:\s*([^;]+);/g)) tokens.get(palette)!.set(m[1], m[2].trim());
}
/** Paleta em teste; trocada antes de cada grupo. */
let palette: Palette = 'cobalt';

function hex(h: string): RGB {
  const s = h.replace('#', '');
  const full = s.length === 3 ? [...s].map((c) => c + c).join('') : s;
  return [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16)) as RGB;
}

/** Resolve um valor de cor de token num tema. Suporta hex, var(), light-dark() e color-mix(in srgb, a N%, b). */
function resolve(value: string, theme: Theme): RGB {
  const v = value.trim();
  if (v.startsWith('#')) return hex(v);
  const ref = v.match(/^var\((--mf-[\w-]+)\)$/);
  if (ref) return token(ref[1], theme);
  const ld = v.match(/^light-dark\(\s*([^,]+?)\s*,\s*([^)]+?)\s*\)$/);
  if (ld) return resolve(theme === 'light' ? ld[1] : ld[2], theme);
  const mix = v.match(/^color-mix\(in srgb,\s*(.+?)\s+(\d+(?:\.\d+)?)%\s*,\s*(.+)\)$/);
  if (mix) {
    const p = Number(mix[2]) / 100;
    const a = resolve(mix[1], theme);
    const b = resolve(mix[3], theme);
    return a.map((c, i) => c * p + b[i] * (1 - p)) as RGB;
  }
  throw new Error(`cor não suportada no teste: ${v}`);
}

function token(name: string, theme: Theme): RGB {
  const v = tokens.get(palette)!.get(name);
  if (!v) throw new Error(`token ausente em ${palette}: ${name}`);
  return resolve(v, theme);
}

/** Branco com transparência sobre um fundo opaco. */
function whiteAlpha(alpha: number, bg: RGB): RGB {
  return bg.map((c) => 255 * alpha + c * (1 - alpha)) as RGB;
}

function luminance([r, g, b]: RGB): number {
  const lin = (c: number) => {
    const s = c / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

export function ratio(a: RGB, b: RGB): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

const WHITE: RGB = [255, 255, 255];
const TEXT = 4.5;
const UI = 3;

type Pair = { label: string; fg: (t: Theme) => RGB; bg: (t: Theme) => RGB; min: number };
const tk = (n: string) => (t: Theme) => token(n, t);
const fixed = (c: RGB) => () => c;

const PAIRS: Pair[] = [
  // Texto principal e secundário nas superfícies.
  ...['--mf-paper', '--mf-desk', '--mf-received', '--mf-hover', '--mf-selected'].flatMap((bg) => [
    { label: `ink / ${bg}`, fg: tk('--mf-ink'), bg: tk(bg), min: TEXT },
    { label: `ink-2 / ${bg}`, fg: tk('--mf-ink-2'), bg: tk(bg), min: TEXT },
  ]),
  // Erro.
  { label: 'danger / paper', fg: tk('--mf-danger'), bg: tk('--mf-paper'), min: TEXT },
  { label: 'danger / desk', fg: tk('--mf-danger'), bg: tk('--mf-desk'), min: TEXT },
  // Limão: texto sobre ele sempre grafite; limão como texto/selo na faixa.
  { label: 'on-accent / accent', fg: tk('--mf-on-accent'), bg: tk('--mf-accent'), min: TEXT },
  { label: 'accent / slab', fg: tk('--mf-accent'), bg: tk('--mf-slab'), min: TEXT },
  { label: 'accent-ink (gráfico) / paper', fg: tk('--mf-accent-ink'), bg: tk('--mf-paper'), min: UI },
  // Faixa cobalto e balões enviados (texto branco).
  { label: 'branco / slab', fg: fixed(WHITE), bg: tk('--mf-slab'), min: TEXT },
  { label: 'branco / sent', fg: fixed(WHITE), bg: tk('--mf-sent'), min: TEXT },
  // Textos translúcidos usados na faixa (app.css): .grp .66, .sync .72, .brand .ib .78, .nav .88.
  ...[0.66, 0.72, 0.78, 0.88].map((a) => ({
    label: `branco ${a} / slab`,
    fg: (t: Theme) => whiteAlpha(a, token('--mf-slab', t)),
    bg: tk('--mf-slab'),
    min: TEXT,
  })),
  // Componentes: anel de foco (app.css :focus-visible) e borda de campos.
  ...['--mf-paper', '--mf-desk', '--mf-received', '--mf-selected'].map((bg) => ({
    label: `foco (accent-ink) / ${bg}`,
    fg: tk('--mf-accent-ink'),
    bg: tk(bg),
    min: UI,
  })),
  {
    label: 'borda do campo de pasta (branco .5) / slab',
    fg: (t: Theme) => whiteAlpha(0.5, token('--mf-slab', t)),
    bg: tk('--mf-slab'),
    min: UI,
  },
  { label: 'foco na faixa (accent) / slab', fg: tk('--mf-accent'), bg: tk('--mf-slab'), min: UI },
  { label: 'borda de campo / paper', fg: tk('--mf-control-line'), bg: tk('--mf-paper'), min: UI },
  { label: 'borda de campo / desk', fg: tk('--mf-control-line'), bg: tk('--mf-desk'), min: UI },
];

describe('contraste dos tokens', () => {
  it('fórmula confere com valores conhecidos', () => {
    expect(ratio(WHITE, [0, 0, 0])).toBeCloseTo(21, 5);
    expect(ratio(hex('#1B1A2E'), hex('#D4EC5A'))).toBeCloseTo(12.92, 1);
    expect(ratio(WHITE, hex('#1E3A8A'))).toBeCloseTo(10.36, 1);
  });

  it('toda paleta define os mesmos tokens', () => {
    const names = (p: Palette) => [...tokens.get(p)!.keys()].filter((n) => n !== '--mf-avatar').sort();
    for (const p of PALETTES) expect(names(p), p).toEqual(names('cobalt'));
  });

  it.each(['graphite', 'pine'] as const)('%s: iniciais no quadro da pessoa', (p) => {
    palette = p;
    for (const theme of ['light', 'dark'] as const) {
      expect(ratio(token('--mf-ink', theme), token('--mf-avatar', theme))).toBeGreaterThanOrEqual(TEXT);
    }
  });

  for (const p of PALETTES) for (const theme of ['light', 'dark'] as const) {
    it.each(PAIRS)(`${p}, ${theme}: $label`, ({ fg, bg, min }) => {
      palette = p;
      const r = ratio(fg(theme), bg(theme));
      expect(r, `${r.toFixed(2)}:1 < ${min}:1`).toBeGreaterThanOrEqual(min);
    });
  }
});
