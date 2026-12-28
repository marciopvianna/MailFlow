<script lang="ts">
  import { t, type Key } from '../lib/i18n.svelte';
  import { onDestroy, tick, untrack } from 'svelte';
  // Compositor da conversa (Fase 3, ADR 0012): responder, responder a todos
  // e encaminhar. A UI manda só a mensagem de origem, o modo e o que foi
  // digitado; citação, cabeçalhos e anexos do original saem do backend.
  import { ask } from '../lib/ask';
  import Icon from '../lib/Icon.svelte';
  import MessageMenu, { type MenuItem } from './MessageMenu.svelte';
  import RecipientField from './RecipientField.svelte';
  import { fileSize } from '../lib/format';
  import { mentionsAttachment, sendStatus, splitAddresses } from '../lib/compose';
  import { DraftSaver, draftsChanged } from '../lib/drafts.svelte';
  import {
    attachmentDiscard,
    attachmentsPick,
    composePrepare,
    composeSend,
    draftForConversation,
    errorMessage,
    type ComposeInit,
    type ComposeMode,
    type ComposeRequest,
    type DraftInput,
    type PickedAttachment,
  } from '../lib/api';

  let {
    conversationId,
    /** Mensagem mais recente com .eml (alvo padrão de "Responder"). */
    lastMessageId,
    onnotice,
    compact = false,
    onunsubscribe,
  }: {
    conversationId: number;
    lastMessageId: number | null;
    onnotice: (text: string) => void;
    /** Depois de um aviso ou oferta: só botões, até a pessoa querer responder. */
    compact?: boolean;
    onunsubscribe?: () => void;
  } = $props();

  const MODES: [ComposeMode, Key, Key?][] = [
    ['reply_all', 'Responder a todos', 'padrão'],
    ['reply', 'Responder', 'só o remetente'],
    ['forward', 'Encaminhar'],
  ];
  const DEFAULT_MODE: ComposeMode = 'reply_all';

  let mode = $state<ComposeMode>(DEFAULT_MODE);
  let target = $state<number | null>(null);
  let init = $state<ComposeInit | null>(null);
  /** Destinatários à vista. Sem eles à vista, não se envia. */
  let open = $state(false);
  let to = $state('');
  let cc = $state('');
  let showCc = $state(false);
  let bcc = $state('');
  let showBcc = $state(false);
  let subject = $state('');
  let text = $state('');
  let picked = $state<PickedAttachment[]>([]);
  let includeOriginal = $state(true);
  let busy = $state(false);
  let status = $state<{ ok: boolean; text: string } | null>(null);
  let textarea = $state<HTMLTextAreaElement>();
  let menuAnchor = $state.raw<HTMLElement | null>(null);
  /** Descarta respostas de um preparo que já não vale (trocou a conversa ou o modo). */
  let prepareGen = 0;
  let preparing = false;
  /** Rascunho desta resposta no banco (ADR 0015). */
  let draftId: string | null = null;
  /** Veio do banco: ao abrir, valem os destinatários guardados, não os do preparo. */
  let restored = false;
  const saver = new DraftSaver((text) => (status = { ok: false, text }));
  /** Saiu da tela com um envio em andamento: o resultado vira aviso. */
  let gone = false;
  /** Leitura do rascunho da conversa: escrever espera por ela. */
  let restoring: Promise<void> = Promise.resolve();
  onDestroy(() => {
    gone = true;
    saver.close();
  });

  const modeLabel = $derived(t(MODES.find(([m]) => m === mode)![1]));
  const menuItems = $derived(
    MODES.map(([m, label, hint]): MenuItem => ({ label: t(label), hint: hint && t(hint), checked: mode === m, run: () => void choose(m) })),
  );

  const dirty = $derived(text.trim().length > 0 || picked.length > 0);

  /**
   * Guarda modo e destinatários junto com o texto: uma resposta escrita para
   * uma pessoa não pode voltar endereçada a todos.
   */
  function keepDraft() {
    if (busy || target === null) return;
    if (dirty) {
      draftId ??= crypto.randomUUID();
      const d: DraftInput = {
        id: draftId,
        account_id: null,
        message_id: target,
        mode,
        to,
        cc,
        bcc,
        subject,
        text,
        include_original: includeOriginal,
        attachments: picked.map((p) => p.token),
      };
      saver.queue(d);
    } else if (draftId) {
      void saver.drop(draftId);
      draftId = null;
    }
  }

  $effect(() => {
    void [dirty, target, mode, to, cc, bcc, subject, text, includeOriginal, picked, busy];
    untrack(keepDraft);
  });

  $effect(() => {
    const id = conversationId;
    untrack(() => {
      if (id === shownFor) return;
      if (shownFor) void saver.flush();
      shownFor = id;
      reset();
      restoring = restore(id);
    });
  });
  let shownFor = 0;

  async function restore(id: number) {
    try {
      await saver.flush();
      const d = await draftForConversation(id);
      // Trocou de conversa ou já começou a escrever: o rascunho continua em "Rascunhos".
      if (!d || d.mode === 'new' || conversationId !== id || dirty || open || draftId) return;
      ({ mode, to, cc, bcc, subject, text } = { ...d, mode: d.mode });
      target = d.message_id;
      showCc = !!cc.trim();
      showBcc = !!bcc.trim();
      includeOriginal = d.include_original;
      picked = d.attachments;
      draftId = d.id;
      restored = !!(to.trim() || cc.trim() || bcc.trim());
      if (d.missing.length) {
        status = { ok: false, text: t('Anexo não encontrado: {x}. Anexe de novo se precisar.', { x: d.missing.join(', ') }) };
      }
      // Só uma edição regrava: a referência a um anexo que sumiu não se perde ao abrir.
      saver.known({
        id: d.id,
        account_id: null,
        message_id: target,
        mode,
        to,
        cc,
        bcc,
        subject,
        text,
        include_original: includeOriginal,
        attachments: picked.map((p) => p.token),
      });
    } catch (e) {
      status = { ok: false, text: errorMessage(e) };
    }
  }

  function reset() {
    prepareGen++;
    preparing = false;
    draftId = null;
    restored = false;
    mode = DEFAULT_MODE;
    target = null;
    init = null;
    open = false;
    menuAnchor = null;
    to = '';
    cc = '';
    showCc = false;
    bcc = '';
    showBcc = false;
    subject = '';
    text = '';
    picked = [];
    includeOriginal = true;
    status = null;
  }

  /** Fecha sem perder nada; sem conteúdo, volta ao padrão. */
  function close() {
    if (text.trim() || picked.length) {
      prepareGen++;
      preparing = false;
      open = false;
    } else reset();
  }

  /** `keep`: mantém os destinatários e o assunto do rascunho. */
  async function prepare(m: ComposeMode, messageId: number, keep = false) {
    const gen = ++prepareGen;
    preparing = true;
    status = null;
    // O que foi pedido vale mesmo se o preparo falhar e for refeito depois.
    if (!init) {
      mode = m;
      target = messageId;
    }
    try {
      const r = await composePrepare(messageId, m);
      if (gen !== prepareGen) return;
      mode = m;
      target = messageId;
      init = r;
      if (keep) {
        restored = false;
      } else {
        to = r.to.join(', ');
        cc = r.cc.join(', ');
        showCc = r.cc.length > 0;
        subject = r.subject;
      }
      open = true;
    } catch (e) {
      if (gen === prepareGen) status = { ok: false, text: errorMessage(e) };
    } finally {
      if (gen === prepareGen) preparing = false;
    }
  }

  /** Chamado pelo menu de cada mensagem. */
  export async function start(m: ComposeMode, messageId: number) {
    await restoring;
    await prepare(m, messageId);
    await tick();
    textarea?.focus();
  }

  async function ensurePrepared() {
    await restoring;
    if (open || preparing) return;
    const id = target ?? lastMessageId;
    if (init) open = true;
    else if (id !== null) await prepare(mode, id, restored);
  }

  async function choose(m: ComposeMode) {
    await restoring;
    const id = target ?? lastMessageId;
    if (id !== null) await prepare(m, id);
    textarea?.focus();
  }

  async function attach() {
    const id = conversationId;
    try {
      const files = await attachmentsPick();
      if (gone || conversationId !== id) {
        // O diálogo ficou aberto e a conversa mudou: o arquivo não vai para a errada.
        for (const f of files) void attachmentDiscard(f.token);
        if (files.length) onnotice(t('Você mudou de conversa; os arquivos não foram anexados.'));
        return;
      }
      picked = [...picked, ...files];
    } catch (e) {
      status = { ok: false, text: errorMessage(e) };
    }
  }

  function unpick(p: PickedAttachment) {
    picked = picked.filter((x) => x.token !== p.token);
    void attachmentDiscard(p.token);
  }

  /** Só vale o que está à vista. */
  const visible = $derived({
    to: splitAddresses(to),
    cc: showCc ? splitAddresses(cc) : [],
    bcc: showBcc ? splitAddresses(bcc) : [],
  });

  const canSend = $derived(
    !busy && open && init !== null && target !== null && visible.to.length + visible.cc.length + visible.bcc.length > 0 && (text.trim().length > 0 || mode === 'forward'),
  );

  async function send() {
    if (!canSend || target === null) return;
    const originals = mode === 'forward' && includeOriginal && init!.original_attachments.length > 0;
    if (!picked.length && !originals && mentionsAttachment(text) && !(await ask(t('O texto fala em anexo, mas nada foi anexado. Enviar assim mesmo?'), 'Enviar'))) return;
    const sentFrom = conversationId;
    // Montado antes de qualquer espera: trocar de conversa não muda o que sai.
    const req: ComposeRequest = {
      message_id: target,
      mode,
      draft_id: draftId,
      ...visible,
      subject,
      text,
      attachments: picked.map((p) => p.token),
      include_original_attachments: mode === 'forward' && includeOriginal,
    };
    busy = true;
    status = null;
    try {
      // Guardado por inteiro antes de sair: se o envio falhar, nada se perde.
      await saver.flush();
      const r = await composeSend(req);
      draftsChanged.n++;
      const result = sendStatus(r.report);
      if (gone || conversationId !== sentFrom) {
        onnotice(result.text);
        return;
      }
      reset();
      status = result;
    } catch (e) {
      if (gone || conversationId !== sentFrom) onnotice(t('A resposta não foi enviada e continua em Rascunhos. {errorMessage}', { errorMessage: errorMessage(e) }));
      else status = { ok: false, text: errorMessage(e) };
    } finally {
      busy = false;
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      void send();
    }
  }
