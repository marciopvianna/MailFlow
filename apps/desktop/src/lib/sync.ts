/** Texto para o código guardado da última sincronização. */
export function syncErrorText(code: string): string {
  switch (code) {
    case 'revoked':
      return 'Outro aparelho retirou este. O que está aqui continua; para voltar, saia e entre de novo com a chave.';
    case 'destination':
      return 'A pasta não estava acessível. Conecte o disco ou a rede.';
    case 'not_found':
      return 'Os arquivos da sincronização não estão mais nesse lugar.';
    case 'missing_key':
      return 'A chave não está no cofre. Saia e entre de novo com ela.';
    case 'damaged':
      return 'Um arquivo está danificado ou foi alterado por fora. O que este aparelho já tinha está certo.';
    case 'newer_format':
      return 'Outro aparelho usa uma versão mais nova do MailFlow. Atualize este.';
    case 'no_space':
      return 'Faltou espaço no destino ou neste aparelho.';
    case 'api_disabled':
      return 'A API do Google Drive não está ativada no seu projeto do Google Cloud.';
    case 'offline':
      return 'Não houve conexão com o Google Drive. Ela tenta de novo sozinha.';
    default:
      return 'Algo deu errado. Ela tenta de novo sozinha.';
  }
}

const PLATFORMS: Record<string, string> = { windows: 'Windows', linux: 'Linux', android: 'Android', macos: 'macOS' };
export const platformName = (p: string) => PLATFORMS[p] ?? 'Aparelho';
