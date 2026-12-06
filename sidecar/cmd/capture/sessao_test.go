// SPDX-License-Identifier: Apache-2.0
// Testes da sessão expirada: o caso real de 06/12 (iframe foi para /pt-BR/casino e a tela ficou cinza)
// recarrega a página da mesa uma vez; o jogo normal e iframes vazios nunca recarregam.

package main

import (
	"testing"
	"time"
)

const paginaBR = "https://www.jogatudo.com/pt-BR/game/playtech-brasileira.roleta-brasileira"

func TestIframeForaDaMesa(t *testing.T) {
	casos := []struct {
		iframe string
		fora   bool
	}{
		{"https://www.jogatudo.com/pt-BR/casino", true}, // 06/12 17:01, tela cinza
		{"https://jogatudo.com/pt-BR/casino", true},
		{"chrome-error://chromewebdata/", true},
		{"https://p9801.rtxxx.xyz/livedistributed/26.11.3.1/js/entry.js?game=rol", false},
		{"https://igaming-rgs.xyz/play/f0720a71?lang=pt", false},
		{"", false},
		{"about:blank", false},
	}
	for _, c := range casos {
		if got := iframeForaDaMesa(c.iframe, paginaBR); got != c.fora {
			t.Errorf("iframeForaDaMesa(%q) = %v, esperado %v", c.iframe, got, c.fora)
		}
	}
}

func TestPaginaDaMesa(t *testing.T) {
	if !paginaDaMesa("page", paginaBR) {
		t.Fatal("aba da mesa não reconhecida")
	}
	if paginaDaMesa("iframe", paginaBR) || paginaDaMesa("page", "https://www.jogatudo.com/pt-BR/casino") {
		t.Fatal("só a aba /game/ é a mesa")
	}
}

func TestRecarregadorSoComMesaParada(t *testing.T) {
	var r Recarregador
	t0 := time.Date(2026, 12, 6, 17, 1, 0, 0, time.UTC)
	giro := t0.Add(-10 * time.Second).UnixMilli() // último giro 10 s antes do iframe cair

	r.RegistraPagina("SID-PAGINA", paginaBR)
	if r.Avalia("https://p9801.rtxxx.xyz/livedistributed/x", t0) {
		t.Fatal("jogo normal não é suspeita")
	}
	if !r.Avalia("https://www.jogatudo.com/pt-BR/casino", t0) {
		t.Fatal("iframe no cassino deveria marcar suspeita")
	}
	if sid := r.Pronta(t0.Add(20*time.Second), giro); sid != "" {
		t.Fatalf("30 s sem giro ainda é intervalo normal, veio %q", sid)
	}
	if sid := r.Pronta(t0.Add(40*time.Second), giro); sid != "SID-PAGINA" {
		t.Fatalf("50 s sem giro com o iframe no cassino deveria recarregar, veio %q", sid)
	}
	// Caiu de novo logo depois: cooldown segura.
	r.Avalia("chrome-error://chromewebdata/", t0.Add(50*time.Second))
	if sid := r.Pronta(t0.Add(60*time.Second), giro); sid != "" {
		t.Fatalf("dentro do cooldown não recarrega, veio %q", sid)
	}
	if sid := r.Pronta(t0.Add(40*time.Second+RecargaCooldown+time.Second), giro); sid != "SID-PAGINA" {
		t.Fatalf("depois do cooldown recarrega de novo, veio %q", sid)
	}
	if r.Recargas() != 2 {
		t.Fatalf("recargas = %d, esperado 2", r.Recargas())
	}
}

func TestRecarregadorMesaGirandoNaoRecarrega(t *testing.T) {
	var r Recarregador
	t0 := time.Date(2026, 12, 6, 17, 1, 0, 0, time.UTC)
	r.RegistraPagina("SID-PAGINA", paginaBR)
	r.Avalia("https://www.jogatudo.com/pt-BR/widget", t0) // iframe do site com a mesa viva
	if sid := r.Pronta(t0.Add(60*time.Second), t0.Add(30*time.Second).UnixMilli()); sid != "" {
		t.Fatalf("a mesa girou depois da suspeita: não recarrega, veio %q", sid)
	}
	if sid := r.Pronta(t0.Add(120*time.Second), t0.Add(30*time.Second).UnixMilli()); sid != "" {
		t.Fatalf("suspeita foi limpa pelo giro: não recarrega depois, veio %q", sid)
	}
}

func TestRecarregadorSemPaginaNaoRecarrega(t *testing.T) {
	var r Recarregador
	t0 := time.Date(2026, 12, 6, 17, 1, 0, 0, time.UTC)
	r.Avalia("chrome-error://chromewebdata/", t0)
	if sid := r.Pronta(t0.Add(5*time.Minute), 0); sid != "" {
		t.Fatalf("sem aba da mesa conhecida não há o que recarregar, veio %q", sid)
	}
}
