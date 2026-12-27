<script lang="ts">
  import { count, marker, t } from '../lib/i18n.svelte';
  // Contatos tirados das mensagens guardadas (ADR 0016). Nada é digitado
  // aqui nem enviado a lugar nenhum.
  import { untrack } from 'svelte';
  import Icon from '../lib/Icon.svelte';
  import { fixedRange } from '../lib/virtual';
  import { listTime, personInitials, personTint } from '../lib/format';
  import { contactConversations, contactsList, errorMessage, type Contact, type ConversationSummary } from '../lib/api';

  let {
    refreshKey,
    onopen,
    onwrite,
    open: isOpen = $bindable(false),
  }: {
    /** Muda quando as conversas são refeitas. */
    refreshKey: number;
    onopen: (conversationId: number) => void;
    onwrite: (c: Contact) => void;
    /** Há um contato aberto (no celular, ele cobre a lista). */
    open?: boolean;
  } = $props();

  const ROW = 60;
  const PAGE = 100;

  let q = $state('');
  let talked = $state(true);
  let items = $state<Contact[]>([]);
  let cursor: string | null = null;
  let done = $state(false);
  let error = $state<string | null>(null);
  let loading = false;
  let gen = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let scroller = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let viewport = $state(600);
  let selected = $state<Contact | null>(null);
  let convs = $state<ConversationSummary[] | null>(null);

  $effect(() => {
    isOpen = !!selected;
  });
  export function close() {
    selected = null;
  }

  const range = $derived(fixedRange(scrollTop, viewport, ROW, items.length));
  const label = (c: Contact) => c.name || c.address;

  async function loadMore() {
    if (loading || done) return;
    loading = true;
    const g = gen;
    try {
      const p = await contactsList(q, talked, cursor, PAGE);
      if (g !== gen) return;
      items = items.concat(p.items);
      cursor = p.next_cursor;
      done = p.next_cursor === null;
      error = null;
    } catch (e) {
      if (g === gen) error = errorMessage(e);
    } finally {
      if (g === gen) loading = false;
    }
  }

  function reload() {
    gen++;
    items = [];
    cursor = null;
    done = false;
    loading = false;
    if (scroller) scroller.scrollTop = 0;
    scrollTop = 0;
    void loadMore();
  }

  $effect(() => {
    void talked;
    void refreshKey;
    untrack(() => {
      reload();
      if (selected) void open(selected);
    });
  });

  function oninput() {
    clearTimeout(timer);
    timer = setTimeout(reload, 150);
  }

  async function open(c: Contact) {
    if (selected?.address !== c.address) convs = null;
    selected = c;
    try {
      const v = await contactConversations(c.address);
      if (selected?.address === c.address) convs = v;
    } catch (e) {
      if (selected?.address === c.address) {
        convs = [];
        error = errorMessage(e);
      }
    }
  }

  function onscroll() {
    if (!scroller) return;
    scrollTop = scroller.scrollTop;
    if (scrollTop + viewport > items.length * ROW - ROW * 20) void loadMore();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const i = items.findIndex((c) => c.address === selected?.address);
    const next = Math.max(0, Math.min(items.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1)));
    if (!items[next] || !scroller) return;
    void open(items[next]);
    const top = next * ROW;
    if (top < scroller.scrollTop) scroller.scrollTop = top;
    else if (top + ROW > scroller.scrollTop + viewport) scroller.scrollTop = top + ROW - viewport;
  }
</script>

<section class="list" aria-label={t('Contatos')}>
  <div class="lh">
    <div class="lt"><h1>{t('Contatos')}</h1></div>
    <label class="search">
      <Icon name="search" size={17} />
      <input placeholder={t('Buscar nome ou endereço')} aria-label={t('Buscar contato')} maxlength="200" bind:value={q} {oninput}
        onkeydown={(e) => { if (e.key === 'Escape') { q = ''; reload(); } }} />
      {#if q}<button class="ib" title={t('Limpar busca')} onclick={() => { q = ''; reload(); }}><Icon name="x" size={15} /></button>{/if}
    </label>
    <div class="chips" role="group" aria-label={t('Quais contatos')}>
      <button class="chip" class:on={talked} aria-pressed={talked} onclick={() => (talked = true)}>{t('Com quem falo')}</button>
      <button class="chip" class:on={!talked} aria-pressed={!talked} onclick={() => (talked = false)}>{t('Todos')}</button>
    </div>
  </div>
  {#if error}<div class="empty" role="alert">{error}</div>{/if}
  <div class="scroller" bind:this={scroller} bind:clientHeight={viewport} {onscroll} {onkeydown} {...items.length ? { role: 'listbox', tabindex: 0 } : { role: 'group' }} aria-label={t('Contatos')}>
    <div class="spacer-box" style:height="{items.length * ROW}px">
      {#each items.slice(range.start, range.end) as c, i (c.address)}
        {@const [bg, fg] = personTint(label(c))}
        <button class="cv ct" class:on={selected?.address === c.address} role="option" aria-selected={selected?.address === c.address} tabindex="-1"
          style:height="{ROW}px" style:transform="translateY({(range.start + i) * ROW}px)" onclick={() => open(c)}>
          <span class="av" style:background={bg} style:color={fg}>{personInitials(label(c))}</span>
          <b>{label(c)}</b>
          <span class="pv">{c.name ? c.address : t('Sem nome')}</span>
        </button>
      {/each}
    </div>
    {#if done && items.length === 0}
      <div class="empty">
        {q.trim() ? t('Ninguém com esse nome ou endereço.') : talked ? t('Quem receber um e-mail seu aparece aqui.') : t('Os contatos aparecem depois da primeira sincronização.')}
      </div>
    {/if}
  </div>
</section>

<section class="conv ctd" aria-label={t('Contato')}>
  {#if selected}
    {@const c = selected}
    {@const [bg, fg] = personTint(label(c))}
    <header class="th">
      <span class="av" style:background={bg} style:color={fg}>{personInitials(label(c))}</span>
      <div class="grow"><h2>{label(c)}</h2><p>{c.address}</p></div>
    </header>
    <div class="ctb">
      <p>
        {c.sent_to ? count(c.sent_to, 'Você escreveu 1 vez.', 'Você escreveu {n} vezes.') : t('Você nunca escreveu.')} {c.received ? count(c.received, 'Recebeu 1 mensagem.', 'Recebeu {n} mensagens.') : ''}
      </p>
      <button class="rb pri" onclick={() => onwrite(c)}>{c.name ? t('Escrever para {name}', { name: c.name.split(' ')[0] }) : t('Escrever para este endereço')}</button>
      <h3>{t('Conversas')}</h3>
      {#if convs === null}<p>{t('Carregando…')}</p>{:else if !convs.length}<p>{t('Nenhuma conversa visível.')}</p>{/if}
      {#each convs ?? [] as v (v.id)}
        <button class="ctv" onclick={() => onopen(v.id)}>
          <b>{marker(v.title)}</b><time>{listTime(v.last_at)}</time><span>{v.last_preview}</span>
        </button>
      {/each}
    </div>
  {:else}
    <div class="dragbar" data-drag></div>
    <div class="tl-empty">{t('Escolha um contato na lista.')}</div>
  {/if}
</section>
