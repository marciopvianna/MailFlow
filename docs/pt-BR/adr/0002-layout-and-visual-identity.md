<a href="../../adr/0002-layout-and-visual-identity.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0002-layout-and-visual-identity.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0002 — Layout desktop e identidade visual

- **Status:** aceita (usuário, 2026-12-18). O [ADR 0020](0020-color-palettes.md) acrescenta duas paletas opcionais; esta continua o padrão.

## Contexto
A spec §4.1 propõe três painéis com barra lateral e roxo #8054DC como destaque. O usuário pediu um mockup para decidir antes de implementar.

## Alternativas avaliadas no mockup
- Layouts: A (barra lateral completa), B (trilho de ícones), C (dois painéis).
- Visual 1 (cartões flutuantes, roxo da spec): **rejeitado** pelo usuário ("cara de layout gerado por IA").
- Visual 2 (faixa sólida + aba fundida + destaque único) em quatro paletas: Tinta e selo, Petróleo e coral, **Cobalto e limão**, Vinho e areia.
- Logos: 10 propostas em SVG; geração por IA externa descartada (exigia plano pago).

## Decisão
- Layout **A com recolher para B** (faixa recolhível ao trilho de ícones; painéis retráteis exigidos pela spec).
- Visual 2 com paleta **Cobalto e limão**; tokens em docs/DESIGN_SYSTEM.md **substituem a tabela da spec §4.5**.
- Fonte Atkinson Hyperlegible Next embutida.
- Logotipo **Avião de papel** (gesto de enviar + rastro de fluxo).

## Consequências
- `packages/design-system/tokens.css` é a fonte única de cores; nada de hex solto em componentes.
- Contraste AA dos pares precisa de teste automatizado (Fase 1).
- Fonte embutida acrescenta ~60–90 KB (woff2, 3 pesos, subset latin) ao bundle; sem rede em runtime.

## Evidência
Mockup interativo aprovado (claude.ai artifact `YSqqZRXv3BNz1Abba3g8Af`).
