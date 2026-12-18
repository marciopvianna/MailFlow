import { mount } from 'svelte';
import '@fontsource/atkinson-hyperlegible-next/latin-400.css';
import '@fontsource/atkinson-hyperlegible-next/latin-700.css';
import '@fontsource/atkinson-hyperlegible-next/latin-800.css';
import '../../../packages/design-system/tokens.css';
import './styles/app.css';
import App from './App.svelte';
import OriginalWindow from './windows/OriginalWindow.svelte';

const target = document.getElementById('app');
if (!target) throw new Error('Elemento #app ausente');

// Janelas "Ver original" usam a mesma página com ?original=<id>.
const original = Number(new URLSearchParams(location.search).get('original'));

export default Number.isInteger(original) && original > 0
  ? mount(OriginalWindow, { target, props: { id: original } })
  : mount(App, { target });
