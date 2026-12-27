// Formatação de datas e tamanhos em pt-BR. Timestamps em segundos Unix.

const WEEKDAYS = ['Domingo', 'Segunda', 'Terça', 'Quarta', 'Quinta', 'Sexta', 'Sábado'];
const WEEKDAYS_SHORT = ['Dom', 'Seg', 'Ter', 'Qua', 'Qui', 'Sex', 'Sáb'];
export const MONTHS = [
  'janeiro', 'fevereiro', 'março', 'abril', 'maio', 'junho',
  'julho', 'agosto', 'setembro', 'outubro', 'novembro', 'dezembro',
];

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
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** Rótulo curto da lista: hora hoje, "Ontem", dia da semana na semana, data depois. */
export function listTime(ts: number, now: Date = new Date()): string {
  const d = new Date(ts * 1000);
  const diff = dayDiff(d, now);
  if (diff <= 0) return timeHM(ts);
  if (diff === 1) return 'Ontem';
  if (diff < 7) return WEEKDAYS_SHORT[d.getDay()];
  const base = `${pad(d.getDate())}/${pad(d.getMonth() + 1)}`;
  return d.getFullYear() === now.getFullYear() ? base : `${base}/${String(d.getFullYear()).slice(2)}`;
}

/** Nome do dia por extenso, ex.: "Sexta, 18 de dezembro". */
export function dayName(d: Date, now: Date = new Date()): string {
  const base = `${WEEKDAYS[d.getDay()]}, ${d.getDate()} de ${MONTHS[d.getMonth()]}`;
  return d.getFullYear() === now.getFullYear() ? base : `${base} de ${d.getFullYear()}`;
}

/** Separador de dia na conversa: "Hoje", "Ontem" ou o nome do dia. */
export function dayLabel(ts: number, now: Date = new Date()): string {
  const d = new Date(ts * 1000);
  const diff = dayDiff(d, now);
  if (diff === 0) return 'Hoje';
  if (diff === 1) return 'Ontem';
  return dayName(d, now);
}

/** Cabeçalho de dia na agenda: "Hoje, sexta, 18 de dezembro". */
export function agendaDay(d: Date, now: Date = new Date()): string {
  const name = dayName(d, now);
  const diff = dayDiff(now, d);
  if (diff === 0) return `Hoje, ${name.charAt(0).toLowerCase()}${name.slice(1)}`;
  if (diff === 1) return `Amanhã, ${name.charAt(0).toLowerCase()}${name.slice(1)}`;
  return name;
}

/** Data curta dentro de uma frase: "14 de dezembro" (com o ano, se for outro). */
export function shortDate(ts: number, now: Date = new Date()): string {
  const d = new Date(ts * 1000);
  const base = `${d.getDate()} de ${MONTHS[d.getMonth()]}`;
  return d.getFullYear() === now.getFullYear() ? base : `${base} de ${d.getFullYear()}`;
}

export function sameDay(a: number, b: number): boolean {
  return dayDiff(new Date(a * 1000), new Date(b * 1000)) === 0;
}

export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1).replace('.', ',')} MB`;
  return `${(bytes / 1024 ** 3).toFixed(1).replace('.', ',')} GB`;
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
