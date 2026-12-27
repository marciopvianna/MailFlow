import { lang, locale, lower, t } from './i18n.svelte';

// Datas e tamanhos. Timestamps em segundos Unix. O português tem formas
// próprias ("Sexta, 18 de dezembro"); os outros idiomas vêm do Intl.

const WEEKDAYS = ['Domingo', 'Segunda', 'Terça', 'Quarta', 'Quinta', 'Sexta', 'Sábado'];
const WEEKDAYS_SHORT = ['Dom', 'Seg', 'Ter', 'Qua', 'Qui', 'Sex', 'Sáb'];
const MONTHS = [
  'janeiro', 'fevereiro', 'março', 'abril', 'maio', 'junho',
  'julho', 'agosto', 'setembro', 'outubro', 'novembro', 'dezembro',
];

const upper = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
/** `Intl` é caro de criar e a lista pede muitos: guarda os já criados. */
const formats = new Map<string, Intl.DateTimeFormat>();
function intl(d: Date, options: Intl.DateTimeFormatOptions): string {
  const key = locale() + JSON.stringify(options);
  let f = formats.get(key);
  if (!f) formats.set(key, (f = new Intl.DateTimeFormat(locale(), options)));
  return f.format(d);
}

/** "dezembro", dentro de uma frase. */
export function monthName(month: number): string {
  return lang() === 'pt' ? MONTHS[month] : intl(new Date(2024, month, 1), { month: 'long' });
}
/** Título do mês na agenda: "Dezembro de 2026". */
export function monthTitle(year: number, month: number): string {
  return lang() === 'pt' ? `${upper(MONTHS[month])} de ${year}` : upper(intl(new Date(year, month, 1), { month: 'long', year: 'numeric' }));
}
/** Iniciais dos dias da semana, a partir do domingo. */
export function weekdayInitials(): string[] {
  if (lang() === 'pt') return WEEKDAYS.map((w) => w[0]);
  // 7/1/2024 foi um domingo.
  return WEEKDAYS.map((_, i) => intl(new Date(2024, 0, 7 + i), { weekday: 'narrow' }).toUpperCase());
}

const pad = (n: number) => String(n).padStart(2, '0');

export function startOfDay(d: Date): Date {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate());
}

/** Diferença em dias de calendário locais (b - a). */
export function dayDiff(a: Date, b: Date): number {
  return Math.round((startOfDay(b).getTime() - startOfDay(a).getTime()) / 86_400_000);
}

export function timeHM(ts: number): string {
  const d = new Date(ts * 1000);
  if (lang() !== 'pt') return intl(d, { hour: 'numeric', minute: '2-digit' });
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** Rótulo curto da lista: hora hoje, "Ontem", dia da semana na semana, data depois. */
export function listTime(ts: number, now: Date = new Date()): string {
  const d = new Date(ts * 1000);
  const diff = dayDiff(d, now);
  if (diff <= 0) return timeHM(ts);
  if (diff === 1) return t('Ontem');
  const sameYear = d.getFullYear() === now.getFullYear();
  if (lang() !== 'pt') {
    if (diff < 7) return upper(intl(d, { weekday: 'short' }));
    return intl(d, { day: 'numeric', month: 'numeric', ...(sameYear ? {} : { year: '2-digit' }) });
  }
  if (diff < 7) return WEEKDAYS_SHORT[d.getDay()];
  const base = `${pad(d.getDate())}/${pad(d.getMonth() + 1)}`;
  return sameYear ? base : `${base}/${String(d.getFullYear()).slice(2)}`;
}

/** Nome do dia por extenso, ex.: "Sexta, 18 de dezembro". */
export function dayName(d: Date, now: Date = new Date()): string {
  const sameYear = d.getFullYear() === now.getFullYear();
  if (lang() !== 'pt') return upper(intl(d, { weekday: 'long', day: 'numeric', month: 'long', ...(sameYear ? {} : { year: 'numeric' }) }));
  const base = `${WEEKDAYS[d.getDay()]}, ${d.getDate()} de ${MONTHS[d.getMonth()]}`;
  return sameYear ? base : `${base} de ${d.getFullYear()}`;
}

/** Separador de dia na conversa: "Hoje", "Ontem" ou o nome do dia. */
export function dayLabel(ts: number, now: Date = new Date()): string {
  const d = new Date(ts * 1000);
  const diff = dayDiff(d, now);
  if (diff === 0) return t('Hoje');
  if (diff === 1) return t('Ontem');
  return dayName(d, now);
}

/** Cabeçalho de dia na agenda: "Hoje, sexta, 18 de dezembro". */
export function agendaDay(d: Date, now: Date = new Date()): string {
  const name = dayName(d, now);
  const diff = dayDiff(now, d);
  if (diff !== 0 && diff !== 1) return name;
  // Em inglês o dia da semana leva maiúscula também no meio da frase.
  return `${diff === 0 ? t('Hoje') : t('Amanhã')}, ${lang() === 'en' ? name : lower(name)}`;
}

/** Data curta dentro de uma frase: "14 de dezembro" (com o ano, se for outro). */
export function shortDate(ts: number, now: Date = new Date()): string {
  const d = new Date(ts * 1000);
  const sameYear = d.getFullYear() === now.getFullYear();
  if (lang() !== 'pt') return intl(d, { day: 'numeric', month: 'long', ...(sameYear ? {} : { year: 'numeric' }) });
  const base = `${d.getDate()} de ${MONTHS[d.getMonth()]}`;
  return sameYear ? base : `${base} de ${d.getFullYear()}`;
}

export function sameDay(a: number, b: number): boolean {
  return dayDiff(new Date(a * 1000), new Date(b * 1000)) === 0;
}

export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  const [v, unit] = bytes < 1024 ** 3 ? [bytes / 1024 ** 2, 'MB'] : [bytes / 1024 ** 3, 'GB'];
  return `${v.toLocaleString(locale(), { minimumFractionDigits: 1, maximumFractionDigits: 1, useGrouping: false })} ${unit}`;
}

export function initials(text: string): string {
  const words = text.split(/\s+/).filter((w) => /^[\p{Lu}\d]/u.test(w));
  const pick = (words.length ? words : text.split(/\s+/)).slice(0, 2);
  return pick.map((w) => w[0] ?? '').join('').toUpperCase() || '?';
}

/** Iniciais de uma pessoa: primeiro nome e último sobrenome; num endereço, a primeira letra. */
export function personInitials(name: string): string {
  const words = name.replace(/@.*$/, '').split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  if (name.includes('@') || words.length < 2) return (words[0]?.[0] ?? '?').toUpperCase();
  return (words[0][0] + words[words.length - 1][0]).toUpperCase();
}

/** Primeira pessoa de "Ana Lima, Bia Reis +2". */
export function firstPerson(participants: string): string {
  return participants.split(',')[0].replace(/ \+\d+$/, '').trim() || '?';
}

/** Tinta suave e estável por id (fundo, texto). */
const TINTS: [string, string][] = [
  ['#E2E8F8', '#1E3A8A'],
  ['#EEF6C9', '#4F6300'],
  ['#DDEBF7', '#1F4E79'],
  ['#F6DEDA', '#8A2E22'],
  ['#DFF0E6', '#1F5E3D'],
  ['#EEE5D8', '#5C4321'],
];
export function tint(id: number): [string, string] {
  return TINTS[Math.abs(id) % TINTS.length];
}
/** A mesma pessoa tem sempre a mesma tinta. */
export function personTint(name: string): [string, string] {
  let h = 0;
  for (const c of name.toLowerCase()) h = (h * 31 + c.codePointAt(0)!) | 0;
  return tint(h);
}
