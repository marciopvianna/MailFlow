<script lang="ts">
  import { count, t } from '../lib/i18n.svelte';
  // Assinatura em texto ou HTML, com pré-visualização isolada.
  import { onDestroy, onMount } from 'svelte';
  import IsolatedView from './IsolatedView.svelte';
  import { errorMessage, signaturePreview, type AccountSettings } from '../lib/api';

  let { form = $bindable(), id }: { form: AccountSettings; id: string } = $props();

  let mode = $state<'text' | 'html'>('text');
  let preview = $state<{ src: string; remote_blocked: number } | null>(null);
  let error = $state<string | null>(null);
  let images = $state(false);
  let loading = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let gen = 0;

  onMount(() => {
    if (form.signature_html.trim()) {
      mode = 'html';
      void refresh();
    }
  });
  onDestroy(() => clearTimeout(timer));

  /** Só a forma escolhida vale: HTML gera a versão texto sozinho. */
  export function value(): Pick<AccountSettings, 'signature' | 'signature_html'> {
    return mode === 'html'
      ? { signature: '', signature_html: form.signature_html }
      : { signature: form.signature, signature_html: '' };
  }

  async function refresh() {
    clearTimeout(timer);
    const g = ++gen;
    const html = form.signature_html.trim();
    if (!html) {
      preview = null;
      return;
    }
    loading = images;
    try {
      const p = await signaturePreview(html, images);
      if (g !== gen) return;
      preview = p;
      error = null;
    } catch (e) {
      if (g === gen) error = errorMessage(e);
    } finally {
      if (g === gen) loading = false;
    }
  }

  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(() => void refresh(), 400);
  }
</script>

<span class="seg2" role="group" aria-label={t('Formato da assinatura')}>
  <button type="button" aria-pressed={mode === 'text'} onclick={() => (mode = 'text')}>{t('Texto')}</button>
  <button type="button" aria-pressed={mode === 'html'} onclick={() => { mode = 'html'; void refresh(); }}>HTML</button>
</span>
{#if mode === 'text'}
  <textarea class="fi" rows="4" maxlength="2000" bind:value={form.signature} aria-label={t('Assinatura em texto')} aria-describedby="{id}-help"
    placeholder={t('Fulano de Tal\nCargo, Empresa\n(11) 0000-0000')}></textarea>
{:else}
  <textarea class="fi code" rows="6" bind:value={form.signature_html} oninput={schedule} spellcheck="false" aria-label={t('Assinatura em HTML')}
    aria-describedby="{id}-help" placeholder={t('Cole aqui o HTML da assinatura')}></textarea>
  {#if error}<p class="bad" role="alert">{error}</p>{/if}
  {#if preview}
    <div class="sig-prev"><IsolatedView src={preview.src} title={t('Pré-visualização da assinatura')} /></div>
    {#if loading}
      <p class="help">{t('Carregando imagens…')}</p>
    {:else if preview.remote_blocked > 0}
      <p class="help"> {count(preview.remote_blocked, '1 imagem fica na internet. Quem recebe a vê normalmente.', '{n} imagens ficam na internet. Quem recebe as vê normalmente.')} {#if images}{t('Não foi possível carregar aqui.')}{:else}<button type="button" class="tb" onclick={() => { images = true; void refresh(); }}>{t('Carregar imagens')}</button>{/if}
      </p>
    {/if}
  {/if}
{/if}
<p id="{id}-help" class="help">{t('Vai no fim de todo e-mail desta conta. Nas conversas do MailFlow ela fica oculta.')}</p>
