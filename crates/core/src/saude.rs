// SPDX-License-Identifier: Apache-2.0
//! Saúde medida de verdade para a tela Saúde do Console: sidecar (`:8790/health`), Chrome dedicado
//! (`:9222/json/list`, abas Playtech/Evolution) e idade do último giro. Nada é presumido "ok":
//! sem resposta = `null` e estado `fora`. Sondagem em thread própria a cada 5 s (§12).

use serde::Serialize;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// Giro mais velho que isto com a captura no ar = fita parada (rodada dura ~35 s).
pub const GIRO_PARADO_MS: i64 = 120_000;

/// Estado do sidecar de captura.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sidecar {
    /// `OK` ou `DEGRADED`, como o próprio sidecar reporta.
    pub status: String,
    pub total_spins: i64,
    pub last_event_at: i64,
}

/// Abas de mesa vistas no Chrome dedicado.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Abas {
    pub playtech: usize,
    pub evolution: usize,
}

/// Fotografia da saúde.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Saude {
    /// Momento da sondagem (ms).
    pub medido_em: i64,
    pub sidecar: Option<Sidecar>,
    /// `None` = porta 9222 muda (Chrome dedicado fechado).
    pub chrome: Option<Abas>,
    /// Último giro gravado no banco (ms).
    pub ultimo_giro_ts: Option<i64>,
    /// `ok`, `parado`, `degradado` ou `fora`.
    pub captura: &'static str,
}

/// Lê o corpo do `/health` do sidecar.
pub fn parse_sidecar(body: &str) -> Option<Sidecar> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    Some(Sidecar {
        status: v.get("status")?.as_str()?.to_string(),
        total_spins: v.get("total_spins").and_then(serde_json::Value::as_i64).unwrap_or(0),
        last_event_at: v.get("last_event_at").and_then(serde_json::Value::as_i64).unwrap_or(0),
    })
}

/// Conta as abas/iframes de mesa na lista de alvos do CDP.
pub fn parse_abas(body: &str) -> Option<Abas> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let mut abas = Abas::default();
    for t in v.as_array()? {
        let url = t.get("url").and_then(serde_json::Value::as_str).unwrap_or("").to_ascii_lowercase();
        if url.contains("playtech") {
            abas.playtech += 1;
        } else if url.contains("evo-games") || url.contains("evolution") {
            abas.evolution += 1;
        }
    }
    Some(abas)
}

/// Resume a captura: sidecar fora → `fora`; sidecar degradado → `degradado`;
/// último giro velho demais → `parado`; senão `ok`.
pub fn classifica(sidecar: Option<&Sidecar>, ultimo_giro_ts: Option<i64>, agora_ms: i64) -> &'static str {
    let Some(s) = sidecar else {
        return "fora";
    };
    if s.status != "OK" {
        return "degradado";
    }
    match ultimo_giro_ts {
        Some(ts) if agora_ms - ts <= GIRO_PARADO_MS => "ok",
        _ => "parado",
    }
}

/// GET HTTP/1.1 mínimo com timeout curto (sem dependência nova). Devolve o corpo se 200.
pub fn http_get(addr: &str, path: &str, timeout: Duration) -> Option<String> {
    let sock: SocketAddr = addr.parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&sock, timeout).ok()?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    let _ = stream.take(4 * 1024 * 1024).read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return None;
    }
    // O sidecar e o Chrome respondem com Content-Length; chunked não é esperado aqui.
    Some(body.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_o_health_do_sidecar() {
        let s = parse_sidecar(r#"{"status":"OK","total_spins":12,"last_event_at":1700}"#).expect("ok");
        assert_eq!(s, Sidecar { status: "OK".into(), total_spins: 12, last_event_at: 1700 });
        assert_eq!(parse_sidecar("nada"), None);
    }

    #[test]
    fn conta_abas_das_duas_provedoras() {
        let body = r#"[{"type":"page","url":"https://jogatudo.com/live"},
            {"type":"iframe","url":"https://games.playtech.com/roulette"},
            {"type":"iframe","url":"https://x.evo-games.com/frontend/evo/r2/"}]"#;
        assert_eq!(parse_abas(body), Some(Abas { playtech: 1, evolution: 1 }));
    }

    #[test]
    fn captura_so_e_ok_com_sidecar_ok_e_giro_recente() {
        let ok = Sidecar { status: "OK".into(), total_spins: 1, last_event_at: 0 };
        let deg = Sidecar { status: "DEGRADED".into(), ..ok.clone() };
        assert_eq!(classifica(None, Some(1_000), 1_000), "fora");
        assert_eq!(classifica(Some(&deg), Some(1_000), 1_000), "degradado");
        assert_eq!(classifica(Some(&ok), Some(0), GIRO_PARADO_MS + 1), "parado");
        assert_eq!(classifica(Some(&ok), None, 1_000), "parado");
        assert_eq!(classifica(Some(&ok), Some(1_000), 30_000), "ok");
    }

    #[test]
    fn porta_fechada_devolve_none_rapido() {
        let t0 = std::time::Instant::now();
        assert_eq!(http_get("127.0.0.1:1", "/health", Duration::from_millis(300)), None);
        assert!(t0.elapsed() < Duration::from_secs(2));
    }
}
