import { mailErrorText, type ExportReport, type RetentionView } from './api';
import { backupErrorText } from './backup';

const n = (v: number) => v.toLocaleString('pt-BR');
const mails = (v: number) => (v === 1 ? '1 mensagem' : `${n(v)} mensagens`);

export const TERMS: [number, string][] = [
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
      return 'Configure um backup primeiro. Só sai do servidor o que tem cópia conferida nele.';
    case 'backup_key':
      return 'Confirme a chave de recuperação em Backup. Sem ela, a cópia não abre em outro computador.';
    case 'backup_never':
      return 'Espere o primeiro backup terminar.';
    case 'backup_failed':
      return 'O último backup não foi feito. Resolva isso em Backup.';
    case 'backup_same_disk':
      return 'O backup está no mesmo disco dos e-mails: se ele quebrar, tudo se perde. Use outro disco ou o Google Drive.';
    case 'uidl_unreliable':
      return 'O servidor POP3 repete identificadores, então não dá para apagar uma mensagem com certeza.';
    case 'retention_gmail':
      return 'Ainda não funciona com o Gmail: nele, o que apagar faz depende de uma opção da conta, e isso não foi testado.';
    case 'exact_removal_unsupported':
      return 'Este servidor não permite apagar uma mensagem sem arriscar outras.';
    case 'sync_imap':
      return 'Os seus outros dispositivos leem os e-mails deste servidor. Com a sincronização ligada, nada sai dele.';
    case 'sync_content':
      return 'Em Dispositivos, ligue o envio das mensagens. Sem isso, os outros ficariam sem elas.';
    case 'sync_receiver':
      return 'Outro dispositivo recebe os e-mails desta conta. A remoção é configurada nele.';
    case 'sync_pending':
      return 'Espere a sincronização terminar: os outros dispositivos ainda não têm tudo.';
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
  if (!v) return 'Guardar tudo no servidor';
  const done = v.removed ? `. ${v.removed === 1 ? '1 já saiu' : `${n(v.removed)} já saíram`} de lá` : '';
  if (v.days === null) return `Guardar tudo no servidor${done}`;
  return `${TERMS.find(([d]) => d === v.days)?.[1] ?? `Remover depois de ${v.days} dias`}${done}`;
}

export function reachText(v: RetentionView, days: number): string {
  const c = v.reach.find(([d]) => d === days)?.[1] ?? 0;
  return c === 0 ? 'Hoje, nenhuma mensagem está nesse prazo.' : `Hoje, ${mails(c)} ${c === 1 ? 'está' : 'estão'} nesse prazo.`;
}

export function exportSummary(r: ExportReport): { ok: boolean; text: string } {
  const lost = r.problems ? ` ${mails(r.problems)} ${r.problems === 1 ? 'ficou' : 'ficaram'} de fora: o arquivo sumiu ou foi alterado.` : '';
  if (r.cancelled) return { ok: true, text: `Cancelado. ${mails(r.messages)} já ${r.messages === 1 ? 'tinha sido exportada' : 'tinham sido exportadas'}.${lost}` };
  return { ok: !r.problems, text: `${mails(r.messages)} ${r.messages === 1 ? 'exportada' : 'exportadas'}.${lost}` };
}
