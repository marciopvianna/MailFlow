// Regras comuns à resposta na conversa e à mensagem nova.
import { t } from './i18n.svelte';
import type { QueueReport } from './api';

/** "Ana <a@b>, c@d" → lista, sem vazios. */
export const splitAddresses = (s: string): string[] =>
  s
    .split(/[,;]/)
    .map((x) => x.trim())
    .filter(Boolean);

/** "Ana <a@b>" → "a@b", em minúsculas. */
export function bareAddress(s: string): string {
  const m = /<([^<>]*)>\s*$/.exec(s);
  return (m ? m[1] : s).trim().toLowerCase();
}

/** Nome com vírgula, aspas ou sinais confundiria a separação: vai só o endereço. */
export function formatAddress(name: string, address: string): string {
  return name && !/[<>,;"]/.test(name) ? `${name} <${address}>` : address;
}

/** Trecho em digitação (depois da última vírgula). */
export function lastPart(value: string): string {
  return value.slice(Math.max(value.lastIndexOf(','), value.lastIndexOf(';')) + 1).trim();
}

/** Troca o trecho em digitação pelo contato escolhido. */
export function completeLast(value: string, chosen: string): string {
  const i = Math.max(value.lastIndexOf(','), value.lastIndexOf(';'));
  const before = value.slice(0, i + 1).trim();
  return `${before ? `${before} ` : ''}${chosen}, `;
}

/** O texto fala em anexo, mas nada foi anexado. */
export const mentionsAttachment = (text: string): boolean => /(^|[^\p{L}])(anexos?|anexei|anexad[oa]s?|anexando|attach(ed|ments?|ing)|adjunt[oa]s?|adjuntamos|adjunté|adjuntado)(?![\p{L}])/iu.test(text);

export function sendStatus(q: QueueReport): { ok: boolean; text: string } {
  if (q.accepted)
    return {
      ok: true,
      text: q.sent_copy_failed
        ? t('Aceita pelo servidor. A cópia em Enviados falhou; a cópia local está guardada.')
        : t('Aceita pelo servidor de envio.'),
    };
  if (q.uncertain)
    return { ok: false, text: t('Envio incerto: a conexão caiu depois do envio. Confira em Configurações, Contas, antes de reenviar.') };
  if (q.failed) return { ok: false, text: t('O servidor recusou o envio. Detalhes em Configurações, Contas.') };
  return { ok: true, text: t('Na fila: nova tentativa automática em instantes.') };
}
