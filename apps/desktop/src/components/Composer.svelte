<script lang="ts">
  import { untrack } from 'svelte';
  // Compositor da conversa (Fase 3, ADR 0012): responder, responder a todos
  // e encaminhar. A UI manda só a mensagem de origem, o modo e o que foi
  // digitado; citação, cabeçalhos e anexos do original saem do backend.
  import Icon from '../lib/Icon.svelte';
  import MessageMenu, { type MenuItem } from './MessageMenu.svelte';
  import { fileSize } from '../lib/format';
  import {
    attachmentDiscard,
    attachmentsPick,
    composePrepare,
    composeSend,
    errorMessage,
    type ComposeInit,
    type ComposeMode,
    type PickedAttachment,
  } from '../lib/api';

  let {
    conversationId,
    /** Mensagem mais recente com .eml (alvo padrão de "Responder"). */
    lastMessageId,
  }: { conversationId: number; lastMessageId: number | null } = $props();

  const MODES: [ComposeMode, string, string?][] = [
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

  const modeLabel = $derived(MODES.find(([m]) => m === mode)![1]);
  const menuItems = $derived(
    MODES.map(([m, label, hint]): MenuItem => ({ label, hint, checked: mode === m, run: () => void choose(m) })),
  );

  /**
   * Rascunho por conversa (só nesta sessão). Guarda também modo e
   * destinatários: uma resposta escrita para uma pessoa não pode voltar
   * endereçada a todos.
   */
  interface Draft {
    mode: ComposeMode;
    target: number | null;
    init: ComposeInit | null;
    to: string;
    cc: string;
    showCc: boolean;
    subject: string;
    text: string;
    includeOriginal: boolean;
  }
  const drafts = new Map<number, Draft>();
  let shownFor = 0;

  $effect(() => {
    const id = conversationId;
    untrack(() => {
      if (id === shownFor) return;
      if (shownFor) {
        if (text.trim()) drafts.set(shownFor, { mode, target, init, to, cc, showCc, subject, text, includeOriginal });
        else drafts.delete(shownFor);
      }
      shownFor = id;
      reset();
      const d = drafts.get(id);
      if (d) ({ mode, target, init, to, cc, showCc, subject, text, includeOriginal } = d);
    });
  });

  function reset() {
    for (const p of picked) void attachmentDiscard(p.token);
    prepareGen++;
    preparing = false;
    mode = DEFAULT_MODE;
    target = null;
    init = null;
    open = false;
    menuAnchor = null;
    to = '';
    cc = '';
    showCc = false;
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

  async function prepare(m: ComposeMode, messageId: number) {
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
      to = r.to.join(', ');
      cc = r.cc.join(', ');
      showCc = r.cc.length > 0;
      subject = r.subject;
      open = true;
    } catch (e) {
      if (gen === prepareGen) status = { ok: false, text: errorMessage(e) };
    } finally {
      if (gen === prepareGen) preparing = false;
    }
  }

  /** Chamado pelo menu de cada mensagem. */
  export async function start(m: ComposeMode, messageId: number) {
    await prepare(m, messageId);
    textarea?.focus();
  }

  async function ensurePrepared() {
    if (open || preparing) return;
    const id = target ?? lastMessageId;
    if (init) open = true;
    else if (id !== null) await prepare(mode, id);
  }

  async function choose(m: ComposeMode) {
    const id = target ?? lastMessageId;
    if (id !== null) await prepare(m, id);
    textarea?.focus();
  }

  async function attach() {
    try {
      picked = [...picked, ...(await attachmentsPick())];
    } catch (e) {
      status = { ok: false, text: errorMessage(e) };
    }
  }

  function unpick(p: PickedAttachment) {
    picked = picked.filter((x) => x.token !== p.token);
    void attachmentDiscard(p.token);
  }

  const split = (s: string) =>
    s
      .split(/[,;]/)
      .map((x) => x.trim())
      .filter(Boolean);

  const canSend = $derived(
    !busy && open && init !== null && target !== null && split(to).length > 0 && (text.trim().length > 0 || mode === 'forward'),
  );

  async function send() {
    if (!canSend || target === null) return;
    const sentFrom = conversationId;
    busy = true;
    status = null;
    try {
      const r = await composeSend({
        message_id: target,
        mode,
        to: split(to),
        cc: showCc ? split(cc) : [],
        subject,
        text,
        attachments: picked.map((p) => p.token),
        include_original_attachments: mode === 'forward' && includeOriginal,
      });
      const q = r.report;
      const msg = q.accepted
        ? q.sent_copy_failed
          ? 'Aceita pelo servidor. A cópia em Enviados falhou; a cópia local está guardada.'
          : 'Aceita pelo servidor de envio.'
        : q.uncertain
          ? 'Envio incerto: a conexão caiu depois do envio. Confira em Configurações → Contas antes de reenviar.'
          : q.failed
            ? 'O servidor recusou o envio. Detalhes em Configurações → Contas.'
            : 'Na fila: nova tentativa automática em instantes.';
      drafts.delete(sentFrom);
      if (conversationId !== sentFrom) return; // outra conversa já está na tela
      picked = [];
      const keep = { ok: q.accepted > 0 || q.retry_later > 0, text: msg };
      reset();
      status = keep;
    } catch (e) {
      status = { ok: false, text: errorMessage(e) };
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
    <div class="cmp-note">Responder e encaminhar funcionam nas conversas de contas conectadas.</div>
  </div>
{:else}
  <div class="cmp">
    <div class="cmp-box" class:open>
      {#if open && init}
        <div class="cmp-head">
          <span>{modeLabel}</span>
          <button type="button" class="ib cmp-close" title="Fechar (o rascunho fica guardado)" aria-label="Fechar" onclick={close}>
            <Icon name="x" size={16} />
          </button>
        </div>
        <div class="cmp-fields">
          <div class="cmp-row">
            <label for="cmp-to">Para</label>
            <input id="cmp-to" bind:value={to} autocomplete="off" spellcheck="false" placeholder="nome@exemplo.com" />
            {#if !showCc}<button type="button" class="cmp-cc" onclick={() => (showCc = true)}>Cc</button>{/if}
          </div>
          {#if showCc}
            <div class="cmp-row">
              <label for="cmp-cc">Cc</label>
              <input id="cmp-cc" bind:value={cc} autocomplete="off" spellcheck="false" />
            </div>
          {/if}
          {#if mode === 'forward'}
            <div class="cmp-row">
              <label for="cmp-subj">Assunto</label>
              <input id="cmp-subj" bind:value={subject} autocomplete="off" />
            </div>
          {/if}
        </div>
      {/if}

      <textarea
        bind:this={textarea}
        rows="1"
        placeholder={open ? 'Escreva sua mensagem' : `${modeLabel}…`}
        aria-label="Mensagem"
        bind:value={text}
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
                ? `Anexo do original: ${init.original_attachments[0].name}`
                : `${init.original_attachments.length} anexos do original`}
            </label>
          {/if}
          {#each picked as p (p.token)}
            <span class="chip">
              <Icon name="file" size={15} />
              <span class="nm">{p.name}</span> <small>{fileSize(p.size)}</small>
              <button type="button" class="x" aria-label="Remover {p.name}" onclick={() => unpick(p)}><Icon name="x" size={14} /></button>
            </span>
          {/each}
        </div>
      {/if}

      <div class="cmp-foot">
        <button type="button" class="ib" title="Anexar arquivos" aria-label="Anexar arquivos" onclick={attach}><Icon name="clip" /></button>
        <button
          type="button"
          class="ib cmp-mode"
          title="Responder a todos, responder ou encaminhar"
          aria-label="Tipo de envio: {modeLabel}"
          aria-haspopup="menu"
          aria-expanded={menuAnchor !== null}
          onclick={(e) => (menuAnchor = menuAnchor ? null : e.currentTarget)}
        ><Icon name="more" /></button>
        {#if status}
          <span class="cmp-note" class:bad={!status.ok} role="status">{status.text}</span>
        {:else if open && init}
          <span class="cmp-note" title="De {init.from}. A citação e a assinatura vão automaticamente.">
            De {init.from}, com citação e assinatura
          </span>
        {:else}
          <span class="cmp-note">{text.trim() ? `Rascunho: ${modeLabel}` : ''}</span>
        {/if}
        <button type="button" class="send" disabled={!canSend} onclick={send} title="Enviar (Ctrl+Enter)">{busy ? 'Enviando…' : 'Enviar'}</button>
      </div>
    </div>
  </div>
  {#if menuAnchor}
    <MessageMenu anchor={menuAnchor} items={menuItems} label="Tipo de envio" onclose={() => (menuAnchor = null)} />
  {/if}
{/if}
