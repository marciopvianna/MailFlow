import { mount } from 'svelte';
import '@fontsource/atkinson-hyperlegible-next/latin-400.css';
import '@fontsource/atkinson-hyperlegible-next/latin-700.css';
import '@fontsource/atkinson-hyperlegible-next/latin-800.css';
import '../../../packages/design-system/tokens.css';
import './styles/app.css';
import { settingsGet } from './lib/api';
import { setLanguage } from './lib/i18n.svelte';
import App from './App.svelte';
import OriginalWindow from './windows/OriginalWindow.svelte';

/** O idioma vem antes da tela, para não piscar em português. */
async function language(): Promise<void> {
  const choice = await settingsGet().then((s) => s.language).catch(() => 'system' as const);
  await setLanguage(choice).catch(() => {});
}

const target = document.getElementById('app');
if (!target) throw new Error('Elemento #app ausente');

// Janelas "Ver original" usam a mesma página com ?original=<id>.
const original = Number(new URLSearchParams(location.search).get('original'));

void language().then(() =>
  Number.isInteger(original) && original > 0
    ? mount(OriginalWindow, { target, props: { id: original } })
    : mount(App, { target }),
);
