<script lang="ts">
  import { tick, untrack } from 'svelte';
  import Icon from '../lib/Icon.svelte';
  import { fixedRange } from '../lib/virtual';
  import { initials, listTime, tint, timeHM, dayLabel } from '../lib/format';
  import {
    conversationsList,
    errorMessage,
    search,
    serverFolders,
    type Account,
    type ConversationFilter,
    type ConversationSummary,
    type Density,
    type Folder,
    type SearchHit,
    type ServerFolder,
  } from '../lib/api';

  let {
    accounts,
    folders,
    folderId,
    density,
    compact,
    onexpand,
    selectedId,
    onopen,
    onfolder,
  }: {
    accounts: Account[];
    folders: Folder[];
    folderId: number | null;
    density: Density;
    /** Encolhida: só iniciais, horário e não lidas. */
    compact: boolean;
    onexpand: () => Promise<void> | void;
    selectedId: number | null;
    onopen: (id: number, messageId?: number) => void;
    onfolder: (id: number | null) => void;
  } = $props();

  const ROW: Record<Density, number> = { compact: 58, normal: 68, comfortable: 78 };
  const PAGE = 100;
  const FILTERS: [ConversationFilter, string][] = [
    ['all', 'Todas'],
    ['unread', 'Não lidas'],
    ['pinned', 'Fixadas'],
    ['follow_up', 'Acompanhar'],
    ['attachment', 'Com anexos'],
  ];

  let filter = $state<ConversationFilter>('all');
  let accountId = $state<number | null>(null);
  let items = $state<ConversationSummary[]>([]);
  let cursor: string | null = null;
  let done = $state(false);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let generation = 0;

  let scroller = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let viewport = $state(600);
  let menuOpen = $state(false);
  let mailbox = $state<ServerFolder | null>(null);
  let boxes = $state<ServerFolder[] | null>(null);
  let boxesError = $state<string | null>(null);

  let q = $state('');
  let searchInput = $state<HTMLInputElement>();
  let hits = $state<SearchHit[] | null>(null);
  let hitsCursor = $state<string | null>(null);
  let searching = $state(false);
  let pending = $state(0);
  let searchGen = 0;
  let searchTimer: ReturnType<typeof setTimeout> | undefined;

  const rowH = $derived(ROW[density]);
  const range = $derived(fixedRange(scrollTop, viewport, rowH, items.length));
  const visible = $derived(items.slice(range.start, range.end));
  const title = $derived(
    mailbox?.label ?? (folderId === null ? 'Conversas' : (folders.find((f) => f.id === folderId)?.name ?? 'Pasta')),
  );
  const narrowed = $derived(filter !== 'all' || accountId !== null || mailbox !== null || folderId !== null || hits !== null);
  const scoped = $derived(mailbox !== null || folderId !== null);
  const acctById = $derived(new Map(accounts.map((a) => [a.id, a])));

  async function loadMore() {
    if (loading || done) return;
    loading = true;
    const gen = generation;
    try {
      const page = await conversationsList({ cursor, filter, folder_id: folderId, account_id: accountId, mailbox_id: mailbox?.id ?? null, limit: PAGE });
      if (gen !== generation) return;
      items = items.concat(page.items);
      cursor = page.next_cursor;
      done = page.next_cursor === null;
      error = null;
    } catch (e) {
      if (gen === generation) error = errorMessage(e);
    } finally {
      if (gen === generation) loading = false;
    }
  }

  export function reload(): Promise<void> {
    generation++;
    items = [];
    cursor = null;
    done = false;
    loading = false;
    if (scroller) scroller.scrollTop = 0;
    scrollTop = 0;
    // Índice ainda incompleto na última busca: refaz com o que entrou.
    if (hits !== null && pending > 0) runSearch();
    return loadMore();
  }

  // Recarrega quando filtro, pasta ou conta mudam.
  $effect(() => {
    void filter;
    void folderId;
    void accountId;
    void mailbox;
    untrack(() => {
      reload();
      // A busca vale para a conta e a pasta escolhidas.
      if (q.trim()) runSearch();
    });
  });

  // Pastas do servidor: recarregadas a cada abertura do menu (contagens mudam com a sincronização).
  async function toggleMenu() {
    menuOpen = !menuOpen;
    if (!menuOpen) return;
    try {
      boxes = await serverFolders();
      boxesError = null;
    } catch (e) {
      boxesError = errorMessage(e);
    }
  }

  function pickMailbox(b: ServerFolder | null) {
    mailbox = b;
    menuOpen = false;
  }

  function onscroll() {
    if (!scroller) return;
    scrollTop = scroller.scrollTop;
    if (scrollTop + viewport > items.length * rowH - rowH * 20) loadMore();
  }

  function onkey(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const idx = items.findIndex((c) => c.id === selectedId);
    const next = Math.max(0, Math.min(items.length - 1, idx + (e.key === 'ArrowDown' ? 1 : -1)));
    const c = items[next];
    if (!c) return;
    onopen(c.id);
    if (scroller) {
      const top = next * rowH;
      if (top < scroller.scrollTop) scroller.scrollTop = top;
      else if (top + rowH > scroller.scrollTop + viewport) scroller.scrollTop = top + rowH - viewport;
    }
  }

  async function runSearch(more = false) {
    const text = q.trim();
    const gen = ++searchGen;
    if (!text) {
      clearSearch();
      return;
    }
    searching = true;
    try {
      const page = await search({
        text,
        cursor: more ? hitsCursor : null,
        account_id: accountId,
        folder_id: folderId,
        mailbox_id: mailbox?.id ?? null,
        tz_offset_min: -new Date().getTimezoneOffset(),
        limit: 50,
      });
      if (gen !== searchGen) return;
      hits = more && hits ? hits.concat(page.items) : page.items;
      hitsCursor = page.next_cursor;
      pending = page.pending;
      error = null;
    } catch (e) {
      if (gen === searchGen) error = errorMessage(e);
    } finally {
      if (gen === searchGen) searching = false;
    }
  }

  function clearSearch() {
    clearTimeout(searchTimer);
    searchGen++;
    q = '';
    hits = null;
    hitsCursor = null;
    searching = false;
  }

  async function expand() {
    await onexpand();
    await tick();
    searchInput?.focus();
  }

  function oninput() {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => runSearch(), 200);
  }

  /** Usado pelo benchmark: busca imediata, sem debounce. */
  export async function searchNow(text: string): Promise<number> {
    q = text;
    await runSearch();
    return hits?.length ?? 0;
  }

  /** Usado pelo benchmark: rola a lista carregando páginas até `rows` linhas. */
  export async function scrollThrough(rows: number): Promise<void> {
    while (items.length < rows && !done) await loadMore();
    if (!scroller) return;
    const target = Math.min(rows, items.length) * rowH;
    for (let y = 0; y < target; y += viewport) {
      scroller.scrollTop = y;
      onscroll();
      await new Promise(requestAnimationFrame);
    }
  }

