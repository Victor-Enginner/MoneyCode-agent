// SPDX-License-Identifier: Apache-2.0
// Testes do espelho: escolha da aba certa por mesa e recorte do jogo na foto.
// Sem Chrome: só as funções puras.
package main

import "testing"

func TestEscolheAbaSoPaginaDaMesa(t *testing.T) {
	abas := []Aba{
		{Type: "iframe", URL: "https://p9801.rtxxx.xyz/livedistributed/x?game=rol", WSURL: "ws://a"},
		{Type: "page", URL: "https://www.jogatudo.com/pt-BR/live-casino", WSURL: "ws://b"},
		{Type: "page", URL: "https://www.jogatudo.com/pt-BR/game/playtech-brasileira.roleta-brasileira", WSURL: "ws://c"},
		{Type: "page", URL: "https://www.jogatudo.com/pt-BR/game/evolution-live.immersive-roulette", WSURL: "ws://d"},
	}
	if a := EscolheAba(abas, "playtech-brasileira"); a == nil || a.WSURL != "ws://c" {
		t.Fatalf("brasileira: %+v", a)
	}
	if a := EscolheAba(abas, "immersive-roulette"); a == nil || a.WSURL != "ws://d" {
		t.Fatalf("immersive: %+v", a)
	}
	if a := EscolheAba(abas[:2], "playtech-brasileira"); a != nil {
		t.Fatalf("aba fechada deveria dar nil, veio %+v", a)
	}
}

func TestRecorteReduzEPulaCarregamento(t *testing.T) {
	if Recorte(nil) != nil || Recorte(&Retangulo{W: 100, H: 100}) != nil {
		t.Fatal("sem iframe útil não há recorte")
	}
	c := Recorte(&Retangulo{X: 340, Y: 160, W: 1520, H: 855})
	if c == nil || c["scale"].(float64) != 0.5 || c["width"].(float64) != 1520 {
		t.Fatalf("recorte grande: %+v", c)
	}
	c = Recorte(&Retangulo{X: -3, Y: 10, W: 600, H: 340})
	if c["scale"].(float64) != 1 || c["x"].(float64) != 0 {
		t.Fatalf("recorte pequeno não amplia e não sai da página: %+v", c)
	}
}
