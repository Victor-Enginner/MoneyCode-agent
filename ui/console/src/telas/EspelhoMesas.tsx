// SPDX-License-Identifier: Apache-2.0
// Mesas ao vivo: a imagem de cada mesa, tirada do Chrome dedicado pelo monster-espelho (:8792).
// Só leitura e só enquanto a aba do Console está visível. Sem imagem, mostra o motivo; nunca imagem velha como atual.
import { useEffect, useRef, useState } from 'react';
import { DASH } from '../fmt';
import { Painel } from '../ui';

const MESAS = [
  { id: 'brasileira', nome: 'Roleta Brasileira', provedor: 'Playtech' },
  { id: 'immersive', nome: 'Immersive Roulette', provedor: 'Evolution' },
] as const;

const INTERVALO_MS = 1000;
const VELHA_MS = 5000;

type Estado =
  | { tipo: 'carregando' }
  | { tipo: 'ok'; url: string; em: number }
  | { tipo: 'sem-aba' }
  | { tipo: 'fora' };

function espelhoBase() {
  return `${location.protocol}//${location.hostname}:8792`;
}

function useFotoAoVivo(id: string): Estado {
  const [estado, setEstado] = useState<Estado>({ tipo: 'carregando' });
  const urlAtual = useRef<string | null>(null);

  useEffect(() => {
    let vivo = true;
    let timer: number | undefined;
    const troca = (novo: Estado) => {
      if (!vivo) {
        if (novo.tipo === 'ok') URL.revokeObjectURL(novo.url);
        return;
      }
      const antiga = urlAtual.current;
      urlAtual.current = novo.tipo === 'ok' ? novo.url : null;
      setEstado(novo);
      if (antiga) URL.revokeObjectURL(antiga);
    };
    const ciclo = async () => {
      if (!document.hidden) {
        try {
          const r = await fetch(`${espelhoBase()}/espelho/${id}.jpg?t=${Date.now()}`, { cache: 'no-store' });
          if (r.ok) {
            const em = Number(r.headers.get('X-Foto-Em')) || Date.now();
            troca({ tipo: 'ok', url: URL.createObjectURL(await r.blob()), em });
          } else {
            troca(r.status === 404 ? { tipo: 'sem-aba' } : { tipo: 'fora' });
          }
        } catch {
          troca({ tipo: 'fora' });
        }
      }
      if (vivo) timer = window.setTimeout(ciclo, INTERVALO_MS);
    };
    void ciclo();
    return () => {
      vivo = false;
      window.clearTimeout(timer);
      if (urlAtual.current) URL.revokeObjectURL(urlAtual.current);
      urlAtual.current = null;
    };
  }, [id]);

  return estado;
}

function Tela(props: { id: string; nome: string; provedor: string }) {
  const estado = useFotoAoVivo(props.id);
  const [agora, setAgora] = useState(() => Date.now());
  useEffect(() => {
    const t = window.setInterval(() => setAgora(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, []);
  const velha = estado.tipo === 'ok' && agora - estado.em > VELHA_MS;
  const led =
    estado.tipo === 'ok' && !velha ? 'bg-ok' : estado.tipo === 'carregando' ? 'bg-muted' : estado.tipo === 'sem-aba' ? 'bg-muted' : 'bg-warn';
  const legenda =
    estado.tipo === 'ok'
      ? velha
        ? `imagem parada há ${Math.round((agora - estado.em) / 1000)} s`
        : 'ao vivo'
      : estado.tipo === 'sem-aba'
        ? 'aba fechada no Chrome'
        : estado.tipo === 'fora'
          ? 'espelho fora do ar'
          : 'conectando…';

  return (
    <figure className="min-w-0">
      <figcaption className="mb-1 flex items-center justify-between gap-2 text-[11px]">
        <span className="truncate">
          <span className="font-semibold text-fg">{props.nome}</span> <span className="text-muted">· {props.provedor}</span>
        </span>
        <span className="flex shrink-0 items-center gap-1.5 text-muted">
          <span className={`inline-block size-2 rounded-full ${led}`} aria-hidden />
          {legenda}
        </span>
      </figcaption>
      <div className="relative aspect-video overflow-hidden rounded border border-line bg-black">
        {estado.tipo === 'ok' ? (
          <img
            src={estado.url}
            alt={`Mesa ${props.nome} ao vivo`}
            className={`absolute inset-0 size-full object-contain ${velha ? 'opacity-40' : ''}`}
            draggable={false}
          />
        ) : (
          <div className="absolute inset-0 grid place-items-center p-3 text-center text-xs text-muted">
            {estado.tipo === 'sem-aba' ? (
              <span>Mesa não está aberta no Chrome do MONSTER.</span>
            ) : estado.tipo === 'fora' ? (
              <span>
                Espelho fora do ar. Ele sobe junto com o <span className="text-fg">MONSTER LIVE</span>.
              </span>
            ) : (
              <span>{DASH}</span>
            )}
          </div>
        )}
      </div>
    </figure>
  );
}

export default function EspelhoMesas() {
  return (
    <Painel titulo="Mesas ao vivo" extra={<span className="text-[10px] text-muted">só imagem · o bot não clica por aqui</span>}>
      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-1">
        {MESAS.map((m) => (
          <Tela key={m.id} {...m} />
        ))}
      </div>
    </Painel>
  );
}
