<a href="../DESIGN_SYSTEM.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="DESIGN_SYSTEM.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Design system

Referência visual aprovada: mockup interativo (claude.ai artifact `YSqqZRXv3BNz1Abba3g8Af`, versão de 2026-12-18). Decisão: ADR 0002. Implementação: [packages/design-system/tokens.css](../../packages/design-system/tokens.css).

## Princípios
1. **Uma só ousadia:** a faixa de navegação sólida cobalto, cuja aba ativa se funde à coluna da lista. Todo o resto é quieto.
2. **Limão só para atenção:** não lidas, ação principal ("Nova conversa"), convite sem resposta, indicador de sync.
3. **Painéis encostados**, separados por linhas finas; sem sombras decorativas, degradês, blur, cartões flutuantes.
4. **Leitura primeiro:** fonte desenhada para legibilidade; linhas curtas nos balões; contraste AA.

## Tokens de cor (substituem a spec §4.5)
| Token | Claro | Escuro | Uso |
|---|---|---|---|
| `--mf-slab` | #1E3A8A | #172B66 | faixa de navegação, cabeçalho do mini-calendário |
| `--mf-sent` | #1E3A8A | #3557C4 | balões enviados (texto branco) |
| `--mf-accent` | #D4EC5A | #D4EC5A | atenção; texto sobre ele sempre `#1B1A2E` |
| `--mf-accent-ink` | #6B8500 | #D4EC5A | limão como **traço gráfico** sobre fundo claro (ex.: rastro do logo). Não usar para texto: 4,07:1 no papel |
| `--mf-ink` | #1B1A2E | #EEEBF7 | texto principal, botões neutros |
| `--mf-ink-2` | #5E5C70 | #A9A5BD | texto secundário |
| `--mf-paper` | #FBFBF9 | #1D1A2A | superfícies (lista, cabeçalhos, composer) |
| `--mf-desk` | #F1F0F4 | #15131F | fundo da conversa, campos |
| `--mf-received` | #FFFFFF | #262236 | balões recebidos |
| `--mf-line` | #DFDDE6 | #302B42 | divisórias (decorativas) |
| `--mf-control-line` | #85829A | #77729A | borda de campos de texto (≥ 3:1, WCAG 1.4.11) |
| `--mf-hover` | #EFEDF5 | #252135 | fundo ao passar o ponteiro |
| `--mf-selected` | color-mix(sent 14%, paper) | idem | item selecionado |

Contraste WCAG 2.x (calculado em 2026-12-18 pela fórmula de luminância relativa):

| Par | Razão | AA texto |
|---|---|---|
| branco / #1E3A8A (faixa, enviadas) | 10,36 | ok |
| branco / #172B66 (faixa escura) | 13,34 | ok |
| branco / #3557C4 (enviadas escuro) | 6,34 | ok |
| #1B1A2E / #D4EC5A (texto sobre limão) | 12,92 | ok |
| #1B1A2E / #FBFBF9 (texto) | 16,43 | ok |
| #EEEBF7 / #1D1A2A (texto escuro) | 14,48 | ok |
| #5E5C70 / #FBFBF9 (secundário) | 6,25 | ok |
| #5E5C70 / #F1F0F4 (secundário na mesa) | 5,71 | ok |
| #A9A5BD / #1D1A2A (secundário escuro) | 7,14 | ok |
| #A9A5BD / #15131F | 7,69 | ok |
| #D4EC5A / #1E3A8A (limão na faixa) | 7,86 | ok |
| #6B8500 / #FBFBF9 (limão escuro) | 4,07 | **só gráfico (≥ 3:1)** |

Teste automatizado: [contrast.test.ts](../../apps/desktop/src/lib/contrast.test.ts) lê o `tokens.css` real e verifica 29 pares por tema e paleta (texto 4,5:1; componentes, foco e gráficos 3:1), inclusive o branco translúcido da faixa e `--mf-selected`. Anel de foco: `--mf-accent-ink` nas superfícies e `--mf-accent` dentro da faixa cobalto (o traço escuro do limão some sobre o cobalto).