</script>

<section class="list" aria-label="Lista de conversas">
  {#if compact}
    <div class="lh mini">
      <button class="ib" class:on={narrowed} title={narrowed ? `${title}: filtro ou busca em uso. Expandir a lista` : 'Buscar e filtrar (expande a lista)'}
        aria-label="Expandir a lista para buscar e filtrar" onclick={expand}><Icon name="search" size={18} /></button>
    </div>
  {:else}
  <div class="lh">
    <div class="lt">
      <h2>{title}</h2>
      {#if accounts.length > 1}
        <select class="acct" aria-label="Conta" bind:value={accountId}>
          <option value={null}>Todas as contas</option>
          {#each accounts as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
        </select>
      {/if}
    </div>
    <label class="search">
      <Icon name="search" size={17} />
      <input placeholder={scoped ? `Buscar em ${title}` : 'Buscar em todas as mensagens'}
        aria-label="Buscar"
        bind:this={searchInput}
        maxlength="200"
        bind:value={q}
        {oninput}
        onkeydown={(e) => e.key === 'Escape' && clearSearch()}
      />
      {#if q}
        <button class="ib" title="Limpar busca" onclick={clearSearch}><Icon name="x" size={15} /></button>
      {/if}
    </label>
    <div class="fchips" aria-label="Pastas">
      <button class="chip" class:on={folderId === null} onclick={() => onfolder(null)}>Todas</button>
      {#each folders as f (f.id)}
        <button class="chip" class:on={folderId === f.id} onclick={() => onfolder(f.id)}>{f.name}</button>
      {/each}
    </div>
    {#if hits !== null && mailbox}
      <div class="chips">
        <button class="chip on" onclick={() => pickMailbox(null)} aria-label="Buscar fora de {mailbox.label}">
          Em {mailbox.label} <Icon name="x" size={13} />
        </button>
      </div>
    {/if}
    {#if hits === null}
      <div class="chips" role="toolbar" aria-label="Filtros">
        {#each FILTERS as [v, label] (v)}
          <button class="chip" class:on={filter === v} aria-pressed={filter === v} onclick={() => (filter = v)}>{label}</button>
        {/each}
        <button class="chip" class:on={mailbox !== null} aria-expanded={menuOpen} aria-haspopup="menu" onclick={toggleMenu}>
          {mailbox ? mailbox.label : 'Mais'}
        </button>
        {#if mailbox}
          <button class="chip clear" title="Sem filtro de pasta do servidor" aria-label="Limpar filtro de pasta do servidor" onclick={() => pickMailbox(null)}>
            <Icon name="x" size={13} />
          </button>
        {/if}
        {#if menuOpen}
          <div class="menu boxes" role="menu">
            <p>Pastas do servidor</p>
            {#if boxesError}
              <p role="alert">{boxesError}</p>
            {:else if boxes === null}
              <p>Carregando…</p>
            {:else if boxes.length === 0}
              <p>Nenhuma pasta sincronizada ainda.</p>
            {:else}
              <button role="menuitemradio" aria-checked={mailbox === null} class:on={mailbox === null} onclick={() => pickMailbox(null)}>
                <span>Todas as conversas</span>
              </button>
              {#each boxes as b, i (b.id)}
                {#if accounts.length > 1 && (i === 0 || boxes[i - 1].account_id !== b.account_id)}
                  <hr /><p>{acctById.get(b.account_id)?.address ?? 'Conta'}</p>
                {/if}
                <button role="menuitemradio" aria-checked={mailbox?.id === b.id} class:on={mailbox?.id === b.id} onclick={() => pickMailbox(b)}>
                  <span>{b.label}</span>
                  <small>{b.unread > 0 ? `${b.unread} não lidas · ` : ''}{b.conversations}</small>
                </button>
              {/each}
            {/if}
          </div>
        {/if}
      </div>
    {/if}
  </div>
  {/if}

  {#if error}<div class="empty" role="alert">{error}</div>{/if}

  {#if hits !== null && !compact}
    <div class="hits" aria-live="polite">
      {#if pending > 0}
        <p class="note">Preparando a busca: faltam {pending} mensagens. Os resultados ainda podem estar incompletos.</p>
      {/if}
      {#if hits.length === 0 && !searching}
        <div class="empty">
          <p>Nenhuma mensagem encontrada para “{q.trim()}”{scoped ? ` em ${title}` : ''}.</p>
          <p>Para refinar: <code>de:ana</code> <code>para:bia</code> <code>assunto:proposta</code> <code>anexo:nota</code>
            <code>tem:anexo</code> <code>depois:01/2026</code> <code>antes:31/12/2026</code> <code>"frase exata"</code></p>
        </div>
      {/if}
      {#each hits as h (h.message_id)}
        <button class="hit" onclick={() => onopen(h.conversation_id, h.message_id)}>
          <span class="top"><b>{h.title}</b><time>{dayLabel(h.sent_at)}, {timeHM(h.sent_at)}</time></span>
          <span class="who">{h.sender}</span>
          <p>{#each h.snippet as s}{#if s.hit}<mark>{s.text}</mark>{:else}{s.text}{/if}{/each}</p>
        </button>
      {/each}
      {#if hitsCursor}<button class="more-btn" onclick={() => runSearch(true)}>Mostrar mais resultados</button>{/if}
    </div>
  {:else}
    <div
      class="scroller"
      bind:this={scroller}
      bind:clientHeight={viewport}
      {onscroll}
      onkeydown={onkey}
      tabindex="0"
      role="listbox"
      aria-label="Conversas"
    >
      <div class="spacer-box" style:height="{items.length * rowH + (done ? 0 : 40)}px">
        {#each visible as c, i (c.id)}
          {@const [bg, fg] = tint(c.id)}
          <button
            class="cv"
            class:on={c.id === selectedId}
            class:un={c.unread > 0}
            role="option"
            aria-selected={c.id === selectedId}
            tabindex="-1"
            style:height="{rowH}px"
            style:transform="translateY({(range.start + i) * rowH}px)"
            onclick={() => onopen(c.id)}
            title={compact ? `${c.title}\n${c.last_preview}` : accounts.length > 1 ? acctById.get(c.account_id)?.address : undefined}
          >
            <span class="av" style:background={bg} style:color={fg}>{initials(c.title)}</span>
            <b>{c.title}</b>
            <time>{listTime(c.last_at)}</time>
            <span class="pv">{c.last_preview}</span>
            {#if c.unread > 0}<i class="n" aria-label="{c.unread} não lidas">{c.unread}</i>
            {:else if c.pinned}<span class="pin" title="Fixada"><Icon name="pin" size={15} /></span>
            {:else}<span></span>{/if}
          </button>
        {/each}
        {#if !done}
          <div class="loading-row" style:top="{items.length * rowH}px">Carregando…</div>
        {/if}
      </div>
      {#if done && items.length === 0}
        <div class="empty">Nenhuma conversa aqui. Troque o filtro ou a pasta.</div>
      {/if}
    </div>
  {/if}
</section>