</script>

{#if lastMessageId === null}
  <div class="cmp">
    <div class="cmp-note">{t('Responder e encaminhar funcionam nas conversas de contas conectadas.')}</div>
  </div>
{:else if compact && !open && !dirty && !status}
  <div class="cmp cmp-min">
    {#if onunsubscribe}<button type="button" class="rb" onclick={onunsubscribe}>{t('Cancelar inscrição')}</button>{/if}
    <button type="button" class="rb" onclick={() => void start('reply', lastMessageId!)}><Icon name="reply" size={18} />{t('Responder')}</button>
  </div>
{:else}
  <div class="cmp">
    <div class="cmp-box" class:open>
      {#if open && init}
        <div class="cmp-head">
          <span>{modeLabel}</span>
          <button type="button" class="ib cmp-close" title={t('Fechar (o rascunho fica guardado)')} aria-label={t('Fechar')} onclick={close}>
            <Icon name="x" size={16} />
          </button>
        </div>
        <div class="cmp-fields">
          <RecipientField id="cmp-to" label={t('Para')} bind:value={to} readonly={busy}>
            {#if !showCc}<button type="button" class="cmp-cc" onclick={() => (showCc = true)}>{t('Cc')}</button>{/if}
            {#if !showBcc}<button type="button" class="cmp-cc" title={t('Cópia oculta: os outros não veem')} onclick={() => (showBcc = true)}>{t('Cco')}</button>{/if}
          </RecipientField>
          {#if showCc}<RecipientField id="cmp-cc" label={t('Cc')} bind:value={cc} readonly={busy} />{/if}
          {#if showBcc}<RecipientField id="cmp-bcc" label={t('Cco')} bind:value={bcc} readonly={busy} />{/if}
          {#if mode === 'forward'}
            <div class="cmp-row">
              <label for="cmp-subj">{t('Assunto')}</label>
              <input id="cmp-subj" bind:value={subject} autocomplete="off" />
            </div>
          {/if}
        </div>
      {/if}

      <textarea
        bind:this={textarea}
        rows="1"
        placeholder={open ? t('Escreva sua mensagem') : `${modeLabel}…`}
        aria-label={t('Mensagem')}
        bind:value={text}
        readonly={busy}
        onfocus={ensurePrepared}
        oninput={ensurePrepared}
        {onkeydown}
      ></textarea>

      {#if picked.length || (mode === 'forward' && init?.original_attachments.length)}
        <div class="cmp-atts">
          {#if mode === 'forward' && init?.original_attachments.length}
            <label class="chip">
              <input type="checkbox" bind:checked={includeOriginal} />
              {init.original_attachments.length === 1
                ? t('Anexo do original: {x}', { x: init.original_attachments[0].name })
                : t('{n} anexos do original', { n: init.original_attachments.length })}
            </label>
          {/if}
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
        <button type="button" class="ib" title={t('Anexar arquivos')} aria-label={t('Anexar arquivos')} onclick={attach}><Icon name="clip" /></button>
        <button
          type="button"
          class="ib cmp-mode"
          title={t('Responder a todos, responder ou encaminhar')}
          aria-label={t('Tipo de envio: {modeLabel}', { modeLabel })}
          aria-haspopup="menu"
          aria-expanded={menuAnchor !== null}
          onclick={(e) => (menuAnchor = menuAnchor ? null : e.currentTarget)}
        ><Icon name="more" /></button>
        {#if status}
          <span class="cmp-note" class:bad={!status.ok} role="status">{status.text}</span>
        {:else if open && init}
          <span class="cmp-note" title={t('De {from}. A citação e a assinatura vão automaticamente.', { from: init.from })}> {t('De {from}, com citação e assinatura', { from: init.from })} </span>
        {:else}
          <span class="cmp-note">{text.trim() ? t('Rascunho: {mode}', { mode: modeLabel }) : ''}</span>
        {/if}
        <button type="button" class="send" disabled={!canSend} onclick={send} title={t('Enviar (Ctrl+Enter)')}>{busy ? t('Enviando…') : t('Enviar')}</button>
      </div>
    </div>
  </div>
  {#if menuAnchor}
    <MessageMenu anchor={menuAnchor} items={menuItems} label={t('Tipo de envio')} onclose={() => (menuAnchor = null)} />
  {/if}
{/if}
