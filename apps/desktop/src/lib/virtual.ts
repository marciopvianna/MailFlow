// Virtualização de listas com alturas variáveis (timeline) e fixas (lista).
// Mantém alturas estimadas até que cada item seja medido.

export interface Range {
  start: number; // primeiro índice renderizado
  end: number; // exclusivo
}

export class VarList {
  private heights: number[] = [];
  private offs: number[] | null = null;

  constructor(private readonly estimate: number) {}

  get count(): number {
    return this.heights.length;
  }

  reset(n: number): void {
    this.heights = new Array<number>(n).fill(this.estimate);
    this.offs = null;
  }

  /** Itens novos no início (histórico mais antigo). Devolve a altura acrescentada. */
  prepend(n: number): number {
    this.heights = new Array<number>(n).fill(this.estimate).concat(this.heights);
    this.offs = null;
    return n * this.estimate;
  }

  append(n: number): void {
    this.heights = this.heights.concat(new Array<number>(n).fill(this.estimate));
    this.offs = null;
  }

  /** Registra a altura medida; devolve a variação (nova - anterior). */
  set(i: number, h: number): number {
    if (i < 0 || i >= this.heights.length) return 0;
    const d = h - this.heights[i];
    if (d !== 0) {
      this.heights[i] = h;
      this.offs = null;
    }
    return d;
  }

  /** Somas de prefixo: offsets[i] = topo do item i; offsets[count] = total. */
  offsets(): number[] {
    if (!this.offs) {
      const o = new Array<number>(this.heights.length + 1);
      o[0] = 0;
      for (let i = 0; i < this.heights.length; i++) o[i + 1] = o[i] + this.heights[i];
      this.offs = o;
    }
    return this.offs;
  }

  offsetOf(i: number): number {
    return this.offsets()[Math.max(0, Math.min(i, this.heights.length))];
  }

  total(): number {
    return this.offsetOf(this.heights.length);
  }

  /** Índices visíveis em [top - overscan, top + viewport + overscan]. */
  range(top: number, viewport: number, overscan: number): Range {
    const o = this.offsets();
    const n = this.heights.length;
    if (n === 0) return { start: 0, end: 0 };
    const lo = Math.max(0, top - overscan);
    const hi = top + viewport + overscan;
    // Visíveis: itens cujo topo < hi e cuja base > lo.
    return { start: Math.max(0, upperBound(o, lo) - 1), end: Math.min(n, lowerBound(o, hi)) };
  }
}

/** Primeiro índice com o[i] >= x (o crescente). */
function lowerBound(o: number[], x: number): number {
  let a = 0;
  let b = o.length;
  while (a < b) {
    const m = (a + b) >> 1;
    if (o[m] < x) a = m + 1;
    else b = m;
  }
  return a;
}

/** Primeiro índice com o[i] > x (o crescente). */
function upperBound(o: number[], x: number): number {
  let a = 0;
  let b = o.length;
  while (a < b) {
    const m = (a + b) >> 1;
    if (o[m] <= x) a = m + 1;
    else b = m;
  }
  return a;
}

/** Faixa visível para linhas de altura fixa. */
export function fixedRange(top: number, viewport: number, rowH: number, count: number, overscanRows = 6): Range {
  const start = Math.max(0, Math.floor(top / rowH) - overscanRows);
  const end = Math.min(count, Math.ceil((top + viewport) / rowH) + overscanRows);
  return { start, end: Math.max(start, end) };
}
