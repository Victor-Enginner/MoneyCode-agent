# Estudo da Immersive Roulette (Evolution) na Jogatudo — Fase 2, só leitura

Data: 06/12/2026, com o MONSTER em live na Roleta Brasileira ao mesmo tempo. Nenhum clique na Immersive. Scripts em `scripts/estudo-evolution/`.

## 1. As duas mesas juntas (portão da Fase 0)

- **As duas ficam abertas ao mesmo tempo na mesma conta**, com o jogo carregado (vídeo, pano, "PLACE YOUR BETS") e a Brasileira operando em live.
- **Saldo único:** a Immersive mostra o mesmo saldo da Brasileira (R$ 82,93). Confirma a premissa do coordenador de banca do desenho.
- **Uma aba por janela, as duas visíveis.**
  - Duas abas na mesma janela: só a ativa fica `visible`. A outra fica `hidden`, e a Evolution nem sai da tela de carregamento.
  - Corrigido abrindo a Immersive numa janela própria (`Target.createTarget {newWindow:true}`), sem mexer na janela da Brasileira.
  - Os cliques por CDP vão direto à página, então uma janela sobre a outra não bloqueia clique.
- **O Chrome do `start-monster` não tinha os flags anti-throttling do watchdog.** Com a janela atrás de outra, as duas mesas ficavam `hidden`. Corrigido em `start-monster.ps1`; vale no próximo início do Chrome.
  - Hipótese a confirmar: isso pode explicar parte do "lag nas colunas" de 17/11.

## 2. Onde está cada coisa (iframe `…/frontend/evo/r2/`)

O jogo roda num **contexto de execução que não é o padrão do frame**: `Runtime.evaluate` sem `contextId` só vê a tela de carregamento. Escolher o contexto com mais `[data-role]` (ver `estudo_spots.mjs`).

| Para quê | Seletor | Formato observado |
|---|---|---|
| Estado da rodada | `[data-role="traffic-light-text"]` | `PLACE YOUR BETS` → `BETS CLOSING` → `NEXT GAME SOON` |
| Último número | primeiro `[data-role="recent-number"]` (13 na lista) | `25` |
| Saldo | `[data-role="balance-label-value"]` | `R$82.93` com marcas bidi `U+2066..2069`; ponto decimal, vírgula de milhar (`R$24,668`) |
| Bilhete | `[data-role="total-bet-label-value"]` | `R$0` |
| Fichas | `[data-role="chip-stack"]`, `[data-role="selected-chip"]` | `0.10 0.50 1 5 25 100` (sem 0,20) |
| Desfazer / dobrar | `undo-button`, `double-button` | **o bot nunca usa** (ADR 0007) |
| Horário do jogo | `[data-role="game-time"]` | `08:36:51` |

### Pontos de aposta: `[data-bet-spot-id]`

- **Usar só dentro de `[data-role="perspective-betting-grid"]`.** Existe outra grade com os mesmos ids (a pista/racetrack), em posições diferentes.
- **Colunas** (conferido por posição, mesma linha dos números):

  | Spot | Coluna | Números |
  |---|---|---|
  | `top2to1` | 3 | 3, 6 … 36 |
  | `middle2to1` | 2 | 2, 5 … 35 |
  | `bottom2to1` | 1 | 1, 4 … 34 |

- **Demais spots:**
  - dúzias: `1st12`, `2nd12`, `3rd12`;
  - 1:1: `red`, `black`, `even`, `odd`, `from1to18`, `from19to36`;
  - números: `0` a `36`;
  - setores: `voisins_du_zero`, `tiers_du_cylindre`, `orphelins_a_cheval`, `jeu_zero`.
- **Coordenadas:** o centro do clique sai de `getBoundingClientRect()` do spot, mais o deslocamento do iframe na página. Bem mais confiável que o pano em canvas da Playtech.

## 3. Ciclo da rodada (2 rodadas medidas)

| Fase | Duração |
|---|---|
| `PLACE YOUR BETS` | 12,1 a 12,6 s |
| `BETS CLOSING` | 11,6 a 13,4 s (ainda não sabemos se aceita aposta: tratar como fechado) |
| `NEXT GAME SOON` | ~25 s até o número aparecer em `recent-number`; a mesa reabre ~3 s depois |
| Rodada inteira | ~51 s |

**Janela útil para o bot:** do número novo até o fim de `PLACE YOUR BETS`, são ~15 s. Com o mesmo orçamento da Brasileira (§2), cabe.

## 4. Limites da mesa

- Mesa: R$ 0,10 a 10.000.
- Coluna, dúzia e 1:1: R$ 0,10 a 10.000.
- Pleno: R$ 0,10 a 1.000.
- A escada inteira cabe nos limites.

## 5. Riscos e pendências para o adaptador

1. **Janela pequena demais:** com a Immersive em 760×520, as linhas das colunas ficam a ~9 px uma da outra. Na operação, a janela precisa ser maior, ou ir para outro monitor.
2. **`BETS CLOSING`:** confirmar se aceita aposta antes de usar. Até lá, o bot só clica em `PLACE YOUR BETS`.
3. **Texto em inglês na interface:** os estados são `PLACE YOUR BETS` etc. O adaptador deve aceitar também a versão em português, caso o idioma mude.
4. **Próximo passo:**
   - adaptador de **leitura** no sidecar (número, estado, saldo, bilhete), com 200 giros sem erro;
   - depois, cliques em **dry-run** (resolver o alvo e conferir o bilhete sem confirmar).

## 6. Incidente: a Immersive aberta contaminou a Brasileira (06/12, 05:2x–05:51)

1. **O que aconteceu:** o auto-attach da captura injeta o observer em toda aba e iframe.
   - Com a Immersive aberta, a fita e o saldo dela entraram como se fossem da Brasileira. Os `spin_id` tinham dois contadores intercalados.
   - O alvo dos cliques passou a apontar às vezes para a aba da Immersive.
2. **Efeito:**
   - Padrões leram números das duas mesas misturados.
   - Os cliques abortaram por alvo não resolvido. Nenhuma ficha entrou fora do bilhete esperado; o saldo ficou intacto.
3. **Correção:** o observer não se instala em frames da Evolution (`inject.js`, spec em `sidecar/cdp/inject_spec`). A Immersive fechada às 05:51 até a correção subir.
4. **Portão da Fase 0:** o teste de 30 min deu "NÃO PASSOU" (as duas ao vivo 43/60). O motivo é o fechamento proposital da Immersive às 05:51, não uma queda da mesa: até ali, as duas estavam ao vivo em todas as checagens.
   - **Refazer** com a correção no ar.
5. **Regra para a Fase 2:** o adaptador da Evolution precisa de sessão CDP e caminho de dados próprios, com o id da mesa em todo evento. Nada de inferir a mesa pelo último payload.
