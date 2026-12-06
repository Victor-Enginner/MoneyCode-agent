// SPDX-License-Identifier: Apache-2.0
//! Configuração única do operador (`config/operacao.json`), editada pela aba Ajustes do Console.
//! Substitui `tuning.json` + `stake.json`: no primeiro boot migra os dois e passa a ser a única fonte.
//! Também calcula o custo do ciclo inteiro de cada tipo de aposta, para a tela mostrar antes de salvar.

use crate::dag::{zero_insurance_cents, EVEN_MONEY_BASE_CENTS, EVEN_MONEY_MAX_STEPS};
use monster_risk::{even_money_stake_cents, even_money_zero_chip, stake_cents};
use monster_strategy_native::{matcher_kind, BetKind, MatcherTuning, MATCHER_IDS};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Versão do formato do arquivo.
pub const OPERACAO_VERSION: u32 = 1;

/// Fichas de entrada por fora que o operador pode escolher (centavos).
/// Fora desta lista é recusado: cada valor muda a escada e passa pelo Monte Carlo.
pub const ALLOWED_BASES: [u64; 5] = [10, 20, 40, 50, 100];

/// Degraus da escada ×3 de coluna/dúzia (o mesmo `max_steps` do `Cfg` do core).
pub const OUTSIDE_MAX_STEPS: u8 = 5;

/// Mesa conhecida pelo MONSTER.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct MesaInfo {
    pub id: &'static str,
    pub nome: &'static str,
    pub provedora: &'static str,
    /// Fichas da bandeja da mesa (centavos).
    pub fichas_cents: &'static [u64],
    /// `false` enquanto não existe adaptador de captura e clique para a mesa.
    pub pronta: bool,
}

/// Catálogo de mesas. A Immersive só fica pronta na Fase 2 (adaptador Evolution).
pub const MESAS: [MesaInfo; 2] = [
    MesaInfo {
        id: "brasileira",
        nome: "Roleta Brasileira",
        provedora: "Playtech",
        fichas_cents: &[10, 20, 50, 100, 500, 1000, 2000, 5000],
        pronta: true,
    },
    MesaInfo {
        id: "immersive",
        nome: "Immersive Roulette",
        provedora: "Evolution",
        fichas_cents: &[10, 50, 100, 500, 2500, 10000],
        pronta: false,
    },
];

/// Mesa ligada ou desligada pelo operador.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MesaCfg {
    pub id: String,
    pub ligada: bool,
}

/// Fichas de entrada (centavos).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fichas {
    /// Ficha por cobertura de coluna/dúzia; o 1:1 usa `max(isto, 40)`.
    pub por_fora_cents: u64,
    /// Lucro alvo da escada de números (só vale com `apenas_por_fora = false`).
    pub numero_cents: u64,
}

/// Conteúdo de `config/operacao.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operacao {
    pub v: u32,
    pub mesas: Vec<MesaCfg>,
    pub fichas: Fichas,
    /// `true` = só coluna, dúzia e 1:1; estratégias de número ficam desligadas à força.
    pub apenas_por_fora: bool,
    /// Faixas de repetição e estratégias desligadas pelo operador.
    pub padroes: MatcherTuning,
}

impl Default for Operacao {
    fn default() -> Self {
        Self {
            v: OPERACAO_VERSION,
            mesas: MESAS
                .iter()
                .map(|m| MesaCfg { id: m.id.to_string(), ligada: m.pronta })
                .collect(),
            fichas: Fichas { por_fora_cents: 20, numero_cents: 10 },
            apenas_por_fora: true,
            padroes: MatcherTuning::default(),
        }
    }
}

/// De onde veio a configuração carregada no boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origem {
    /// Lida de `operacao.json`.
    Arquivo,
    /// Montada a partir de `tuning.json`/`stake.json` (primeiro boot com o arquivo novo).
    Migrada,
    /// Nenhum arquivo válido: padrão do binário.
    Padrao,
    /// `operacao.json` existe mas é inválido; o motivo fica para o log e o arquivo não é sobrescrito.
    Invalida(String),
}

