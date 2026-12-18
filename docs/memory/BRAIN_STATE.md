# BRAIN_STATE.md — Memória Operacional 24/7 (`gbrain` + `harness2` + `DataLab`)

## 1. Diagnóstico Sistêmico da Mesa (`DataLab` + `HazyResearch/ncm` + `simple-jev`)
- **Amostra analisada**: `500` giros reais
- **Classe de Regime (`simple-jev`)**: `WHEEL_BIAS_DETECTED`
- **Probabilidade NCM de quebra no próximo giro**: `65.8%`
- **Chi-Quadrado Roda (37 casas, df=36)**: `204.48` (viés significativo p<0.05: `true`)
- **Chi-Quadrado Colunas `2 to 1` (df=2)**: `0.65`
- **Wald-Wolfowitz Runs Z-score**: `0.39`
- **Entropia de Shannon Normalizada**: `0.9184`
- **Top 3 Números Quentes**: `19 (27x), 26 (26x), 23 (25x)`

## 2. Evidência de Estratégias (`google-research/harness2` & `Meldwork`)
- **Estratégias Tier 1 (Invictas na mesa)**: `6`
- **Lucro Líquido Combinado Tier 1**: `+R$ 23,60` (`+2360c`)

| Estratégia | Tier (`harness2`) | Ciclos (`V / E`) | Degraus (`D1·D2·D3·D4`) | P&L Histórico | Vale Entrar? |
| :--- | :--- | :---: | :---: | :---: | :---: |
| `quebra_permanencia_coluna` | `Tier1Invicto` | `39V / 0E` | `27·10·2·0` | `+780c` | `SIM` |
| `quebra_numero_repetido` | `Tier1Invicto` | `24V / 0E` | `17·4·3·0` | `+480c` | `SIM` |
| `quebra_permanencia_duzia` | `Tier1Invicto` | `19V / 0E` | `11·6·0·2` | `+380c` | `SIM` |
| `fibonacci_lag` | `Tier1Invicto` | `19V / 0E` | `13·6·0·0` | `+380c` | `SIM` |
| `quebra_cor_6x` | `Tier1Invicto` | `9V / 0E` | `4·1·2·2` | `+180c` | `SIM` |
| `quebra_par_impar_6x` | `Tier1Invicto` | `8V / 0E` | `3·2·1·1` | `+160c` | `SIM` |
| `quebra_alto_baixo_6x` | `Tier2Monitorado` | `17V / 1E` | `8·2·3·4` | `-4500c` | `NAO` |
