import { messageLink } from './api';
import { ask } from './ask';
import { t } from './i18n.svelte';

/** Nome do site como o navegador o vê: um nome com letras parecidas aparece em código (xn--…). */
export function linkHost(url: string): string {
  try {
    return new URL(url).hostname;
  } catch {
    return url;
  }
}

/** Endereço curto o bastante para caber na pergunta. */
export function shortUrl(url: string, max = 160): string {
  return url.length <= max ? url : `${url.slice(0, max)}…`;
}

/** Pergunta e abre no navegador. `link` nulo: a página de cancelamento da inscrição. */
export async function openMailLink(id: number, link: number | null): Promise<void> {
  const url = await messageLink(id, link, false);
  const host = linkHost(url);
  const question =
    link === null
      ? t('Abrir a página de cancelamento de {host} no navegador?', { host })
      : t('Abrir {host} no navegador?', { host });
  if (await ask(`${question}\n\n${shortUrl(url)}`, 'Abrir')) await messageLink(id, link, true);
}
