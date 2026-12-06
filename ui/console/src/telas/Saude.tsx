// SPDX-License-Identifier: Apache-2.0
// Tela Saúde: só o que foi medido (sonda do core a cada 5 s). Sem resposta = "fora", nunca "ok" presumido.
import type { SaudeResp, Tick } from '../api';
import { ago, DASH, uptime } from '../fmt';
import { Painel } from '../ui';

type Tom = 'ok' | 'warn' | 'bad' | 'off';
const COR: Record<Tom, string> = { ok: 'bg-ok', warn: 'bg-warn', bad: 'bg-bad', off: 'bg-dim' };
const TXT: Record<Tom, string> = { ok: 'ok', warn: 'atenção', bad: 'fora', off: 'sem dado' };

function Linha(props: { nome: string; tom: Tom; detalhe: string; dica?: string }) {
  return (
    <li className="grid grid-cols-[14px_170px_80px_1fr] items-baseline gap-3 border-b border-line/60 py-2 text-xs last:border-0">
      <span className={`h-2.5 w-2.5 translate-y-0.5 rounded-full ${COR[props.tom]}`} aria-hidden />
      <span className="font-semibold">{props.nome}</span>
      <span className={`text-[11px] uppercase ${props.tom === 'ok' ? 'text-ok' : props.tom === 'off' ? 'text-muted' : props.tom === 'warn' ? 'text-warn' : 'text-bad'}`}>
        {TXT[props.tom]}
      </span>
      <span className="text-muted">
        {props.detalhe}
        {props.dica && <span className="block text-[11px] text-fg/80">{props.dica}</span>}
      </span>
    </li>
  );
}

export default function Saude(props: { saude: SaudeResp | null; erro: string | null; tick: Tick | null }) {
  const d = props.saude;
  if (!d) {
    return (
      <Painel titulo="Saúde">
        <ul>
          <Linha nome="Core (8791)" tom="bad" detalhe={props.erro ? `sem resposta: ${props.erro}` : 'carregando…'} />
        </ul>
      </Painel>
    );
  }
  const s = d.saude;
  const sidecarTom: Tom = !s.sidecar ? 'bad' : s.sidecar.status === 'OK' ? 'ok' : 'warn';
  const chromeTom: Tom = !s.chrome ? 'bad' : s.chrome.playtech > 0 ? 'ok' : 'warn';
  const capTom: Tom = s.captura === 'ok' ? 'ok' : s.captura === 'fora' ? 'bad' : 'warn';
  const giroIdade = s.ultimo_giro_ts ? Date.now() - s.ultimo_giro_ts : null;

  return (
    <div className="grid gap-4 lg:grid-cols-[1fr_320px]">
      <Painel titulo="Componentes" extra={<span className="num text-[10px] text-muted">medido {ago(s.medido_em)}</span>}>
        <ul>
          <Linha
            nome="Core"
            tom={d.core.parado ? 'warn' : 'ok'}
            detalhe={`${d.core.modo === 'live' ? 'dinheiro real' : 'dry-run'} · no ar ${uptime(d.core.uptime_sec)}`}
            dica={d.core.parado ? 'Executor parado (kill/pausa). A captura segue.' : undefined}
          />
          <Linha
            nome="Sidecar de captura"
            tom={sidecarTom}
            detalhe={s.sidecar ? `${s.sidecar.status} · ${s.sidecar.total_spins} giros · último evento ${ago(s.sidecar.last_event_at)}` : 'sem resposta em 127.0.0.1:8790/health'}
            dica={!s.sidecar ? 'Abra pelo atalho MONSTER LIVE: ele sobe Chrome, captura e core.' : undefined}
          />
          <Linha
            nome="Chrome dedicado"
            tom={chromeTom}
            detalhe={s.chrome ? `abas Playtech ${s.chrome.playtech} · Evolution ${s.chrome.evolution}` : 'porta 9222 muda (Chrome dedicado fechado)'}
            dica={s.chrome && s.chrome.playtech === 0 ? 'A Roleta Brasileira não está aberta no Chrome dedicado.' : undefined}
          />
          <Linha
            nome="Leitura da mesa"
            tom={capTom}
            detalhe={`${s.captura} · último giro no banco ${ago(s.ultimo_giro_ts)}`}
            dica={s.captura === 'parado' ? 'Sem giro novo há mais de 2 min: mesa pausada ou leitura travada.' : undefined}
          />
        </ul>
      </Painel>
      <Painel titulo="Sessão">
        <ul className="grid gap-1.5 text-xs">
          <li className="flex justify-between">
            <span className="text-muted">Último giro</span>
            <span className={`num ${giroIdade !== null && giroIdade > 120_000 ? 'text-warn' : ''}`}>{ago(s.ultimo_giro_ts)}</span>
          </li>
          <li className="flex justify-between">
            <span className="text-muted">Erros na última hora</span>
            <span className="num">{props.tick ? props.tick.errors.filter((e) => Date.now() - e.ts < 3_600_000).length : DASH}</span>
          </li>
          <li className="flex justify-between">
            <span className="text-muted">Entradas órfãs</span>
            <span className={`num ${(props.tick?.orphans.length ?? 0) > 0 ? 'text-warn' : ''}`}>{props.tick ? props.tick.orphans.length : DASH}</span>
          </li>
          <li className="flex justify-between">
            <span className="text-muted">Divergências de extrato</span>
            <span className="num">{props.tick?.session.divergence_count ?? DASH}</span>
          </li>
        </ul>
      </Painel>
    </div>
  );
}
