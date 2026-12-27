<script lang="ts">
  import { count, locale, t } from '../lib/i18n.svelte';
  // Janela "Ver original" (Fase 3, ADR 0009): cabeçalhos pelo IPC e o corpo
  // só pelo visualizador isolado (mfview + iframe sandbox=""). Nada do HTML
  // da mensagem entra nesta página.
  import { onMount } from 'svelte';
  import Icon from '../lib/Icon.svelte';
  import { ANDROID } from '../lib/platform';
  import IsolatedView from '../components/IsolatedView.svelte';
  import WindowControls from '../components/WindowControls.svelte';
  import { errorMessage, imageSenderSet, messageOriginalMeta, originalViewUrl, settingsGet, type OriginalMeta, type MailAddr } from '../lib/api';
  import { fileSize } from '../lib/format';

  let { id }: { id: number } = $props();

  let meta = $state<OriginalMeta | null>(null);
  let src = $state('');
  let error = $state('');
  /** Imagens externas: baixadas pelo backend e embutidas (a janela segue sem rede). */
  let images = $state(false);
  let loading = $state(false);
  let note = $state('');

  async function show(withImages: boolean) {
    images = withImages;
    loading = withImages;
    src = await originalViewUrl(id, withImages);
  }

  async function loadImages() {
    try {
      await show(true);
    } catch (e) {
      note = errorMessage(e);
    }
  }

  async function trustSender(trusted: boolean) {
    const addr = meta?.from?.email;
    if (!addr || !meta) return;
    try {
      await imageSenderSet(addr, trusted);
      meta.images_trusted = trusted;
      if (trusted && !images) await show(true);
    } catch (e) {
      note = errorMessage(e);
    }
  }

  const fmtAddr = (a: MailAddr) => (a.name ? `${a.name} <${a.email}>` : a.email);
  const fmtList = (l: MailAddr[]) => l.map(fmtAddr).join(', ');
  const fmtDate = (ts: number) =>
    new Date(ts * 1000).toLocaleString(locale(), { dateStyle: 'full', timeStyle: 'short' });

  onMount(async () => {
    settingsGet()
      .then((s) => {
        if (s.theme !== 'system') document.documentElement.dataset.theme = s.theme;
        document.documentElement.dataset.palette = s.palette;
      })
      .catch(() => {});
    try {
      meta = await messageOriginalMeta(id);
      await show(meta.images_trusted && meta.remote_blocked > 0);
      if (meta.subject) document.title = `${meta.subject} — MailFlow`;
    } catch {
      error = t('Não foi possível ler esta mensagem do disco.');
    }
  });
</script>

<div class="orig" data-android={ANDROID ? '' : undefined}>
  {#if ANDROID}<button class="ib mbk" aria-label={t('Voltar')} onclick={() => history.back()}><Icon name="back" size={22} /></button>{:else}<WindowControls />{/if}
  <header class="oh">
    {#if error}
      <p role="alert">{error}</p>
    {:else if meta}
      <h1>{meta.subject || t('(sem assunto)')}</h1>
      <dl>
        {#if meta.from}<dt>{t('De')}</dt><dd>{fmtAddr(meta.from)}</dd>{/if}
        {#if meta.to.length}<dt>{t('Para')}</dt><dd>{fmtList(meta.to)}</dd>{/if}
        {#if meta.cc.length}<dt>{t('Cc')}</dt><dd>{fmtList(meta.cc)}</dd>{/if}
        {#if meta.date}<dt>{t('Data')}</dt><dd>{fmtDate(meta.date)}</dd>{/if}
        {#if meta.attachments.length}
          <dt>{t('Anexos')}</dt>
          <dd class="atts">
            {#each meta.attachments as a, i (i)}<span>{a.name} <small>{fileSize(a.size)}</small></span>{/each}
          </dd>
        {/if}
      </dl>
      {#if meta.remote_blocked > 0}
        <p class="note">
          {#if !images} {count(meta.remote_blocked, '1 imagem externa bloqueada para proteger sua privacidade (abrir avisa o remetente).', '{n} imagens externas bloqueadas para proteger sua privacidade (abrir avisa o remetente).')} <button type="button" class="rb" onclick={loadImages}>{t('Carregar imagens')}</button>
            {#if meta.from}
              <button type="button" class="rb" onclick={() => trustSender(true)}>{t('Sempre carregar de {email}', { email: meta.from.email })}</button>
            {/if}
          {:else if loading} {t('Carregando imagens…')} {:else} {meta.images_trusted ? t('Imagens externas carregadas (sempre para este remetente).') : t('Imagens externas carregadas.')} {#if meta.images_trusted}
              <button type="button" class="rb" onclick={() => trustSender(false)}>{t('Não carregar mais automaticamente')}</button>
            {/if}
          {/if} {t('Links não abrem nesta visualização.')} </p>
      {/if}
      {#if note}<p class="note" role="alert">{note}</p>{/if}
    {:else}
      <p>{t('Carregando…')}</p>
    {/if}
  </header>
  {#if src && !error}
    <IsolatedView {src} title={t('Conteúdo original do e-mail')} onload={() => (loading = false)} />
  {/if}
</div>
