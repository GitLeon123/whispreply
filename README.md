<p align="center">
  <img src="assets/whispreply.png" width="72" height="72" alt="">
</p>

<h1 align="center">Whispreply</h1>

<p align="center">
  Push-to-talk dictation for Windows. Run it offline with Whisper or use the Mistral API.
</p>

<p align="center">
  <strong><a href="https://github.com/GitLeon123/whispreply/releases/latest">Download for Windows</a></strong> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#dictation-stats">Dictation stats</a> ·
  <a href="#keyboard-shortcuts">Keyboard shortcuts</a> ·
  <a href="#privacy-and-storage">Privacy</a> ·
  <a href="BUILDING.md">Build from source</a>
</p>

Hold <kbd>Ctrl</kbd> + <kbd>Win</kbd> and speak. When you release the keys, Whispreply removes filler words, fixes punctuation and inserts the text at your cursor.

| You say | Whispreply types |
| --- | --- |
| “The invoice is due on the fifth, no wait, on the sixth of May. Can you pay it?” | The invoice is due on May 6. Can you pay it? |

![Whispreply’s Start screen with a sample seven-day streak, word count, dictation speed and estimated time saved](assets/screenshot.png)

## Quick start

Choose a file from the [latest release](https://github.com/GitLeon123/whispreply/releases/latest).

- **Installer** — Run `Whispreply-<version>-Setup.exe` to install for your Windows account without administrator rights.
- **Portable** — Extract `Whispreply-<version>-Portable.zip` and run `Whispreply.exe`. Keep `portable.txt` next to it to enable portable mode.

On first launch, choose a mode on **Start**. You can switch later under **Einstellungen** (Settings). The interface is in German, and speech recognition detects your language automatically.

| Mode | What to do |
| --- | --- |
| **Local** | Download **Whisper Large v3 Turbo** (574 MB) for transcription and **Ministral 3 3B** (2.1 GB) for text cleanup. You can then dictate offline. |
| **Mistral API** | Create a key in the [Mistral console](https://console.mistral.ai/), select **Mistral API** and save the key. No model downloads are required. Under **Einstellungen → Mistral-Modelle**, choose Voxtral Mini 3.1 or Small 3.1 for transcription and a separate model for cleanup. |

Local mode uses a Vulkan-compatible GPU when available and falls back to the CPU. For a smaller download on a CPU-only PC, try **Whisper Small** (190 MB).

To try it, click in a text field, hold <kbd>Ctrl</kbd> + <kbd>Win</kbd> and speak. Release both keys to insert your text.

## Dictation stats

**Start** shows your streak of consecutive dictation days, total words and average words per minute. The word count includes the final text after corrections and snippet expansion.

Whispreply estimates how long the same text would take to type at **52 words per minute**, the rounded average from a [physical keyboard study by Dhakal and colleagues](https://userinterfaces.aalto.fi/136Mkeystrokes/). It subtracts your recording time and shows zero if typing would have been faster. The estimate excludes processing and editing time.

For example, typing 520 words at that speed takes 10 minutes. If you recorded them in 4 minutes, the dashboard shows 6 minutes saved.

## Keyboard shortcuts

| Action | Default shortcut |
| --- | --- |
| Dictate | Hold <kbd>Ctrl</kbd> + <kbd>Win</kbd> while speaking. Release to insert. |
| Start hands-free dictation | Double-tap <kbd>Ctrl</kbd> + <kbd>Win</kbd> or press <kbd>Space</kbd> while holding the shortcut. |
| Finish hands-free dictation | Press <kbd>Ctrl</kbd> + <kbd>Win</kbd> once to insert the text. |
| Cancel dictation | <kbd>Esc</kbd> |
| Paste the last dictation again | <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>Z</kbd> |

You can change the dictation shortcut under **Einstellungen → Diktieren → Kurzbefehl**. Closing the window keeps Whispreply running in the system tray.

## Customize your text

- **Wörterbuch** (Dictionary) — Add names and technical terms so both Whisper and Mistral know how to spell them.
- **Snippets** — Turn a spoken phrase like “my address” into a full mailing address. Multiword phrases also work within sentences.
- **Stil** (Style) — Choose how much to correct and set separate tones for chat, email and other apps.

An empty dictionary or snippet list shows examples. Select one to fill the fields, edit it and click **Hinzufügen** to save it.

### Prompts for AI tools

Whispreply can turn dictations of **eight words or more** into prompts for T3 Code, Claude, Codex and ChatGPT. It also checks window titles in supported browsers and terminals. Purple bars in the recording indicator show when prompt mode is active.

In **Stil**, edit the list of apps and choose how much to rewrite.

| Level | Result |
| --- | --- |
| Off | Use the usual dictation settings. |
| Light (default) | Clarify the wording while keeping your phrasing and order. |
| Medium | Lead with the task and list the details as bullet points. |
| Strong | Group the request into sections such as goals, context and requirements. |

## Privacy and storage

Whispreply doesn't save audio recordings. **Local mode** processes speech and text on your PC. **Mistral mode** sends audio and dictionary entries to Mistral for transcription and text for cleanup. If Mistral transcription fails, Whispreply falls back to the selected local speech model when it's installed.

Starting with **1.2.0**, Whispreply keeps the latest dictation in memory for **Paste last** until you quit. It no longer saves a transcript history. The `stats.json` file contains only a word count, recording duration, streak and last active day. Windows Credential Manager stores your API key, including in portable mode.

| Data | Installed version | Portable version |
| --- | --- | --- |
| Settings, usage statistics and log | `%APPDATA%\Whispreply` | `Daten` next to `Whispreply.exe` |
| Downloaded models | `%LOCALAPPDATA%\Whispreply\models` | `Daten\models` |

### Upgrading from 1.1.0 or earlier

Quit Whispreply from the system tray before upgrading. For a portable installation, keep your existing `Daten` folder next to the new executable.

Whispreply reads the totals and dates from the old `history.json` if no statistics file exists. **Finish one successful dictation and check that `stats.json` exists** before removing `history.json`. The old file still contains your transcripts. Whispreply leaves it in place so you can keep or delete it yourself.

## Development

Whispreply is a native Rust app that builds into a single Windows executable. The [build guide](BUILDING.md) covers prerequisites, tests, command-line examples and packaging.

## Credits

- **Speech and text processing** — [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [llama.cpp](https://github.com/ggml-org/llama.cpp) and [Silero VAD](https://github.com/snakers4/silero-vad) (MIT)
- **User interface** — [Slint](https://slint.dev) (GPLv3 or Slint Royalty-Free License)
- **Fonts** — [Figtree](assets/fonts/Figtree-OFL.txt) and [EB Garamond](assets/fonts/EBGaramond-OFL.txt) (SIL Open Font License)
- **Icons** — [Lucide](https://lucide.dev) (ISC)

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg)](https://slint.dev)
