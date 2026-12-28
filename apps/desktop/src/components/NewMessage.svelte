<script lang="ts">
  import { t } from '../lib/i18n.svelte';
  // Mensagem nova (ADR 0015): ocupa o lugar da conversa e vira rascunho
  // sozinha enquanto se digita.
  import { onDestroy, onMount, untrack } from 'svelte';
  import { ask } from '../lib/ask';
  import Icon from '../lib/Icon.svelte';
  import RecipientField from './RecipientField.svelte';
  import { fileSize } from '../lib/format';
  import { mentionsAttachment, sendStatus, splitAddresses } from '../lib/compose';
  import { DraftSaver, draftsChanged } from '../lib/drafts.svelte';
  import {
    attachmentDiscard,
    attachmentsPick,
    composeSend,
    errorMessage,
    mailAccounts,
    type Draft,
    type DraftInput,
    type MailAccountView,
    type PickedAttachment,
  } from '../lib/api';

  let {
    draft = null,
    to: initialTo = '',
    onclose,
    onnotice,
  }: {
    draft?: Draft | null;
    to?: string;
    onclose: () => void;
    onnotice: (text: string) => void;
  } = $props();

  // Valores iniciais: a tela é recriada a cada mensagem.
  const first = untrack(() => draft);
  const id = first?.id ?? crypto.randomUUID();
  let saved = first !== null;

  let accounts = $state<MailAccountView[] | null>(null);
  let accountId = $state(first?.account_id ?? '');
  let to = $state(first?.to ?? untrack(() => initialTo));
  let cc = $state(first?.cc ?? '');
  let bcc = $state(first?.bcc ?? '');
  let showCc = $state(!!first?.cc);
  let showBcc = $state(!!first?.bcc);
  let subject = $state(first?.subject ?? '');
  let text = $state(first?.text ?? '');
  let picked = $state<PickedAttachment[]>(first?.attachments ?? []);
  let busy = $state(false);
  let error = $state<string | null>(
    first?.missing.length ? t('Anexo não encontrado: {x}. Anexe de novo se precisar.', { x: first.missing.join(', ') }) : null,
  );
  let toField = $state<RecipientField>();
  let textarea = $state<HTMLTextAreaElement>();

  const saver = new DraftSaver((e) => (error = e));
  const from = $derived(accounts?.find((a) => a.id === accountId) ?? null);
  const blank = $derived(!text.trim() && !subject.trim() && !to.trim() && !cc.trim() && !bcc.trim() && !picked.length);

  const snapshot = (): DraftInput => ({
    id,
    account_id: accountId,
    message_id: null,
    mode: 'new',
    to,
    cc,
    bcc,
    subject,
    text,
    include_original: false,
    attachments: picked.map((p) => p.token),
  });
  if (first) saver.known(snapshot());

  $effect(() => {
    const d = snapshot();
    const empty = blank;
    untrack(() => {
      if (busy || !accountId) return;
      if (!empty) {
        // Só o destinatário que veio do contato ainda não é um rascunho.
        if (!saved && d.to === initialTo && !d.text && !d.subject && !d.cc && !d.bcc && !d.attachments.length) return;
        saved = true;
        saver.queue(d);
      } else if (saved) {
        saved = false;
        void saver.drop(id);
      }
    });
  });

  onMount(async () => {
    if (to) textarea?.focus();
    else toField?.focus();
    try {
      accounts = (await mailAccounts()).filter((a) => a.enabled);
      if (!accounts.some((a) => a.id === accountId)) accountId = accounts[0]?.id ?? '';
    } catch (e) {
      error = errorMessage(e);
    }
  });
  let gone = false;
  onDestroy(() => {
    gone = true;
    saver.close();
  });

  async function attach() {
    try {
      picked = [...picked, ...(await attachmentsPick())];
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function unpick(p: PickedAttachment) {
    picked = picked.filter((x) => x.token !== p.token);
    void attachmentDiscard(p.token);
  }

  const visible = $derived({ cc: showCc ? splitAddresses(cc) : [], bcc: showBcc ? splitAddresses(bcc) : [], to: splitAddresses(to) });
  const canSend = $derived(
    !busy && !!accountId && visible.to.length + visible.cc.length + visible.bcc.length > 0 && (text.trim().length > 0 || picked.length > 0),
  );

  async function send() {
    if (!canSend) return;
    if (!picked.length && mentionsAttachment(text) && !(await ask(t('O texto fala em anexo, mas nada foi anexado. Enviar assim mesmo?'), 'Enviar'))) return;
    if (!subject.trim() && !(await ask(t('Enviar sem assunto?'), 'Enviar'))) return;
    busy = true;
    error = null;
    try {
      // Guardado por inteiro antes de sair: se o envio falhar, nada se perde.
      await saver.flush();
      const r = await composeSend({
        message_id: null,
        mode: null,
        account_id: accountId,
        draft_id: id,
        ...visible,
        subject,
        text,
        attachments: picked.map((p) => p.token),
        include_original_attachments: false,
      });
      saved = false;
      draftsChanged.n++;
      onnotice(sendStatus(r.report).text);
      if (!gone) onclose();
    } catch (e) {
      error = errorMessage(e);
      busy = false;
      if (gone) onnotice(t('A mensagem não foi enviada e continua em Rascunhos. {error}', { error }));
    }
  }

  function close() {
    if (saved) onnotice(t('Rascunho guardado. Ele fica no filtro da lista, em Rascunhos.'));
    onclose();
  }

  async function discard() {
    if (!blank && !(await ask(t('Apagar este rascunho?'), 'Apagar', true))) return;
    busy = true;
    await saver.drop(id);
    saved = false;
    onclose();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      void send();
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="conv nm-pane" aria-label={t('Nova mensagem')} {onkeydown}>
  <header class="th">
    <div class="grow"><h2>{t('Nova mensagem')}</h2><p>{from ? t('De {email}', { email: from.settings.email }) : ' '}</p></div>
    <button class="tb" title={t('O rascunho fica guardado no filtro da lista, em Rascunhos')} onclick={close}>{t('Fechar')}</button>
  </header>
  <div class="cmp-fields">
    {#if accounts && accounts.length > 1}
      <div class="cmp-row">
        <label for="nm-from">{t('De')}</label>
        <select id="nm-from" bind:value={accountId} disabled={busy}>
          {#each accounts as a (a.id)}<option value={a.id}>{a.settings.email}</option>{/each}
        </select>
      </div>
    {/if}
    <RecipientField bind:this={toField} id="nm-to" label={t('Para')} bind:value={to} readonly={busy}>
      {#if !showCc}<button type="button" class="cmp-cc" onclick={() => (showCc = true)}>{t('Cc')}</button>{/if}
      {#if !showBcc}<button type="button" class="cmp-cc" title={t('Cópia oculta: os outros não veem')} onclick={() => (showBcc = true)}>{t('Cco')}</button>{/if}
    </RecipientField>
    {#if showCc}<RecipientField id="nm-cc" label={t('Cc')} bind:value={cc} readonly={busy} />{/if}
    {#if showBcc}<RecipientField id="nm-bcc" label={t('Cco')} bind:value={bcc} readonly={busy} />{/if}
    <div class="cmp-row">
      <label for="nm-subj">{t('Assunto')}</label>
      <input id="nm-subj" bind:value={subject} maxlength="900" autocomplete="off" readonly={busy} />
    </div>
  </div>
  <textarea bind:this={textarea} bind:value={text} readonly={busy} placeholder={t('Escreva sua mensagem')} aria-label={t('Mensagem')}></textarea>
  {#if picked.length}
    <div class="cmp-atts">
      {#each picked as p (p.token)}
        <span class="chip">
          <Icon name="file" size={15} />
          <span class="nm">{p.name}</span> <small>{fileSize(p.size)}</small>
          <button type="button" class="x" aria-label={t('Remover {name}', { name: p.name })} onclick={() => unpick(p)}><Icon name="x" size={14} /></button>
        </span>
      {/each}
    </div>
  {/if}
  <div class="cmp-foot">
    <button type="button" class="ib" title={t('Anexar arquivos')} aria-label={t('Anexar arquivos')} onclick={attach} disabled={busy}><Icon name="clip" /></button>
    <span class="cmp-note" class:bad={error} role="status">
      {#if error}{error}{:else if accounts && !accounts.length}{t('Conecte uma conta em Configurações para enviar.')}{:else}{t('A assinatura da conta vai automaticamente.')}{/if}
    </span>
    <button type="button" class="tb" onclick={discard} disabled={busy}>{t('Descartar')}</button>
    <button type="button" class="send" disabled={!canSend} onclick={send} title={t('Enviar (Ctrl+Enter)')}>{busy ? t('Enviando…') : t('Enviar')}</button>
  </div>
</section>
