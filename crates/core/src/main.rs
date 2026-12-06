// SPDX-License-Identifier: Apache-2.0
//! Binário principal do orquestrador `monster-core` (DAG + Risco + Executor + Reconciliador + FUI Server).
//! Sincroniza 100% ao vivo o Saldo real (`Balance`), P&L real, Aposta na mesa (`Bet`) e a fita de 12 números da Playtech,
//! garantindo coerência total entre Colunas (`2to1`) e Dúzias (`1st/2nd/3rd 12`) na FUI (`http://127.0.0.1:8791`).

use monster_capture::{CaptureSource, SpinBus, StreamClient, DEFAULT_STREAM_ADDR};
use monster_core::balance_audit::{BalanceWatch, WatchEvent};
use monster_core::caution::{Caution, CautionChange};
use monster_core::money_guard::{GuardEvent, MoneyGuard};
use monster_core::operacao::{Operacao, Origem, ALLOWED_BASES};
use monster_core::saude::Saude;
use monster_core::shadow::{ShadowRunner, ShadowSettle, ShadowStats, SHADOW_CARDS};
use monster_core::{
    boot_reconcile, build_brain_snapshot, evaluate_all_matchers_history,
    cfg_for_strategy, ensure_session, evaluate_dag_with_history, has_recent_number, load_chronological_history,
    load_session_chronological, place, read_session_newest_until, reconcile_spin,
    session_prev_spin_ts,
    spins_after_trigger, SessionDecision, MISSED_SPIN_GAP_MS,
    family_radars, sync_strip_to_db, terminal_radar, write_gbrain_file, Calibration, CdpActuator,
    CoverAck, DryRunActuator, OPERATOR_TERMINALS,
    window_budget_ms, ExecutionMode, GateCtx, HistoryBuffer, KillSwitch, LadderSteps,
    LiveHttpActuator, Plan,
    PlayedEntry, Window30, HISTORY_CAPACITY, WINDOW_CAPACITY,
};
use monster_risk::{
    cum_loss_cents, run_monte_carlo, run_monte_carlo_numbers, stake_cents, Cfg, McParams,
    NumbersMcParams, State, Verdict, DEFAULT_CHIP_DENOMS_CENTS,
};
use monster_store::{
    all_ladder_steps, init_pool, insert_error, upsert_ladder_state, insert_intent, insert_spin, IntentDecision, NewIntent, NewSpin,
    SpinSource, SqlitePool,
};
use monster_strategy_native::{
    gale_cover, matcher_id_static, matcher_kind, ForcedGale, Matcher, MatcherTuning, MATCHER_IDS,
};
use monster_ui::{DivergenceDto, FuiController, SettlementDto, ShadowDto};
use std::env;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LIVE_FUI_HTML: &str = include_str!("../../../ui/live.html");

/// Ajuste das sequências editado na dashboard: vive em disco para sobreviver ao restart.
/// Raiz do projeto: `MONSTER_ROOT` se definido, senão a pasta atual (os scripts entram nela).
/// Nada de caminho fixo de máquina: o projeto roda de qualquer pasta, em qualquer PC.
fn monster_root() -> std::path::PathBuf {
    env::var("MONSTER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")))
}

/// Caminho de um arquivo do projeto como `String` (relativo à raiz).
fn project_path(rel: &str) -> String {
    monster_root().join(rel).to_string_lossy().into_owned()
}

fn tuning_path() -> String {
    project_path("config/tuning.json")
}

/// Configuração única do operador (aba Ajustes). Substitui `tuning.json` + `stake.json`.
fn operacao_path() -> std::path::PathBuf {
    monster_root().join("config/operacao.json")
}

/// Carrega `operacao.json` (ou migra os arquivos antigos) e grava o arquivo novo quando
/// ele ainda não existe. Arquivo inválido é avisado e NÃO é sobrescrito.
fn load_operacao() -> Operacao {
    let path = operacao_path();
    let (op, origem) = Operacao::load_or_migrate(
        &path,
        std::path::Path::new(&tuning_path()),
        std::path::Path::new(&stake_path()),
    );
    match &origem {
        Origem::Arquivo => println!("[AJUSTES] configuração lida de {}", path.display()),
        Origem::Migrada | Origem::Padrao => {
            let de = if origem == Origem::Migrada { "tuning.json + stake.json" } else { "padrão do binário" };
            match op.save(&path) {
                Ok(()) => println!("[AJUSTES] {} criado a partir de {de}", path.display()),
                Err(err) => eprintln!("[AJUSTES] não consegui criar {}: {err}", path.display()),
            }
        }
        Origem::Invalida(err) => eprintln!(
            "[AJUSTES] {} inválido ({err}); usando tuning.json + stake.json até a aba Ajustes salvar de novo",
            path.display()
        ),
    }
    if op.apenas_por_fora {
        println!("[AJUSTES] só apostas por fora: estratégias de número desligadas");
    }
    op
}

