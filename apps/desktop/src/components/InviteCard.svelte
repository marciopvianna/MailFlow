<script module lang="ts">
  import { SvelteMap } from 'svelte/reactivity';
  /** Resultado do último envio por convite: a conversa recarrega logo depois. */
  const notes = new SvelteMap<number, string>();
</script>

<script lang="ts">
  import { type Key, marker, t } from '../lib/i18n.svelte';
  import Icon from '../lib/Icon.svelte';
  import { monthName } from '../lib/format';
  import { attendeeSummary, canRespond, inviteWhen, recurrenceText } from '../lib/calendar';
  import { errorMessage, inviteRespond, type Invite, type InviteAnswer, type InviteResponse } from '../lib/api';

  let { invite, onchange }: { invite: Invite; onchange?: (inv: Invite) => void } = $props();

  let busy = $state(false);
  let changing = $state(false);
  let error = $state<string | null>(null);
  let current = $state<Invite | null>(null);
  const inv = $derived(current ?? invite);

  const LABEL: Record<InviteResponse, Key> = {
    accepted: 'Você aceitou',
    tentative: 'Você respondeu talvez',
    declined: 'Você recusou',
  };
  const SENT: Record<NonNullable<InviteAnswer['state']>, Key> = {
    accepted: 'Resposta aceita pelo servidor de envio.',
    queued: 'Resposta na fila: nova tentativa automática em instantes.',
    sending: 'Enviando a resposta…',
    uncertain: 'Envio incerto: a conexão caiu depois do envio. Confira em Configurações → Contas antes de responder de novo.',
  };

  const start = $derived(new Date(inv.starts_at * 1000));
  const open = $derived(canRespond(inv, Date.now() / 1000));
  const people = $derived(attendeeSummary(inv.attendees));
  const names = $derived(
    inv.attendees
      .filter((a) => a.response !== null)
      .map((a) => `${a.name}: ${t(({ accepted: 'aceitou', tentative: 'talvez', declined: 'recusou' } as const)[a.response!])}`)
      .join('\n'),
  );
  /** Por que não há botões. */
  const closed = $derived(
    inv.cancelled
      ? t('Reunião cancelada pelo organizador.')
      : !inv.is_current
        ? t('Há uma versão mais nova deste convite.')
        : inv.ends_at <= Date.now() / 1000
          ? t('Esta reunião já terminou.')
          : t('Este evento não pede resposta.'),
  );

  async function respond(r: InviteResponse) {
    busy = true;
    error = null;
    notes.delete(inv.id);
    try {
      const a = await inviteRespond(inv.id, r);
      current = a.invite;
      changing = false;
      if (a.state) notes.set(a.invite.id, t(SENT[a.state]));
      onchange?.(a.invite);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="inv" class:off={inv.cancelled || !inv.is_current}>
  <div class="leaf" aria-hidden="true">
    <small>{monthName(start.getMonth()).slice(0, 3)}</small><b>{start.getDate()}</b>
  </div>
  <div class="ii">
    <b>{marker(inv.title)}</b>
    <span class="when">{inviteWhen(inv)}</span>
    {#if inv.recurrence}<span>{recurrenceText(inv.recurrence)}</span>{/if}
    {#if inv.location}<span>{inv.location}</span>{/if}
    {#if inv.organizer}<small>{t('Organizado por {organizer}', { organizer: inv.organizer })}</small>{/if}
    {#if people}<small title={names}>{people}</small>{/if}
    {#if inv.zone_assumed}<small>{t('O convite não informa o fuso; o horário supõe o deste computador.')}</small>{/if}
  </div>
  <div class="rsvp">
    {#if inv.my_response && !changing}
      <span class="done"><Icon name={inv.my_response === 'declined' ? 'x' : 'check'} size={17} />{t(LABEL[inv.my_response])}</span>
      {#if open}<button class="lnk" onclick={() => (changing = true)}>{t('Alterar resposta')}</button>{/if}
    {:else if open}
      <button class="rb" class:pri={!changing} disabled={busy} onclick={() => respond('accepted')}>{t('Aceitar')}</button>
      <button class="rb" disabled={busy} onclick={() => respond('tentative')}>{t('Talvez')}</button>
      <button class="rb" disabled={busy} onclick={() => respond('declined')}>{t('Recusar')}</button>
      {#if changing}<button class="lnk" disabled={busy} onclick={() => (changing = false)}>{t('Manter resposta')}</button>{/if}
    {/if}
    {#if !open}<span class="why">{closed}</span>{/if}
  </div>
  {#if error}
    <small class="hint bad" role="alert">{error}</small>
  {:else if busy}
    <small class="hint" role="status">{t('Enviando a resposta…')}</small>
  {:else if notes.has(inv.id) && !changing}
    <small class="hint" role="status">{notes.get(inv.id)}</small>
  {:else if inv.synthetic}
    <small class="hint">{t('Dados sintéticos: nenhuma resposta é enviada.')}</small>
  {:else if open && (!inv.my_response || changing)}
    <small class="hint">{t('A resposta vai por e-mail para {reply_to}.', { reply_to: inv.reply_to })}</small>
  {/if}
</div>
