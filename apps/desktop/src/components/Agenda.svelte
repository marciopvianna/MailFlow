<script lang="ts">
  import Icon from '../lib/Icon.svelte';
  import { agendaDay, MONTHS, startOfDay, timeHM } from '../lib/format';
  import { addMonths, dayInMonth, isPending, monthCells, monthOf, monthRange, type MonthRef } from '../lib/calendar';
  import { errorMessage, invitesRange, type Invite } from '../lib/api';

  let {
    wide,
    selectedConversation,
    refreshKey,
    onopen,
    onwide,
    mode = $bindable('list'),
  }: {
    mode?: 'list' | 'month';
    wide: boolean;
    selectedConversation: number | null;
    refreshKey: number;
    onopen: (conversationId: number, messageId: number) => void;
    onwide: (on: boolean) => void;
  } = $props();

  const WEEK = ['D', 'S', 'T', 'Q', 'Q', 'S', 'S'];
  const STATUS = { accepted: 'Aceito', tentative: 'Talvez', declined: 'Recusado' } as const;

  let month = $state<MonthRef>(monthOf(new Date()));
  let selDay = $state<number | null>(new Date().getDate());
  let invites = $state<Invite[]>([]);
  let error = $state<string | null>(null);

  const now = Date.now() / 1000;
  const today = new Date();

  $effect(() => {
    void refreshKey;
    const [from, to] =
      mode === 'list'
        ? [startOfDay(today).getTime() / 1000 - 7 * 86400, startOfDay(today).getTime() / 1000 + 60 * 86400]
        : monthRange(month);
    invitesRange(from, to)
      .then((r) => {
        invites = r;
        error = null;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  const byDay = $derived.by(() => {
    const groups: { day: Date; items: Invite[] }[] = [];
    for (const inv of invites) {
      const d = startOfDay(new Date(inv.starts_at * 1000));
      const last = groups[groups.length - 1];
      if (last && last.day.getTime() === d.getTime()) last.items.push(inv);
      else groups.push({ day: d, items: [inv] });
    }
    return groups;
  });

  const inMonth = $derived.by(() => {
    const map = new Map<number, Invite[]>();
    for (const inv of invites) {
      const d = dayInMonth(inv.starts_at, month);
      if (d === null) continue;
      map.set(d, [...(map.get(d) ?? []), inv]);
    }
    return map;
  });
  const cells = $derived(monthCells(month));
  const isThisMonth = $derived(month.year === today.getFullYear() && month.month === today.getMonth());
  const dayItems = $derived(selDay === null ? [] : (inMonth.get(selDay) ?? []));

  function setMode(m: 'list' | 'month') {
    mode = m;
    if (m === 'list') onwide(false);
  }

  function open(inv: Invite) {
    onwide(false);
    onopen(inv.conversation_id, inv.message_id);
  }

  function isPast(d: number): boolean {
    return new Date(month.year, month.month, d + 1).getTime() <= startOfDay(today).getTime();
  }
</script>

{#snippet item(inv: Invite)}
  <button class="agi" class:on={inv.conversation_id === selectedConversation} class:past={inv.ends_at < now} onclick={() => open(inv)}>
    <time class:ad={inv.all_day}>{inv.all_day ? 'Dia inteiro' : timeHM(inv.starts_at)}</time>
    <span><b class:cut={inv.cancelled}>{inv.title}</b><span>{inv.organizer}{inv.location ? `, ${inv.location}` : ''}</span></span>
    {#if inv.cancelled}<i class="stt">Cancelada</i>
    {:else if inv.my_response}<i class="stt">{STATUS[inv.my_response]}</i>
    {:else if isPending(inv, now)}<i class="stt pend">Responder</i>{/if}
  </button>
{/snippet}

<section class="list" aria-label="Agenda">
  <div class="lh">
    <div class="lt"><h2>Agenda</h2></div>
  </div>
  <div class="agt">
    <div class="seg2" role="group" aria-label="Visualização">
      <button aria-pressed={mode === 'list'} onclick={() => setMode('list')}>Lista</button>
      <button aria-pressed={mode === 'month'} onclick={() => setMode('month')}>Mês</button>
    </div>
    {#if mode === 'month'}
      <button class="xb" aria-pressed={wide} onclick={() => onwide(!wide)}>
        <Icon name={wide ? 'shrink' : 'grow'} size={16} />{wide ? 'Reduzir calendário' : 'Ampliar calendário'}
      </button>
    {/if}
  </div>
  {#if error}<p class="agh" role="alert">{error}</p>{/if}

  <div class="agscroll">
    {#if mode === 'list'}
      <p class="agh">Reuniões recebidas por e-mail em convites .ics, de 7 dias atrás até os próximos 60 dias. Reuniões que se repetem mostram só a próxima data.</p>
      {#each byDay as g (g.day.getTime())}
        <div class="agd">{agendaDay(g.day)}</div>
        {#each g.items as inv (inv.id)}{@render item(inv)}{/each}
      {:else}
        <p class="agh">Nenhum convite nesse período.</p>
      {/each}
    {:else}
      <div class="mon">
        <div class="monh">
          <button class="ib" title="Mês anterior" onclick={() => { month = addMonths(month, -1); selDay = null; }}><Icon name="left" /></button>
          <h4>{MONTHS[month.month].charAt(0).toUpperCase() + MONTHS[month.month].slice(1)} de {month.year}</h4>
          {#if !isThisMonth}
            <button class="xb" onclick={() => { month = monthOf(today); selDay = today.getDate(); }}>Hoje</button>
          {/if}
          <button class="ib" title="Próximo mês" onclick={() => { month = addMonths(month, 1); selDay = null; }}><Icon name="right" /></button>
        </div>
        <div class="grid">
          {#each WEEK as w, i (i)}<div class="wd" aria-hidden="true">{w}</div>{/each}
          {#each cells as d, i (i)}
            {#if d === null}
              <div></div>
            {:else}
              {@const evs = inMonth.get(d) ?? []}
              <div
                class="dy"
                class:past={isPast(d)}
                class:today={isThisMonth && d === today.getDate()}
                class:sel={selDay === d}
                role="button"
                tabindex="0"
                aria-label="{d} de {MONTHS[month.month]}, {evs.length} reuniões"
                onclick={() => (selDay = d)}
                onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && (selDay = d)}
              >
                <span>{d}</span>
                {#if evs.length}
                  <span class="dots">{#each evs.slice(0, 4) as ev (ev.id)}<i class:p={isPending(ev, now)}></i>{/each}</span>
                {/if}
                {#each evs as ev (ev.id)}
                  <button class="ch" class:p={isPending(ev, now)} class:cut={ev.cancelled} title={ev.title} tabindex={wide ? 0 : -1}
                    onclick={(e) => { e.stopPropagation(); open(ev); }}>{ev.all_day ? '' : timeHM(ev.starts_at)} {ev.title}</button>
                {/each}
              </div>
            {/if}
          {/each}
        </div>
      </div>
      {#if !wide && selDay !== null}
        <div class="agd">{agendaDay(new Date(month.year, month.month, selDay))}</div>
        {#each dayItems as inv (inv.id)}{@render item(inv)}{:else}<p class="agh">Nenhuma reunião neste dia.</p>{/each}
      {/if}
    {/if}
  </div>
</section>