/// Snapshot do ajuste vigente (o guarda é `Copy`, então solta o lock imediatamente).
fn tuning_snapshot(shared: &Arc<Mutex<MatcherTuning>>) -> MatcherTuning {
    match shared.lock() {
        Ok(g) => g.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

/// Reconstrói os matchers a partir do ajuste vigente. Matcher nunca fica indisponível:
/// se o lock estiver envenenado, o guard é recuperado em vez de devolver lista vazia.
fn matchers_now(shared: &Arc<Mutex<MatcherTuning>>) -> Vec<Arc<dyn Matcher>> {
    match shared.lock() {
        Ok(g) => g.matchers(),
        Err(poisoned) => poisoned.into_inner().matchers(),
    }
}

/// Ficha de entrada escolhida na dashboard: o valor sobrevive ao restart.
fn stake_path() -> String {
    project_path("config/stake.json")
}


/// Janela mínima entre entradas, mesmo sem Game Code (WS + fita duplicando o mesmo giro).
const MIN_ENTRY_GAP_MS: i64 = 15_000;
/// Uma rodada da Playtech dura ~35 s: Game Code igual depois disso é texto velho no DOM,
/// não a mesma rodada. Sem esse teto o bot ignorou sinais por 33 min (13/11, código preso).
const ROUND_KEY_TTL_MS: i64 = 45_000;

/// Escadas com degrau pendente que NÃO acabaram de perder neste giro: devem ser zeradas.
/// Histórico das estratégias em observação (uma linha JSON por ciclo encerrado).
fn shadow_log_path() -> String {
    project_path("logs/shadow.jsonl")
}

/// Loga e grava um ciclo simulado encerrado. Nunca toca na mesa.
fn record_shadow(s: &ShadowSettle, now_ms: i64) {
    println!(
        "[SOMBRA] {} | {} no degrau {} (saiu {}){} | {}{:.2} (simulado, sem aposta)",
        s.nome,
        if s.won { "GANHOU" } else { "ESTOUROU" },
        s.step,
        s.number,
        if s.blocked_by_exposure { " | parou na trava de exposição" } else { "" },
        if s.net_cents >= 0 { "+R$ " } else { "-R$ " },
        s.net_cents.unsigned_abs() as f64 / 100.0
    );
    let line = serde_json::json!({
        "ts": now_ms, "id": s.id, "won": s.won, "step": s.step,
        "net_cents": s.net_cents, "number": s.number, "blocked": s.blocked_by_exposure,
    });
    let res = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(shadow_log_path())
        .and_then(|mut f| writeln!(f, "{line}"));
    if let Err(err) = res {
        eprintln!("[SOMBRA-ERR] falha ao gravar logs/shadow.jsonl: {err}");
    }
}

/// Recarrega o placar acumulado das observações anteriores.
fn restore_shadow_stats(shadows: &mut [ShadowRunner]) {
    let Ok(text) = std::fs::read_to_string(shadow_log_path()) else {
        return;
    };
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let id = v.get("id").and_then(|x| x.as_str()).unwrap_or_default();
        let Some(r) = shadows.iter_mut().find(|r| r.card.id == id) else {
            continue;
        };
        r.stats.add(&ShadowSettle {
            id: r.card.id,
            nome: r.card.nome,
            won: v.get("won").and_then(|x| x.as_bool()).unwrap_or(false),
            step: v.get("step").and_then(|x| x.as_u64()).and_then(|x| u8::try_from(x).ok()).unwrap_or(1),
            net_cents: v.get("net_cents").and_then(|x| x.as_i64()).unwrap_or(0),
            number: v.get("number").and_then(|x| x.as_u64()).and_then(|x| u8::try_from(x).ok()).unwrap_or(0),
            blocked_by_exposure: v.get("blocked").and_then(|x| x.as_bool()).unwrap_or(false),
        });
    }
    for r in shadows.iter() {
        let ShadowStats { cycles, wins, blows, net_cents, .. } = r.stats.clone();
        println!(
            "[SOMBRA] {} em observação | histórico: {cycles} ciclos, {wins} ganhos, {blows} estouros, saldo simulado {:.2}",
            r.card.nome,
            net_cents as f64 / 100.0
        );
    }
}

fn shadow_dtos(shadows: &[ShadowRunner]) -> Vec<ShadowDto> {
    shadows
        .iter()
        .map(|r| {
            let (step, chip) = r.open();
            ShadowDto {
                id: r.card.id.to_string(),
                nome: r.card.nome.to_string(),
                step,
                chip_cents: chip,
                cycles: r.stats.cycles,
                wins: r.stats.wins,
                blows: r.stats.blows,
                net_cents: r.stats.net_cents,
                worst_cents: r.stats.worst_cents,
            }
        })
        .collect()
}

/// Giros de pausa de um script depois de 2 ciclos perdidos seguidos (trava do caderno).
const SCRIPT_PAUSE_SPINS: u64 = 30;

/// Conta ciclos do script; 2 perdidos seguidos param o script por `SCRIPT_PAUSE_SPINS` giros.
fn note_script_cycle(
    id: &str,
    won: bool,
    spin_counter: u64,
    lost: &mut std::collections::HashMap<String, u8>,
    paused: &mut std::collections::HashMap<String, u64>,
) {
    if won {
        lost.insert(id.to_string(), 0);
        return;
    }
    let streak = lost.entry(id.to_string()).or_insert(0);
    *streak += 1;
    if *streak >= 2 {
        *streak = 0;
        paused.insert(id.to_string(), spin_counter + SCRIPT_PAUSE_SPINS);
        println!(
            "[SCRIPT-TRAVA] {id} perdeu 2 ciclos seguidos — parado por {SCRIPT_PAUSE_SPINS} giros (\"a mesa não está aderente ao padrão\")"
        );
    }
}

/// Publica mudança do modo cautela no log e no painel (o Telegram lê do painel).
fn report_caution(fui: &FuiController, caution: &Caution, change: CautionChange) {
    match change {
        CautionChange::None => {}
        CautionChange::On(reason) => {
            println!("[CAUTELA] LIGADO — {reason} | só coluna e dúzia até 2 acertos de primeira ou 20 giros calmos");
            fui.sync_caution(Some(caution.reason().to_string()));
        }
        CautionChange::Off(why) => {
            println!("[CAUTELA] DESLIGADO — {why} | todas as estratégias liberadas");
            fui.sync_caution(None);
        }
    }
}

/// Como a entrada pendente foi resolvida na mesa.
enum EntryOutcome {
    /// Giro seguinte chegou no tempo normal: o número do evento é o resultado.
    Normal,
    /// Giro(s) perdido(s): `result` veio da fita; `missed` (mais recente primeiro) faltava no banco.
    Missed { result: u8, missed: Vec<u8> },
    /// Giro perdido e a fita não permite saber o resultado.
    Unknown,
}

/// Decide o resultado real da entrada. Com intervalo normal vale o evento; acima de
/// `MISSED_SPIN_GAP_MS` a fita da mesa diz o que saiu logo depois do giro da entrada.
fn resolve_entry_outcome(
    pool: &SqlitePool,
    latest_strip: &Mutex<Vec<u8>>,
    ev_number: u8,
    ev_ts: i64,
    trigger_ts: i64,
) -> EntryOutcome {
    if trigger_ts <= 0 || ev_ts - trigger_ts <= MISSED_SPIN_GAP_MS {
        return EntryOutcome::Normal;
    }
    let strip = latest_strip.lock().map(|s| s.clone()).unwrap_or_default();
    let before = read_session_newest_until(pool, trigger_ts, 12).unwrap_or_default();
    let Some(after) = spins_after_trigger(&strip, &before) else {
        return EntryOutcome::Unknown;
    };
    let Some(&result) = after.last() else {
        return EntryOutcome::Unknown;
    };
    // Fita já atualizada mostra o giro do evento no topo: ele não é giro perdido.
    let missed: Vec<u8> = if after.first() == Some(&ev_number) {
        after[1..].to_vec()
    } else {
        after
    };
    if missed.is_empty() {
        // Rodada só demorou (troca de dealer): fita confirma que nada se perdeu.
        return EntryOutcome::Normal;
    }
    EntryOutcome::Missed { result, missed }
}

/// Grava na TIMELINE os giros que o observer perdeu, entre o giro da entrada e o atual.
fn record_missed_spins(pool: &SqlitePool, missed_newest_first: &[u8], trigger_ts: i64, ev_ts: i64) {
    let step = (ev_ts - trigger_ts) / (missed_newest_first.len() as i64 + 1);
    for (j, &number) in missed_newest_first.iter().rev().enumerate() {
        let ts = trigger_ts + step * (j as i64 + 1);
        let _ = insert_spin(
            pool,
            &NewSpin {
                spin_id: format!("gap-{ev_ts}-{j}-{number}"),
                number,
                ts,
                source: SpinSource::Mo,
                received_at: now_unix_ms(),
                latency_ms: Some(0),
            },
        );
    }
}

/// Aplica o resultado da conferência de extrato e devolve a base de P&L (talvez ajustada).
/// Divergência avisa (log, `errors`, painel, Telegram) e NÃO pausa: o operador decide.
/// Movimento externo (saque, depósito) sai da base para não virar lucro nem prejuízo do bot.
fn handle_watch_event(
    event: WatchEvent,
    base_bal: i64,
    init_bal_atom: &AtomicI64,
    pool: &SqlitePool,
    fui: &FuiController,
) -> i64 {
    match event {
        WatchEvent::None => base_bal,
        WatchEvent::AuditOk { audit, observed_total_cents } => {
            println!(
                "[EXTRATO-OK] {} num={} | delta={}¢ | saldo esperado={}¢ lido={}¢",
                audit.strategy_id, audit.number, audit.delta_cents, audit.expected_total_cents, observed_total_cents
            );
            base_bal
        }
        WatchEvent::Divergent { audit, observed_total_cents } => {
            let diff = observed_total_cents - audit.expected_total_cents;
            let now = now_unix_ms();
            eprintln!(
                "[EXTRATO-DIVERGENTE] {} num={} | delta calculado={}¢ | saldo esperado={}¢ lido={}¢ | diferença={}¢",
                audit.strategy_id, audit.number, audit.delta_cents, audit.expected_total_cents, observed_total_cents, diff
            );
            let _ = insert_error(
                pool,
                "extrato_divergence",
                &format!(
                    "strategy={} number={} expected={} observed={} diff={}",
                    audit.strategy_id, audit.number, audit.expected_total_cents, observed_total_cents, diff
                ),
                now,
            );
            fui.sync_balance_divergence(DivergenceDto {
                strategy_id: audit.strategy_id,
                number: audit.number,
                expected_cents: audit.expected_total_cents,
                observed_cents: observed_total_cents,
                diff_cents: diff,
                ts: now,
            });
            base_bal
        }
        WatchEvent::External { delta_cents } => {
            println!(
                "[MOVIMENTO-EXTERNO] saldo mudou {}¢ sem entrada do bot (saque, depósito ou ficha manual) — fora do P&L",
                delta_cents
            );
            let new_base = base_bal + delta_cents;
            init_bal_atom.store(new_base, Ordering::Relaxed);
            new_base
        }
    }
}

fn stale_ladders(steps: &LadderSteps, gale_alive: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = steps
        .iter()
        .filter(|(sid, &step)| step > 0 && Some(sid.as_str()) != gale_alive)
        .map(|(sid, _)| sid.clone())
        .collect();
    out.sort();
    out
}

/// Regra "uma entrada por rodada" tolerante a Game Code congelado no DOM.
fn is_same_round(round_key: &str, last_round: &str, last_entry_at_ms: i64, now_ms: i64) -> bool {
    if last_entry_at_ms <= 0 {
        return false;
    }
    let since = now_ms - last_entry_at_ms;
    since < MIN_ENTRY_GAP_MS || (!round_key.is_empty() && last_round == round_key && since < ROUND_KEY_TTL_MS)
}


/// Copia a config vigente: a ficha pode mudar em runtime, então nada guarda `Cfg` fixo.
fn cfg_snapshot(shared: &Arc<Mutex<Cfg>>) -> Cfg {
    match shared.lock() {
        Ok(g) => g.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

/// Escada de uma ficha, para a dashboard mostrar o custo antes de aplicar.
fn ladder_rows(base_cents: u64, max_steps: u8) -> Vec<serde_json::Value> {
    (1..=max_steps)
        .map(|step| {
            let stake = stake_cents(step, base_cents);
            serde_json::json!({
                "step": step,
                "stake_per_cover_cents": stake,
                "exposure_cents": stake * 2,
                "cum_loss_cents": cum_loss_cents(step, base_cents),
            })
        })
        .collect()
}

/// Lê a requisição inteira (cabeçalho + corpo) respeitando `Content-Length`, para o
/// `POST /api/tuning` não perder o JSON quando ele não chega no primeiro pacote.
fn read_http_request(stream: &mut std::net::TcpStream) -> std::io::Result<(String, String)> {
    let mut raw: Vec<u8> = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&chunk[..n]);
        if let Some(head_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
            let len = head
                .lines()
                .find_map(|line| {
                    let lower = line.to_ascii_lowercase();
                    lower
                        .strip_prefix("content-length:")
                        .and_then(|v| v.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            if raw.len() >= head_end + 4 + len {
                let body = String::from_utf8_lossy(&raw[head_end + 4..]).to_string();
                return Ok((head, body));
            }
        }
        if raw.len() > 64 * 1024 {
            break;
        }
    }
    let text = String::from_utf8_lossy(&raw).to_string();
    match text.find("\r\n\r\n") {
        Some(i) => Ok((text[..i].to_string(), text[i + 4..].to_string())),
        None => Ok((text, String::new())),
    }
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Remove apenas os spins legados gravados com `spin_id` do formato antigo `rid-<número>`,
/// que colapsavam giros diferentes no mesmo identificador e corrompiam a TIMELINE.
/// Preserva `intents`/`fills`: registro financeiro nunca é apagado por rotina de higiene.
fn cleanup_legacy_rid_spins(pool: &SqlitePool) -> u64 {
    pool.with_conn(|conn| {
        let deleted = conn.execute(
            "DELETE FROM spins WHERE spin_id GLOB 'rid-[0-9]' OR spin_id GLOB 'rid-[0-9][0-9]'",
            [],
        )?;
        Ok(deleted as u64)
    })
    .unwrap_or(0)
}

/// Recarrega `Window30` e `HistoryBuffer` a partir do banco para que DAG, walk-forward e TIMELINE
/// enxerguem exatamente a mesma sequência de giros que a mesa da Playtech está exibindo.
fn reload_live_history(
    pool: &SqlitePool,
    window: &Arc<Mutex<Window30>>,
    history: &Arc<Mutex<HistoryBuffer>>,
) {
    // Walk-forward e regime: histórico longo da mesa (estatística vale entre sessões).
    let chrono = load_chronological_history(pool, HISTORY_CAPACITY);
    if let Ok(mut h) = history.lock() {
        let mut fresh = HistoryBuffer::new();
        for &n in &chrono {
            fresh.push_live(n);
        }
        *h = fresh;
    }
    // Padrões de entrada: só a sessão atual. Número de outra sessão nunca fecha streak.
    let session = load_session_chronological(pool, WINDOW_CAPACITY);
    if let Ok(mut w) = window.lock() {
        let mut fresh = Window30::new();
        for &n in &session {
            fresh.push(n);
        }
        *w = fresh;
    }
}

/// Resposta JSON padrão das rotas da FUI.
fn send_json(stream: &mut std::net::TcpStream, status: &str, payload: &serde_json::Value) {
    let body = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    let out = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(out.as_bytes());
}

fn operacao_snapshot(shared: &Arc<Mutex<Operacao>>) -> Operacao {
    match shared.lock() {
        Ok(g) => g.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

/// Aplica uma configuração JÁ validada: motor (estratégias), ficha viva, FUI e disco.
/// Falha de escrita não reverte: vale em memória e volta como aviso para a tela.
fn apply_operacao(
    next: Operacao,
    operacao: &Arc<Mutex<Operacao>>,
    tuning: &Arc<Mutex<MatcherTuning>>,
    live_cfg: &Arc<Mutex<Cfg>>,
    fui: &FuiController,
) -> Option<String> {
    match tuning.lock() {
        Ok(mut g) => *g = next.effective_tuning(),
        Err(poisoned) => *poisoned.into_inner() = next.effective_tuning(),
    }
    if let Ok(mut g) = live_cfg.lock() {
        g.base_cents = next.fichas.por_fora_cents;
        g.number_base_cents = next.fichas.numero_cents;
    }
    let _ = fui.set_base(next.fichas.por_fora_cents);
    let warning = next.save(&operacao_path()).err().map(|err| {
        eprintln!("[AJUSTES] aplicado em memória, não salvo: {err}");
        format!("aplicado, mas não salvo em disco: {err}")
    });
    match operacao.lock() {
        Ok(mut g) => *g = next,
        Err(poisoned) => *poisoned.into_inner() = next,
    }
    warning
}

/// Monte Carlo da ficha nova com a banca de agora. `Ok((p_ruina, dd_p95))` ou o motivo da recusa.
fn mc_gate(base: u64, live_cfg: &Arc<Mutex<Cfg>>, bankroll: &Arc<AtomicI64>) -> Result<(f64, u64), String> {
    let mut candidate = cfg_snapshot(live_cfg);
    let bank = bankroll.load(Ordering::Relaxed);
    if bank <= 0 {
        return Err(
            "A banca da mesa ainda não foi lida (captura fora ou mesa fechada). O Monte Carlo precisa do saldo real: abra a mesa e tente de novo."
                .to_string(),
        );
    }
    let antes = candidate.base_cents;
    candidate.base_cents = base;
    let mc = run_monte_carlo(&McParams { initial_bankroll_cents: bank, cfg: candidate, ..McParams::default() });
    if mc.p_ruin >= 0.05 {
        return Err(format!(
            "Monte Carlo reprovou a ficha de {base}¢ com banca de {bank}¢: P(ruína)={:.2}% (limite 5%)",
            mc.p_ruin * 100.0
        ));
    }
    println!(
        "[STAKE] ficha {antes}¢ -> {base}¢ | P(ruína)={:.2}% | DD p95={}¢",
        mc.p_ruin * 100.0,
        mc.drawdown_p95_cents
    );
    Ok((mc.p_ruin, mc.drawdown_p95_cents))
}

/// Tudo que a aba Ajustes precisa numa chamada: config salva, catálogo de mesas e estratégias,
/// custo do ciclo inteiro para CADA ficha permitida (a tela mostra antes de salvar) e proteções.
fn ajustes_payload(op: &Operacao, bank_cents: i64, max_exposure_pct: f64) -> serde_json::Value {
    use monster_core::money_guard::{BANK_EMPTY_CENTS, BANK_REARM_CENTS, FLOOR_ARM_CENTS, FLOOR_PCT};
    let efetivo = op.effective_tuning();
    let estrategias: Vec<serde_json::Value> = MATCHER_IDS
        .iter()
        .filter_map(|id| {
            let (tipo, nome) = matcher_kind(id)?;
            Some(serde_json::json!({
                "id": id,
                "nome": nome,
                "tipo": tipo,
                "desligada_pelo_operador": op.padroes.disabled.iter().any(|d| d == id),
                "ativa": !efetivo.disabled.iter().any(|d| d == id),
            }))
        })
        .collect();
    let custos: serde_json::Map<String, serde_json::Value> = ALLOWED_BASES
        .iter()
        .map(|b| {
            let ciclos: Vec<serde_json::Value> = monster_core::operacao::custos(*b)
                .into_iter()
                .map(|c| {
                    let alcance = monster_core::operacao::alcance(&c, bank_cents, max_exposure_pct);
                    let mut v = serde_json::json!(c);
                    v["alcance"] = serde_json::json!(alcance);
                    v
                })
                .collect();
            (b.to_string(), serde_json::json!(ciclos))
        })
        .collect();
    serde_json::json!({
        "operacao": op,
        "mesas": monster_core::operacao::MESAS,
        "estrategias": estrategias,
        "fichas_permitidas": ALLOWED_BASES,
        "custos": custos,
        "sequencias_padrao": MatcherTuning::default().sequences,
        "banca_cents": bank_cents,
        "max_exposure_pct": max_exposure_pct,
        "protecao": {
            "banca_zerada_cents": BANK_EMPTY_CENTS,
            "rearma_cents": BANK_REARM_CENTS,
            "piso_liga_cents": FLOOR_ARM_CENTS,
            "piso_pct": FLOOR_PCT,
            "stop_win": false,
        },
    })
}

/// Serve o build do Console (`ui/console/dist`) em `/console`. Lê do disco a cada pedido:
/// trocar o painel não exige recompilar o core. Caminho com `..` é recusado.
fn serve_console(stream: &mut std::net::TcpStream, first_line: &str) {
    let path = first_line.split_whitespace().nth(1).unwrap_or("/console");
    let path = path.split('?').next().unwrap_or(path);
    let rel = path.trim_start_matches("/console").trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    if rel.split('/').any(|seg| seg == ".." || seg.contains('\\') || seg.contains(':')) {
        let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let dist = monster_root().join("ui/console/dist");
    // Rota do SPA sem extensão (ex.: /console/ajustes) cai no index.html.
    let file = if std::path::Path::new(rel).extension().is_some() { dist.join(rel) } else { dist.join("index.html") };
    let ctype = match file.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "json" => "application/json",
        "woff2" => "font/woff2",
        "png" => "image/png",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    };
    match std::fs::read(&file) {
        Ok(bytes) => {
            // Arquivos com hash no nome podem ficar em cache; o index.html nunca.
            let cache = if rel.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-store" };
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nCache-Control: {cache}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            );
            let _ = stream.write_all(hdr.as_bytes());
            let _ = stream.write_all(&bytes);
        }
        Err(_) => {
            let msg = "Console ainda não foi compilado: rode `npm run build` em ui/console.";
            let hdr = format!(
                "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                msg.len()
            );
            let _ = stream.write_all(hdr.as_bytes());
            let _ = stream.write_all(msg.as_bytes());
        }
    }
}

/// Sonda de saúde em thread própria (5 s): sidecar, Chrome dedicado e último giro do banco.
/// Nunca bloqueia o painel: a rota `/api/saude` só lê a última fotografia.
fn spawn_saude_probe(pool: SqlitePool) -> Arc<Mutex<Saude>> {
    use monster_core::saude::{classifica, http_get, parse_abas, parse_sidecar};
    let shared = Arc::new(Mutex::new(Saude::default()));
    let out = shared.clone();
    thread::spawn(move || loop {
        let t = Duration::from_millis(800);
        let sidecar = http_get("127.0.0.1:8790", "/health", t).and_then(|b| parse_sidecar(&b));
        let chrome = http_get("127.0.0.1:9222", "/json/list", t).and_then(|b| parse_abas(&b));
        let ultimo_giro_ts = pool
            .with_conn(|conn| {
                conn.query_row("SELECT MAX(ts) FROM spins", [], |r| r.get::<_, Option<i64>>(0))
            })
            .ok()
            .flatten();
        let agora = now_unix_ms();
        let foto = Saude {
            medido_em: agora,
            captura: classifica(sidecar.as_ref(), ultimo_giro_ts, agora),
            sidecar,
            chrome,
            ultimo_giro_ts,
        };
        match out.lock() {
            Ok(mut g) => *g = foto,
            Err(poisoned) => *poisoned.into_inner() = foto,
        }
        thread::sleep(Duration::from_secs(5));
    });
    shared
}

/// Dependências do servidor HTTP da FUI, agrupadas: são oito e a ordem posicional
/// não diz nada na chamada.
struct FuiServerDeps {
    pool: SqlitePool,
    fui: FuiController,
    kill_switch: KillSwitch,
    history: Arc<Mutex<HistoryBuffer>>,
    live_cfg: Arc<Mutex<Cfg>>,
    bankroll: Arc<AtomicI64>,
    tuning: Arc<Mutex<MatcherTuning>>,
    operacao: Arc<Mutex<Operacao>>,
    saude: Arc<Mutex<Saude>>,
    modo: &'static str,
}

fn spawn_fui_http_server(deps: FuiServerDeps) {
    thread::spawn(move || {
        let FuiServerDeps {
            pool,
            fui,
            kill_switch,
            history,
            live_cfg,
            bankroll,
            tuning,
            operacao,
            saude,
            modo,
        } = deps;
        let boot_instant = std::time::Instant::now();
        let Ok(listener) = TcpListener::bind("127.0.0.1:8791") else {
            eprintln!("[FUI-HTTP] porta 127.0.0.1:8791 já em uso");
            return;
        };
        println!("[FUI-HTTP] Painel de Operação vivo em http://127.0.0.1:8791");

        for stream_res in listener.incoming() {
            let Ok(mut stream) = stream_res else {
                continue;
            };
            // Timeout curto: um cliente que abre e não fala não pode travar o painel.
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let Ok((head, body)) = read_http_request(&mut stream) else {
                continue;
            };
            if head.is_empty() {
                continue;
            }
            let first_line = head.lines().next().unwrap_or("");

            if first_line.starts_with("GET /api/tick") {
                fui.touch_uptime(boot_instant.elapsed().as_secs());
                if let Ok(tick) = fui.build_bus_tick(&pool, "quebra_permanencia_coluna") {
                    if let Ok(body) = serde_json::to_string(&tick) {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        continue;
                    }
                }
                let _ = stream.write_all(b"HTTP/1.1 500 Internal Server Error\r\nConnection: close\r\n\r\n");
            } else if first_line.starts_with("GET /api/stats") {
                // Estatística no formato do painel da Playtech: janela 100/200/500/1000.
                let n = first_line
                    .split("n=")
                    .nth(1)
                    .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
                    .and_then(|d| d.parse::<usize>().ok())
                    .filter(|n| monster_core::table_stats::STATS_WINDOWS.contains(n))
                    .unwrap_or(100);
                let body = match monster_core::table_stats::load_table_spins(&pool, n) {
                    Ok(spins) => serde_json::to_string(&monster_core::table_stats::compute(&spins, n))
                        .unwrap_or_else(|_| "{}".to_string()),
                    Err(err) => format!("{{\"error\":\"{err}\"}}"),
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                continue;
            } else if first_line.starts_with("GET /api/lab") {
                let matchers = matchers_now(&tuning);
                let body = match monster_core::lab::load_clean_spins(&pool) {
                    Ok((raw, spins)) => serde_json::to_string(&monster_core::lab::run_lab(
                        raw,
                        &spins,
                        &monster_core::lab::default_hypotheses(&matchers),
                    ))
                    .unwrap_or_else(|_| "{}".to_string()),
                    Err(err) => format!("{{\"error\":\"{err}\"}}"),
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                continue;
            } else if first_line.starts_with("GET /api/patterns") {
                let chrono = history
                    .lock()
                    .map(|h| h.to_chronological_vec())
                    .unwrap_or_default();
                let matchers = matchers_now(&tuning);
                let cfg = cfg_snapshot(&live_cfg);
                let stats = evaluate_all_matchers_history(&matchers, &chrono, &cfg);
                if let Ok(body) = serde_json::to_string(&stats) {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    continue;
                }
                let _ = stream.write_all(b"HTTP/1.1 500 Internal Server Error\r\nConnection: close\r\n\r\n");
            } else if first_line.starts_with("GET /api/brain") {
                let chrono = history
                    .lock()
                    .map(|h| h.to_chronological_vec())
                    .unwrap_or_default();
                let matchers = matchers_now(&tuning);
                let cfg = cfg_snapshot(&live_cfg);
                let snap = build_brain_snapshot(&matchers, &chrono, &cfg);
                if let Ok(body) = serde_json::to_string(&snap) {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    continue;
                }
                let _ = stream.write_all(b"HTTP/1.1 500 Internal Server Error\r\nConnection: close\r\n\r\n");
            } else if first_line.starts_with("GET /api/tuning") {
                let resp = serde_json::json!({
                    // O que o operador escolheu (sem a trava "só por fora", aplicada por cima).
                    "current": operacao_snapshot(&operacao).padroes,
                    "defaults": MatcherTuning::default(),
                    // Allowlist do interruptor: o Telegram e a dashboard editam
                    // pelos mesmos ids, então o nome mora só no strategy-native.
                    "matchers": MATCHER_IDS,
                });
                send_json(&mut stream, "200 OK", &resp);
            } else if first_line.starts_with("POST /api/tuning") {
                let (status, payload) = match serde_json::from_str::<MatcherTuning>(&body) {
                    Ok(padroes) => {
                        let mut next = operacao_snapshot(&operacao);
                        next.padroes = padroes;
                        match next.validate() {
                            Ok(()) => {
                                let warning = apply_operacao(next.clone(), &operacao, &tuning, &live_cfg, &fui);
                                ("200 OK", serde_json::json!({"ok": true, "tuning": next.padroes, "warning": warning}))
                            }
                            Err(err) => ("400 Bad Request", serde_json::json!({"ok": false, "error": err})),
                        }
                    }
                    Err(err) => (
                        "400 Bad Request",
                        serde_json::json!({"ok": false, "error": format!("JSON inválido: {err}")}),
                    ),
                };
                send_json(&mut stream, status, &payload);
            } else if first_line.starts_with("GET /api/base") {
                let cfg = cfg_snapshot(&live_cfg);
                let payload = serde_json::json!({
                    "base_cents": cfg.base_cents,
                    "max_steps": cfg.max_steps,
                    "allowed": ALLOWED_BASES,
                    "bank_cents": bankroll.load(Ordering::Relaxed),
                    "ladder": ladder_rows(cfg.base_cents, cfg.max_steps),
                });
                send_json(&mut stream, "200 OK", &payload);
            } else if first_line.starts_with("POST /api/base") {
                let pedido = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v.get("base_cents").and_then(|b| b.as_u64()));
                let (status, payload) = match pedido {
                    Some(base) if ALLOWED_BASES.contains(&base) => {
                        let mut next = operacao_snapshot(&operacao);
                        next.fichas.por_fora_cents = base;
                        match mc_gate(base, &live_cfg, &bankroll) {
                            Err(err) => ("409 Conflict", serde_json::json!({"ok": false, "error": err})),
                            Ok((p_ruin, dd)) => {
                                let max_steps = cfg_snapshot(&live_cfg).max_steps;
                                let warning = apply_operacao(next, &operacao, &tuning, &live_cfg, &fui);
                                (
                                    "200 OK",
                                    serde_json::json!({
                                        "ok": true,
                                        "base_cents": base,
                                        "p_ruin": p_ruin,
                                        "drawdown_p95_cents": dd,
                                        "max_steps": max_steps,
                                        "ladder": ladder_rows(base, max_steps),
                                        "warning": warning,
                                    }),
                                )
                            }
                        }
                    }
                    _ => (
                        "400 Bad Request",
                        serde_json::json!({
                            "ok": false,
                            "error": format!("ficha inválida; escolha entre {:?}", ALLOWED_BASES),
                        }),
                    ),
                };
                send_json(&mut stream, status, &payload);
            } else if first_line.starts_with("GET /api/saude") {
                let foto = saude.lock().map(|g| g.clone()).unwrap_or_default();
                let payload = serde_json::json!({
                    "core": {
                        "modo": modo,
                        "parado": kill_switch.is_tripped(),
                        "uptime_sec": boot_instant.elapsed().as_secs(),
                    },
                    "saude": foto,
                });
                send_json(&mut stream, "200 OK", &payload);
            } else if first_line.starts_with("GET /api/ajustes") {
                let op = operacao_snapshot(&operacao);
                // `?banca=8000`: banca de referência (centavos) para a tela simular antes de ter mesa.
                let referencia = first_line
                    .split("banca=")
                    .nth(1)
                    .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
                    .and_then(|d| d.parse::<i64>().ok());
                let banca = referencia.unwrap_or_else(|| bankroll.load(Ordering::Relaxed));
                let payload = ajustes_payload(&op, banca, cfg_snapshot(&live_cfg).max_exposure_pct);
                send_json(&mut stream, "200 OK", &payload);
            } else if first_line.starts_with("POST /api/ajustes") {
                let (status, payload) = match serde_json::from_str::<Operacao>(&body) {
                    Err(err) => (
                        "400 Bad Request",
                        serde_json::json!({"ok": false, "error": format!("JSON inválido: {err}")}),
                    ),
                    Ok(next) => match next.validate() {
                        Err(err) => ("400 Bad Request", serde_json::json!({"ok": false, "error": err})),
                        Ok(()) => {
                            let antes = operacao_snapshot(&operacao);
                            // Ficha nova só entra depois do Monte Carlo com a banca de agora (§13).
                            let gate = if next.fichas.por_fora_cents == antes.fichas.por_fora_cents {
                                Ok(None)
                            } else {
                                mc_gate(next.fichas.por_fora_cents, &live_cfg, &bankroll).map(Some)
                            };
                            match gate {
                                Err(err) => ("409 Conflict", serde_json::json!({"ok": false, "error": err})),
                                Ok(mc) => {
                                    println!(
                                        "[AJUSTES] salvo pela aba Ajustes | ficha {}¢ | só por fora={} | desligadas={:?}",
                                        next.fichas.por_fora_cents, next.apenas_por_fora, next.padroes.disabled
                                    );
                                    let warning = apply_operacao(next.clone(), &operacao, &tuning, &live_cfg, &fui);
                                    let mut out = ajustes_payload(
                                        &next,
                                        bankroll.load(Ordering::Relaxed),
                                        cfg_snapshot(&live_cfg).max_exposure_pct,
                                    );
                                    out["ok"] = serde_json::json!(true);
                                    out["warning"] = serde_json::json!(warning);
                                    out["p_ruin"] = serde_json::json!(mc.map(|m: (f64, u64)| m.0));
                                    ("200 OK", out)
                                }
                            }
                        }
                    },
                };
                send_json(&mut stream, status, &payload);
            } else if first_line.starts_with("POST /api/kill") {
                kill_switch.trip();
                let _ = fui.kill();
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}");
            } else if first_line.starts_with("POST /api/pause") {
                // Pausa de verdade: antes só mudava o texto do painel e o executor seguia apostando.
                kill_switch.trip();
                let _ = fui.pause();
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}");
            } else if first_line.starts_with("POST /api/resume") {
                kill_switch.reset();
                let _ = fui.resume();
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}");
            } else if first_line.starts_with("GET /console") {
                serve_console(&mut stream, first_line);
            } else {
                let disk_html = std::fs::read(project_path("ui/live.html"))
                    .unwrap_or_else(|_| LIVE_FUI_HTML.as_bytes().to_vec());
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    disk_html.len()
                );
                let _ = stream.write_all(hdr.as_bytes());
                let _ = stream.write_all(&disk_html);
            }
        }
    });
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let mut mode = ExecutionMode::DryRun;
    let mut stream_addr = DEFAULT_STREAM_ADDR.to_string();
    let mut db_uri = project_path("monster.db");
    let mut bankroll_cents: i64 = 4_000;
    // Inicio padrao R$ 40: coluna 20¢ e 5 degraus ×3 (20/60/180/540/1620 por coluna); numeros com lucro alvo 10¢.
    // Perda máxima de um estouro = 2420¢. Exposição do degrau 5 = 1620¢, que é ~51% da banca
    // depois de 4 perdas (3200¢) — por isso o teto de exposição sobe para 0,55.
    // Stop loss fixo DESLIGADO: o stop é o piso móvel do vigia (money_guard), que só liga a partir
    // de R$ 100 e protege 80% do melhor valor. O antigo 4000¢ cortava gale 1:1 longo no meio
    // assim que a banca passava de R$ 40 (achado da varredura de 17/11/2026).
    let mut cfg = Cfg {
        base_cents: 20,
        number_base_cents: 10,
        max_steps: 5,
        max_bet_per_cover_cents: 100_000,
        max_exposure_pct: 0.55,
        stop_loss_cents: i64::MAX / 4,
        stop_win_pct: 0.08,
        min_window_ms: 2000,
        cooldown_spins: 2,
        max_entries_per_hour: 40,
        chip_denoms_cents: DEFAULT_CHIP_DENOMS_CENTS.to_vec(),
    };

    // `--mc-only` imprime os dois Monte Carlo e sai: é como se testa uma mudança de
    // `base_cents`/`max_steps`/banca sem abrir sessão (gate do §13).
    let mut mc_only = false;
    // `--lab` roda o laboratório de hipóteses sobre o banco e sai (não toca na mesa nem reconcilia).
    let mut lab_only = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--mc-only" => mc_only = true,
            "--lab" => lab_only = true,
            "--live" => mode = ExecutionMode::Live,
            "--dry-run" => mode = ExecutionMode::DryRun,
            "--stream" if i + 1 < args.len() => {
                stream_addr = args[i + 1]
                    .trim_start_matches("http://")
                    .trim_end_matches("/stream")
                    .to_string();
                i += 1;
            }
            "--db" if i + 1 < args.len() => {
                db_uri.clone_from(&args[i + 1]);
                i += 1;
            }
            "--bank-cents" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<i64>() {
                    bankroll_cents = v;
                }
                i += 1;
            }
            "--base-cents" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<u64>() {
                    cfg.base_cents = v;
                }
                i += 1;
            }
            "--steps" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<u8>() {
                    cfg.max_steps = v;
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }

    // Ficha salva na aba Ajustes vence o padrão do binário; o MC abaixo já roda com ela.
    let operacao = load_operacao();
    cfg.base_cents = operacao.fichas.por_fora_cents;
    cfg.number_base_cents = operacao.fichas.numero_cents;
    println!(
        "[STAKE] ficha de fora: {}¢ por cobertura · números: lucro alvo {}¢/ciclo, máx {} casas",
        cfg.base_cents,
        cfg.number_base_cents,
        monster_risk::MAX_NUMBER_COVERS
    );

    // 1. Validação obrigatória de Monte Carlo antes de iniciar (§13 e §15.4).
    let mc_report = run_monte_carlo(&McParams {
        initial_bankroll_cents: bankroll_cents,
        cfg: cfg.clone(),
        ..McParams::default()
    });
    println!(
        "[MONSTER-CORE] Monte Carlo (10.000 sessões) | P(ruína)={:.2}% | DD p95={}¢ | EV/h={:.1}¢",
        mc_report.p_ruin * 100.0,
        mc_report.drawdown_p95_cents,
        mc_report.ev_per_hour_cents
    );

    // 1b. Mesmo gate para cobertura de números (cluster de terminais: k = 15 pockets).
    // A geometria é outra — `k·x` de exposição, escada própria — então o MC de colunas não cobre.
    let mc_numbers = run_monte_carlo_numbers(&NumbersMcParams {
        initial_bankroll_cents: bankroll_cents,
        numbers: 15,
        cfg: cfg.clone(),
        ..NumbersMcParams::default()
    });
    println!(
        "[MONSTER-CORE] MC números (k={} · {} degraus) | estouro/ciclo={:.2}% | P(ruína)={:.2}% | DD p95={}¢ | exp. máx={}¢ | EV/h={:.1}¢ | gate={}",
        mc_numbers.numbers,
        mc_numbers.max_steps,
        mc_numbers.p_blow_per_cycle * 100.0,
        mc_numbers.p_ruin * 100.0,
        mc_numbers.drawdown_p95_cents,
        mc_numbers.max_exposure_cents,
        mc_numbers.ev_per_hour_cents,
        if mc_numbers.gate_passes() { "PASS" } else { "FAIL" }
    );
    if mc_only {
        return Ok(());
    }
    if lab_only {
        let pool = init_pool(&db_uri)?;
        let tuning = Arc::new(Mutex::new(operacao.effective_tuning()));
        let matchers = matchers_now(&tuning);
        let (raw, spins) = monster_core::lab::load_clean_spins(&pool)?;
        let r = monster_core::lab::run_lab(raw, &spins, &monster_core::lab::default_hypotheses(&matchers));
        println!(
            "[LAB] giros brutos={} limpos={} | qui2 37 casas={:.1} (df=36, desvio a 5% acima de 51,0) | recomendado {}",
            r.giros_brutos, r.giros_limpos, r.qui2_casas, r.giros_recomendados
        );
        println!("{:<30} {:>6} {:>7} {:>7} {:>6} {:>8} {:>7}  VEREDITO", "HIPOTESE", "APOST", "ACERTO", "ACASO", "Z", "EV", "P");
        for l in &r.linhas {
            println!(
                "{:<30} {:>6} {:>6.1}% {:>6.1}% {:>6.2} {:>7.1}% {:>7.3}  {}",
                l.id, l.teste.bets, l.teste.hit_pct, l.teste.chance_pct, l.teste.z, l.teste.ev_pct, l.p_teste, l.veredito
            );
        }
        return Ok(());
    }

    // 2. Inicializa SQLite WAL, remove registros inválidos antigos e reconcilia órfãos no boot (§9).
    let pool = init_pool(&db_uri)?;
    let legacy_removed = cleanup_legacy_rid_spins(&pool);
    if legacy_removed > 0 {
        println!("[MONSTER-CORE] {legacy_removed} spins legados (spin_id rid-<n>) removidos da TIMELINE");
    }
    let boot = boot_reconcile(&pool, None)?;
    println!(
        "[MONSTER-CORE] Boot reconciliado | modo={:?} | orphans_swept={} | singleton_lock_removed={}",
        mode, boot.orphans_swept, boot.singleton_lock_removed
    );

    let tuning = Arc::new(Mutex::new(operacao.effective_tuning()));
    let operacao = Arc::new(Mutex::new(operacao));
    let matchers = matchers_now(&tuning);
    let boot_tuning = tuning_snapshot(&tuning);
    println!(
        "[TUNING] sequências | coluna {}..={} | dúzia {}..={} | cor {}..={} | alto/baixo {}..={} | par/ímpar {}..={} | desligados={:?}",
        boot_tuning.sequences.coluna.min, boot_tuning.sequences.coluna.max,
        boot_tuning.sequences.duzia.min, boot_tuning.sequences.duzia.max,
        boot_tuning.sequences.cor.min, boot_tuning.sequences.cor.max,
        boot_tuning.sequences.alto_baixo.min, boot_tuning.sequences.alto_baixo.max,
        boot_tuning.sequences.par_impar.min, boot_tuning.sequences.par_impar.max,
        boot_tuning.disabled
    );
    let cal = Calibration::default();
    let dry_actuator = DryRunActuator::new();
    let live_actuator = LiveHttpActuator::new(stream_addr.clone());
    let kill_switch = KillSwitch::new();
    let fui = FuiController::new(cfg.clone());
    // A ficha pode ser trocada pela dashboard em runtime: o DAG e o executor leem daqui
    // a cada giro, nunca de uma cópia presa no boot.
    let live_cfg = Arc::new(Mutex::new(cfg.clone()));
    let boot_instant = std::time::Instant::now();

    // Histórico inicial exclusivamente do banco (sincronizado com a fita da mesa): nada de números inventados.
    let initial_chrono = load_chronological_history(&pool, HISTORY_CAPACITY);
    let mut initial_hist = HistoryBuffer::new();
    for &n in &initial_chrono {
        initial_hist.push_live(n);
    }
    // Janela de padrões começa vazia: a sessão (continua ou nova) é decidida na primeira
    // fita lida da mesa, e só então a janela é carregada.
    let window = Arc::new(Mutex::new(Window30::new()));
    let boot_ms = now_unix_ms();
    let session_ready = Arc::new(AtomicBool::new(false));
    // Última fita lida da mesa: autoridade para achar o resultado real quando um giro se perde.
    let latest_strip: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));

    let init_chrono = initial_hist.to_chronological_vec();
    let init_snap = build_brain_snapshot(&matchers, &init_chrono, &cfg);
    let _ = write_gbrain_file(
        std::path::Path::new(&project_path("docs/memory/BRAIN_STATE.md")),
        &init_snap,
    );
    let init_stats = evaluate_all_matchers_history(&matchers, &init_chrono, &cfg);
    println!(
        "=== [WALK-FORWARD: {} GIROS DA MESA ANALISADOS] ===",
        init_chrono.len()
    );
    for st in &init_stats {
        println!("  -> {:<28} | {}", st.strategy_id, st.summary);
    }
    println!("====================================================");

    let history = Arc::new(Mutex::new(initial_hist));
    let shared_bankroll_cents = Arc::new(AtomicI64::new(0));
    let shared_pnl_cents = Arc::new(AtomicI64::new(0));
    let initial_table_balance = Arc::new(AtomicI64::new(0));
    // Conferência de extrato pós-resultado (§9): saldo real contra o delta do reconciliador.
    let balance_watch = Arc::new(Mutex::new(BalanceWatch::default()));
    let table_round_open = Arc::new(AtomicBool::new(false));
    // `Game Code` da rodada exibida pela Playtech: chave de "uma entrada por rodada".
    let table_round = Arc::new(Mutex::new(String::new()));

    // Thread de sincronização contínua (500 ms) com o DOM da Playtech:
    // saldo real, P&L real, aposta na mesa, último ganho e fita de 12 números -> SQLite -> FUI.
    {
        let live_act_poll = live_actuator.clone();
        let fui_poll = fui.clone();
        let pool_poll = pool.clone();
        let win_poll = window.clone();
        let hist_poll = history.clone();
        let bank_atom = shared_bankroll_cents.clone();
        let pnl_atom = shared_pnl_cents.clone();
        let init_bal_atom = initial_table_balance.clone();
        let round_open_atom = table_round_open.clone();
        let round_key_atom = table_round.clone();
        let watch_poll = balance_watch.clone();
        let session_ready_poll = session_ready.clone();
        let strip_poll = latest_strip.clone();
        // Última fita sem encaixe já registrada no log (vive dentro da thread de leitura).
        let mut ultima_fita_sem_encaixe: Vec<u8> = Vec::new();

        thread::spawn(move || loop {
            if let Some(tel) = live_act_poll.fetch_telemetry() {
                round_open_atom.store(tel.round_open, Ordering::Relaxed);
                if !tel.game_code.is_empty() {
                    if let Ok(mut g) = round_key_atom.lock() {
                        g.clone_from(&tel.game_code);
                    }
                }

                if let Some(real_bal) = tel.balance_cents {
                    let prev_init = init_bal_atom.load(Ordering::Relaxed);
                    let base_bal = if prev_init <= 0 {
                        init_bal_atom.store(real_bal, Ordering::Relaxed);
                        real_bal
                    } else {
                        prev_init
                    };
                    let total = real_bal + i64::try_from(tel.preview_cents).unwrap_or(0);
                    let event = watch_poll
                        .lock()
                        .map(|mut w| w.observe(total, now_unix_ms()))
                        .unwrap_or(WatchEvent::None);
                    let base_bal = handle_watch_event(event, base_bal, &init_bal_atom, &pool_poll, &fui_poll);
                    bank_atom.store(real_bal, Ordering::Relaxed);
                    pnl_atom.store(real_bal - base_bal, Ordering::Relaxed);
                }

                if tel.strip.len() >= 4 {
                    if let Ok(mut s) = strip_poll.lock() {
                        s.clone_from(&tel.strip);
                    }
                }

                // Primeira fita após o boot decide a sessão: continua (troca rápida) ou abre outra
                // semeada com a fita da mesa. Até decidir, o executor não entra.
                if !session_ready_poll.load(Ordering::Relaxed) {
                    match ensure_session(&pool_poll, &tel.strip, boot_ms, now_unix_ms()) {
                        Ok(Some(SessionDecision::Continue)) => {
                            println!("[SESSAO] fita da mesa continua o histórico — sessão anterior mantida");
                            reload_live_history(&pool_poll, &win_poll, &hist_poll);
                            session_ready_poll.store(true, Ordering::Relaxed);
                        }
                        Ok(Some(SessionDecision::Open { started_at, seeded, reason })) => {
                            println!(
                                "[SESSAO] nova sessão ({reason}) às {started_at} | fita da mesa {:?} vira a base ({seeded} giro(s)) | histórico anterior fora da TIMELINE e dos padrões",
                                tel.strip
                            );
                            reload_live_history(&pool_poll, &win_poll, &hist_poll);
                            session_ready_poll.store(true, Ordering::Relaxed);
                        }
                        Ok(None) => {}
                        Err(err) => eprintln!("[SESSAO-ERR] falha ao decidir sessão: {err}"),
                    }
                }

                // A fita da Playtech é a autoridade da TIMELINE: grava só os giros ausentes e recarrega os buffers.
                if session_ready_poll.load(Ordering::Relaxed) && tel.strip.len() >= 4 {
                    match sync_strip_to_db(&pool_poll, &tel.strip, &tel.game_code, now_unix_ms()) {
                        Ok(report) if report.inserted > 0 => {
                            reload_live_history(&pool_poll, &win_poll, &hist_poll);
                            println!(
                                "[TELEMETRIA-LIVE] fita={:?} | {} giro(s) novo(s){} | saldo=R$ {:.2} | aposta=R$ {:.2}",
                                tel.strip,
                                report.inserted,
                                if report.rebuilt { " (baseline regravada)" } else { "" },
                                (bank_atom.load(Ordering::Relaxed) as f64) / 100.0,
                                (tel.preview_cents as f64) / 100.0
                            );
                        }
                        Ok(report) if report.unmatched => {
                            // Uma linha por fita diferente (a leitura roda várias vezes por segundo).
                            if ultima_fita_sem_encaixe != tel.strip {
                                println!(
                                    "[FITA-SEM-ENCAIXE] fita={:?} não encaixa no histórico da sessão — nenhum giro gravado por ela (observer parado?)",
                                    tel.strip
                                );
                                ultima_fita_sem_encaixe = tel.strip.clone();
                            }
                        }
                        Ok(_) => {}
                        Err(err) => eprintln!("[TELEMETRIA-LIVE] falha ao sincronizar fita: {err}"),
                    }
                }

                let balance = match bank_atom.load(Ordering::Relaxed) {
                    0 => None,
                    v => Some(v),
                };
                let pnl = if balance.is_some() {
                    Some(pnl_atom.load(Ordering::Relaxed))
                } else {
                    None
                };
                fui_poll.sync_table_telemetry(
                    balance,
                    pnl,
                    Some(tel.preview_cents),
                    Some(tel.last_win_cents),
                );
            }
            thread::sleep(Duration::from_millis(500));
        });
    }

    spawn_fui_http_server(FuiServerDeps {
        pool: pool.clone(),
        fui: fui.clone(),
        kill_switch: kill_switch.clone(),
        history: history.clone(),
        live_cfg: live_cfg.clone(),
        bankroll: shared_bankroll_cents.clone(),
        tuning: tuning.clone(),
        operacao: operacao.clone(),
        saude: spawn_saude_probe(pool.clone()),
        modo: if matches!(mode, ExecutionMode::Live) { "live" } else { "dry-run" },
    });

    let mut spins_since_blow = cfg.cooldown_spins;
    // Freio de risco: com gale recorrente, degrau 4 ou sequência longa, só coluna e dúzia.
    let mut caution = Caution::default();
    // Banca zerada = alerta geral e executor parado. Sem stop win. Nunca move dinheiro.
    let mut money_guard = MoneyGuard::default();
    let mut first_table_base: Option<i64> = None;
    // Trava do caderno por script: 2 ciclos perdidos seguidos -> script parado por 30 giros.
    let mut script_lost_streak: std::collections::HashMap<String, u8> = std::collections::HashMap::new();
    let mut script_paused_until: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    let mut spin_counter: u64 = 0;
    // Scripts do operador em observação: simulam a escada sem apostar (logs/shadow.jsonl).
    let mut shadows: Vec<ShadowRunner> = SHADOW_CARDS.iter().map(|c| ShadowRunner::new(*c)).collect();
    restore_shadow_stats(&mut shadows);
    // A escada vive em `ladder_state`, uma linha por estratégia (§5.3). Carrega o estado persistido
    // no boot para o reinício retomar o degrau real em vez de voltar ao degrau 1.
    let mut ladder_steps: LadderSteps = match all_ladder_steps(&pool) {
        Ok(rows) => rows.into_iter().collect(),
        Err(err) => {
            eprintln!("[BOOT] falha ao ler ladder_state ({err}) — escadas começam no degrau 1");
            LadderSteps::new()
        }
    };
    let mut pending_entry: Option<(Plan, Vec<CoverAck>)> = None;
    // `ts` do giro em que a entrada pendente foi feita: mede se algum giro se perdeu até o resultado.
    let mut pending_trigger_ts: i64 = 0;
    // Coberturas da última entrada: o gale obrigatório repete exatamente a mesma aposta.
    let mut last_entry_cover: Option<(String, Vec<monster_strategy_native::Cover>)> = None;
    // Gale que não entrou na mesa: repete o mesmo degrau no giro seguinte.
    let mut gale_retry: Option<String> = None;
    let mut last_entry_round = String::new();
    let mut last_entry_at_ms: i64 = 0;

    let bus = SpinBus::new();
    let rx = bus.subscribe();
    let addr_for_worker = stream_addr.clone();

    thread::spawn(move || {
        let mut client = StreamClient::new(addr_for_worker, bus);
        loop {
            if let Err(err) = client.connect_and_consume(None) {
                eprintln!("[MONSTER-CORE] stream desconectado ({err}), reconectando em 2s...");
                thread::sleep(Duration::from_secs(2));
            }
        }
    });

    println!("[MONSTER-CORE] Conectado ao sidecar em {stream_addr} — aguardando giros...");

    while let Ok(ev) = rx.recv() {
        let now_ms = now_unix_ms();
        let spin_received_at = std::time::Instant::now();
        let src = match ev.source {
            CaptureSource::Ws => SpinSource::Ws,
            CaptureSource::Mo => SpinSource::Mo,
            CaptureSource::Ext => SpinSource::Ext,
            CaptureSource::Ocr => SpinSource::Ocr,
        };
        // A mesma rodada pode chegar pelo WS e pela fita DOM: grava uma única vez.
        let already_recorded = has_recent_number(&pool, ev.number, ev.ts, 3_000).unwrap_or(false);
        // Config vigente do giro: ficha e degraus podem ter mudado pela dashboard.
        let cfg_now = cfg_snapshot(&live_cfg);

        if already_recorded {
            println!(
                "[DEDUPE] spin={} num={} já registrado nos últimos 3s (WS/fita) — ignorado",
                ev.spin_id, ev.number
            );
        } else {
            let _ = insert_spin(
                &pool,
                &NewSpin {
                    spin_id: ev.spin_id.clone(),
                    number: ev.number,
                    ts: ev.ts,
                    source: src,
                    received_at: now_ms,
                    latency_ms: Some(ev.latency_ms),
                },
            );
        }

        // Buraco na sequência (observer reconectou): antes de qualquer análise, a fita da mesa
        // completa os giros perdidos. Sem isso, 35-14-[12 perdido]-8 virou "3x coluna 2" em
        // 14/11 e o bot entrou duas rodadas cedo. Sem confirmação da fita, este giro não entra.
        let mut window_uncertain = false;
        if !already_recorded && session_ready.load(Ordering::Relaxed) {
            if let Ok(Some(prev_ts)) = session_prev_spin_ts(&pool, ev.ts) {
                match resolve_entry_outcome(&pool, &latest_strip, ev.number, ev.ts, prev_ts) {
                    EntryOutcome::Normal => {}
                    EntryOutcome::Missed { missed, .. } => {
                        record_missed_spins(&pool, &missed, prev_ts, ev.ts);
                        println!(
                            "[GIRO-PERDIDO] fita da mesa mostra {:?} antes do {} — gravado(s) antes de analisar padrões",
                            missed, ev.number
                        );
                    }
                    EntryOutcome::Unknown => {
                        window_uncertain = true;
                        eprintln!(
                            "[GIRO-PERDIDO] {} s sem giro antes do {} e a fita não confirma a sequência — sem entrada neste giro",
                            (ev.ts - prev_ts) / 1000,
                            ev.number
                        );
                    }
                }
            }
        }

        // Reconcilia entrada pendente do spin anterior, se houver (§9).
        // Um evento duplicado da MESMA rodada (WS + fita) não pode mexer na escada: sem esta
        // guarda a perda era contada duas vezes e a entrada seguinte pulava um degrau.
        // Estratégia que acabou de perder NESTE giro: é a única com direito a gale agora.
        let mut gale_alive: Option<String> = None;
        if already_recorded {
            if pending_entry.is_some() {
                println!(
                    "[DEDUPE] rodada repetida (num={}) — reconciliação da entrada pendente ignorada",
                    ev.number
                );
            }
        } else if let Some((prev_plan, prev_acks)) = pending_entry.take() {
            // Rodada resolvida: o overlay sai do pano junto com a entrada.
            fui.set_cover_numbers(Vec::new());
            let outcome = resolve_entry_outcome(&pool, &latest_strip, ev.number, ev.ts, pending_trigger_ts);
            let result_number = match &outcome {
                EntryOutcome::Normal => Some(ev.number),
                EntryOutcome::Missed { result, missed } => {
                    record_missed_spins(&pool, missed, pending_trigger_ts, ev.ts);
                    println!(
                        "[GIRO-PERDIDO] {} giro(s) perdido(s) entre a entrada e o {} — resultado real da entrada={} (fita da mesa) | gale interrompido",
                        missed.len(),
                        ev.number,
                        result
                    );
                    Some(*result)
                }
                EntryOutcome::Unknown => {
                    eprintln!(
                        "[GIRO-PERDIDO] {} s sem giro e a fita não mostra o resultado de {} — entrada não liquidada por número; escada zerada, saldo real segue no P&L",
                        (ev.ts - pending_trigger_ts) / 1000,
                        prev_plan.strategy_id
                    );
                    let _ = insert_error(
                        &pool,
                        "missed_spin_unknown",
                        &format!("strategy={} trigger_ts={} next={}", prev_plan.strategy_id, pending_trigger_ts, ev.number),
                        now_ms,
                    );
                    None
                }
            };
            let gale_ok = matches!(outcome, EntryOutcome::Normal);
            if let Some(result_number) = result_number {
            match reconcile_spin(
                &pool,
                PlayedEntry {
                    strategy_id: &prev_plan.strategy_id,
                    ladder_step: prev_plan.ladder_step,
                    acks: &prev_acks,
                },
                result_number,
                &cfg_for_strategy(&cfg_now, &prev_plan.strategy_id),
                None,
                now_ms,
            ) {
                Ok(rep) => {
                    if initial_table_balance.load(Ordering::Relaxed) <= 0 {
                        shared_bankroll_cents.fetch_add(rep.expected_delta_cents, Ordering::Relaxed);
                        shared_pnl_cents.fetch_add(rep.expected_delta_cents, Ordering::Relaxed);
                    }
                    ladder_steps.insert(rep.strategy_id.clone(), rep.next_step);
                    let audit_open = balance_watch
                        .lock()
                        .map(|mut w| w.settle(rep.expected_delta_cents, &rep.strategy_id, result_number, now_ms))
                        .unwrap_or(false);
                    if !audit_open && mode == ExecutionMode::Live {
                        println!("[EXTRATO] sem saldo lido antes da entrada — conferência desta rodada não aberta");
                    }
                    // Gale só no giro seguinte à perda: com giro perdido esse giro já passou.
                    if rep.next_step > 0 && gale_ok {
                        gale_alive = Some(rep.strategy_id.clone());
                    }
                    if rep.strategy_id.starts_with("script_") && (rep.won || rep.ladder_blown) {
                        note_script_cycle(
                            &rep.strategy_id,
                            rep.won,
                            spin_counter,
                            &mut script_lost_streak,
                            &mut script_paused_until,
                        );
                    }
                    let change = if rep.won || rep.ladder_blown {
                        caution.on_cycle_end(prev_plan.ladder_step, rep.won)
                    } else {
                        caution.on_ladder_step(rep.next_step.saturating_add(1))
                    };
                    report_caution(&fui, &caution, change);
                    if rep.ladder_blown {
                        spins_since_blow = 0;
                    } else {
                        spins_since_blow = spins_since_blow.saturating_add(1);
                    }
                    println!(
                        "[RECONCILE] spin={} num={} | estrategia={} | degrau_jogado={} | won={} delta={}¢ | pnl={}¢ | proximo_degrau={}",
                        ev.spin_id,
                        result_number,
                        rep.strategy_id,
                        prev_plan.ladder_step,
                        rep.won,
                        rep.expected_delta_cents,
                        shared_pnl_cents.load(Ordering::Relaxed),
                        rep.next_step
                    );
                    // Resultado vai no próximo tick: o Telegram confirma a operação com o
                    // delta do reconciliador, não com dedução de saldo.
                    let _ = fui.sync_settlement(SettlementDto {
                        strategy_id: rep.strategy_id.clone(),
                        won: rep.won,
                        delta_cents: rep.expected_delta_cents,
                        step: prev_plan.ladder_step,
                        number: result_number,
                        max_steps: cfg_now.max_steps,
                        ts: now_ms,
                    });
                }
                Err(err) => {
                    eprintln!("[RECONCILE-ERR] {err}");
                }
            }
            }
        } else {
            spins_since_blow = spins_since_blow.saturating_add(1);
        }

        // Gale só existe no giro seguinte à perda. Escada parada (padrão sumiu, entrada
        // bloqueada, kill switch) é abandonada: padrão novo sempre começa no degrau 1.
        // Sem isso, em 13/11 a perda de um padrão de 10 giros antes entrou como "4º gale"
        // (R$ 22,20) no primeiro giro de um padrão novo.
        if !already_recorded && gale_alive.is_none() {
            gale_alive = gale_retry.take();
        }
        if !already_recorded {
            for sid in stale_ladders(&ladder_steps, gale_alive.as_deref()) {
                // Gale interrompido = ciclo encerrado sem acerto.
                let lost_step = ladder_steps.get(&sid).copied().unwrap_or(1);
                if sid.starts_with("script_") {
                    note_script_cycle(&sid, false, spin_counter, &mut script_lost_streak, &mut script_paused_until);
                }
                let change = caution.on_cycle_end(lost_step.max(1), false);
                report_caution(&fui, &caution, change);
                ladder_steps.insert(sid.clone(), 0);
                match upsert_ladder_state(&pool, &sid, 0, 0, Some(now_ms)) {
                    Ok(()) => println!("[LADDER] escada de {sid} zerada: gale interrompido não passa para outro padrão"),
                    Err(err) => eprintln!("[LADDER-ERR] falha ao zerar {sid}: {err}"),
                }
            }
        }

        if window_uncertain {
            continue;
        }

        // Sessão ainda não decidida (fita da mesa não lida): o giro fica gravado, mas nenhum
        // padrão é avaliado sobre uma janela que pode misturar duas sessões.
        if !session_ready.load(Ordering::Relaxed) {
            println!(
                "[SESSAO] spin={} num={} gravado — aguardando a fita da mesa para decidir a sessão; sem entrada",
                ev.spin_id, ev.number
            );
            continue;
        }

        // Buffers reconstruídos do banco (já sincronizado com a fita da Playtech):
        // DAG e TIMELINE nunca divergem nem duplicam o mesmo giro.
        reload_live_history(&pool, &window, &history);
        let recent = window
            .lock()
            .map(|w| w.to_recent_vec())
            .unwrap_or_default();
        let chrono_hist = history
            .lock()
            .map(|h| h.to_chronological_vec())
            .unwrap_or_default();
        if !already_recorded {
            spin_counter += 1;
        }
        let change = caution.on_spin(&recent);
        report_caution(&fui, &caution, change);
        if mode == ExecutionMode::Live {
            let bank = shared_bankroll_cents.load(Ordering::Relaxed);
            // Saques/depósitos da sessão = quanto a base de P&L andou desde a primeira leitura.
            let base_now = initial_table_balance.load(Ordering::Relaxed);
            if first_table_base.is_none() && base_now > 0 {
                first_table_base = Some(base_now);
            }
            let external = first_table_base.map_or(0, |b| base_now - b);
            let floor_still_on = fui
                .get_session()
                .ok()
                .and_then(|s| s.banner_detail)
                .is_some_and(|b| b.starts_with("STOP LOSS"));
            match money_guard.check(bank, external, floor_still_on) {
                GuardEvent::None => {}
                GuardEvent::FloorArmed { message } => println!("[VIGIA] {message}"),
                GuardEvent::FloorBreached { message } => {
                    fui.halt(&message);
                    println!("[VIGIA] {message}");
                }
                GuardEvent::Halt { message, .. } => {
                    kill_switch.trip();
                    fui.halt(&message);
                    println!("[VIGIA] {message}");
                }
                GuardEvent::Rearm { message } => {
                    kill_switch.reset();
                    let _ = fui.resume();
                    println!("[VIGIA] {message}");
                }
            }
        }
        if !already_recorded {
            let bank = u64::try_from(shared_bankroll_cents.load(Ordering::Relaxed)).unwrap_or(0);
            let cap = (bank as f64 * cfg_now.max_exposure_pct) as u64;
            for runner in &mut shadows {
                if let Some(s) = runner.on_spin(&recent, cap) {
                    record_shadow(&s, now_ms);
                }
            }
            fui.sync_shadow(shadow_dtos(&shadows));
        }

        // Placar ao vivo dos terminais 2-3-6-9: leitura pura da fita real (sem replay de
        // fixture). Serve para o operador comparar a percepção com a medição.
        // Radares do painel: só a sessão atual, como a TIMELINE.
        let session_hist = load_session_chronological(&pool, 100);
        fui.sync_terminal_radar(Some(terminal_radar(
            &session_hist,
            100,
            OPERATOR_TERMINALS,
            3,
            0.44,
        )));
        fui.sync_family_radars(family_radars(&session_hist, 100));

        let cur_bank = shared_bankroll_cents.load(Ordering::Relaxed);
        let cur_pnl = shared_pnl_cents.load(Ordering::Relaxed);
        // Janela: o giro é a autoridade (o texto da UI chega depois por polling). Replay e
        // reconexão entregam sempre giro velho, aí a janela é zero e o gate dá Skip.
        let window_open = table_round_open.load(Ordering::Relaxed);
        let spin_age_ms = now_ms.saturating_sub(ev.ts);
        let st = State {
            bankroll_cents: if cur_bank > 0 { cur_bank } else { bankroll_cents },
            exposure_cents: 0,
            session_pnl_cents: cur_pnl,
            remaining_window_ms: window_budget_ms(window_open, spin_age_ms),
            spins_since_blow,
            // Neutro: o DAG usa o degrau da própria estratégia vencedora (`ladder_steps`).
            step: 0,
        };

        // Ajuste de sequências pode mudar a qualquer momento pela dashboard: os matchers
        // são reconstruídos a cada giro para o gatilho novo valer no próximo sinal.
        // Modo cautela tira números e apostas 1:1 da disputa: coluna/dúzia seguem concorrendo.
        // Estratégia que acabou de perder: o giro é do gale dela, com as MESMAS coberturas, com ou
        // sem gatilho novo e sem disputar com outra (regra do operador: vai até o green).
        // Ela concorre sozinha; os gates de risco (degraus, exposição, stop loss) continuam valendo.
        // Ciclo que já começou vai até o green mesmo com o modo cautela ligado: a cautela segura
        // ENTRADAS novas, não abandona um gale no meio (que transformava a perda em definitiva).
        let forced_gale = gale_alive
            .as_deref()
            .and_then(matcher_id_static)
            .and_then(|id| {
                last_entry_cover
                    .as_ref()
                    .filter(|(sid, _)| sid == id)
                    .map(|(_, cover)| ForcedGale { id, cover: cover.clone() })
            });
        let matchers: Vec<Arc<dyn Matcher>> = match forced_gale {
            Some(gale) => {
                println!(
                    "[GALE] {} perdeu no giro anterior — próximo degrau sai agora, mesmas coberturas, sem esperar gatilho",
                    gale.id
                );
                vec![Arc::new(gale)]
            }
            None if money_guard.floor_hit() => {
                println!("[VIGIA] stop loss ativo — sem entradas novas até /resume");
                Vec::new()
            }
            None => matchers_now(&tuning)
                .into_iter()
                .filter(|m| caution.allows(m.id()))
                .filter(|m| script_paused_until.get(m.id()).is_none_or(|&until| spin_counter >= until))
                .collect(),
        };
        let (dag_out, best_hist) = evaluate_dag_with_history(
            &ev.spin_id,
            &recent,
            &chrono_hist,
            &matchers,
            &cfg_now,
            &GateCtx {
                state: &st,
                ladder_steps: &ladder_steps,
            },
            0.55,
        );
        println!(
            "[DAG] spin={} num={} | regime={:?} | p_troca={:.2} bloco={} | sinais={} | verdict={:?} | hist={} | {}µs",
            ev.spin_id,
            ev.number,
            dag_out.regime,
            dag_out.bocpd.p_change,
            dag_out.bocpd.map_run_length,
            dag_out.aggregates.len(),
            dag_out.verdict,
            best_hist
                .as_ref()
                .map(|h| h.summary.as_str())
                .unwrap_or("sem-sinal"),
            dag_out.elapsed_us
        );

        if let (Some(Verdict::Place), Some(plan)) = (dag_out.verdict, dag_out.plan) {
            // Regra dura: no máximo UMA entrada por rodada da Playtech, mesmo que a rodada chegue
            // por duas fontes (WS + fita DOM) ou o DAG emita o sinal mais de uma vez.
            let round_key = table_round.lock().map(|g| g.clone()).unwrap_or_default();
            let same_round = is_same_round(&round_key, &last_entry_round, last_entry_at_ms, now_ms);
            if same_round {
                println!(
                    "[EXECUTOR] rodada {} já possui entrada (última em {}ms) — sinal duplicado ignorado",
                    if round_key.is_empty() { "—" } else { round_key.as_str() },
                    now_ms - last_entry_at_ms
                );
                continue;
            }
            let actuator: &dyn CdpActuator = match mode {
                ExecutionMode::DryRun => &dry_actuator,
                ExecutionMode::Live => &live_actuator,
            };
            // Só dinheiro real mexe no saldo da mesa: dry-run não abre conferência de extrato.
            if mode == ExecutionMode::Live {
                if let Ok(mut w) = balance_watch.lock() {
                    w.begin_entry();
                }
            }
            live_actuator.set_round_deadline(Some(
                spin_received_at + std::time::Duration::from_millis(monster_core::executor::CLICK_CUTOFF_AFTER_SPIN_MS),
            ));
            // Aviso "BOT APOSTANDO — NÃO TOQUE NA MESA" no Console durante toda a sequência de
            // cliques: o seletor de ficha é um só e clique do operador no meio engole o do bot (06/12).
            let rotulo_cliques = format!(
                "{} · {}",
                plan.covers.iter().map(|(c, _)| c.display_label()).collect::<Vec<_>>().join(" + "),
                monster_ui::format_optional_cents(Some(plan.total_cents as i64))
            );
            fui.set_betting_now(Some(rotulo_cliques));
            let resultado_place = place(&pool, actuator, &plan, &cal, &kill_switch, now_ms);
            fui.set_betting_now(None);
            match resultado_place {
                Ok(fills) => {
                    last_entry_at_ms = now_ms;
                    last_entry_round = round_key;
                    let cover_names = plan
                        .covers
                        .iter()
                        .map(|(c, _)| c.display_label())
                        .collect::<Vec<_>>()
                        .join(" + ");
                    println!(
                        "[EXECUTOR {:?}] ENTRADA CONFIRMADA | strategy={} | degrau={} | coberturas={} | total={}¢ | preview={}¢",
                        mode,
                        plan.strategy_id,
                        plan.ladder_step,
                        cover_names,
                        plan.total_cents,
                        fills.preview_cents,
                    );
                    let label = format!(
                        "{} · R$ {},{:02}",
                        cover_names,
                        plan.stake_per_cover_cents / 100,
                        plan.stake_per_cover_cents % 100
                    );
                    let live_bank = shared_bankroll_cents.load(Ordering::Relaxed);
                    fui.sync_live_metrics(
                        boot_instant.elapsed().as_secs(),
                        if live_bank > 0 { Some(live_bank) } else { None },
                        Some(shared_pnl_cents.load(Ordering::Relaxed)),
                        Some(label),
                        Some(plan.total_cents),
                    );
                    // Overlay do pano por número: o cluster chega aqui já expandido em plenos.
                    let mut covered: Vec<u8> = plan
                        .covers
                        .iter()
                        .flat_map(|(cover, _)| cover.numbers())
                        .collect();
                    covered.sort_unstable();
                    covered.dedup();
                    fui.set_cover_numbers(covered);
                    let played: Vec<_> = plan.covers.iter().map(|(c, _)| *c).collect();
                    last_entry_cover = Some((plan.strategy_id.clone(), gale_cover(&played)));
                    pending_entry = Some((plan, fills.items));
                    pending_trigger_ts = ev.ts;
                }
                Err(err) => {
                    if let Ok(mut w) = balance_watch.lock() {
                        w.cancel_entry();
                    }
                    // Gale que não entrou na mesa (mesa recusou tudo): a escada não é abandonada,
                    // tenta de novo no próximo giro no MESMO degrau.
                    if matches!(err, monster_core::ExecError::PreviewMismatch { preview: 0, .. })
                        && plan.ladder_step > 1
                    {
                        println!("[GALE] {} não entrou na mesa — repete o degrau {} no próximo giro", plan.strategy_id, plan.ladder_step);
                        gale_retry = Some(plan.strategy_id.clone());
                    }
                    eprintln!("[EXECUTOR-ABORT] {err}");
                }
            }
        } else {
            // Verifica se algum padrão entrou em pré-alerta de observação (3x em Coluna/Dúzia ou 5x em Cor/Alto-Baixo/Par-Ímpar)
            if let Some(pre) = dag_out
                .aggregates
                .iter()
                .find(|a| a.confidence >= 0.40 && a.confidence < 0.55)
            {
                let covers_str = pre
                    .cover
                    .iter()
                    .map(|c| c.display_label())
                    .collect::<Vec<_>>()
                    .join(" + ");
                let pre_reason = format!(
                    "OBSERVANDO (pré-gatilho armado p/ {}) — entra na próxima repetição",
                    covers_str
                );
                println!(
                    "[OBSERVANDO] spin={} | padrao={} | alvo={} (aguardando confirmacao no proximo giro)",
                    ev.spin_id, pre.strategy_id, covers_str
                );
                let _ = insert_intent(
                    &pool,
                    &NewIntent {
                        spin_id: ev.spin_id.clone(),
                        strategy_id: pre.strategy_id.clone(),
                        confidence: pre.confidence,
                        ev_cents: 0,
                        decision: IntentDecision::Skipped,
                        reason: Some(pre_reason),
                        ladder_step: ladder_steps.get(&pre.strategy_id).copied().unwrap_or(0),
                        stake_cents: 0,
                        created_at: now_ms,
                    },
                );
            }
            let live_bank = shared_bankroll_cents.load(Ordering::Relaxed);
            fui.sync_live_metrics(
                boot_instant.elapsed().as_secs(),
                if live_bank > 0 { Some(live_bank) } else { None },
                Some(shared_pnl_cents.load(Ordering::Relaxed)),
                None,
                None,
            );
        }
    }

    Ok(())
}

