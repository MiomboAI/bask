<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg">
    <img src="docs/logo.svg" alt="Emulsion" height="60">
  </picture>
</h1>

**Short films with sound and music, from a few lines of text. Picture and sound are
both made in pure Rust, and the only dependency is ffmpeg.**

[![Tests](https://raw.githubusercontent.com/derekblair/emulsion/badges/tests.svg)](tools/test)
[![MIT licence](docs/badges/licence.svg)](LICENSE)
[![Rust, no other crates](docs/badges/crates.svg)](Cargo.lock)
[![Needs only ffmpeg](docs/badges/ffmpeg.svg)](crates/cli/src/encode.rs)
![No GPU](docs/badges/gpu.svg)

https://github.com/user-attachments/assets/3c885cbc-9dd4-4d72-812a-9b8e8337ff08

These 33 seconds are [48 lines of text](scenes/lastlight.em), 573 tokens (cl100k_base;
o200k_base gives the same): a pool, the sea, a wood, the evening and the lamps in a yard.
The piano, the strings, the birds and the crickets are computed like the picture:
[no recording is in it](#the-sound-is-rust-too). Words such as `forest` and `pool`
stand for a lot more text, 5,600 lines in a [library](crates/lang/std) that all films
share; `pool` and the lamps went into it for this one. There is also
[the film in full HD](https://github.com/derekblair/emulsion/releases/download/films/last-light-1080p.mp4),
125 MB.

The pictures are made to pass for photographs, and [do not yet](#where-it-stands): an AI
judge, shown each beside a photograph, picked out ours in 11 of 12 pairs. AI agents wrote
all of it, the renderer, the language and the films.

Paste this to your coding agent:

```text
Make a short, realistic film with Emulsion. A film is a small text file in its own
language. The renderer is written in Rust, but you never need to touch the Rust code.
It is good at water, sky, woods, lamps, glass, candles and rooms. It has no people,
animals or vehicles: if the film needs one, tell me instead of building it from shapes.

1. Get it, a single program called em. Films need ffmpeg as well.
   Linux, macOS: curl -fsSL https://raw.githubusercontent.com/derekblair/emulsion/main/install.sh | sh
   If em is not found afterwards, call it as ~/.local/bin/em
   Windows: irm https://raw.githubusercontent.com/derekblair/emulsion/main/install.ps1 | iex
2. Learn the language, one page: em card
   Every thing, material, place and light it knows: em words
   What some of them are and take: em words mug oak kitchen
   Finished films to start from: em example
3. Write film.em. Say little: whatever you leave out gets a sensible default.
4. Read what each shot shows, in words, until the last line says ok: em check film.em
5. Make a quick picture of every shot: em look film.em --size 640 --spp 1 -o look.png
   Open it, be critical, change film.em and look again until it is right.
   Without the two numbers it is larger and cleaner, and takes several times as long.
   It can need 3 GB of memory.
6. Make a small version with sound: em render film.em --size 640 -o film.mp4
   On 4 cores that takes about a minute for each second of film: run it in the background.
   Without --size it is full HD, which takes several seconds per frame on 8 cores.

The film: (say here what you want to see)
```

Nine of the short films in [`scenes`](scenes), one still each, and how long the
whole text of the film is:

| ![Sunlight in a swimming pool](docs/stills/pool.jpg) | ![Lamps in trees at night, out of focus](docs/stills/lamps.jpg) | ![The sun going down over the sea](docs/stills/sunset.jpg) |
|:---:|:---:|:---:|
| [`pool.em`](scenes/pool.em), 91 tokens | [`lamps.em`](scenes/lamps.em), 202 tokens | [`sunset.em`](scenes/sunset.em), 82 tokens |
| ![Pines in winter fog with the sun behind them](docs/stills/pines.jpg) | ![Raindrops on a window, the lights of a street behind it](docs/stills/window.jpg) | ![A little whisky in a tasting glass](docs/stills/whisky.jpg) |
| [`pines.em`](scenes/pines.em), 131 tokens | [`window.em`](scenes/window.em), 99 tokens | [`whisky.em`](scenes/whisky.em), 70 tokens |
| ![A red candle in the dark](docs/stills/candle.jpg) | ![A forest in the morning, sunbeams in the mist](docs/stills/forest.jpg) | ![Calm water in the evening sun](docs/stills/calm.jpg) |
| [`candle.em`](scenes/candle.em), 86 tokens | [`forest.em`](scenes/forest.em), 74 tokens | [`calm.em`](scenes/calm.em), 81 tokens |

## How it works, in simple terms

You write down what is in a shot and where the camera stands, in a small language
made for that. The program does the rest:

1. **Build.** It makes every object out of maths. Words such as `watch` and `study`
   come from a library written in the same language
   ([`crates/lang/std`](crates/lang/std)).
2. **Move.** Physics moves whatever falls, pours, floats, steams or drapes.
3. **Light.** It follows rays of light through the scene to find the colour of
   every pixel. Most of the realism comes from this.
4. **Clean.** Few rays leave noise, so each frame is cleaned with the help of the
   frames around it.
5. **Finish.** Exposure, lens and film grain follow measured photographs.
6. **Sound.** It computes the noise of whatever moves, the weather, the room and the
   music from the same description.

All of that is Rust written for this project on the standard library alone: no
other crates, no C, no GPU. ffmpeg packs the finished frames and sound into a
video file; stills and sound files do not even need that. There are no models,
textures, photographs, recordings or sound samples in it, no game engine, and no AI
that generates pictures, sound or music.

## A shot is a few lines

The watch in [the film further down](#another-film) is this, 60 tokens in all:

```
look kodak
shot 5s 100mm f11 on watch.face up 48 fill 62% orbit 12
  study
  watch turn 25
  notebook at 15,-9 turn 60
  pen at 6,3.5 turn 38
```

`study` brings the desk, the room and its light. Whatever a film does not say,
such as exposure, focus, wear and sound, gets a sensible default.

## The sound is Rust too

Every sound is computed from what makes it, by some 2,500 lines in
[`crates/sound`](crates/sound/src):

- **Things that meet.** The physics knows what hits what, and how hard. Size, walls
  and material decide which tones ring. [`dominoes.em`](scenes/dominoes.em) makes 93
  knocks and has not a word about sound in it.
- **Weather, water and places.** Rain is single drops close by and a wash of them
  farther off, poured water the bubbles that ring in it, a café people talking
  without words. The rain was tuned to field recordings, the surf to published
  measurements.
- **Music.** `music piano strings calm warm tempo 72` is composed by rule: chords
  from the mood, a melody grown from one short motif, the cuts of the film on the
  beat. Piano and strings are computed from how strings vibrate.
- **Echo and loudness.** The echo follows from the size and the walls of the space,
  a living room, a hall or a clearing. At the end the loudness is measured and set.

`em hear film.em -o film.wav` writes the sound alone and says what is heard when.

## Try it

One line puts `em`, a single program, into `~/.local/bin`:

```
curl -fsSL https://raw.githubusercontent.com/derekblair/emulsion/main/install.sh | sh
```

On Windows it is `irm https://raw.githubusercontent.com/derekblair/emulsion/main/install.ps1 | iex`
in PowerShell. Both fetch a ready-built program: there is one for Linux on x86-64 and
on ARM, for Macs with an Apple chip and for Windows. Elsewhere, as on a Mac with an Intel
chip, the line builds `em`, which takes [Rust](https://rustup.rs) and a few minutes. It has
been tried on fresh machines of all these kinds. Films need ffmpeg.

```
em example coffee > coffee.em
em look coffee.em --size 640 --spp 1 -o quick.png
em look coffee.em -o coffee.png
em render coffee.em --size 640 -o coffee.mp4
```

The quick picture costs about 15 processor seconds, the good one about 100, and the
small film about 280. With two threads on each of 8 cores the good picture takes some
10 seconds and the film some 30.

What `em` can do:

| Command | What it does |
|---|---|
| `em render film.em -o film.mp4` | the film in full HD, with sound; `--size 640` for a quick try |
| `em look film.em -o sheet.png` | one picture of every shot |
| `em check film.em` | what each shot shows, in words |
| `em hear film.em -o film.wav` | the sound alone, and what is heard when |
| `em card` | the language on one page |
| `em example sunset` | a finished film to start from; without a name, which there are |
| `em words` | every thing, material, place and light there is |
| `em words mug oak` | what these are and take |
| `em help look` | what a command can be told, with an example |

## Another film

29 seconds from [`scenes/goodnight.em`](scenes/goodnight.em), 725 tokens. The dice
fall by physics, and what they knock on is what you hear.

https://github.com/user-attachments/assets/58795383-6474-43ec-a2f6-76009bb563d0

## Where it stands

Emulsion is hill-climbed by AI agents on picture error, speed and token count,
with AI critics who see its pictures among photographs and say what still looks
rendered.
[`bench/ledger.jsonl`](bench/ledger.jsonl) records what was tried, failures
included.

| | Now |
|---|---|
| **Speed** | 21 to 70 processor seconds per full HD frame for the six shots of the film on top, and 8.5 processor hours for all 792 frames, measured on 28 December 2026 on one 8-core server processor. It has 16 threads to share that among. The stills above took longer: each got 57 times as many light paths as a film's frame gets at the least |
| **Realism** | not there yet. AI judges see a still beside a photograph of the same kind of thing and say which was rendered. In the latest round, twelve pictures of strings of lamps at night that nobody chose, the judge named 11 and after a closer look was 72 % sure on average, where 50 % is a guess. The round before it was 12 of 12 and 81 %. In an older round of five subjects judges named the pool and the sunset in 5 of 6 pairs and two other pictures of the sea every time |
| **Memory** | 9 to 16 GB for full HD frames of that film, several of which are worked on at once. A small picture of one of its shots takes up to 3 GB |
| **Length of a film** | 60 tokens for the watch, 573 for the film on top |
| **What is missing** | people, animals and vehicles. It cannot read models made elsewhere, and it is far from real time |

What gives it away most, say the judges: things are too clean and too much alike.
Nothing lies on the floor of the pool, waves come in even rows, and trees share
one kind of bark.

## Evals

What decides whether it gets better, for anybody to run: [`evals`](evals/README.md).

| Question | Latest result |
|---|---|
| Can a judge tell its pictures from photographs? | nearly always: strings of lamps at night in 11 of 12 pairs, where 6 is guessing, after four rounds in which it was all 12. How sure the judges were fell from 94 % to 72 over these five rounds. In the last round of several subjects it was 25 of 30 pairs. [The rules](evals/README.md) say what has to happen before we claim that judges cannot tell |
| Can an agent use it that has never seen it? | two made their film in 12 and 15 minutes; one of the films missed its brief |
| What do others do better? | beside Sculta and Jolteon, which make models and pictures from short texts too, it loses four rows of nine: a first look takes them less than a quarter of our time and a third of our memory. [The board](evals/duel/BOARD.md) has all of them |
| How far are its pictures from the exact ones? | 39.5 dB on average over ten small test scenes with 16 light paths per pixel, on 28 December 2026 |
| How long is a film? | the 37 in [`scenes`](scenes) have 149 tokens on average |

## Find your way

- [`docs/LANGUAGE.md`](docs/LANGUAGE.md): the language
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md): how the parts fit together, and how to work on them
- [`scenes`](scenes): short films to start from
- [`crates`](crates): the renderer, the simulations, the sound and the language

## Licence

[MIT](LICENSE)
