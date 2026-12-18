<script lang="ts">
  // Janela "Ver original" (Fase 3, ADR 0009): cabeçalhos pelo IPC e o corpo
  // só pelo visualizador isolado (mfview + iframe sandbox=""). Nada do HTML
  // da mensagem entra nesta página.
  import { onMount } from 'svelte';
  import IsolatedView from '../components/IsolatedView.svelte';
  import { messageOriginalMeta, originalViewUrl, settingsGet, type OriginalMeta, type MailAddr } from '../lib/api';
  import { fileSize } from '../lib/format';

  let { id }: { id: number } = $props();

  let meta = $state<OriginalMeta | null>(null);
  let src = $state('');
  let error = $state('');

  const fmtAddr = (a: MailAddr) => (a.name ? `${a.name} <${a.email}>` : a.email);
  const fmtList = (l: MailAddr[]) => l.map(fmtAddr).join(', ');
  const fmtDate = (ts: number) =>
    new Date(ts * 1000).toLocaleString('pt-BR', { dateStyle: 'full', timeStyle: 'short' });

  onMount(async () => {
    settingsGet()
      .then((s) => {
        if (s.theme !== 'system') document.documentElement.dataset.theme = s.theme;
      })
      .catch(() => {});
    try {
      src = await originalViewUrl(id);
      meta = await messageOriginalMeta(id);
      if (meta.subject) document.title = `${meta.subject} — MailFlow`;
    } catch {
      error = 'Não foi possível ler esta mensagem do disco.';
    }
  });
</script>

<div class="orig">
  <header class="oh">
    {#if error}
      <p role="alert">{error}</p>
    {:else if meta}
      <h1>{meta.subject || '(sem assunto)'}</h1>
      <dl>
        {#if meta.from}<dt>De</dt><dd>{fmtAddr(meta.from)}</dd>{/if}
        {#if meta.to.length}<dt>Para</dt><dd>{fmtList(meta.to)}</dd>{/if}
        {#if meta.cc.length}<dt>Cc</dt><dd>{fmtList(meta.cc)}</dd>{/if}
        {#if meta.date}<dt>Data</dt><dd>{fmtDate(meta.date)}</dd>{/if}
        {#if meta.attachments.length}
          <dt>Anexos</dt>
          <dd class="atts">
            {#each meta.attachments as a, i (i)}<span>{a.name} <small>{fileSize(a.size)}</small></span>{/each}
          </dd>
        {/if}
      </dl>
      {#if meta.remote_blocked > 0}
        <p class="note">
          {meta.remote_blocked === 1
            ? '1 imagem externa foi bloqueada'
            : `${meta.remote_blocked} imagens externas foram bloqueadas`} para proteger sua privacidade.
          Links também não abrem nesta visualização.
        </p>
      {/if}
    {:else}
      <p>Carregando…</p>
    {/if}
  </header>
  {#if src && !error}
    <IsolatedView {src} title="Conteúdo original do e-mail" />
  {/if}
</div>