impl Operacao {
    /// Recusa ficha fora da lista, mesa desconhecida ou não pronta, e faixas inválidas.
    pub fn validate(&self) -> Result<(), String> {
        if self.v != OPERACAO_VERSION {
            return Err(format!("versão {} desconhecida (esperada {OPERACAO_VERSION})", self.v));
        }
        if !ALLOWED_BASES.contains(&self.fichas.por_fora_cents) {
            return Err(format!("ficha por fora inválida; escolha entre {ALLOWED_BASES:?} centavos"));
        }
        if !ALLOWED_BASES.contains(&self.fichas.numero_cents) {
            return Err(format!("ficha de número inválida; escolha entre {ALLOWED_BASES:?} centavos"));
        }
        for m in &self.mesas {
            let info = MESAS
                .iter()
                .find(|i| i.id == m.id)
                .ok_or_else(|| format!("mesa desconhecida: {}", m.id))?;
            if m.ligada && !info.pronta {
                return Err(format!("{} ainda não tem adaptador (Fase 2): não pode ser ligada", info.nome));
            }
        }
        if !self.mesas.iter().any(|m| m.ligada) {
            return Err("ligue pelo menos uma mesa".to_string());
        }
        self.padroes.validate()
    }

    /// Ajuste que o motor usa: o do operador mais as estratégias de número quando `apenas_por_fora`.
    pub fn effective_tuning(&self) -> MatcherTuning {
        let mut t = self.padroes.clone();
        if self.apenas_por_fora {
            for id in MATCHER_IDS {
                let numero = matches!(matcher_kind(id), Some((BetKind::Numero, _)));
                if numero && !t.disabled.iter().any(|d| d == id) {
                    t.disabled.push(id.to_string());
                }
            }
        }
        t
    }

    /// Mesa ligada?
    pub fn mesa_ligada(&self, id: &str) -> bool {
        self.mesas.iter().any(|m| m.id == id && m.ligada)
    }

    /// Lê `operacao.json`; sem ele, migra `tuning.json` + `stake.json`; sem nada, padrão.
    pub fn load_or_migrate(operacao: &Path, tuning: &Path, stake: &Path) -> (Self, Origem) {
        if let Ok(raw) = std::fs::read_to_string(operacao) {
            return match serde_json::from_str::<Operacao>(&raw) {
                Ok(op) => match op.validate() {
                    Ok(()) => (op, Origem::Arquivo),
                    Err(err) => (Self::migrate(tuning, stake).0, Origem::Invalida(err)),
                },
                Err(err) => (Self::migrate(tuning, stake).0, Origem::Invalida(format!("JSON ilegível: {err}"))),
            };
        }
        Self::migrate(tuning, stake)
    }

    fn migrate(tuning: &Path, stake: &Path) -> (Self, Origem) {
        let mut op = Self::default();
        let mut migrou = false;
        if let Some(t) = std::fs::read_to_string(tuning)
            .ok()
            .and_then(|raw| serde_json::from_str::<MatcherTuning>(&raw).ok())
            .filter(|t| t.validate().is_ok())
        {
            op.padroes = t;
            migrou = true;
        }
        if let Some(v) = std::fs::read_to_string(stake)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        {
            let pick = |k: &str| v.get(k).and_then(serde_json::Value::as_u64).filter(|b| ALLOWED_BASES.contains(b));
            if let Some(b) = pick("base_cents") {
                op.fichas.por_fora_cents = b;
                migrou = true;
            }
            if let Some(b) = pick("number_base_cents") {
                op.fichas.numero_cents = b;
            }
        }
        (op, if migrou { Origem::Migrada } else { Origem::Padrao })
    }

    /// Grava de forma atômica (arquivo temporário + rename): queda no meio nunca deixa JSON pela metade.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, body + "\n")?;
        std::fs::rename(&tmp, path)
    }
}

/// Um degrau da escada com o que sai da banca nele.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DegrauCusto {
    pub degrau: u8,
    /// Ficha por cobertura no degrau.
    pub ficha_cents: u64,
    /// Total apostado no degrau (coberturas + ficha do 0).
    pub total_cents: u64,
    /// Soma dos degraus até aqui: o que se perde se o ciclo estourar neste degrau.
    pub acumulado_cents: u64,
    /// O que a trava de exposição mede no degrau (coluna/dúzia: as 2 coberturas; 1:1: aposta + 0).
    pub exposicao_cents: u64,
}

