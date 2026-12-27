# Building Whispreply on Windows

To run Whispreply without compiling it, [download the installer or portable ZIP](https://github.com/GitLeon123/whispreply/releases/latest) and follow the [quick start](README.md#quick-start).

## Prerequisites

- Git and Rust for the `x86_64-pc-windows-msvc` target
- Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK
- CMake and Ninja on your `PATH`
- The [Vulkan SDK](https://vulkan.lunarg.com/) with `VULKAN_SDK` set to its installation directory

The build compiles Vulkan shaders even if you plan to use the CPU for dictation.

## Compile and test

Run these commands in a Developer PowerShell for Visual Studio with the x64 tools enabled.

```powershell
git clone https://github.com/GitLeon123/whispreply.git
Set-Location whispreply
git submodule update --init
cargo test --release
cargo build --release
```

The standalone executable is `target\release\whispreply.exe`. Speech and text models are separate downloads. Follow the [setup instructions](README.md#quick-start) to configure local models or the Mistral API.

## Try the command line

Run the examples from the repository root. Replace `recording.wav` with a 16-bit PCM WAV file.

```powershell
.\target\release\whispreply.exe --transcribe recording.wav
.\target\release\whispreply.exe --transcribe recording.wav --cpu
.\target\release\whispreply.exe --transcribe recording.wav --mistral
.\target\release\whispreply.exe --clean "um can we meet on friday no wait on monday"
.\target\release\whispreply.exe --demo
```

- `--transcribe` uses the selected local speech model by default. Add `--cpu` to disable GPU acceleration or `--mistral` to send the recording to Mistral using your saved API key.
- `--clean` tests the local text model without recording audio.
- `--demo` previews the recording indicator using your microphone for the level meter. It doesn't insert text.

## Package a release

Install Python 3 and [NSIS](https://nsis.sourceforge.io/). Run the packaging script from the repository root.

```powershell
python packaging/package.py
```

If `makensis` is missing from your `PATH`, pass its full path as the first argument.

```powershell
python packaging/package.py "C:\Program Files (x86)\NSIS\makensis.exe"
```

The script reads the version from [Cargo.toml](Cargo.toml) and writes `Whispreply-<version>-Setup.exe` and `Whispreply-<version>-Portable.zip` to `dist\`. Both packages include third-party license notices. The ZIP also contains `portable.txt`, which enables portable mode.
