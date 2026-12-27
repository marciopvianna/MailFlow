import { t } from './i18n.svelte';

/** No Android a tela é uma coluna só, sem botões de janela nem pastas do sistema. */
export const ANDROID = /\bAndroid\b/.test(navigator.userAgent);
/** Onde os e-mails ficam: "neste computador" ou "neste celular". */
export const device = () => t(ANDROID ? 'celular' : 'computador');
