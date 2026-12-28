<script lang="ts">
  import { count, type Key, known, marker, number, t } from '../lib/i18n.svelte';
  import { ANDROID } from '../lib/platform';
  import { folderTree, isInside } from '../lib/folders';
  import { tick, untrack } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { ask } from '../lib/ask';
  import Icon from '../lib/Icon.svelte';
  import { fixedRange } from '../lib/virtual';
  import MessageMenu, { type MenuItem } from './MessageMenu.svelte';
  import { firstPerson, listTime, personInitials, personTint, timeHM, dayLabel } from '../lib/format';
  import { draftsChanged } from '../lib/drafts.svelte';
  import { startDrag, swipe } from '../lib/drag.svelte';
  import {
    ALL_CONVERSATIONS,
    MAX_BULK,
    conversationIds,
    conversationsList,
    draftDelete,
    draftsList,
    errorMessage,
    filterCounts,
    search,
    serverFolders,
    type Account,
    type ConversationAction,
    type ConversationFilter,
    type ConversationSummary,
    type Density,
    type FilterCounts,
    type ListView,
    type DraftSummary,
    type Folder,
    type SearchHit,
    type ServerFolder,
  } from '../lib/api';

  let {
    accounts,
    folders,
    view,
    onview,
    density,
    compact,
    onexpand,
    selectedId,
    onopen,
    ondraft,
    menuFor,
    onmove,
    onswipe,
    selecting = $bindable(false),
    onbulk,
    bulkMenu,
  }: {
    accounts: Account[];
    folders: Folder[];
    /** Filtro, conta e pastas em uso; quem guarda é o App. */
    view: ListView;
    onview: (patch: Partial<ListView>) => Promise<void> | void;
    density: Density;
    /** Encolhida: só iniciais, horário e não lidas. */
    compact: boolean;
    onexpand: () => Promise<void> | void;
    selectedId: number | null;
    onopen: (id: number, messageId?: number) => void;
    ondraft: (d: DraftSummary) => void;
    /** Ações de uma conversa (fixar, acompanhar, mover). */
    menuFor: (c: ConversationSummary) => MenuItem[];
    onmove: (c: ConversationSummary, folderId: number) => void;
    /** Arrastar a linha para o lado: exclui ou marca como lida. */
    onswipe?: (c: ConversationSummary, action: 'trash' | 'read') => Promise<void>;
    /** Escolhendo várias conversas: tocar marca em vez de abrir. */
    selecting?: boolean;
    /** Falso: não foi feito, e a seleção continua. Ausente: sem seleção. */
    onbulk?: (ids: number[], action: ConversationAction) => Promise<boolean>;
    /** O resto das opções da seleção; `done` encerra a seleção. */
    bulkMenu?: (ids: number[], done: () => void) => MenuItem[];
  } = $props();

  const ROW: Record<Density, number> = { compact: 58, normal: 68, comfortable: 78 };
  const PAGE = 100;
  const FILTERS: [ConversationFilter, Key][] = [
    ['all', 'Todas'],
    ['unread', 'Não lidas'],
    ['pinned', 'Fixadas'],
    ['follow_up', 'Acompanhar'],
    ['starred', 'Com estrela'],
    ['attachment', 'Com anexos'],
    ['archived', 'Arquivadas'],
  ];

  const filter = $derived(view.filter);
  const accountId = $derived(view.account_id);
  const folderId = $derived(view.folder_id);
  const mailboxId = $derived(view.mailbox_id);
  let items = $state<ConversationSummary[]>([]);
  let cursor: string | null = null;
  let done = $state(false);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let generation = 0;

  let scroller = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let viewport = $state(600);
  let menu = $state.raw<{ kind: 'filter' | 'folder' | 'server' | 'bulk'; anchor: HTMLElement } | null>(null);
  let boxes = $state.raw<ServerFolder[]>([]);
  let counts = $state.raw<FilterCounts | null>(null);
  const mailbox = $derived(boxes.find((b) => b.id === mailboxId) ?? null);

  /** "Rascunhos" escolhido no menu: a lista mostra os rascunhos. */
  let showDrafts = $state(false);
  let drafts = $state<DraftSummary[]>([]);
  let rowMenu = $state.raw<{ c: ConversationSummary; anchor: HTMLElement; at: { x: number; y: number } | null } | null>(null);

  $effect(() => {
    void draftsChanged.n;
    let live = true;
    draftsList()
      .then((d) => live && (drafts = d))
      .catch((e) => live && (error = errorMessage(e)));
    return () => (live = false);
  });

  const MODE_TEXT = { new: 'Mensagem nova', reply: 'Resposta', reply_all: 'Resposta a todos', forward: 'Encaminhamento' } as const;

  async function removeDraft(d: DraftSummary) {
    if (!(await ask(t('Apagar este rascunho?'), 'Apagar', true))) return;
    try {
      await draftDelete(d.id);
      draftsChanged.n++;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Uma conversa mudou (fixada, movida): atualiza a linha sem recarregar a lista. */
  export function patch(c: ConversationSummary, insert = true) {
    const inFolder = folderId === null || isInside(folders, c.folder_id, folderId);
    const stays = inFolder && (filter !== 'pinned' || c.pinned) && (filter !== 'follow_up' || c.follow_up) && (filter !== 'starred' || c.starred);
    const i = items.findIndex((x) => x.id === c.id);
    if (i >= 0) {
      if (stays) items[i] = c;
      else items.splice(i, 1);
    } else if (stays && insert) void reload();
  }

  const picked = new SvelteSet<number>();
  /** Última conversa marcada: Shift+clique vai dela até a clicada. */
  let anchorId: number | null = null;
  let busy = $state(false);
  /** "Todas" foi usado e nada mudou desde então. */
  let all = $state(false);

  function startSelecting(id?: number) {
    picked.clear();
    all = false;
    anchorId = id ?? null;
    if (id !== undefined) picked.add(id);
    selecting = true;
  }

  function stopSelecting() {
    selecting = false;
  }
  $effect(() => {
    if (!selecting) untrack(() => (picked.clear(), (anchorId = null)));
  });
  $effect(() => {
    if (compact || showDrafts || hits !== null) untrack(stopSelecting);
  });
  $effect(() => stopSelecting);

  async function selectAll() {
    if (!onbulk) return;
    try {
      const ids = await conversationIds(view);
      if (!selecting) startSelecting();
      picked.clear();
      for (const id of ids) picked.add(id);
      all = ids.length > 0;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function toggle(id: number, range: boolean) {
    all = false;
    const [a, b] = [items.findIndex((c) => c.id === anchorId), items.findIndex((c) => c.id === id)];
    if (range && a >= 0 && b >= 0) for (const c of items.slice(Math.min(a, b), Math.max(a, b) + 1)) picked.add(c.id);
    else if (!picked.delete(id)) picked.add(id);
    anchorId = id;
  }

  function clickRow(c: ConversationSummary, e: MouseEvent) {
    const many = e.ctrlKey || e.metaKey || e.shiftKey;
    if (!selecting && !(many && onbulk && !compact)) return onopen(c.id);
    if (!selecting) {
      // Shift parte da conversa aberta; Ctrl começa pela clicada.
      startSelecting();
      if (e.shiftKey) anchorId = selectedId;
    }
    toggle(c.id, e.shiftKey);
  }

  async function bulk(action: ConversationAction) {
    if (busy || !picked.size || !onbulk) return;
    busy = true;
    try {
      if (await onbulk([...picked], action)) stopSelecting();
    } finally {
      busy = false;
    }
  }

  function openBulkMenu(anchor: HTMLElement) {
    menu = menu ? null : { kind: 'bulk', anchor };
  }

  const rowItems = (c: ConversationSummary): MenuItem[] =>
    onbulk && !compact ? [{ label: t('Selecionar'), run: () => startSelecting(c.id) }, ...menuFor(c)] : menuFor(c);

  function openRowMenu(c: ConversationSummary, anchor: HTMLElement, at: { x: number; y: number } | null) {
    rowMenu = { c, anchor, at };
  }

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
    showDrafts ? t('Rascunhos') : mailboxId !== null ? (mailbox ? known(mailbox.label) : t('Pasta do servidor')) : (folderId === null ? t('Conversas') : (folders.find((f) => f.id === folderId)?.name ?? t('Pasta'))),
  );
  const narrowed = $derived(filter !== 'all' || accountId !== null || mailboxId !== null || folderId !== null || hits !== null || showDrafts);
  const scoped = $derived(mailboxId !== null || folderId !== null);
  const acctById = $derived(new Map(accounts.map((a) => [a.id, a])));

  async function loadMore() {
    if (loading || done) return;
    loading = true;
    const gen = generation;
    try {
      const page = await conversationsList({ cursor, filter, folder_id: folderId, account_id: accountId, mailbox_id: mailboxId, limit: PAGE });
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

  /** Busca de novo o que está à vista, sem sair do lugar na lista. */
  export async function refresh(): Promise<void> {
    if (hits !== null && pending > 0) runSearch();
    const gen = ++generation;
    const want = Math.ceil((scrollTop + viewport) / rowH) + PAGE;
    let list: ConversationSummary[] = [];
    let next: string | null = null;
    loading = true;
    try {
      do {
        const page = await conversationsList({ cursor: next, filter, folder_id: folderId, account_id: accountId, mailbox_id: mailboxId, limit: PAGE });
        if (gen !== generation) return;
        list = list.concat(page.items);
        next = page.next_cursor;
      } while (next !== null && list.length < want);
      items = list;
      cursor = next;
      done = next === null;
      error = null;
    } catch (e) {
      if (gen === generation) error = errorMessage(e);
    } finally {
      if (gen === generation) loading = false;
    }
  }

  const swipeFor = (c: ConversationSummary) =>
    onswipe && !compact && !selecting
      ? {
          can: (side: 'left' | 'right') => (side === 'left' ? place() !== 'trash' : c.unread > 0),
          run: (side: 'left' | 'right') => onswipe(c, side === 'left' ? 'trash' : 'read'),
        }
      : undefined;

  // Recarrega quando filtro, pasta ou conta mudam.
  $effect(() => {
    void filter;
    void folderId;
    void accountId;
    void mailboxId;
    untrack(() => {
      stopSelecting();
      showDrafts = false;
      reload();
      // A busca vale para a conta e a pasta escolhidas.
      if (q.trim()) runSearch();
    });
  });

  const filterLabel = $derived(t(FILTERS.find(([v]) => v === filter)![1]));
  const filtered = $derived(filter !== 'all' && !showDrafts);

  /** De onde vêm as conversas em exibição, para as ações: papel da pasta do
   * servidor (`trash`, `junk`…) ou `archived`. */
  export function place(): string | null {
    if (mailboxId !== null) return mailbox?.role ?? null;
    return filter === 'archived' ? 'archived' : null;
  }

  /** Nome e contagem das pastas do servidor (mudam com a sincronização). */
  async function loadBoxes() {
    try {
      boxes = await serverFolders();
      // A pasta guardada não existe mais.
      if (mailboxId !== null && !boxes.some((b) => b.id === mailboxId)) void onview({ mailbox_id: null });
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    if (mailboxId !== null) untrack(() => !mailbox && void loadBoxes());
  });

  function openFilters(anchor: HTMLElement) {
    if (menu) return void (menu = null);
    menu = { kind: 'filter', anchor };
    counts = null;
    filterCounts(view)
      .then((c) => (counts = c))
      .catch((e) => (error = errorMessage(e)));
  }

  function openFolders(anchor: HTMLElement) {
    menu = menu ? null : { kind: 'folder', anchor };
  }

  async function openServerFolders(anchor: HTMLElement) {
    await loadBoxes();
    menu = { kind: 'server', anchor };
  }

  /** Sai dos rascunhos; o resto da escolha fica como estava. */
  export function leaveDrafts() {
    showDrafts = false;
  }

  function choose(patch: Partial<ListView>) {
    showDrafts = false;
    void onview(patch);
  }

  const num = (n: number) => (n > 0 ? number(n) : undefined);

  function menuItems(kind: 'filter' | 'folder' | 'server' | 'bulk', anchor: HTMLElement): MenuItem[] {
    if (kind === 'bulk') return bulkMenu?.([...picked], stopSelecting) ?? [];
    if (kind === 'folder')
      return [
        { label: t('Todas as conversas'), checked: !showDrafts && !scoped, run: () => choose({ folder_id: null, mailbox_id: null }) },
        ...folderTree(folders).map(({ folder: f, depth }): MenuItem => ({
          label: f.name,
          indent: depth - 1,
          // A pasta mostra também o que está nas de dentro.
          hint: num(folders.reduce((n, x) => n + (isInside(folders, x.id, f.id) ? x.conversation_count : 0), 0)),
          checked: !showDrafts && folderId === f.id,
          run: () => choose({ folder_id: f.id, mailbox_id: null }),
        })),
      ];
    if (kind === 'server')
      return boxes.length === 0
        ? [{ label: t('Nenhuma pasta sincronizada ainda'), run: () => {} }]
        : [
            { label: t('Todas as conversas'), checked: !showDrafts && mailboxId === null, run: () => choose({ mailbox_id: null }) },
            ...boxes.map((b, i): MenuItem => ({
              group: i === 0 || boxes[i - 1].account_id !== b.account_id ? (accounts.length > 1 ? (acctById.get(b.account_id)?.address ?? t('Conta')) : '') : undefined,
              label: known(b.label),
              hint: b.unread > 0 ? `${num(b.unread)} ${b.unread === 1 ? t('não lida') : t('não lidas')}` : num(b.conversations),
              checked: !showDrafts && mailboxId === b.id,
              run: () => choose({ mailbox_id: b.id, folder_id: null }),
            })),
          ];
    return [
      ...FILTERS.map(([v, label]): MenuItem => ({
        label: t(label),
        hint: v === 'all' || !counts ? undefined : num(counts[v]),
        checked: !showDrafts && filter === v,
        run: () => choose({ filter: v }),
      })),
      { group: '', label: t('Rascunhos'), hint: num(drafts.length), checked: showDrafts, run: () => { clearSearch(); showDrafts = true; } },
      { label: t('Pastas do servidor…'), hint: mailbox ? known(mailbox.label) : undefined, run: () => void openServerFolders(anchor) },
    ];
  }

  function onscroll() {
    if (!scroller) return;
    scrollTop = scroller.scrollTop;
    if (scrollTop + viewport > items.length * rowH - rowH * 20) loadMore();
  }

  function onkey(e: KeyboardEvent) {
    if (onbulk && !compact && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      return void selectAll();
    }
    if (selecting) {
      if (e.key === 'Escape') {
        e.preventDefault();
        stopSelecting();
      } else if (e.key === 'Delete' && place() !== 'trash') void bulk('trash');
      return;
    }
    if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) {
      const c = items.find((x) => x.id === selectedId);
      const row = scroller?.querySelector<HTMLElement>('.cv.on');
      if (!c || !row) return;
      e.preventDefault();
      openRowMenu(c, row, null);
      return;
    }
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
        mailbox_id: mailboxId,
        filter,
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

  /** Usado pelo benchmark: um passo de rolagem contínua. */
  export function scrollStep(px: number): void {
    if (!scroller) return;
    const end = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 1;
    scroller.scrollTop = end ? 0 : scroller.scrollTop + px;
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

<section class="list" aria-label={t('Lista de conversas')}>
  {#if compact}
    <div class="lh mini">
      <button class="ib" class:on={narrowed} title={narrowed ? t('{title}: filtro ou busca em uso. Expandir a lista', { title }) : t('Buscar e filtrar (expande a lista)')}
        aria-label={t('Expandir a lista para buscar e filtrar')} onclick={expand}><Icon name="search" size={18} /></button>
    </div>
  {:else if selecting}
  <div class="lh sel" aria-busy={busy}>
    <div class="lt">
      {#if !ANDROID}<button class="ib" title={t('Cancelar seleção')} aria-label={t('Cancelar seleção')} onclick={stopSelecting}><Icon name="x" size={19} /></button>{/if}
      <h1 role="status">{picked.size ? count(picked.size, '1 selecionada', '{n} selecionadas') : t('Selecione')}</h1>
      <button class="lnk" disabled={busy} title={all ? undefined : t('Todas as conversas desta lista')} onclick={() => (all ? startSelecting() : void selectAll())}>{all ? t('Nenhuma') : t('Todas')}</button>
    </div>
    <div class="sa" role="toolbar" aria-label={t('Ações da seleção')}>
      {#if place() !== 'trash'}<button disabled={busy || !picked.size} title={t('Vai para a Lixeira do servidor')} onclick={() => bulk('trash')}><Icon name="trash" />{t('Excluir')}</button>{/if}
      <button disabled={busy || !picked.size} title={t('Marcar como lida')} onclick={() => bulk('read')}><Icon name="mail" />{t('Lida')}</button>
      <button disabled={busy || !picked.size} title={t('Marcar como não lida')} onclick={() => bulk('unread')}><Icon name="unread" />{t('Não lida')}</button>
      {#if ['trash', 'junk', 'archived'].includes(place() ?? '')}
        <button disabled={busy || !picked.size} title={t('Voltar para a lista')} onclick={() => bulk('restore')}><Icon name="reply" />{t('Devolver')}</button>
      {:else}
        <button disabled={busy || !picked.size} title={t('Tira da lista e da Caixa de entrada do servidor')} onclick={() => bulk('archive')}><Icon name="archive" />{t('Arquivar')}</button>
      {/if}
      <button disabled={busy || !picked.size} aria-haspopup="menu" aria-expanded={menu?.kind === 'bulk'} onclick={(e) => openBulkMenu(e.currentTarget)}><Icon name="more" />{t('Mais')}</button>
    </div>
    {#if picked.size === MAX_BULK}<p class="note">{t('O máximo por vez é {n}, a partir das mais recentes.', { n: number(MAX_BULK) })}</p>{/if}
  </div>
  {:else}
  <div class="lh">
    <div class="lt">
      <h1>
        {#if folders.length > 0}
          <button class="pick" title={t('Escolher pasta')} aria-haspopup="menu" aria-expanded={menu?.kind === 'folder'} onclick={(e) => openFolders(e.currentTarget)}>
            <span>{title}</span><Icon name="down" size={17} />
          </button>
        {:else}{title}{/if}
      </h1>
      {#if accounts.length > 1}
        <select class="acct" aria-label={t('Conta')} value={accountId ?? ''} onchange={(e) => choose({ account_id: e.currentTarget.value ? Number(e.currentTarget.value) : null })}>
          <option value="">{t('Todas as contas')}</option>
          {#each accounts as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
        </select>
      {/if}
      {#if onbulk && items.length > 0 && hits === null && !showDrafts}
        <button class="ib" title={t('Selecionar conversas')} aria-label={t('Selecionar conversas')} onclick={() => startSelecting()}><Icon name="select" size={19} /></button>
      {/if}
    </div>
    <div class="search">
      <Icon name="search" size={17} />
      <input placeholder={scoped ? t('Buscar em {title}', { title }) : t('Buscar em todas as mensagens')}
        aria-label={t('Buscar')}
        bind:this={searchInput}
        maxlength="200"
        bind:value={q}
        {oninput}
        onkeydown={(e) => e.key === 'Escape' && clearSearch()}
      />
      {#if q}
        <button class="ib" title={t('Limpar busca')} onclick={clearSearch}><Icon name="x" size={15} /></button>
      {/if}
      <button class="fbtn" class:on={filtered} title={filtered ? t('Filtro: {name}', { name: filterLabel }) : t('Filtrar')} aria-label={filtered ? t('Filtro: {name}', { name: filterLabel }) : t('Filtrar')}
        aria-haspopup="menu" aria-expanded={menu?.kind === 'filter'} onclick={(e) => openFilters(e.currentTarget)}>
        <Icon name="filter" size={17} />{#if filtered}<span>{filterLabel}</span>{/if}
      </button>
    </div>
  </div>
  {/if}

  {#if error}<div class="empty" role="alert">{error}</div>{/if}

  {#if hits !== null && !compact}
    <div class="hits" aria-live="polite">
      {#if pending > 0}
        <p class="note">{t('Preparando a busca: faltam {pending} mensagens. Os resultados ainda podem estar incompletos.', { pending })}</p>
      {/if}
      {#if hits.length === 0 && !searching}
        <div class="empty">
          <p>{scoped ? t('Nenhuma mensagem encontrada para “{q}” em {title}.', { q: q.trim(), title }) : t('Nenhuma mensagem encontrada para “{q}”.', { q: q.trim() })} {filtered ? t('Filtro em uso: “{name}”.', { name: filterLabel }) : ''}</p>
          <p>{t('Para refinar:')} <code>{t('de:ana')}</code> <code>{t('para:bia')}</code> <code>{t('assunto:proposta')}</code> <code>{t('anexo:nota')}</code>
            <code>{t('tem:anexo')}</code> <code>{t('depois:01/2026')}</code> <code>{t('antes:31/12/2026')}</code> <code>{t('"frase exata"')}</code></p>
        </div>
      {/if}
      {#each hits as h (h.message_id)}
        <button class="hit" onclick={() => onopen(h.conversation_id, h.message_id)}>
          <span class="top"><b>{marker(h.title)}</b><time>{dayLabel(h.sent_at)}, {timeHM(h.sent_at)}</time></span>
          <span class="who">{marker(h.sender)}</span>
          <p>{#each h.snippet as s}{#if s.hit}<mark>{s.text}</mark>{:else}{s.text}{/if}{/each}</p>
        </button>
      {/each}
      {#if hitsCursor}<button class="more-btn" onclick={() => runSearch(true)}>{t('Mostrar mais resultados')}</button>{/if}
    </div>
  {:else if showDrafts && !compact}
    <div class="hits">
      {#each drafts as d (d.id)}
        <div class="dr">
          <button class="hit" onclick={() => ondraft(d)}>
            <span class="top"><b>{marker(d.title)}</b><time>{listTime(d.updated_at)}</time></span>
            <span class="who">{d.to ? t('{kind} para {to}', { kind: t(MODE_TEXT[d.mode]), to: d.to }) : t(MODE_TEXT[d.mode])}</span>
            <p>{d.preview || t('Sem texto')}</p>
          </button>
          <button class="ib" title={t('Apagar rascunho')} aria-label={t('Apagar rascunho: {title}', { title: marker(d.title) })} onclick={() => removeDraft(d)}><Icon name="x" size={16} /></button>
        </div>
      {:else}
        <div class="empty">{t('Nenhum rascunho. O que você escreve é guardado sozinho e aparece aqui até ser enviado.')}</div>
      {/each}
    </div>
  {:else}
    <div
      class="scroller"
      bind:this={scroller}
      bind:clientHeight={viewport}
      {onscroll}
      onkeydown={onkey}
      {...items.length ? { role: 'listbox', tabindex: 0, 'aria-multiselectable': selecting } : { role: 'group' }}
      aria-label={t('Conversas')}
    >
      <div class="spacer-box" style:height="{items.length * rowH + (done ? 0 : 40)}px">
        {#each visible as c, i (c.id)}
          {@const who = firstPerson(marker(c.participants))}
          {@const [bg, fg] = personTint(who)}
          {@const moved = swipe.id === c.id}
          {#if moved && swipe.dx !== 0}
            {@const del = swipe.dx < 0}
            <div class="swp" class:del class:armed={swipe.armed} aria-hidden="true" style:height="{rowH}px" style:transform="translateY({(range.start + i) * rowH}px)">
              <span><Icon name={del ? 'trash' : 'check'} size={19} />{del ? (place() === 'trash' ? t('Já está na Lixeira') : t('Excluir')) : c.unread > 0 ? t('Marcar como lida') : t('Já está lida')}</span>
            </div>
          {/if}
          <button
            class="cv"
            class:moved
            class:held={moved && swipe.held}
            style:translate={moved ? `${swipe.dx}px 0` : null}
            class:on={selecting ? picked.has(c.id) : c.id === selectedId}
            class:un={c.unread > 0}
            role="option"
            aria-selected={selecting ? picked.has(c.id) : c.id === selectedId}
            tabindex="-1"
            style:height="{rowH}px"
            style:transform="translateY({(range.start + i) * rowH}px)"
            onclick={(e) => clickRow(c, e)}
            onpointerdown={(e) => selecting || startDrag(c, e, (f) => onmove(c, f), swipeFor(c))}
            oncontextmenu={(e) => { e.preventDefault(); if (swipe.id === null && !selecting) openRowMenu(c, e.currentTarget, { x: e.clientX, y: e.clientY }); }}
            title={compact ? `${marker(c.title)}\n${c.last_preview}` : accounts.length > 1 ? acctById.get(c.account_id)?.address : undefined}
          >
            {#if selecting}<span class="av pk" class:on={picked.has(c.id)}>{#if picked.has(c.id)}<Icon name="check" size={20} />{/if}</span>
            {:else}<span class="av" style:background={bg} style:color={fg}>{personInitials(who)}</span>{/if}
            <b>{marker(c.title)}</b>
            <time>{listTime(c.last_at)}</time>
            <span class="pv">{c.last_preview}</span>
            {#if c.unread > 0}<i class="n" aria-label={t('{unread} não lidas', { unread: c.unread })}>{c.unread}</i>
            {:else if c.pinned}<span class="pin" title={t('Fixada')}><Icon name="pin" size={15} /></span>
            {:else if c.starred}<span class="pin" title={t('Com estrela')}><Icon name="star" size={15} /></span>
            {:else if c.follow_up}<span class="pin" title={t('Acompanhando')}><Icon name="flag" size={15} /></span>
            {:else}<span></span>{/if}
          </button>
        {/each}
        {#if !done}
          <div class="loading-row" style:top="{items.length * rowH}px">{t('Carregando…')}</div>
        {/if}
      </div>
      {#if done && items.length === 0}
        <div class="empty">
          <p>{ANDROID && !accounts.length ? t('Abra o menu e adicione uma conta em Configurações.') : filtered ? t('Nenhuma conversa aqui com o filtro “{name}”.', { name: filterLabel }) : t('Nenhuma conversa aqui.')}</p>
          {#if narrowed}<button class="more-btn" onclick={() => choose(ALL_CONVERSATIONS)}>{t('Mostrar todas')}</button>{/if}
        </div>
      {/if}
    </div>
  {/if}
  {#if menu}
    {#key menu}
      <MessageMenu anchor={menu.anchor} items={menuItems(menu.kind, menu.anchor)} width={260} alignEnd={menu.kind !== 'folder'} label={menu.kind === 'filter' ? t('Filtros') : menu.kind === 'bulk' ? t('Ações da seleção') : t('Pastas')} onclose={() => (menu = null)} />
    {/key}
  {/if}
  {#if rowMenu}
    {#key rowMenu}
      <MessageMenu anchor={rowMenu.anchor} at={rowMenu.at} items={rowItems(rowMenu.c)} label={t('Opções da conversa')} onclose={() => (rowMenu = null)} />
    {/key}
  {/if}
</section>
