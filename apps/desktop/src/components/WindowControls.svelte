<script lang="ts">
  import { t } from '../lib/i18n.svelte';
  // Minimizar, maximizar e fechar dentro da janela (sem a barra do sistema),
  // e o arraste da janela pelos cabeçalhos do app.
  import { onMount } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';

  import { flushDrafts } from '../lib/drafts.svelte';

  const win = getCurrentWindow();
  let maximized = $state(false);

  const DRAG = '.brand, .lh, .th, .sm h1, .synthetic, .fatal h1, .oh, [data-drag]';
  const NO_DRAG = 'button, input, select, textarea, a, label, dd, [role="separator"], .menu';

  function run(action: Promise<unknown>) {
    action.catch(() => console.error('A janela recusou o comando.'));
  }

  function onmousedown(e: MouseEvent) {
    const hit = e.target;
    if (e.button !== 0 || !(hit instanceof Element) || hit.closest(NO_DRAG) || !hit.closest(DRAG)) return;
    e.preventDefault();
    // Duplo clique no cabeçalho maximiza ou restaura, como na barra do Windows.
    if (e.detail === 2) run(win.toggleMaximize());
    else if (e.detail === 1) run(win.startDragging());
  }

  /** O que foi digitado há menos de meio segundo também é guardado. */
  async function close() {
    await Promise.race([flushDrafts(), new Promise((r) => setTimeout(r, 1500))]);
    await win.close();
  }

  onMount(() => {
    const check = () => void win.isMaximized().then((m) => (maximized = m)).catch(() => {});
    check();
    const un = win.onResized(check);
    return () => void un.then((u) => u()).catch(() => {});
  });
</script>

<svelte:window {onmousedown} />

<!-- Fora da ordem do Tab, como os botões nativos; o teclado usa Alt+F4 e Win+setas. -->
<header class="wc" aria-label={t('Janela')}>
  <button tabindex="-1" title={t('Minimizar')} aria-label={t('Minimizar')} onclick={() => run(win.minimize())}>
    <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5.5h10" /></svg>
  </button>
  <button tabindex="-1" title={maximized ? t('Restaurar') : t('Maximizar')} aria-label={maximized ? t('Restaurar') : t('Maximizar')} onclick={() => run(win.toggleMaximize())}>
    <svg viewBox="0 0 10 10" aria-hidden="true"><path d={maximized ? 'M.5 2.5h7v7h-7zM2.5 2.5v-2h7v7h-2' : 'M.5.5h9v9h-9z'} /></svg>
  </button>
  <button class="cl" tabindex="-1" title={t('Fechar')} aria-label={t('Fechar')} onclick={() => run(close())}>
    <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M.5.5l9 9M9.5.5l-9 9" /></svg>
  </button>
</header>
