// Agenda: grade mensal (semana começa no domingo) e o que mostrar de cada convite.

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
  if (i.all_day) return sameDay ? `${dayName(start)}, dia inteiro` : `${dayName(start)} até ${dayName(last)}`;
  if (i.ends_at <= i.starts_at) return `${dayName(start)}, ${timeHM(i.starts_at)}`;
  return sameDay
    ? `${dayName(start)}, ${timeHM(i.starts_at)} às ${timeHM(i.ends_at)}`
    : `${dayName(start)}, ${timeHM(i.starts_at)} até ${dayName(last)}, ${timeHM(i.ends_at)}`;
}

/** Respostas dos outros convidados numa linha; vazio se ninguém respondeu. */
export function attendeeSummary(list: Attendee[]): string {
  const n = (r: Attendee['response']) => list.filter((a) => a.response === r).length;
  const [yes, maybe, no, none] = [n('accepted'), n('tentative'), n('declined'), n(null)];
  if (none === list.length) return '';
  const parts: string[] = [];
  if (yes) parts.push(yes === 1 ? '1 aceitou' : `${yes} aceitaram`);
  if (maybe) parts.push(`${maybe} talvez`);
  if (no) parts.push(no === 1 ? '1 recusou' : `${no} recusaram`);
  if (none) parts.push(`${none} sem resposta`);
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
