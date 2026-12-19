import type { ImportReport } from './api';

const n = (v: number) => v.toLocaleString('pt-BR');

/** Resultado da importação em palavras; `ok: false` quando algo não entrou. */
export function importSummary(r: ImportReport): { ok: boolean; text: string } {
  const parts = [
    r.added === 0 ? 'Nenhuma mensagem nova.' : r.added === 1 ? '1 mensagem importada.' : `${n(r.added)} mensagens importadas.`,
  ];
  if (r.cancelled) parts.unshift('Cancelado. O que já entrou fica.');
  if (r.existing) parts.push(r.existing === 1 ? '1 já estava aqui.' : `${n(r.existing)} já estavam aqui.`);
  if (r.deleted) parts.push(`${n(r.deleted)} ${r.deleted === 1 ? 'estava apagada' : 'estavam apagadas'} no Thunderbird e não ${r.deleted === 1 ? 'veio' : 'vieram'}.`);
  if (r.invalid) parts.push(`${n(r.invalid)} ${r.invalid === 1 ? 'item não é um e-mail válido ou é grande' : 'itens não são e-mails válidos ou são grandes'} demais.`);
  if (r.unreadable_files) parts.push(`${n(r.unreadable_files)} ${r.unreadable_files === 1 ? 'arquivo não pôde' : 'arquivos não puderam'} ser lido${r.unreadable_files === 1 ? '' : 's'} até o fim.`);
  return { ok: r.invalid === 0 && r.unreadable_files === 0, text: parts.join(' ') };
}
