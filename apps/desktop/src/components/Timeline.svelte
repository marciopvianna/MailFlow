<script lang="ts">
  import { count, marker, t } from '../lib/i18n.svelte';
  import { tick, untrack } from 'svelte';
  import Icon from '../lib/Icon.svelte';
  import InviteCard from './InviteCard.svelte';
  import Composer from './Composer.svelte';
  import MailCard from './MailCard.svelte';
  import MessageMenu, { type MenuItem } from './MessageMenu.svelte';
  import { VarList } from '../lib/virtual';
  import { openMailLink } from '../lib/maillink';
  import { dayLabel, fileSize, sameDay, timeHM } from '../lib/format';
  import { ANDROID, device } from '../lib/platform';
  import { attachmentSave, errorMessage, exportRun, messageFullText, messagesPage, openOriginalWindow, type ConversationSummary, type Invite, type MessageItem } from '../lib/api';

  let {
    conversation,
    focusMessageId = null,
    contextOpen,
    ontogglectx,
    oninvite,
    menuFor,
    ondelete,
    onnotice,
  }: {
    conversation: ConversationSummary;
    focusMessageId?: number | null;
    contextOpen: boolean;
    ontogglectx: () => void;
    oninvite?: (inv: Invite) => void;
    /** Ações da conversa (fixar, acompanhar, mover). */
    menuFor: (c: ConversationSummary) => MenuItem[];
    /** Exclui a mensagem; ausente quando ela já está na Lixeira. */
    ondelete?: (id: number) => void;
    onnotice: (text: string) => void;
  } = $props();

  const FIRST = 20;
  const OLDER = 50;
  const OVERSCAN = 600;
  const MAX_JUMP = 5000;

  // Ordem cronológica (mais antiga primeiro). O servidor devolve da mais nova para a mais antiga.
  let msgs = $state<MessageItem[]>([]);
  let cursor: string | null = null;
  let done = $state(false);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let generation = 0;
  /** Texto completo (com histórico e assinatura) das mensagens expandidas. */
  let full = $state<Record<number, string>>({});

  /** E-mails montados que a pessoa preferiu ler como texto. */
  let asText = $state<Record<number, true>>({});
  /** Mensagens cuja empresa informou como cancelar a inscrição. */
  let unsubscribe = $state<Record<number, boolean>>({});
  const designed = (m: MessageItem) => m.designed !== null && !asText[m.id];

  async function cancelSubscription(id: number) {
    try {
      await openMailLink(id, null);
    } catch (e) {
      onnotice(errorMessage(e));
    }
  }

  async function openOriginal(id: number) {
    // No celular não há segunda janela: o original abre nesta, e Voltar retorna.
    if (ANDROID) {
      location.href = `index.html?original=${id}`;
      return;
    }
    try {
      await openOriginalWindow(id);
    } catch {
      error = t('Não foi possível abrir o e-mail original.');
    }
  }

  async function toggleFull(m: MessageItem) {
    if (full[m.id] !== undefined) {
      delete full[m.id];
      return;
    }
    try {
      full[m.id] = await messageFullText(m.id);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Menu "⋯" aberto: de qual mensagem e preso a qual botão. */
  let menu = $state.raw<{ m: MessageItem; anchor: HTMLElement } | null>(null);

  function toggleMenu(m: MessageItem, e: MouseEvent) {
    menu = menu?.m.id === m.id ? null : { m, anchor: e.currentTarget as HTMLElement };
  }

  let convMenu = $state.raw<HTMLElement | null>(null);

  async function saveAttachment(m: MessageItem, index: number | null) {
    try {
      const n = await attachmentSave(m.id, index);
      if (n > 0) onnotice(n === 1 ? t('Anexo salvo.') : t('{n} anexos salvos.', { n }));
    } catch (e) {
      onnotice(errorMessage(e));
    }
  }

  async function saveEml(id: number) {
    try {
      if (await exportRun({ kind: 'message', id })) onnotice(t('E-mail salvo.'));
    } catch (e) {
      onnotice(errorMessage(e));
    }
  }

  function menuItems(m: MessageItem): MenuItem[] {
    const items: MenuItem[] = [];
    if (m.has_original) {
      items.push(
        { label: t('Responder a todos'), hint: t('padrão'), run: () => composer?.start('reply_all', m.id) },
        { label: t('Responder'), hint: t('só o remetente'), run: () => composer?.start('reply', m.id) },
        { label: t('Encaminhar'), run: () => composer?.start('forward', m.id) },
      );
    }
    if (m.designed !== null) {
      items.push({
        label: asText[m.id] ? t('Mostrar como foi montado') : t('Mostrar só o texto'),
        run: () => {
          if (asText[m.id]) delete asText[m.id];
          else asText[m.id] = true;
        },
      });
    }
    if (m.trimmed && !designed(m)) {
      items.push({
        label: full[m.id] !== undefined ? t('Mostrar só a mensagem') : t('Mostrar texto completo'),
        run: () => toggleFull(m),
      });
    }
    if (m.has_original) {
      items.push({
        label: t('Ver original'),
        title: t('Abrir o e-mail como foi enviado, em outra janela'),
        run: () => openOriginal(m.id),
      });
      items.push({ label: t('Salvar como .eml'), title: t('O e-mail original, para abrir em outro programa'), run: () => void saveEml(m.id) });
      if (ondelete) {
        items.push({
          group: '',
          label: t('Excluir mensagem'),
          title: t('Vai para a Lixeira do servidor'),
          run: () => ondelete(m.id),
        });
      }
    }
    return items;
  }

  const ANSWER = { accepted: ['{name} aceitou o convite', 'Você aceitou o convite'], tentative: ['{name} respondeu talvez ao convite', 'Você respondeu talvez ao convite'], declined: ['{name} recusou o convite', 'Você recusou o convite'] } as const;
  function answerLine(m: MessageItem): string {
    const r = m.invite_reply!;
    const [other, me] = r.response ? ANSWER[r.response] : (['{name} respondeu ao convite', 'Você respondeu ao convite'] as const);
    return m.is_sent ? t(me) : t(other, { name: r.name });
  }
  function counterLine(m: MessageItem): string {
    const c = m.invite_counter!;
    const at = c.all_day ? t('{day}, dia inteiro', { day: dayLabel(c.starts_at) }) : `${dayLabel(c.starts_at)}, ${timeHM(c.starts_at)}`;
    return m.is_sent ? t('Você propôs outro horário: {at}', { at }) : t('{name} propôs outro horário: {at}', { name: c.name, at });
  }
  /** Com convite no cartão, o próprio convite.ics não se repete como anexo. */
  const shownAttachments = (m: MessageItem) =>
    m.attachments
      .map((a, index) => ({ ...a, index }))
      .filter((a) => !((m.invite || m.invite_reply || m.invite_counter) && /\.ics$/i.test(a.name)));

  const list = new VarList(84);
  let version = $state(0);
  let el = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let viewport = $state(600);
  let stick = true;
  let composer = $state<Composer>();
  /** Mensagem mais recente com .eml: alvo padrão de "Responder". */
  const lastMessage = $derived.by(() => {
    for (let i = msgs.length - 1; i >= 0; i--) if (msgs[i].has_original) return msgs[i];
    return null;
  });
  const lastMessageId = $derived(lastMessage?.id ?? null);

  const range = $derived.by(() => {
    void version;
    return list.range(scrollTop, viewport, OVERSCAN);
  });
  const total = $derived.by(() => {
    void version;
    return list.total();
  });
  const offsets = $derived.by(() => {
    void version;
    return list.offsets();
  });

  function groupStart(i: number): boolean {
    if (i === 0 || designed(msgs[i])) return true;
    const a = msgs[i - 1];
    const b = msgs[i];
    return a.sender !== b.sender || a.is_sent !== b.is_sent || b.sent_at - a.sent_at > 600 || !sameDay(a.sent_at, b.sent_at);
  }
  const newDay = (i: number) => i === 0 || !sameDay(msgs[i - 1].sent_at, msgs[i].sent_at);

  // Um único ResizeObserver para todas as linhas visíveis.
  const ro = new ResizeObserver((entries) => {
    let changed = false;
    let above = 0;
    for (const e of entries) {
      const node = e.target as HTMLElement;
      const i = Number(node.dataset.index);
      const h = Math.ceil(e.borderBoxSize?.[0]?.blockSize ?? node.offsetHeight);
      const top = list.offsetOf(i);
      const d = list.set(i, h);
      if (d !== 0) {
        changed = true;
        if (el && top < el.scrollTop) above += d;
      }
    }
    if (!changed) return;
    version++;
    if (!el) return;
    if (stick) {
      tick().then(() => el && (el.scrollTop = el.scrollHeight));
    } else if (above !== 0) {
      el.scrollTop += above;
    }
  });

  function measure(node: HTMLElement) {
    ro.observe(node);
    return { destroy: () => ro.unobserve(node) };
  }

  async function fetchPage(limit: number): Promise<MessageItem[] | null> {
    const gen = generation;
    const page = await messagesPage(conversation.id, cursor, limit);
    if (gen !== generation) return null;
    cursor = page.next_cursor;
    done = page.next_cursor === null;
    return page.items.slice().reverse();
  }

  async function loadInitial() {
    generation++;
    full = {};
    asText = {};
    unsubscribe = {};
    msgs = [];
    cursor = null;
    done = false;
    error = null;
    stick = true;
    list.reset(0);
    version++;
    loading = true;
    try {
      const older = await fetchPage(FIRST);
      if (!older) return;
      msgs = older;
      list.reset(older.length);
      version++;
      await tick();
      if (el) el.scrollTop = el.scrollHeight;
      // Um e-mail montado se lê do começo.
      if (msgs.length && designed(msgs[msgs.length - 1])) toStart(msgs.length - 1);
      if (focusMessageId !== null) await jumpTo(focusMessageId);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  }

  async function loadOlder(): Promise<number> {
    if (loading || done || !el) return 0;
    loading = true;
    try {
      const older = await fetchPage(OLDER);
      if (!older || older.length === 0) return 0;
      const prev = el.scrollTop;
      const added = list.prepend(older.length);
      msgs = older.concat(msgs);
      version++;
      await tick();
      el.scrollTop = prev + added;
      scrollTop = el.scrollTop;
      return older.length;
    } catch (e) {
      error = errorMessage(e);
      return 0;
    } finally {
      loading = false;
    }
  }

  function toStart(i: number) {
    if (!el) return;
    stick = false;
    el.scrollTop = list.offsetOf(i);
    scrollTop = el.scrollTop;
  }

  async function jumpTo(messageId: number) {
    let idx = msgs.findIndex((m) => m.id === messageId);
    while (idx < 0 && !done && msgs.length < MAX_JUMP) {
      if ((await loadOlder()) === 0) break;
      idx = msgs.findIndex((m) => m.id === messageId);
    }
    if (idx < 0 || !el) return;
    stick = false;
    el.scrollTop = Math.max(0, list.offsetOf(idx) - 80);
    scrollTop = el.scrollTop;
  }

  /** Usado pelo benchmark: carrega a conversa inteira rolando para o topo. */
  export async function loadAll(): Promise<number> {
    while (!done) {
      if (el) el.scrollTop = 0;
      if ((await loadOlder()) === 0 && !done) await new Promise((r) => setTimeout(r, 10));
      await new Promise(requestAnimationFrame);
    }
    return msgs.length;
  }

  $effect(() => {
    void conversation.id;
    untrack(() => loadInitial());
  });

  $effect(() => {
    const id = focusMessageId;
    if (id !== null) untrack(() => msgs.length > 0 && jumpTo(id));
  });

  // O compositor cresceu ou encolheu: quem estava no fim continua no fim.
  $effect(() => {
    void viewport;
    untrack(() => {
      if (stick && el) el.scrollTop = el.scrollHeight;
    });
  });

  $effect(() => () => ro.disconnect());

  function onscroll() {
    if (!el) return;
    menu = null;
    scrollTop = el.scrollTop;
    // O e-mail montado ainda cresce depois de aberto: não puxa para o fim dele.
    stick = el.scrollHeight - el.scrollTop - el.clientHeight < 8 && !(msgs.length && designed(msgs[msgs.length - 1]));
    if (scrollTop < 400) loadOlder();
  }

</script>

{#snippet options(m: MessageItem)}
  {#if m.trimmed || m.has_original}
    <button
      class="ib mopt"
      title={t('Opções da mensagem')}
      aria-label={t('Opções da mensagem')}
      aria-haspopup="menu"
      aria-expanded={menu?.m.id === m.id}
      onclick={(e) => toggleMenu(m, e)}
    >
      <Icon name="more" size={18} />
    </button>
  {/if}
{/snippet}

<section class="conv" aria-label={t('Conversa')}>
  <header class="th">
    <div class="grow">
      <h2>{marker(conversation.title)}</h2>
      <p>{marker(conversation.participants)}, {count(conversation.msg_count, '1 mensagem', '{n} mensagens')}</p>
    </div>
    <button class="ib" title={t('Opções da conversa')} aria-label={t('Opções da conversa')} aria-haspopup="menu" aria-expanded={convMenu !== null}
      onclick={(e) => (convMenu = convMenu ? null : e.currentTarget)}><Icon name="more" /></button>
    {#if !ANDROID}
      <button class="ib" title={contextOpen ? t('Ocultar detalhes') : t('Mostrar detalhes')} aria-pressed={contextOpen} onclick={ontogglectx}>
        <Icon name="panel" />
      </button>
    {/if}
  </header>

  <div class="tl" bind:this={el} bind:clientHeight={viewport} {onscroll} role="log" aria-label={t('Mensagens')}>
    {#if error}<div class="tl-empty" role="alert">{error}</div>{/if}
    {#if !done && msgs.length > 0}<div class="top-loader">{t('Carregando mensagens anteriores…')}</div>{/if}
    <div class="spacer-box" style:height="{total}px">
      {#each msgs.slice(range.start, range.end) as m, k (m.id)}
        {@const i = range.start + k}
        {@const atts = shownAttachments(m)}
        <div class="row" data-index={i} use:measure style:transform="translateY({offsets[i]}px)">
          {#if newDay(i)}<div class="day">{dayLabel(m.sent_at)}</div>{/if}
          <div class="m" class:me={m.is_sent} class:dz={designed(m)}>
            {#if groupStart(i)}
              <div class="mh">
                {#if !m.is_sent}<b>{marker(m.sender)}</b>{/if}{#if m.designed}<span class="via">{t('via {domain}', { domain: m.designed })}</span>{/if}<time>{timeHM(m.sent_at)}</time>{#if designed(m)}{@render options(m)}{/if}
              </div>
            {/if}
            {#if m.invite_counter}
              <div class="bw"><div class="ev" title={t('Quem organiza a reunião decide; nada muda na Agenda')}><Icon name="cal" size={14} />{counterLine(m)}</div></div>
            {/if}
            {#if m.invite_reply}
              <div class="bw">
                <div class="ev">
                  <Icon name={m.invite_reply.response === 'declined' ? 'x' : 'check'} size={14} />{answerLine(m)}
                  {#if full[m.id] !== undefined}
                    <button class="lnk" onclick={() => toggleFull(m)}>{t('Ocultar mensagem')}</button>
                  {:else if m.body}
                    <button class="lnk" onclick={() => toggleFull(m)}>{t('Ver mensagem')}</button>
                  {/if}
                </div>{@render options(m)}
              </div>
              {#if full[m.id] !== undefined}<div class="bw"><div class="bb">{full[m.id]}</div></div>{/if}
            {:else if designed(m)}
              <MailCard id={m.id} {onnotice} onmeta={(o) => (unsubscribe[m.id] = o.unsubscribe)} />
            {:else if m.body}
              <div class="bw"><div class="bb">{full[m.id] ?? m.body}</div>{@render options(m)}</div>
            {/if}
            {#if atts.length}
              <div class="bw">
                <div class="atl">
                  {#each atts as a (a.index)}
                    <div class="att">
                      <span class="doc"><Icon name="file" size={26} /></span>
                      <div><b title={a.name}>{a.name}</b><small>{fileSize(a.size)}</small></div>
                      {#if m.has_original}
                        <button class="ib" title={t('Salvar no {device}', { device: device() })} aria-label={t('Salvar {name}', { name: a.name })} onclick={() => saveAttachment(m, a.index)}><Icon name="save" /></button>
                      {/if}
                    </div>
                  {/each}
                  {#if atts.length > 1 && m.has_original}
                    <button class="lnk" onclick={() => saveAttachment(m, null)}>{t('Salvar os {n} anexos', { n: atts.length })}</button>
                  {/if}
                </div>
                {#if !m.body && !m.invite_reply && !designed(m)}{@render options(m)}{/if}
              </div>
            {:else if !m.body && !m.invite_reply && !designed(m)}
              <div class="bw">{@render options(m)}</div>
            {/if}
          </div>
          {#if m.invite}<InviteCard invite={m.invite} onchange={oninvite} />{/if}
        </div>
      {/each}
    </div>
    {#if done && msgs.length === 0 && !loading && !error}<div class="tl-empty">{t('Sem mensagens.')}</div>{/if}
  </div>

  {#if menu}
    {#key menu}
      <MessageMenu anchor={menu.anchor} items={menuItems(menu.m)} onclose={() => (menu = null)} />
    {/key}
  {/if}

  {#if convMenu}
    <MessageMenu anchor={convMenu} items={menuFor(conversation)} label={t('Opções da conversa')} onclose={() => (convMenu = null)} />
  {/if}

  <Composer bind:this={composer} conversationId={conversation.id} {lastMessageId} {onnotice}
    compact={lastMessage !== null && designed(lastMessage)}
    onunsubscribe={lastMessage && unsubscribe[lastMessage.id] ? () => cancelSubscription(lastMessage.id) : undefined} />
</section>
