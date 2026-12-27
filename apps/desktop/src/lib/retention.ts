import { count, t, type Key } from './i18n.svelte';
import { mailErrorText, type ExportReport, type RetentionView } from './api';
import { backupErrorText } from './backup';


export const TERMS: [number, Key][] = [
  [30, 'Remover depois de 30 dias'],
  [90, 'Remover depois de 90 dias'],
  [180, 'Remover depois de 6 meses'],
  [365, 'Remover depois de 1 ano'],
  [0, 'Guardar só neste computador'],
];

/** O que falta, ou o que parou a remoção. Nada sai do servidor enquanto isso. */
export function retentionReason(code: string): string {
  switch (code) {
    case 'backup_missing':
      return t('Configure um backup primeiro. Só sai do servidor o que tem cópia conferida nele.');
    case 'backup_key':
      return t('Confirme a chave de recuperação em Backup. Sem ela, a cópia não abre em outro computador.');
    case 'backup_never':
      return t('Espere o primeiro backup terminar.');
    case 'backup_failed':
      return t('O último backup não foi feito. Resolva isso em Backup.');
    case 'backup_same_disk':
      return t('O backup está no mesmo disco dos e-mails: se ele quebrar, tudo se perde. Use outro disco ou o Google Drive.');
    case 'uidl_unreliable':
      return t('O servidor POP3 repete identificadores, então não dá para apagar uma mensagem com certeza.');
    case 'retention_gmail':
      return t('Ainda não funciona com o Gmail: nele, o que apagar faz depende de uma opção da conta, e isso não foi testado.');
    case 'exact_removal_unsupported':
      return t('Este servidor não permite apagar uma mensagem sem arriscar outras.');
    case 'sync_imap':
      return t('Os seus outros dispositivos leem os e-mails deste servidor. Com a sincronização ligada, nada sai dele.');
    case 'sync_content':
      return t('Em Dispositivos, ligue o envio das mensagens. Sem isso, os outros ficariam sem elas.');
    case 'sync_receiver':
      return t('Outro dispositivo recebe os e-mails desta conta. A remoção é configurada nele.');
    case 'sync_pending':
      return t('Espere a sincronização terminar: os outros dispositivos ainda não têm tudo.');
    case 'destination':
    case 'no_space':
    case 'sign_in':
    case 'api_disabled':
    case 'offline':
    case 'missing_key':
    case 'damaged':
    case 'local_io':
      return backupErrorText(code);
    default:
      return mailErrorText(code);
  }
}

export function retentionText(v: RetentionView | undefined): string {
  if (!v) return t('Guardar tudo no servidor');
  const term = TERMS.find(([d]) => d === v.days)?.[1];
  const rule = v.days === null ? t('Guardar tudo no servidor') : term ? t(term) : t('Remover depois de {days} dias', { days: v.days });
  return v.removed ? `${rule}. ${count(v.removed, '1 já saiu de lá', '{n} já saíram de lá')}` : rule;
}

export function reachText(v: RetentionView, days: number): string {
  const c = v.reach.find(([d]) => d === days)?.[1] ?? 0;
  return c === 0 ? t('Hoje, nenhuma mensagem está nesse prazo.') : count(c, 'Hoje, 1 mensagem está nesse prazo.', 'Hoje, {n} mensagens estão nesse prazo.');
}

export function exportSummary(r: ExportReport): { ok: boolean; text: string } {
  const parts = r.cancelled
    ? [t('Cancelado.'), count(r.messages, '1 mensagem já tinha sido exportada.', '{n} mensagens já tinham sido exportadas.')]
    : [count(r.messages, '1 mensagem exportada.', '{n} mensagens exportadas.')];
  if (r.problems) parts.push(count(r.problems, '1 mensagem ficou de fora: o arquivo sumiu ou foi alterado.', '{n} mensagens ficaram de fora: o arquivo sumiu ou foi alterado.'));
  return { ok: r.cancelled || !r.problems, text: parts.join(' ') };
}
