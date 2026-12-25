/** No Android a tela é uma coluna só, sem botões de janela nem pastas do sistema. */
export const ANDROID = /\bAndroid\b/.test(navigator.userAgent);
/** Onde os e-mails ficam: "neste computador" ou "neste celular". */
export const DEVICE = ANDROID ? 'celular' : 'computador';