/// Escada completa de um tipo de aposta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CustoCiclo {
    pub tipo: BetKind,
    pub degraus: Vec<DegrauCusto>,
    /// Pior caso: o ciclo inteiro perdido.
    pub pior_caso_cents: u64,
}

/// Coluna ou dúzia: 2 coberturas, escada ×3, ficha no 0 a partir do degrau 3.
pub fn custo_por_fora(tipo: BetKind, base_cents: u64) -> CustoCiclo {
    let mut acumulado = 0;
    let degraus = (1..=OUTSIDE_MAX_STEPS)
        .map(|k| {
            let ficha = stake_cents(k, base_cents);
            let fora = 2 * ficha;
            let total = fora + zero_insurance_cents(k, fora).unwrap_or(0);
            acumulado += total;
            DegrauCusto { degrau: k, ficha_cents: ficha, total_cents: total, acumulado_cents: acumulado, exposicao_cents: fora }
        })
        .collect();
    CustoCiclo { tipo, degraus, pior_caso_cents: acumulado }
}

/// 1:1: uma cobertura com o 0 em todo degrau, ficha mínima 0,40, até 11 degraus.
pub fn custo_um_pra_um(base_cents: u64) -> CustoCiclo {
    let base = base_cents.max(EVEN_MONEY_BASE_CENTS);
    let mut acumulado = 0;
    let degraus = (1..=EVEN_MONEY_MAX_STEPS)
        .map(|k| {
            let ficha = even_money_stake_cents(k, base);
            let total = ficha + even_money_zero_chip(ficha);
            acumulado += total;
            DegrauCusto { degrau: k, ficha_cents: ficha, total_cents: total, acumulado_cents: acumulado, exposicao_cents: total }
        })
        .collect();
    CustoCiclo { tipo: BetKind::UmPraUm, degraus, pior_caso_cents: acumulado }
}

/// Quantos degraus a banca aguenta: o degrau `k` só entra se a exposição dele couber em
/// `max_exposure_pct` da banca que sobrou depois de perder os anteriores (mesma regra do gate).
pub fn alcance(custo: &CustoCiclo, banca_cents: i64, max_exposure_pct: f64) -> u8 {
    let mut alcance = 0;
    let mut perdido = 0u64;
    for d in &custo.degraus {
        let banca = banca_cents - perdido as i64;
        if banca <= 0 || d.exposicao_cents as f64 > banca as f64 * max_exposure_pct {
            break;
        }
        alcance = d.degrau;
        perdido = d.acumulado_cents;
    }
    alcance
}

