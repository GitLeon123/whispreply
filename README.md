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
  <a href="#keyboard-shortcuts">Keyboard shortcuts</a> ·
  <a href="#privacy-and-storage">Privacy</a> ·
  <a href="BUILDING.md">Build from source</a>
</p>

Hold <kbd>Ctrl</kbd> + <kbd>Win</kbd> and speak. When you release the keys, Whispreply removes filler words, fixes punctuation and inserts the text at your cursor.

| You say | Whispreply types |
| --- | --- |
| “The invoice is due on the fifth, no wait, on the sixth of May. Can you pay it?” | The invoice is due on May 6. Can you pay it? |

## Quick start

Choose a file from the [latest release](https://github.com/GitLeon123/whispreply/releases/latest).

- **Installer** — Run `Whispreply-<version>-Setup.exe` to install for your Windows account without administrator rights.
- **Portable** — Extract `Whispreply-<version>-Portable.zip` and run `Whispreply.exe`. Keep `portable.txt` next to it to enable portable mode.

Open **Settings** with the gear icon in the lower-left corner and choose a mode. The app interface is in German. Speech recognition detects your language automatically.

| Mode | What to do |
| --- | --- |
| **Local** | Download **Whisper Large v3 Turbo** (574 MB) for transcription and **Ministral 3 3B** (2.1 GB) for text cleanup. You can then dictate offline. |
| **Mistral API** | Create an API key in the [Mistral console](https://console.mistral.ai/), select **Mistral API** and save the key. No model downloads are required. |

Local mode uses a Vulkan-compatible GPU when available and falls back to the CPU. For a smaller download on a CPU-only PC, try **Whisper Small** (190 MB).

## Keyboard shortcuts

| Action | Default shortcut |
| --- | --- |
| Dictate | Hold <kbd>Ctrl</kbd> + <kbd>Win</kbd> while speaking. Release to insert. |
| Start hands-free dictation | Double-tap <kbd>Ctrl</kbd> + <kbd>Win</kbd> or press <kbd>Space</kbd> while holding the shortcut. |
| Finish hands-free dictation | Press <kbd>Ctrl</kbd> + <kbd>Win</kbd> once to insert the text. |
| Cancel dictation | <kbd>Esc</kbd> |
| Paste the last dictation again | <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>Z</kbd> |

You can change the dictation shortcut in **Settings**. Closing the window keeps Whispreply running in the system tray.

## Customize your text

- **Dictionary** — Add names and technical terms so both Whisper and Mistral know how to spell them.
- **Snippets** — Turn a spoken phrase like “my address” into a full mailing address. Multiword phrases also work within sentences.
- **Style** — Choose how much to correct and set separate tones for chat, email and other apps.

### Prompts for AI tools

Whispreply can turn dictations of **eight words or more** into prompts for T3 Code, Claude, Codex and ChatGPT. It also checks window titles in supported browsers and terminals. Purple bars in the recording indicator show when prompt mode is active.

In **Style**, edit the list of apps and choose how much to rewrite.

| Level | Result |
| --- | --- |
| Off | Use the usual dictation settings. |
| Light (default) | Clarify the wording while keeping your phrasing and order. |
| Medium | Lead with the task and list the details as bullet points. |
| Strong | Group the request into sections such as goals, context and requirements. |

## Privacy and storage

Whispreply doesn't save audio recordings. **Local mode** processes speech and text on your PC. **Mistral mode** sends audio to Mistral for transcription and text for cleanup. If Mistral transcription fails, Whispreply falls back to the selected local speech model when it's installed.

The **1.1.0 release** saves both the raw transcript and the corrected text in your local dictation history. Whispreply stores the API key in Windows Credential Manager, including in portable mode.

| Data | Installed version | Portable version |
| --- | --- | --- |
| Settings, usage statistics, log and any dictation history | `%APPDATA%\Whispreply` | `Daten` next to `Whispreply.exe` |
| Downloaded models | `%LOCALAPPDATA%\Whispreply\models` | `Daten\models` |

## Development

Whispreply is a native Rust app that builds into a single Windows executable. The [build guide](BUILDING.md) covers prerequisites, tests, command-line examples and packaging.

## Credits

- **Speech and text processing** — [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [llama.cpp](https://github.com/ggml-org/llama.cpp) and [Silero VAD](https://github.com/snakers4/silero-vad) (MIT)
- **User interface** — [Slint](https://slint.dev) (GPLv3 or Slint Royalty-Free License)
- **Fonts** — [Figtree](assets/fonts/Figtree-OFL.txt) and [EB Garamond](assets/fonts/EBGaramond-OFL.txt) (SIL Open Font License)
- **Icons** — [Lucide](https://lucide.dev) (ISC)

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg)](https://slint.dev)
