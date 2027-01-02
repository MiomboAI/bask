# Install it and try it by hand

One line puts `em`, a single program, into `~/.local/bin`:

```sh
curl -fsSL https://raw.githubusercontent.com/MiomboAI/bask/main/install.sh | sh
```

On Windows it is `irm https://raw.githubusercontent.com/MiomboAI/bask/main/install.ps1 | iex`
in PowerShell, which puts `em` into `%LOCALAPPDATA%\Programs\bask` and that folder on
your PATH.

Both fetch a ready-built program: there is one for Linux on x86-64 and on ARM, for Macs
with an Apple or an Intel chip and for Windows. Those for x86-64 need a processor with AVX2.
Elsewhere the line builds `em`, which takes [Rust](https://rustup.rs) and a few minutes. Every
release is installed this way on fresh machines with Linux, macOS and Windows. Films need
ffmpeg: `brew install ffmpeg`, `sudo apt install ffmpeg` or `winget install ffmpeg`.

```sh
em example coffee > coffee.em
em look coffee.em --quick --size 640 -o sketch.png
em look coffee.em --size 640 --spp 2 -o quick.png
em look coffee.em -o coffee.png
em render coffee.em --size 640 -o coffee.mp4
```

This film is one second long. The sketch costs about 1.5 processor seconds, the quick
picture 14, the good one about 95 and the film about 215. With two threads on each of 8 cores
the good picture takes some 10 seconds and the film some 30.

What `em` can do:

| Command | What it does |
|---|---|
| `em render film.em -o film.mp4` | the film in full HD, with sound; `--size 640 --draft` for a quick try, `--on a,b,here` across machines over ssh |
| `em look film.em -o sheet.png` | one picture of every shot; `--quick` for a sketch |
| `em check film.em` | what each shot shows, in words |
| `em hear film.em -o film.wav` | the sound alone, and what is heard when |
| `em card` | the language on one page |
| `em example sunset` | a finished film to start from; without a name, the list of them |
| `em words` | every thing, material, place and light there is |
| `em words mug oak` | what these are, and what can be set on them |
| `em help look` | the options of a command, with an example |

## For a coding agent

All that an agent has to know, with your film in the last line:

```text
Make a short, realistic film with Bask. A film is a small text file in its own
language. The renderer is written in Rust, but you never need to touch the Rust code.
It has no people, no animals but fireflies, and a car and a ship only to be seen from
afar: if the film needs more, tell me instead of building it from shapes.

1. Get it, a single program called em. Films need ffmpeg as well.
   Linux, macOS: curl -fsSL https://raw.githubusercontent.com/MiomboAI/bask/main/install.sh | sh
   If em is not found afterwards, call it as ~/.local/bin/em
   Windows: irm https://raw.githubusercontent.com/MiomboAI/bask/main/install.ps1 | iex
2. Learn the language, one page: em card
   Every thing, material, place and light it knows: em words
   What some of them are and take: em words mug oak kitchen
   Finished films to start from: em example
3. Write film.em. Say little: whatever you leave out gets a sensible default.
4. After every change read what each shot shows, in words: em check film.em
   Go on when the last line says ok. A landscape you have to look at.
5. Make a sketch of every shot: em look film.em --quick --size 640 -o look.png
   Open it and change film.em until all stands where it should. Then a picture:
   em look film.em --size 640 --spp 2 -o look.png
   The first is a draft, never the film. Change, check and look again, at that
   shot alone with --shot 2, until what the shot is about is seen first, sharp and large,
   nothing floats or sticks in something else, and the light comes from a side. After
   eight looks go on, and tell me what is still wrong. Frayed edges and specks come from
   the quick setting: without --spp 2 a picture is cleaner and takes several times as long.
   A landscape can cost 80 processor seconds a shot and 4 GB of memory, and the picture
   is written only at the end: give it time.
6. Read what is heard, and when: em hear film.em -o film.wav
7. Make a small version with sound: em render film.em --size 640 -o film.mp4
   On 4 cores that takes about a minute for each second of film: run it in the background.
   Without --size it is full HD, which takes several seconds per frame on 8 cores.
You are done when the check says ok, the last look left nothing to change and the render
has told how many frames film.mp4 has.

The film: (say here what you want to see)
```
