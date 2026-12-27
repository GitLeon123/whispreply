"""Builds the release files in dist/: python packaging/package.py [path to makensis]"""
import json, os, pathlib, shutil, subprocess, sys, zipfile

root = pathlib.Path(__file__).resolve().parent.parent
dist = root / "dist"
stage = root / "target" / "stage"
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"], cwd=root))
version = next(p["version"] for p in meta["packages"] if p["name"] == "whispreply")

# Panic messages contain source paths, keep the ones of this PC out of the published exe.
home = pathlib.Path(os.environ.get("CARGO_HOME", pathlib.Path.home() / ".cargo"))
flags = [f"--remap-path-prefix={root}=whispreply", f"--remap-path-prefix={home}=cargo", "-Clink-arg=/PDBALTPATH:%_PDB%"]
env = dict(os.environ, CL=f"/d1trimfile:{root}\\ " + os.environ.get("CL", ""))
subprocess.check_call(["cargo", "build", "--release", "--config", f"target.x86_64-pc-windows-msvc.rustflags={json.dumps(flags)}"], cwd=root, env=env)
built = (root / "target/release/whispreply.exe").read_bytes().lower()
for text in (str(pathlib.Path.home()), pathlib.Path.home().as_posix()):
    if text.lower().encode() in built or text.lower().encode("utf-16-le") in built:
        sys.exit(f"{text} is still in the exe, delete target/n and try again")

shutil.rmtree(stage, ignore_errors=True)
stage.mkdir(parents=True)
dist.mkdir(exist_ok=True)
exe = stage / "Whispreply.exe"
shutil.copy(root / "target/release/whispreply.exe", exe)

parts = ["Whispreply includes the following third-party software.\n"]
for title, file in [
    ("whisper.cpp", "vendor/whisper.cpp/LICENSE"),
    ("llama.cpp / ggml", "vendor/llama.cpp/LICENSE"),
    ("Figtree font", "assets/fonts/Figtree-OFL.txt"),
    ("EB Garamond font", "assets/fonts/EBGaramond-OFL.txt"),
]:
    parts.append(f"{'=' * 70}\n{title}\n{'=' * 70}\n{(root / file).read_text(encoding='utf8')}")
parts.append("=" * 70 + "\nSilero VAD (MIT, github.com/snakers4/silero-vad), Lucide icons (ISC, lucide.dev)\n" + "=" * 70)
parts.append("Rust packages\n" + "\n".join(sorted(f"{p['name']} {p['version']}: {p['license'] or 'see project'} {p['repository'] or ''}" for p in meta["packages"] if p["name"] != "whispreply")))
(stage / "Licenses.txt").write_text("\n\n".join(parts), encoding="utf-8-sig")

portable = dist / f"Whispreply-{version}-Portable.zip"
note = (
    'Keep this file next to Whispreply.exe to use portable mode.\n'
    'The "Daten" folder next to the executable holds your settings, usage statistics, logs and downloaded models.\n'
    'If upgrading from 1.1.0 or earlier, keep Daten until stats.json appears there. You can then remove history.json if you no longer need the old transcripts.\n'
    'Your Mistral API key stays in Windows Credential Manager on this PC.\n'
)
with zipfile.ZipFile(portable, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    z.write(exe, "Whispreply/Whispreply.exe")
    z.write(stage / "Licenses.txt", "Whispreply/Licenses.txt")
    z.writestr("Whispreply/portable.txt", "\ufeff" + note)

setup = dist / f"Whispreply-{version}-Setup.exe"
makensis = sys.argv[1] if len(sys.argv) > 1 else "makensis"
subprocess.check_call([makensis, "/V2", "/INPUTCHARSET", "UTF8", f"/DVERSION={version}", f"/DSTAGE={stage}", f"/DOUT={setup}", str(root / "packaging/setup.nsi")])
for f in (portable, setup):
    print(f.name, f"{f.stat().st_size / 1e6:.1f} MB")
