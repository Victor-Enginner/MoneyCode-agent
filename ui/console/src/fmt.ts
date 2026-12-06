// SPDX-License-Identifier: Apache-2.0
// Formatação: centavos inteiros viram R$ tabular; ausente vira "—" (nunca 0 inventado).

export const DASH = '—';

export function brl(cents: number | null | undefined, signed = false): string {
  if (cents === null || cents === undefined || Number.isNaN(cents)) return DASH;
  const sign = cents < 0 ? '-' : signed && cents > 0 ? '+' : '';
  const abs = Math.abs(Math.trunc(cents));
  const reais = Math.floor(abs / 100).toLocaleString('pt-BR');
  return `${sign}R$ ${reais},${String(abs % 100).padStart(2, '0')}`;
}

/** Ficha curta: 20 → "0,20". */
export function ficha(cents: number): string {
  return `${Math.floor(cents / 100)},${String(cents % 100).padStart(2, '0')}`;
}

export function ago(ts: number | null | undefined, now = Date.now()): string {
  if (!ts) return DASH;
  const s = Math.max(0, Math.round((now - ts) / 1000));
  if (s < 60) return `há ${s} s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `há ${m} min`;
  const h = Math.floor(m / 60);
  return `há ${h} h ${m % 60} min`;
}

export function uptime(sec: number | null | undefined): string {
  if (sec === null || sec === undefined) return DASH;
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  return h > 0 ? `${h} h ${m} min` : `${m} min ${sec % 60} s`;
}

export function hora(ts: number): string {
  return new Date(ts).toLocaleTimeString('pt-BR', { hour12: false });
}

const RED = new Set([1, 3, 5, 7, 9, 12, 14, 16, 18, 19, 21, 23, 25, 27, 30, 32, 34, 36]);

/** Classe de fundo do número na roleta. */
export function corNumero(n: number): string {
  if (n === 0) return 'bg-roulette-green text-black';
  return RED.has(n) ? 'bg-roulette-red text-white' : 'bg-roulette-black text-fg ring-1 ring-line-2';
}

export const TIPO_NOME: Record<string, string> = {
  coluna: 'Colunas',
  duzia: 'Dúzias',
  um_pra_um: '1:1 (cor, alto/baixo, par/ímpar)',
  numero: 'Números',
};

export const ESTADO_INFO: Record<string, { rotulo: string; glifo: string; cor: string }> = {
  OBSERVANDO: { rotulo: 'Observando', glifo: '●', cor: 'text-info' },
  ENTRADA: { rotulo: 'Em entrada', glifo: '◈', cor: 'text-ok' },
  PAUSADO: { rotulo: 'Pausado', glifo: '❚❚', cor: 'text-warn' },
  DEGRADED: { rotulo: 'Degradado', glifo: '▲', cor: 'text-warn' },
  ERRO: { rotulo: 'Erro', glifo: '✖', cor: 'text-bad' },
  KILLED: { rotulo: 'Parado (kill)', glifo: '■', cor: 'text-bad' },
};
