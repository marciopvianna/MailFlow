<script lang="ts">
  // O e-mail como foi montado, no visualizador isolado (ADR 0009 e 0031). O
  // documento não tem scripts: o clique num link e a altura chegam pelo
  // backend, só como números. O endereço é lido do e-mail e mostrado antes.
  import { listen } from '@tauri-apps/api/event';
  import IsolatedView from './IsolatedView.svelte';
  import { errorMessage, originalViewUrl } from '../lib/api';
  import { openMailLink } from '../lib/maillink';

  let {
    id,
    images,
    title,
    onload,
    onheight,
    onerror,
  }: {
    id: number;
    images: boolean;
    title: string;
    onload?: () => void;
    /** Pede a altura do conteúdo, para o quadro caber inteiro. */
    onheight?: (px: number) => void;
    onerror: (text: string) => void;
  } = $props();

  let src = $state('');

  $effect(() => {
    // Outra mensagem ou outra opção de imagens: outro documento, outro número.
    const view = crypto.getRandomValues(new Uint32Array(1))[0];
    const [message, withImages] = [id, images];
    let gone = false;
    let asking = false;
    const off = listen<{ view: number; link: number | null; height: number | null }>('mail_view', async ({ payload: p }) => {
      if (gone || p.view !== view) return;
      if (p.height !== null) return onheight?.(p.height);
      if (p.link === null || asking) return;
      asking = true;
      try {
        await openMailLink(message, p.link);
      } catch (e) {
        onerror(errorMessage(e));
      } finally {
        asking = false;
      }
    });
    // Só monta o quadro quando já dá para ouvir a altura.
    off
      .then(() => originalViewUrl(message, withImages, view, onheight !== undefined))
      .then((u) => {
        if (!gone) src = u;
      })
      .catch((e) => onerror(errorMessage(e)));
    return () => {
      gone = true;
      void off.then((f) => f());
    };
  });
</script>

{#if src}<IsolatedView {src} {title} {onload} />{/if}