#[cfg(test)]
mod round_tests {
    use super::{is_same_round, note_script_cycle, stale_ladders, LadderSteps};

    #[test]
    fn gale_so_continua_para_quem_acabou_de_perder() {
        let mut steps = LadderSteps::new();
        steps.insert("quebra_permanencia_coluna".into(), 3);
        steps.insert("quebra_alto_baixo_6x".into(), 3);
        steps.insert("quebra_cor_6x".into(), 0);
        let stale = stale_ladders(&steps, Some("quebra_alto_baixo_6x"));
        assert_eq!(stale, vec!["quebra_permanencia_coluna".to_string()]);
    }

    #[test]
    fn sem_perda_neste_giro_toda_escada_pendente_zera() {
        let mut steps = LadderSteps::new();
        steps.insert("quebra_permanencia_coluna".into(), 3);
        steps.insert("quebra_cor_6x".into(), 4);
        assert_eq!(stale_ladders(&steps, None).len(), 2);
    }

    #[test]
    fn mesmo_codigo_dentro_da_rodada_bloqueia() {
        assert!(is_same_round("A", "A", 1_000, 31_000));
    }

    #[test]
    fn codigo_congelado_no_dom_nao_trava_para_sempre() {
        assert!(!is_same_round("3845027974", "3845027974", 1_000, 1_000 + 484_930));
    }

    #[test]
    fn intervalo_minimo_vale_sem_codigo() {
        assert!(is_same_round("", "", 1_000, 10_000));
        assert!(!is_same_round("", "", 1_000, 20_000));
    }

    #[test]
    fn sem_entrada_anterior_nunca_bloqueia() {
        assert!(!is_same_round("A", "A", 0, 5_000));
    }

    #[test]
    fn script_perde_dois_ciclos_seguidos_e_para_30_giros() {
        let mut lost = std::collections::HashMap::new();
        let mut paused = std::collections::HashMap::new();
        note_script_cycle("script_familia_369", false, 10, &mut lost, &mut paused);
        assert!(paused.is_empty(), "1 ciclo perdido não trava");
        note_script_cycle("script_familia_369", true, 12, &mut lost, &mut paused);
        note_script_cycle("script_familia_369", false, 14, &mut lost, &mut paused);
        assert!(paused.is_empty(), "vitória no meio zera a contagem");
        note_script_cycle("script_familia_369", false, 18, &mut lost, &mut paused);
        assert_eq!(paused.get("script_familia_369"), Some(&48));
        assert!(!paused.contains_key("script_espelhos_gemeos"), "trava é por script");
    }
}
