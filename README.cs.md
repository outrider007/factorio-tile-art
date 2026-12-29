# factorio-tile-art

[English](README.md) · **Česky**

Udělá z obrázku plán (blueprint) do Factoria složený z dlaždic. Hlavně pro loga a vesmírné lodě shora.

Je to webová stránka, která běží v prohlížeči, a obrázky se nikam neposílají. Veřejnou adresu zatím nemá, takže si ji
[sestavíš dvěma příkazy](#vlastní-sestavení).

![Stránka: loď z modrého, bílého, šedého a černého betonu, vlevo nástroje na kreslení, dole předvolby, vpravo nastavení](docs/page.png)

| Obrázek | Dlaždice |
| --- | --- |
| ![Nakreslená vesmírná loď na tmavém pozadí](examples/ship.png) | ![Stejná loď z dlaždic, s vnitřními detaily](examples/ship-tiles.png) |

Stav: začátek. Plány jsou vyzkoušené ve skutečné hře, Factorio 2.0 i 2.1; stránka v Chromu a Firefoxu, v Safari zatím ne.

- Odstraní jednobarevné pozadí, i když je půlka lodi ve stínu, a zahodí titulky kolem.
- Nastavení velikosti, ořezu, otočení, jasu, kontrastu, gamy, prahu, ditheringu, symetrie, obrysů, tloušťky čar a spojení oddělených
  kusů, a předvolby pro začátek. Výsledek se mění přímo při tažení posuvníku.
- Jedna dlaždice, nebo více barev: vybereš, které dlaždice se smí použít a kterou dostane která barva obrázku. S modem Color Coding
  přibude 36 barev.
- Editor na opravy: tužka, čáry, tvary, výplň, výběr, zrcadlové kreslení. Co nakreslíš, zůstane i při změně nastavení.
- Otevře plány s dlaždicemi ze hry, uloží projekt do souboru a pokračuje tam, kde stránka skončila.
- Po první návštěvě funguje i bez internetu a jde nainstalovat jako aplikace z nabídky prohlížeče.
- Velký obrázek jde rozdělit do knihy plánů, jejíž části se přichytí ke společné mřížce.

## Dlaždice

| Sada | Vyzkoušeno ve hře |
| --- | --- |
| Základní hra | 2.0 i 2.1 |
| Color Coding (36 barevných dlaždic, zaškrtávátko) | 2.0 i 2.1 |
| Krastorio 2 | 2.1 |
| Space Age | 2.0 i 2.1 |

**Jakýkoliv jiný mod, třeba Space Exploration:** stránka načte dlaždice z tvé vlastní hry. Spusť hru jednou s parametrem
`--dump-data` (ve Steamu: Vlastnosti, Parametry spuštění), parametr zase smaž a pak na stránku přetáhni `script-output/data-raw-dump.json`
ze [složky s daty hry](https://wiki.factorio.com/Application_directory#User_data_directory). Soubor zůstane v tvém počítači.

V jednom obrázku jdou míchat jen kamenná cesta, betony a podobné dlaždice. Ostatní, třeba zavážka, mají vlastní pravidla, kam se smí
položit.

## Vlastní sestavení

Je potřeba aktuální [Rust](https://rustup.rs) a [Trunk](https://github.com/trunk-rs/trunk).

```sh
rustup target add wasm32-unknown-unknown
cd crates/web && trunk serve --release
```

Pak otevři http://127.0.0.1:8080.

Pro vývoj je tu i příkazová řádka:

```sh
cargo run --release -p tile-art -- make examples/ship.png --preset ship-detail --width 200 --out blueprint.txt --preview preview.png
```

Text ze souboru `blueprint.txt` pak ve hře importuj. `tile-art presets` vypíše předvolby se všemi hodnotami.

## Části

- `crates/core`: celý převod bez vstupu a výstupu, takže poběží i v prohlížeči jako WebAssembly.
- `crates/web`: stránka napsaná v Leptosu. Převod běží ve web workeru.
- `crates/cli`: příkazová řádka pro vývoj.
- `tools/test.sh`: všechny kontroly. Proklikají i stránku ve skutečném prohlížeči a postaví plány v oficiálních serverech Factoria.

Jména a barvy dlaždic na mapě pocházejí z dat hry a modů [Krastorio 2](https://mods.factorio.com/mod/Krastorio2) a
[Color Coding](https://mods.factorio.com/mod/color-coding). Grafika hry ani modů tu není.

[Licence MIT](LICENSE); knihovny ve stránce mají [vlastní](crates/web/public/licenses.txt). Nezávislý projekt, není spojený s Wube Software ani jimi schválený. Factorio je ochranná známka svého vlastníka.
