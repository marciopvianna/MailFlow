<a href="../../adr/0020-color-palettes.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0020-color-palettes.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0020 — Paletas de cores: duas opções sóbrias

- **Status:** aceita (cores escolhidas pelo usuário em 2026-12-24)

## Contexto
O usuário pediu mais duas aparências, formais e discretas, para uso em empresas. O ADR 0002 definiu uma só paleta, Cobalto e limão.

## Alternativas
| Questão | Opções | Escolha |
|---|---|---|
| Cores | quatro candidatas em mockup: Grafite e gelo, Pinho e latão, Marinho e champanhe, Vinho e areia | **Grafite e gelo** e **Pinho e latão** |
| Relação com o tema | novos itens em "Tema"; **escolha separada** | Separada: cada paleta funciona em claro, escuro e igual ao sistema |
| Quadros com iniciais | uma tinta por pessoa; **uma só tinta** | Uma só nas paletas novas; Cobalto e limão não muda |

## Decisão
- `data-palette` no elemento raiz troca só os tokens; nenhuma tela ou regra de layout é duplicada.
- Cobalto e limão continua o padrão. A regra do limão vale para o destaque de cada paleta: só no que pede atenção.
- A preferência fica em `settings` (`ui`), campo `palette`, sem migration. Valor desconhecido volta para Cobalto e limão.

## Consequências
- Toda paleta nova precisa definir os mesmos tokens e passar nos mesmos pares de contraste; o teste falha se faltar algum.
- O logotipo e o ícone do app no Windows continuam nas cores originais.

## Evidência
- `contrast.test.ts`: três paletas, claro e escuro, todos os pares aprovados.
- Janela do app (compilação de desenvolvimento, dados fictícios): troca na hora e preferência mantida ao reabrir.
- **Não testado:** Linux, Android e o efeito na memória (só mudam valores de CSS).
