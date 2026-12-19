<script lang="ts">
  // Compositor da conversa (Fase 3, ADR 0012): responder, responder a todos
  // e encaminhar. A UI manda só a mensagem de origem, o modo e o que foi
  // digitado; citação, cabeçalhos e anexos do original saem do backend.
  import Icon from '../lib/Icon.svelte';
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

  const MODES: [ComposeMode, string][] = [
    ['reply', 'Responder'],
    ['reply_all', 'Responder a todos'],
    ['forward', 'Encaminhar'],
  ];

  let mode = $state<ComposeMode>('reply');
  let target = $state<number | null>(null);
  let init = $state<ComposeInit | null>(null);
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
  /** Texto em andamento por conversa (só nesta sessão). */
  const drafts = new Map<number, string>();
  let shownFor = 0;

  $effect(() => {
    const id = conversationId;
    if (id !== shownFor) {
      if (shownFor) drafts.set(shownFor, text);
      shownFor = id;
      reset(drafts.get(id) ?? '');
    }
  });

  function reset(keepText = '') {
    for (const p of picked) void attachmentDiscard(p.token);
    mode = 'reply';
    target = null;
    init = null;
    to = '';
    cc = '';
    showCc = false;
    subject = '';
    text = keepText;
    picked = [];
    includeOriginal = true;
    status = null;
  }

  async function prepare(m: ComposeMode, messageId: number) {
    status = null;
    try {
      const r = await composePrepare(messageId, m);
      mode = m;
      target = messageId;
      init = r;
      to = r.to.join(', ');
      cc = r.cc.join(', ');
      showCc = r.cc.length > 0;
      subject = r.subject;
    } catch (e) {
      status = { ok: false, text: errorMessage(e) };
    }
  }

  /** Chamado pelos botões de cada mensagem e pelas abas do compositor. */
  export async function start(m: ComposeMode, messageId: number) {
    await prepare(m, messageId);
    textarea?.focus();
  }

  async function ensurePrepared() {
    if (!init && lastMessageId !== null) await prepare(mode, lastMessageId);
  }

  async function switchMode(m: ComposeMode) {
    const id = target ?? lastMessageId;
    if (id !== null) await prepare(m, id);
  }

  async function choose(m: ComposeMode) {
    await switchMode(m);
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
    !busy && target !== null && split(to).length > 0 && (text.trim().length > 0 || mode === 'forward'),
  );

  async function send() {
    if (!canSend || target === null) return;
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
      picked = [];
      text = '';
      drafts.delete(conversationId);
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
    <div class="cmp-box" class:open={init !== null}>
      <div class="cmp-head">
        <div class="cmp-tabs" role="group" aria-label="Tipo de envio">
          {#each MODES as [m, label] (m)}
            <button type="button" aria-pressed={init !== null && mode === m} onclick={() => choose(m)}>{label}</button>
          {/each}
        </div>
        {#if init}
          <button type="button" class="ib cmp-close" title="Fechar (o texto fica guardado)" aria-label="Fechar" onclick={() => reset(text)}>
            <Icon name="x" size={16} />
          </button>
        {/if}
      </div>

      {#if init}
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
        placeholder={init ? 'Escreva sua mensagem' : 'Escreva uma resposta…'}
        aria-label="Mensagem"
        bind:value={text}
        onfocus={ensurePrepared}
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
        {#if status}
          <span class="cmp-note" class:bad={!status.ok} role="status">{status.text}</span>
        {:else if init}
          <span class="cmp-note" title="De {init.from}. A citação e a assinatura vão automaticamente.">
            De {init.from}, com citação e assinatura
          </span>
        {:else}
          <span class="cmp-note"></span>
        {/if}
        <button type="button" class="send" disabled={!canSend} onclick={send} title="Enviar (Ctrl+Enter)">{busy ? 'Enviando…' : 'Enviar'}</button>
      </div>
    </div>
  </div>
{/if}
