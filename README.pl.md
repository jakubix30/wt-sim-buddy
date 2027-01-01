# WT Sim Buddy

**Language:** [English](README.md) | [Polski](README.pl.md)

Ultra-lekki, natywny towarzysz w **Rust + Win32 + `Windows.Media.Ocr`** do **War Thunder Simulator Battles (Enduring Confrontation)** — bez Pythona, bez OpenCV, bez ONNXRuntime i bez PowerShella.

Jeden samodzielny plik `.exe` (**~558 KB**, z wbudowanym dźwiękiem MP3 oraz bazą 684 samolotów i bomb!).

## Podgląd

| HUD w kokpicie + Mini-mapa | `Wciśnij Tab` + licznik bomb |
| :---: | :---: |
| ![HUD w kokpicie i mini-mapa](docs/images/cockpit-hud.png) | ![HUD Wciśnij Tab i bomby](docs/images/hud-press-tab.png) |

| Okno Ustawień (skalowane pod DPI) |
| :---: |
| ![Okno ustawień](docs/images/settings-ui.png) |

## Funkcje

- **Licznik 15:00 (Useful Actions):**
  - Automatycznie wykrywa menu spawnu (`Do boju!`) przez lokalny `Windows.Media.Ocr` i zatrzymuje/startuje timer.
  - Wykrywa zgony z `http://127.0.0.1:8111/hudmsg` i ustawia nową bazę na kolejny wylot.
  - Po upływie `15:00` **automatycznie** zapisuje cykl do CSV, gra dźwięk, ustawia nową bazę i startuje nowe `15:00`.
  - Przed pierwszym odczytem wyświetla **`Wciśnij Tab <MM:SS>`**.
  - Dynamiczne kolory: zielony (lot), żółty (`<= 2:00`), czerwony (`<= 0:30`), złoty (próg osiągnięty).
- **Odczyt tabeli (`Tab`) + krzywa `%` nagrody:**
  - Po `Tab` (`100ms` opóźnienia) odczytuje wynik z pomarańczowego wiersza przez `Windows.Media.Ocr`.
  - Obok wyniku pokazuje realny `%` nagrody Useful Actions (`200=54%`, `300=67%`, `400=76%`, `500=82%`, `600=86%`, `800=90%`, `900=91%`, `1050+=92%`).
  - Ignoruje błędne odczyty OCR `0`, gdy masz już dodatni wynik.
- **Event Tracker (BS ×2.3 × era) + estymator SL/RP:**
  - Wyświetla przeliczone punkty eventowe: `EV +<pkt_z_cyklu> (<pkt_łącznie>) [<era>]`.
  - Opcjonalne pola `SL/min` i `RP/min` w Ustawieniach szacują zarobek na cykl 15-min (`~SL` / `~RP`).
- **Auto-wykrywanie samolotu i kalkulator bomb (684 samoloty):**
  - Wykrywa maszynę z `/indicators` (`type`, najwyższy priorytet), OCR tabeli `Tab` oraz `/hudmsg`.
  - Automatycznie przełącza **erę eventową** (`I-IV`, `V`, `VI`, `VII-IX`).
  - Pokazuje **SB BR**, **liczbę baz i HP** (`4 bazy` / `3 bazy` + opcjonalny ręczny `BR meczu`), **bomby na bazę** oraz **masę TNT (kg)**.
  - **Wbudowany auto-updater z GitHub** (przez systemowy `curl.exe`) sprawdza przy starcie aktualizacje w `pablitoessasito/wt-bombing-calculator` i pobiera nową bazę `aircraft_db.tsv` (offline działa z bazy wkompilowanej).
- **Makro zrzutu bomb (`bomby.ahk` w Win32 `SendInput`):**
  - Wysyła `N` naciśnięć wybranego klawisza (domyślnie `Space`) ze scancode'ami (`KEYEVENTF_SCANCODE`) pod DirectX 12 — tylko gdy War Thunder jest aktywny.
  - Rozróżnia **`NumpadEnter`** od zwykłego **`Enter`** przez lekki hook `WH_KEYBOARD_LL` (`LLKHF_EXTENDED`).
  - Gdy włączone, pokazuje na overlayu liczbę zrzutów (`| 3xSpace`).
