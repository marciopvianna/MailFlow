<script lang="ts">
  import { known, marker, t } from '../lib/i18n.svelte';
  import Icon, { type IconName } from '../lib/Icon.svelte';
  import { personInitials, personTint, shortDate } from '../lib/format';
  import {
    conversationFolders,
    conversationPeople,
    errorMessage,
    senderSignatureView,
    type Account,
    type ConversationSummary,
    type Folder,
    type Person,
    type PersonSignature,
  } from '../lib/api';
  import IsolatedView from './IsolatedView.svelte';

  let {
    conversation,
    account,
    folder,
    onnotice,
  }: {
    conversation: ConversationSummary;
    account?: Account;
    folder?: Folder;
    onnotice: (text: string) => void;
  } = $props();

  const names = $derived(conversation.participants.split(',').map((p) => marker(p.trim())).filter(Boolean));

  /** Quem escreveu, com a assinatura; nulo = carregando ou indisponível. */
  let people = $state.raw<Person[] | null>(null);
  let open = $state<string | null>(null);
  /** A assinatura aberta, como foi enviada. */
  let original = $state.raw<{ src: string; remote_blocked: number } | null>(null);
  let copied = $state('');

  const convId = $derived(conversation.id);
  const count = $derived(conversation.msg_count);

  function close() {
    open = null;
    original = null;
    copied = '';
  }

  $effect(() => {
    void convId;
    people = null;
    close();
  });

  // Mensagem nova na mesma conversa: atualiza sem fechar o que está aberto.
  $effect(() => {
    const id = convId;
    void count;
    let live = true;
    conversationPeople(id)
      .then((v) => {
        if (live) people = v;
      })
      .catch(() => {
        // Sem as assinaturas, ficam os nomes que a conversa já traz.
      });
    return () => {
      live = false;
    };
  });

  const personKey = (p: Person) => p.address || p.name;

  function toggle(p: Person) {
    const k = personKey(p);
    const was = open === k;
    close();
    if (!was) open = k;
  }

  async function showOriginal(s: PersonSignature, images: boolean) {
    const k = open;
    try {
      const v = await senderSignatureView(s.message_id, images);
      if (open === k) original = v;
    } catch (e) {
      onnotice(errorMessage(e));
    }
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      copied = text;
      onnotice(t('Copiado.'));
    } catch {
      onnotice(t('Não foi possível copiar.'));
    }
  }

  /** O endereço de quem escreveu aparece mesmo que a assinatura não o traga. */
  function fields(p: Person, s: PersonSignature): [IconName, string][] {
    const emails = s.emails.length ? s.emails : p.address ? [p.address] : [];
    return [
      ...s.phones.map((v): [IconName, string] => ['phone', v]),
      ...emails.map((v): [IconName, string] => ['mail', v]),
      ...s.sites.map((v): [IconName, string] => ['globe', v]),
    ];
  }

  // Pastas/marcadores do servidor onde a conversa está (null = carregando ou indisponível).
  let onServer = $state<string[] | null>(null);
  $effect(() => {
    const id = conversation.id;
    let live = true;
    onServer = null;
    conversationFolders(id)
      .then((v) => {
        if (live) onServer = v.map((f) => known(f.label));
      })
      .catch(() => {
        if (live) onServer = [];
      });
    return () => {
      live = false;
    };
  });
</script>

{#snippet head(name: string, sub: string)}
  {@const [bg, fg] = personTint(name)}
  <span class="av" aria-hidden="true" style:background={bg} style:color={fg}>{personInitials(name)}</span>
  <span class="who"><b>{name}</b>{#if sub}<small>{sub}</small>{/if}</span>
{/snippet}

<aside class="ctx" aria-label={t('Detalhes da conversa')}>
  <div class="dragbar" data-drag></div>
  <h3>{t('Participantes')}</h3>
  <ul class="pl">
    {#if people && people.length > 0}
      {#each people as p (personKey(p))}
        {@const s = p.signature}
        {@const on = open === personKey(p)}
        <li>
          {#if s}
            <button class="ph" aria-expanded={on} onclick={() => toggle(p)}>
              {@render head(p.name, s.role ?? s.company ?? t('Ver assinatura'))}
              <Icon name={on ? 'up' : 'down'} size={18} />
            </button>
            {#if on}
              <div class="sg">
                {#if original}
                  <IsolatedView src={original.src} title={t('Assinatura de {name}', { name: p.name })} />
                {:else}
                  {#if s.company}<b>{s.company}</b>{/if}
                  {#each s.other as line, i (i)}<p>{line}</p>{/each}
                  {#each fields(p, s) as [icon, value] (icon + value)}
                    <div class="sgf">
                      <Icon name={icon} size={18} /><span>{value}</span>
                      <button class="ib" title={t('Copiar')} aria-label={t('Copiar {value}', { value })} onclick={() => copy(value)}>
                        <Icon name={copied === value ? 'check' : 'copy'} size={16} />
                      </button>
                    </div>
                  {/each}
                {/if}
                <div class="ft">
                  <span>{t('Do e-mail de {shortDate}', { shortDate: shortDate(s.sent_at) })}</span>
                  {#if original}
                    {#if original.remote_blocked > 0}
                      <button class="lnk" title={t('Abrir avisa o remetente')} onclick={() => showOriginal(s, true)}>{t('Carregar imagens')}</button>
                    {/if}
                    <button class="lnk" onclick={() => (original = null)}>{t('Ver dados')}</button>
                  {:else}
                    <button class="lnk" onclick={() => showOriginal(s, false)}>{t('Ver original')}</button>
                  {/if}
                </div>
              </div>
            {/if}
          {:else}
            <div class="ph">{@render head(p.name, t('Sem assinatura nesta conversa'))}</div>
          {/if}
        </li>
      {/each}
    {:else}
      {#each names as p, i (p + i)}
        <li><div class="ph">{@render head(p, '')}</div></li>
      {/each}
    {/if}
  </ul>
  <h3>{t('Detalhes')}</h3>
  <dl class="kv">
    <dt>{t('Conta')}</dt><dd>{account ? `${account.name} (${account.address})` : t('Desconhecida')}</dd>
    <dt>{t('Pasta')}</dt><dd>{folder ? `${folder.name}${folder.kind === 'imap' ? ` (${t('servidor')})` : ` (${t('local')})`}` : t('Nenhuma')}</dd>
    {#if onServer && onServer.length > 0}
      <dt>{t('No servidor')}</dt><dd>{onServer.join(', ')}</dd>
    {/if}
    <dt>{t('Mensagens')}</dt><dd>{conversation.msg_count}</dd>
  </dl>
</aside>