/// Os três ciclos por fora para uma ficha base.
pub fn custos(base_cents: u64) -> Vec<CustoCiclo> {
    vec![
        custo_por_fora(BetKind::Coluna, base_cents),
        custo_por_fora(BetKind::Duzia, base_cents),
        custo_um_pra_um(base_cents),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp_dir(nome: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("monster-operacao-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("tmp");
        d
    }

    #[test]
    fn coluna_a_20_centavos_custa_49_70_no_pior_caso() {
        let c = custo_por_fora(BetKind::Coluna, 20);
        let totais: Vec<u64> = c.degraus.iter().map(|d| d.total_cents).collect();
        // 40, 120, 360+10, 1080+30, 3240+90
        assert_eq!(totais, vec![40, 120, 370, 1110, 3330]);
        assert_eq!(c.pior_caso_cents, 4970);
    }

    #[test]
    fn um_pra_um_segue_a_escada_do_risco_com_o_zero() {
        let c = custo_um_pra_um(20);
        assert_eq!(c.degraus.len(), usize::from(EVEN_MONEY_MAX_STEPS));
        // base sobe para 0,40 e o 0 entra desde o degrau 1
        assert_eq!(c.degraus[0].ficha_cents, 40);
        assert_eq!(c.degraus[0].total_cents, 40 + even_money_zero_chip(40));
        assert_eq!(c.degraus[1].ficha_cents, even_money_stake_cents(2, 40));
        let soma: u64 = c.degraus.iter().map(|d| d.total_cents).sum();
        assert_eq!(c.pior_caso_cents, soma);
    }

    #[test]
    fn banca_de_80_aguenta_a_coluna_inteira_e_corta_o_1_pra_1_cedo() {
        let coluna = custo_por_fora(BetKind::Coluna, 20);
        // degrau 5: 3240 <= 0,55 x (8000 - 1640) = 3498
        assert_eq!(alcance(&coluna, 8_000, 0.55), 5);
        // com R$ 40: degrau 4 (1080) cabe em 0,55 x (4000 - 530) = 1908; o 5 (3240) não
        assert_eq!(alcance(&coluna, 4_000, 0.55), 4);
        let um = custo_um_pra_um(20);
        // 1:1 com R$ 80: a trava corta no degrau 6 dos 11 (o resto só com banca maior)
        assert_eq!(alcance(&um, 8_000, 0.55), 6);
        assert_eq!(alcance(&coluna, 0, 0.55), 0);
    }

    #[test]
    fn apenas_por_fora_desliga_todas_as_estrategias_de_numero() {
        let mut op = Operacao::default();
        op.padroes.disabled.clear();
        let t = op.effective_tuning();
        assert!(t.disabled.iter().any(|d| d == "terminal_quente"));
        assert!(t.disabled.iter().any(|d| d == "script_familia_057"));
        assert!(!t.disabled.iter().any(|d| d == "quebra_permanencia_coluna"));
        assert!(!t.disabled.iter().any(|d| d == "quebra_numero_repetido"));
        // o que o operador desligou não é tocado
        assert!(op.padroes.disabled.is_empty());
        op.apenas_por_fora = false;
        assert!(op.effective_tuning().disabled.is_empty());
    }

    #[test]
    fn immersive_nao_liga_antes_do_adaptador() {
        let mut op = Operacao::default();
        assert!(op.validate().is_ok());
        op.mesas.iter_mut().for_each(|m| m.ligada = m.id == "immersive");
        assert!(op.validate().expect_err("recusa").contains("Fase 2"));
    }

    #[test]
    fn recusa_ficha_fora_da_lista_e_mesa_nenhuma() {
        let mut op = Operacao::default();
        op.fichas.por_fora_cents = 30;
        assert!(op.validate().is_err());
        let mut op = Operacao::default();
        op.mesas.iter_mut().for_each(|m| m.ligada = false);
        assert!(op.validate().is_err());
    }

    #[test]
    fn migra_tuning_e_stake_no_primeiro_boot_e_depois_le_o_arquivo() {
        let d = tmp_dir("migra");
        let (opp, tp, sp) = (d.join("operacao.json"), d.join("tuning.json"), d.join("stake.json"));
        std::fs::write(
            &tp,
            r#"{"coluna":{"min":3,"max":6},"duzia":{"min":4,"max":6},"cor":{"min":6,"max":12},
               "alto_baixo":{"min":6,"max":12},"par_impar":{"min":6,"max":12},"disabled":["setor_vies"]}"#,
        )
        .expect("tuning");
        std::fs::write(&sp, r#"{"base_cents": 40, "number_base_cents": 10}"#).expect("stake");

        let (op, origem) = Operacao::load_or_migrate(&opp, &tp, &sp);
        assert_eq!(origem, Origem::Migrada);
        assert_eq!(op.fichas.por_fora_cents, 40);
        assert_eq!(op.padroes.sequences.coluna.min, 3);
        assert_eq!(op.padroes.disabled, vec!["setor_vies".to_string()]);

        op.save(&opp).expect("salva");
        let (lido, origem) = Operacao::load_or_migrate(&opp, &tp, &sp);
        assert_eq!(origem, Origem::Arquivo);
        assert_eq!(lido, op);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn arquivo_invalido_nao_derruba_o_boot_e_diz_o_motivo() {
        let d = tmp_dir("invalido");
        let opp = d.join("operacao.json");
        std::fs::write(&opp, "{ quebrado").expect("escreve");
        let (op, origem) = Operacao::load_or_migrate(&opp, &d.join("x.json"), &d.join("y.json"));
        assert!(matches!(origem, Origem::Invalida(_)));
        assert_eq!(op, Operacao::default());
        // o arquivo ruim fica no disco para o operador ver
        assert_eq!(std::fs::read_to_string(&opp).expect("lê"), "{ quebrado");
        let _ = std::fs::remove_dir_all(&d);
    }
}
