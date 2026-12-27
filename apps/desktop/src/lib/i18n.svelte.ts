// Idiomas da interface (ADR 0029). O texto em português é a chave: a tela
// continua legível e o TypeScript recusa texto sem tradução. Só o idioma em
// uso é carregado.
import type { en } from './i18n/en';

export type Key = keyof typeof en;
export type Lang = 'pt' | 'en' | 'es';
export type Language = 'system' | Lang;
type Args = Record<string, string | number | null | undefined>;

const LOADERS = {
  en: async () => (await import('./i18n/en')).en,
  es: async () => (await import('./i18n/es')).es,
};
const REGION: Record<Lang, string> = { pt: 'pt-BR', en: 'en-US', es: 'es-419' };

interface Current {
  lang: Lang;
  texts: Record<string, string> | null;
}
let current = $state.raw<Current>({ lang: 'pt', texts: null });

/** Idioma do sistema; sem tradução para ele, inglês. */
export function systemLang(prefs: readonly string[] = navigator.languages): Lang {
  for (const p of prefs) {
    const l = p.slice(0, 2).toLowerCase();
    if (l === 'pt' || l === 'en' || l === 'es') return l;
  }
  return 'en';
}

export async function setLanguage(choice: Language): Promise<Lang> {
  const lang = choice === 'system' ? systemLang() : choice;
  const texts = lang === 'pt' ? null : await LOADERS[lang]();
  current = { lang, texts };
  if (typeof document !== 'undefined') document.documentElement.lang = REGION[lang];
  return lang;
}

export const lang = (): Lang => current.lang;

/** Região para datas e números: a do sistema, se for do mesmo idioma. */
export function locale(): string {
  const l = current.lang;
  const same = typeof navigator === 'undefined' ? undefined : navigator.languages?.find((x) => x.slice(0, 2).toLowerCase() === l);
  return l === 'pt' || !same || same.length === 2 ? REGION[l] : same;
}

/** Texto da tela no idioma em uso; `{nome}` recebe o valor de `args`. */
export function t(key: Key, args?: Args): string {
  const s = current.texts?.[key] ?? key;
  return args ? s.replace(/\{(\w+)\}/g, (all, n: string) => (n in args ? String(args[n] ?? '') : all)) : s;
}

/** Mensagens do backend que levam um dado no meio. */
const PATTERNS: [RegExp, Key][] = [
  [/^entrada inválida: (.+)$/s, 'Entrada inválida: {x}'],
  [/^configuração inválida: (.+)$/s, 'Configuração inválida: {x}'],
  [/^não foi possível conectar ao servidor \((.+)\)$/s, 'Não foi possível conectar ao servidor ({x})'],
  [/^resposta inesperada do servidor \((.+)\)$/s, 'Resposta inesperada do servidor ({x})'],
  [/^Não foi possível ler o anexo (.+)\.$/s, 'Não foi possível ler o anexo {x}.'],
  [/^as pastas vão até (\d+) níveis$/, 'as pastas vão até {x} níveis'],
];

/** Texto que veio do backend, em português: traduz se for conhecido, senão mostra como veio. */
export function known(text: string): string {
  const texts = current.texts;
  if (!texts) return text;
  if (Object.hasOwn(texts, text)) return texts[text];
  for (const [re, key] of PATTERNS) {
    const m = re.exec(text);
    if (m) return t(key, { x: known(m[1]) });
  }
  return text;
}

/** O que o MailFlow grava no lugar do que o e-mail não trouxe. */
const MARKERS: Key[] = ['Você', '(sem assunto)', '(sem remetente)', '(sem título)', 'Arquivos .eml'];

/** Assunto, nome ou título: conteúdo de e-mail nunca é traduzido, só essas marcas. */
export function marker(text: string): string {
  return (MARKERS as string[]).includes(text) ? t(text as Key) : text;
}

/** Singular ou plural (as três línguas só têm essas duas formas); `{n}` é o número. */
export function count(n: number, one: Key, many: Key, args?: Args): string {
  return t(n === 1 ? one : many, { ...args, n: number(n) });
}

export const number = (n: number): string => n.toLocaleString(locale());
/** Primeira letra minúscula, para continuar uma frase. */
export const lower = (s: string): string => s.charAt(0).toLowerCase() + s.slice(1);
