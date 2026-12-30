# WT Sim Tracker RS

**Language:** [English](README.md) | [Polski](README.pl.md)

Ultra-lekki, natywny tracker w **Rust + Win32 + `Windows.Media.Ocr`** do **War Thunder Simulator Battles (Enduring Confrontation)** — bez Pythona, bez OpenCV, bez ONNXRuntime i bez PowerShella.

Jeden samodzielny plik `.exe` (**~383 KB**, z wbudowanym dźwiękiem MP3!).

## Podgląd

| Overlay 15-min (Useful Actions) | Mini-mapa + kalkulator eventowy |
| :---: | :---: |
| ![Overlay w grze](docs/images/overlay-ingame.png) | ![Mini-mapa i event tracker](docs/images/minimap-overlay.png) |

## Funkcje

- **Licznik 15:00 (Useful Actions):**
  - Automatycznie wykrywa menu spawnu (`Do boju!`) przez lokalny `Windows.Media.Ocr` i zatrzymuje/startuje timer.
  - Wykrywa zgony z `http://127.0.0.1:8111/hudmsg`.
  - Po upływie `15:00` **automatycznie** zapisuje cykl do CSV, gra dźwięk, ustawia nową bazę na ostatni wynik i startuje nowe `15:00`.
- **Odczyt wyniku z tabeli (`Tab`):**
  - Po `Tab` (`100ms` opóźnienia) znajduje pomarańczowo podświetlony wiersz gracza w tabeli i odczytuje wynik przez `Windows.Media.Ocr`.
- **Event Tracker (BS ×2.3 × era):**
  - Wyświetla nad timerem przeliczone punkty eventowe: `EV +<pkt_z_cyklu> (<pkt_łącznie>) [<era>]`.
- **Mini-mapa (snapshot po `M`):**
  - Zapamiętuje wycinek mapy taktycznej i wyświetla go jako półprzezroczystą, klik-przelotową mini-mapę nad timerem.
  - Live regulacja rozmiaru (`PgUp`/`PgDn`) i przezroczystości (`Ctrl+PgUp`/`Ctrl+PgDn`).
- **Alerty dźwiękowe (wbudowany MP3):**
  - Gra sygnał przy osiągnięciu progu (`600+`), `2:00`, `0:30` oraz na koniec cyklu `15:00`.
  - Plik audio jest wkompilowany w `.exe` (`assets/alert.mp3`), z możliwością podania własnego pliku w configu i fallbackiem na `Beep`.
- **Kolory timera:**
  - Zielony — normalny lot
  - Żółty — `<= 2:00` do końca cyklu (brakuje punktów)
  - Czerwony — `<= 0:30` do końca cyklu
  - Złoty — osiągnięty próg (`600+`)
- **System Tray + okno Ustawień (skalowane pod DPI):**
  - Prawy klik lub dwuklik na ikonie w zasobniku systemowym otwiera menu i okno konfiguracji (nick, próg pkt, era, mnożnik trybu, rozmiar/opacity mini-mapy, checkboxy, test dźwięku oraz **edycja wszystkich 11 hotkeyów na żywo**).
- **Log cykli CSV:**
  - Zapisuje zakończone cykle (`15m_end`, `death`, `menu`, `manual_reset`) do `wt_sim_cycles.csv`.
- **Auto-ukrywanie poza grą:**
  - Overlay i mini-mapa są widoczne tylko wtedy, gdy okno War Thunder jest aktywne (Alt+Tab ukrywa je automatycznie).

## Mnożniki eventowe (BS ×2.3)

![Tabela mnożników eventowych](docs/images/event-table.png)

| Era samolotu | Mnożnik ery | 600 pkt (BS ×2.3) | 1000 pkt (BS ×2.3) |
| :--- | :---: | :---: | :---: |
| `I-IV` | `x0.9` | 1242 pkt | 2070 pkt |
| `V` | `x1.0` | 1380 pkt | 2300 pkt |
| `VI` | `x1.1` | 1518 pkt | 2530 pkt |
| `VII-IX` | `x1.2` | 1656 pkt | 2760 pkt |

## Domyślne skróty klawiszowe

Wszystkie skróty można zmieniać w oknie **Ustawienia** (prawy klik lub dwuklik w trayu):

| Klawisz | Akcja |
| :--- | :--- |
| `Tab` | Odczytaj wynik z tabeli (OCR) |
| `Delete` | Reset cyklu `15:00` i ustawienie nowej bazy |
| `Shift+Delete` | Ustawienie bazy na `0` |
| `Alt+Delete` | Zamknięcie aplikacji |
| `M` | Zapisz snapshot mini-mapy |
| `Insert` | Pokaż / ukryj mini-mapę |
| `End` | Przełącz erę samolotu (`I-IV` → `V` → `VI` → `VII-IX`) |
| `PgUp` / `PgDn` | Zwiększ / zmniejsz mini-mapę (`±40px`) |
| `Ctrl+PgUp` / `Ctrl+PgDn` | Zwiększ / zmniejsz przezroczystość mini-mapy |

## Konfiguracja (`wt_sim_tracker_config.json`)

Plik tworzony jest automatycznie obok `.exe`:

```json
{
  "nick": "jakubix30",
  "target_points": 600,
  "event_mode_mult": 2.3,
  "event_rank": "I-IV",
  "show_event_points": true,
  "sound_enabled": true,
  "sound_path": "embedded",
  "minimap_enabled": true,
  "minimap_size": 320,
  "minimap_opacity": 185,
  "map_crop": [0.354, 0.172, 0.835, 0.942],
  "log_cycles": true
}
```

## Wymagania

- Windows 10 / 11
- Zainstalowany pakiet językowy OCR dla języka gry (np. `pl`) w ustawieniach Windows
- War Thunder działający w trybie *Pełny ekran w oknie* / *Bez ramek* (żeby overlay był widoczny nad grą)

## Kompilacja ze źródeł

```powershell
cargo build --release
```

Gotowy plik binarny: `target/release/wt_sim_tracker_rs.exe`.

Flagi CLI:
- `--debug` — szczegółowe logi OCR w konsoli
- `--nick <NICK>` — nadpisuje i zapisuje nick w configu
- `--help` — lista opcji i skrótów

## Licencja

[MIT](LICENSE)
