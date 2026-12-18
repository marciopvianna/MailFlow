<script lang="ts">
  import Icon from '../lib/Icon.svelte';
  import { MONTHS, timeHM, dayName } from '../lib/format';
  import { errorMessage, inviteRespond, type Invite, type InviteResponse } from '../lib/api';

  let { invite, onchange }: { invite: Invite; onchange?: (inv: Invite) => void } = $props();

  let busy = $state(false);
  let error = $state<string | null>(null);
  let current = $state<Invite | null>(null);
  const inv = $derived(current ?? invite);

  const LABEL: Record<InviteResponse, string> = {
    accepted: 'Você aceitou',
    tentative: 'Você respondeu talvez',
    declined: 'Você recusou',
  };
  const REPLY: Record<InviteResponse, string> = {
    accepted: 'aceitou',
    tentative: 'respondeu talvez',
    declined: 'recusou',
  };

  const start = $derived(new Date(inv.starts_at * 1000));
  const replies = $derived(inv.attendees.filter((a) => a.response !== null));

  async function respond(r: InviteResponse | null) {
    busy = true;
    error = null;
    try {
      current = await inviteRespond(inv.id, r);
      onchange?.(current);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="inv">
  <div class="leaf" aria-hidden="true">
    <small>{MONTHS[start.getMonth()].slice(0, 3)}</small><b>{start.getDate()}</b>
  </div>
  <div class="ii">
    <b>{inv.title}</b>
    <span>{dayName(start)}, {timeHM(inv.starts_at)} às {timeHM(inv.ends_at)}</span>
    {#if inv.location}<span>{inv.location}</span>{/if}
    <small>Organizado por {inv.organizer}. Convite recebido em convite.ics</small>
  </div>
  <div class="rsvp">
    {#if inv.my_response}
      <span class="done"><Icon name="check" size={17} />{LABEL[inv.my_response]}</span>
      <button class="lnk" disabled={busy} onclick={() => respond(null)}>Alterar resposta</button>
    {:else}
      <button class="rb pri" disabled={busy} onclick={() => respond('accepted')}>Aceitar</button>
      <button class="rb" disabled={busy} onclick={() => respond('tentative')}>Talvez</button>
      <button class="rb" disabled={busy} onclick={() => respond('declined')}>Recusar</button>
    {/if}
  </div>
  <small class="hint" style="grid-column: 1 / -1">Dados sintéticos: nenhuma resposta foi enviada.</small>
  {#if error}<small class="hint" role="alert" style="grid-column: 1 / -1">{error}</small>{/if}
</div>
{#each replies as a (a.name)}
  <div class="ev"><Icon name="check" size={14} />{a.name} {REPLY[a.response!]}</div>
{/each}
