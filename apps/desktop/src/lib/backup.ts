import { locale, t } from './i18n.svelte';
import { dayDiff, timeHM } from './format';

/** "Hoje, 14:20", "Ontem, 09:00", "12/12/2026, 18:05". */
export function when(ts: number, now: Date = new Date()): string {
  const d = new Date(ts * 1000);
  const days = dayDiff(d, now);
  const day = days === 0 ? t('Hoje') : days === 1 ? t('Ontem') : d.toLocaleDateString(locale());
  return `${day}, ${timeHM(ts)}`;
}

/** Nome do ponto de restauração (`AAAAMMDDTHHMMSSZ-id`, em UTC) → data local. */
export function pointDate(name: string, now: Date = new Date()): string {
  const m = /^(\d{4})(\d{2})(\d{2})T(\d{2})(\d{2})(\d{2})Z/.exec(name);
  if (!m) return name;
  const [y, mo, d, h, mi, s] = m.slice(1).map(Number) as [number, number, number, number, number, number];
  return when(Date.UTC(y, mo - 1, d, h, mi, s) / 1000, now);
}

/** Texto para o código guardado do último backup. */
export function backupErrorText(code: string, drive = false): string {
  switch (code) {
    case 'destination':
      return drive ? t('O backup não foi encontrado na conta do Google, ou o Google recusou o acesso.') : t('A pasta não estava acessível. Conecte o disco ou a rede.');
    case 'no_space':
      return drive ? t('Faltou espaço na conta do Google ou neste computador.') : t('Faltou espaço no disco.');
    case 'sign_in':
      return t('O acesso ao Google Drive expirou ou foi retirado.');
    case 'api_disabled':
      return t('A API do Google Drive não está ativada no seu projeto do Google Cloud.');
    case 'offline':
      return t('Não houve conexão com o Google Drive.');
    case 'missing_key':
      return t('A chave não está no cofre deste computador.');
    case 'damaged':
      return t('Parte da cópia está danificada. Um novo backup refaz o que falta.');
    case 'local_io':
      return t('Falha ao ler ou gravar arquivos neste computador.');
    default:
      return t('Algo deu errado. Tente de novo.');
  }
}

/** Pasta do backup como o usuário a conhece. No Android vem um endereço `content://`. */
export function folderName(path: string): string {
  const cut = (p: string) => p.replace(/[\\/][0-9a-f-]{36}$/, '');
  if (!path.startsWith('content://')) return cut(path);
  let id = path.slice(path.lastIndexOf('/') + 1);
  try {
    id = decodeURIComponent(id);
  } catch {
    // Endereço fora do padrão: mostra como veio.
  }
  const colon = id.indexOf(':');
  const place = path.startsWith('content://com.android.externalstorage.documents/')
    ? /^(primary|home):/.test(id) ? t('Memória do celular') : t('Cartão ou pendrive')
    : '';
  return [place, ...cut(id.slice(colon + 1)).split('/')].filter(Boolean).join(' / ');
}
