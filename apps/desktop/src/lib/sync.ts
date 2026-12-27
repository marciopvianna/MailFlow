import { t } from './i18n.svelte';

/** Texto para o código guardado da última sincronização. */
export function syncErrorText(code: string): string {
  switch (code) {
    case 'revoked':
      return t('Outro aparelho retirou este. O que está aqui continua; para voltar, saia e entre de novo com a chave.');
    case 'destination':
      return t('A pasta não estava acessível. Conecte o disco ou a rede.');
    case 'not_found':
      return t('Os arquivos da sincronização não estão mais nesse lugar.');
    case 'missing_key':
      return t('A chave não está no cofre. Saia e entre de novo com ela.');
    case 'damaged':
      return t('Um arquivo está danificado ou foi alterado por fora. O que este aparelho já tinha está certo.');
    case 'newer_format':
      return t('Outro aparelho usa uma versão mais nova do MailFlow. Atualize este.');
    case 'no_space':
      return t('Faltou espaço no destino ou neste aparelho.');
    case 'api_disabled':
      return t('A API do Google Drive não está ativada no seu projeto do Google Cloud.');
    case 'offline':
      return t('Não houve conexão com o Google Drive. Ela tenta de novo sozinha.');
    default:
      return t('Algo deu errado. Ela tenta de novo sozinha.');
  }
}

const PLATFORMS: Record<string, string> = { windows: 'Windows', linux: 'Linux', android: 'Android', macos: 'macOS' };
export const platformName = (p: string) => PLATFORMS[p] ?? t('Aparelho');