- **Mini-mapa (snapshot + tryb live + zoom):**
  - Po **`M`** zapisuje wycinek mapy taktycznej (z opcjonalnym trybem **`Live gdy trzymam M`**, który odświeża co `250ms` i po puszczeniu `M` **cofa do przedostatniego kadru**, żeby nie zapisać animacji zamykania/nieba).
  - Jeden skrót do cyklu **Rozmiaru** (`240→320→400→480→560px`), **Opacity** (`25→50→75→100%`) i **Zoomu obrazu** (`100→150→200→300%`) oraz skrót **Pauzy**.
- **Alerty dźwiękowe (wbudowany MP3):**
  - Gra przy progu `600+`, `2:00`, `0:30` i na koniec cyklu `15:00` (`assets/alert.mp3` wkompilowany w `.exe`, z opcją własnego pliku i fallbackiem `Beep`).
- **System Tray + Ustawienia z auto-zapisem (DPI-scaled):**
  - Prawy klik lub dwuklik w trayu otwiera Ustawienia (nie wymuszają `always-on-top`).
  - **Wszystkie zmiany zapisują się automatycznie.**
  - **Auto-wykrywanie skrótów** po kliknięciu pola (w tym pojedynczego `Shift`/`Ctrl`/`Alt`); **`Esc`** czyści/usuwa skrót.
  - **Ręczne poprawki awaryjne** (`Ustaw timer`, `Ustaw pkt`) na wypadek rozjazdu w trakcie meczu.
- **Log cykli CSV:**
  - Zapisuje zakończone cykle (`15m_end`, `death`, `menu`, `manual_reset`) wraz z `reward_pct`, `est_sl_landing` i `est_rp_landing` do `wt_sim_cycles.csv`.

## Mnożniki eventowe (BS ×2.3)

![Tabela mnożników eventowych](docs/images/event-table.png)

| Era samolotu | Mnożnik ery | 600 pkt (BS ×2.3) | 1000 pkt (BS ×2.3) |
| :--- | :---: | :---: | :---: |
| `I-IV` | `x0.9` | 1242 pkt | 2070 pkt |
| `V` | `x1.0` | 1380 pkt | 2300 pkt |
| `VI` | `x1.1` | 1518 pkt | 2530 pkt |
| `VII-IX` | `x1.2` | 1656 pkt | 2760 pkt |

## Domyślne skróty klawiszowe

Każdy skrót zmienisz klikając pole w **Ustawieniach** (`Esc` usuwa przypisanie):

| Klawisz | Akcja |
| :--- | :--- |
| `Tab` | Odczytaj wynik z tabeli (OCR) |
| `Delete` | Reset cyklu `15:00` i ustawienie nowej bazy |
| `F9` | Reset punktów cyklu (`earned/600 → 0/600`) bez resetowania timera |
| `Shift+Delete` | Ustawienie bazy na `0` |
| `Alt+Delete` | Zamknięcie aplikacji |
| `M` | Zapisz snapshot mini-mapy (lub trzymaj w trybie live) |
| `Pause` | Pauza / wznowienie odświeżania mini-mapy |
| `Insert` | Pokaż / ukryj mini-mapę |
| `End` | Przełącz erę samolotu (`I-IV` → `V` → `VI` → `VII-IX`) |
| `PgUp` | Przełącz rozmiar mini-mapy (`240/320/400/480/560px`) |
| `PgDn` | Przełącz opacity mini-mapy (`25/50/75/100%`) |
| `Home` | Przełącz zoom obrazu mini-mapy (`100/150/200/300%`) |
| `NumpadEnter` | Wykonaj zrzut bomb (gdy makro jest WŁ) |
| `NumpadAdd` | Włącz / wyłącz makro bomb |

## Wymagania

- Windows 10 / 11
- Zainstalowany pakiet językowy OCR dla języka gry (obecnie `pl` pod przycisk `Do boju!`)
- War Thunder uruchomiony w trybie *Pełny ekran w oknie* / *Bez ramek*

## Kompilacja ze źródeł

```powershell
cargo build --release
```

Gotowy plik binarny: `target/release/wt-sim-buddy.exe`.

Flagi CLI:
- `--debug` — szczegółowe logi OCR i mapy
- `--nick <NICK>` — nadpisuje i zapisuje nick w configu
- `--help` — lista opcji i skrótów

## Źródła danych

- Baza samolotów i bomb: [wt-bombing-calculator](https://github.com/pablitoessasito/wt-bombing-calculator)
- Krzywa `%` nagrody Useful Actions (SB EC): [zgłoszenie Gaijin BCFdF5ngLqtR](https://community.gaijin.net/issues/p/warthunder/i/BCFdF5ngLqtR)

## Licencja

[MIT](LICENSE)