### Outras paletas (ADR 0020)
Escolhidas em Configurações > Aparência > Cores, por `data-palette` no elemento raiz. Todos os valores estão no `tokens.css`.

| Paleta | Faixa (claro / escuro) | Enviadas | Destaque |
|---|---|---|---|
| Cobalto e limão (padrão) | #1E3A8A / #172B66 | #1E3A8A / #3557C4 | #D4EC5A |
| Grafite e gelo (`graphite`) | #2C333D / #20262E | #3B4857 / #4A5C70 | #C3D5E6 / #B5CADF |
| Pinho e latão (`pine`) | #1F3D37 / #17302B | #28594F / #2F665B | #DCC48A / #D8C08A |

O destaque segue a mesma regra do limão: só no que pede atenção. Nas duas paletas sóbrias, os quadros com iniciais usam uma só tinta (`--mf-avatar`).

Temas: `light`, `dark`, `system` via `color-scheme` + `light-dark()` no elemento raiz; troca em tempo real, preferência persistida no banco local.

## Tipografia
- **Atkinson Hyperlegible Next** (OFL), embutida a partir de `@fontsource/atkinson-hyperlegible-next` (pesos 400/700/800, subset latin). Fallback: Segoe UI, system-ui.
- Escala: 12.5 (meta) · 13.5 (secundário) · 15 (corpo) · 16 (composer) · 19 (título da conversa) · 22 (título de coluna).

## Layout desktop
```
┌──────────┬────────────────┬───────────────────────────────┬──────────┐
│ faixa    │ lista          │ conversa                      │ contexto │
│ 220px    │ 330px          │ 1fr                           │ 300px    │
│ (64 rec.)│ (100% ampliado)│ (oculta no calendário ampliado)│ opcional │
└──────────┴────────────────┴───────────────────────────────┴──────────┘
```
- Faixa recolhível para trilho de ícones (64 px); recolhida ou não, as pastas também ficam no menu do título da lista. O filtro é um botão dentro da busca, que mostra o nome e um X quando está em uso.
- Sem a barra do sistema: minimizar, maximizar e fechar (46×34 px) no canto superior direito. Os cabeçalhos arrastam a janela.
- Configurações: lista de seções de 290 px com o estado de cada uma; conteúdo de até 680 px em linhas (nome, valor, ação sublinhada) com um editor por vez. No Android, lista em três grupos (E-mail, Suas mensagens, Aplicativo) de linhas de 64 px, e cada seção abre em tela própria com o nome na barra.
- Contexto: cada pessoa que escreveu é uma linha de 56 px com o cargo. Clicar abre empresa, telefones, e-mail e site, cada um com botão de copiar; "Ver original" troca os dados pela assinatura como foi enviada. Uma pessoa aberta por vez.
- Densidade: compacta (6 px), normal (10 px), confortável (15 px) de respiro vertical.

## Componentes
Faixa/aba ativa · item de conversa (quadro arredondado com as iniciais da pessoa, sempre na mesma tinta, título, prévia, hora, contador limão) · balão recebido/enviado · separador de dia (texto + linha) · cartão de anexo · cartão de convite (folha de calendário, título, data/hora, local, Aceitar/Talvez/Recusar) · linha de evento compacta ("Ana aceitou o convite") · composer em linha · chips de filtro e menu "Mais" (caixas clássicas) · Agenda Lista/Mês e calendário ampliado.

## Logotipo
Avião de papel com rastro curvo (fluxo). `brand/logo-mark.svg` (viewBox 48, traço 3,4, pontas arredondadas). Sobre cobalto: avião branco, rastro limão. Sobre papel: avião cobalto, rastro `#6B8500`. Lockup: marca + "MailFlow" em Atkinson 800, uma só cor.

## Movimento
Somente respostas a ação do usuário: recolher faixa, ampliar calendário (~300 ms em `grid-template-columns` + opacidade), entrada dos itens do calendário. Tudo desligado com `prefers-reduced-motion: reduce`.
