// Agenda: grade mensal (semana começa no domingo) e o que mostrar de cada convite.

import { count, known, lang, locale, t, type Key } from './i18n.svelte';
import type { Attendee, Invite } from './api';
import { dayName, timeHM } from './format';

/** Ainda dá para responder: em aberto, não cancelado e não terminado. */
export function canRespond(i: Invite, now: number): boolean {
  return (i.reply_to !== null || i.synthetic) && i.is_current && !i.cancelled && i.ends_at > now;
}

/** Espera a primeira resposta do usuário (limão na Agenda e no aviso da faixa). */
export function isPending(i: Invite, now: number): boolean {
  return i.my_response === null && canRespond(i, now);
}

/** Quando é, por extenso. Dia inteiro termina no começo do dia seguinte. */
export function inviteWhen(i: Invite): string {
  const start = new Date(i.starts_at * 1000);
  const last = new Date((i.all_day ? Math.max(i.ends_at - 1, i.starts_at) : i.ends_at) * 1000);
  const sameDay = start.toDateString() === last.toDateString();
  if (i.all_day) return sameDay ? t('{day}, dia inteiro', { day: dayName(start) }) : t('{from} até {to}', { from: dayName(start), to: dayName(last) });
  if (i.ends_at <= i.starts_at) return `${dayName(start)}, ${timeHM(i.starts_at)}`;
  return sameDay
    ? t('{day}, {from} às {to}', { day: dayName(start), from: timeHM(i.starts_at), to: timeHM(i.ends_at) })
    : t('{from} até {to}', { from: `${dayName(start)}, ${timeHM(i.starts_at)}`, to: `${dayName(last)}, ${timeHM(i.ends_at)}` });
}

/** Repetição que o backend descreve em português ("Toda semana, seg, sex, até 31/01/2027"). */
export function recurrenceText(s: string): string {
  if (lang() === 'pt') return s;
  const DAYS = ['seg', 'ter', 'qua', 'qui', 'sex', 'sáb', 'dom'];
  // 1/1/2024 foi uma segunda.
  const day = (i: number) => new Date(2024, 0, 1 + i).toLocaleDateString(locale(), { weekday: 'short' });
  const EVERY: Record<string, Key> = { dias: 'A cada {n} dias', semanas: 'A cada {n} semanas', meses: 'A cada {n} meses', anos: 'A cada {n} anos' };
  return s
    .split(', ')
    .map((p) => {
      const every = /^A cada (\d+) (dias|semanas|meses|anos)$/.exec(p);
      if (every) return t(EVERY[every[2]], { n: every[1] });
      const times = /^(\d+) vezes$/.exec(p);
      if (times) return count(Number(times[1]), '1 vez', '{n} vezes');
      const until = /^até (\d\d)\/(\d\d)\/(\d{4})$/.exec(p);
      if (until) return t('até {date}', { date: new Date(Number(until[3]), Number(until[2]) - 1, Number(until[1])).toLocaleDateString(locale()) });
      if (p === 'de seg a sex') return `${day(0)}–${day(4)}`;
      return DAYS.includes(p) ? day(DAYS.indexOf(p)) : known(p);
    })
    .join(', ');
}

/** Respostas dos outros convidados numa linha; vazio se ninguém respondeu. */
export function attendeeSummary(list: Attendee[]): string {
  const n = (r: Attendee['response']) => list.filter((a) => a.response === r).length;
  const [yes, maybe, no, none] = [n('accepted'), n('tentative'), n('declined'), n(null)];
  if (none === list.length) return '';
  const parts: string[] = [];
  if (yes) parts.push(count(yes, '1 aceitou', '{n} aceitaram'));
  if (maybe) parts.push(t('{n} talvez', { n: maybe }));
  if (no) parts.push(count(no, '1 recusou', '{n} recusaram'));
  if (none) parts.push(t('{n} sem resposta', { n: none }));
  return parts.join(', ');
}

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
