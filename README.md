<img src="assets/whispreply.png" width="64" height="64" alt="">

# Whispreply

Diktieren in jedem Windows-Programm: Kurzbefehl halten, sprechen, loslassen. Der Text steht korrigiert am Cursor.
Natives Rust, eine einzelne `.exe`, wahlweise komplett lokal (GPU oder CPU) oder über die Mistral-API.

![Whispreply hell und dunkel, darunter die Pille beim Diktieren](assets/screenshot.png)

## Bedienung

| Aktion | Tasten |
| --- | --- |
| Diktieren | `Strg` + `Win` halten, zum Einfügen loslassen |
| Freihändig | `Strg` + `Win` doppelt tippen (oder beim Halten `Leertaste`), zum Beenden noch einmal tippen |
| Abbrechen | `Esc` |
| Letzten Text noch einmal einfügen | `Alt` + `Umschalt` + `Z` |

Der Kurzbefehl lässt sich in den Einstellungen ändern. Schließen des Fensters lässt Whispreply im Infobereich weiterlaufen.

**Lokal:** Unter Einstellungen ein Sprachmodell laden (empfohlen: Whisper Large v3 Turbo) und das Korrekturmodell Ministral 3 3B.
Es wird jede Grafikkarte mit Vulkan-Treiber genutzt, sonst der Prozessor.

**Mistral:** Einen API-Key auf [console.mistral.ai](https://console.mistral.ai) anlegen und unter Einstellungen eintragen.
Er liegt in der Windows-Anmeldeinformationsverwaltung, nicht in einer Datei. Ist Mistral nicht erreichbar, übernimmt das lokale Modell, falls es installiert ist.

## Prompts für KI-Tools

In T3 Code, Claude, Codex und ChatGPT wird ein Diktat ab acht Wörtern automatisch zu einem klaren Prompt, auch im Browser und im Terminal. Die Balken der Pille sind dann lila.
Unter „Stil“ lässt sich die Stärke einstellen (Aus, Leicht, Mittel, Stark) und die Liste der Programme ändern.

## Installieren

- **Setup:** `Whispreply-…-Setup.exe` installiert ohne Administratorrechte in dein Benutzerprofil.
- **Portable:** ZIP entpacken und `Whispreply.exe` starten. Einstellungen, Verlauf und Modelle bleiben im Ordner `Daten` daneben.

Beim ersten Start in den Einstellungen ein Sprachmodell und das Korrekturmodell laden oder einen Mistral-API-Key eintragen.

## Daten

- `%APPDATA%\Whispreply`: Einstellungen, Verlauf und Protokoll
- `%LOCALAPPDATA%\Whispreply\models`: Modelle

Aufnahmen werden nicht gespeichert.

## Bauen

Benötigt Rust, Visual Studio Build Tools (C++), CMake, Ninja im `PATH` und das [Vulkan SDK](https://vulkan.lunarg.com) (`VULKAN_SDK` gesetzt).

```
git submodule update --init
cargo test --release
cargo build --release
```

Ergebnis: `target\release\whispreply.exe`, ohne weitere Laufzeitdateien.

Setup und ZIP baut `python packaging/package.py` (benötigt [NSIS](https://nsis.sourceforge.io), Pfad zu `makensis` als Argument, falls nicht im `PATH`).

Zum Prüfen ohne Mikrofon und Fenster:

```
whispreply --transcribe aufnahme.wav [--mistral] [--cpu]
whispreply --clean "äh das ist ähm ein test"
whispreply --demo
```

## Verwendete Projekte

[whisper.cpp](https://github.com/ggml-org/whisper.cpp), [llama.cpp](https://github.com/ggml-org/llama.cpp) und [Silero VAD](https://github.com/snakers4/silero-vad) (MIT),
[Slint](https://slint.dev) (GPLv3 oder Royalty-free-Lizenz), Schriften Figtree und EB Garamond (OFL), Symbole von [Lucide](https://lucide.dev) (ISC).

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg)](https://slint.dev)
