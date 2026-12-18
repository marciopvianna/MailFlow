// Grade mensal da Agenda (semana começa no domingo).

export interface MonthRef {
  year: number;
  month: number; // 0..11
}

export function monthOf(d: Date): MonthRef {
  return { year: d.getFullYear(), month: d.getMonth() };
}

export function addMonths(m: MonthRef, n: number): MonthRef {
  const d = new Date(m.year, m.month + n, 1);
  return monthOf(d);
}

/** Células da grade: `null` para os dias vazios antes do dia 1. */
export function monthCells(m: MonthRef): (number | null)[] {
  const lead = new Date(m.year, m.month, 1).getDay();
  const days = new Date(m.year, m.month + 1, 0).getDate();
  return [...Array<null>(lead).fill(null), ...Array.from({ length: days }, (_, i) => i + 1)];
}

/** Intervalo [início, fim) do mês em segundos Unix, no fuso local. */
export function monthRange(m: MonthRef): [number, number] {
  const from = new Date(m.year, m.month, 1).getTime() / 1000;
  const to = new Date(m.year, m.month + 1, 1).getTime() / 1000;
  return [from, to];
}

/** Dia do mês (1..31) de um timestamp, ou null se fora do mês. */
export function dayInMonth(ts: number, m: MonthRef): number | null {
  const d = new Date(ts * 1000);
  return d.getFullYear() === m.year && d.getMonth() === m.month ? d.getDate() : null;
}
