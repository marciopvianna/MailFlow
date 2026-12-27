import { count, t } from './i18n.svelte';
import type { ImportReport } from './api';

/** Resultado da importação em palavras; `ok: false` quando algo não entrou. */
export function importSummary(r: ImportReport): { ok: boolean; text: string } {
  const parts = [r.added === 0 ? t('Nenhuma mensagem nova.') : count(r.added, '1 mensagem importada.', '{n} mensagens importadas.')];
  if (r.cancelled) parts.unshift(t('Cancelado. O que já entrou fica.'));
  if (r.existing) parts.push(count(r.existing, '1 já estava aqui.', '{n} já estavam aqui.'));
  if (r.deleted) parts.push(count(r.deleted, '1 estava apagada no Thunderbird e não veio.', '{n} estavam apagadas no Thunderbird e não vieram.'));
  if (r.invalid) parts.push(count(r.invalid, '1 item não é um e-mail válido ou é grande demais.', '{n} itens não são e-mails válidos ou são grandes demais.'));
  if (r.unreadable_files) parts.push(count(r.unreadable_files, '1 arquivo não pôde ser lido até o fim.', '{n} arquivos não puderam ser lidos até o fim.'));
  return { ok: r.invalid === 0 && r.unreadable_files === 0, text: parts.join(' ') };
}
