<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg">
    <img src="docs/logo.svg" alt="Emulsion" height="60">
  </picture>
</h1>

**Emulsion is a small language for short films, and the program that renders them.
From a few lines of text it computes every picture and every sound, in pure Rust on
the processor. No AI video model, no GPU, no Blender: the only dependency is ffmpeg.**

[![Tests](https://raw.githubusercontent.com/derekblair/emulsion/badges/tests.svg)](tools/test)
[![MIT licence](docs/badges/licence.svg)](LICENSE)
[![Rust, no other crates](docs/badges/crates.svg)](Cargo.lock)
[![Needs only ffmpeg](docs/badges/ffmpeg.svg)](crates/cli/src/encode.rs)
![No GPU](docs/badges/gpu.svg)

https://github.com/user-attachments/assets/c5100b31-188b-4d32-ae55-23bba5532aa7

These 33 seconds are [48 lines of text](scenes/lastlight.em), 573 tokens. The third of
the six shots, the wood, is this:

```
shot 5s 28mm f5.6 from -40,140,0 to 0,144,-30 on 0,330,-1000
  forest
  sun 24 back
  haze 40m high 5m
  wind 2 left
  sound birds
```

The first line is the camera: a 28 mm lens at f/5.6 that travels half a metre in five
seconds. The others say what is there. Words such as `forest` stand for a lot more text,
5,600 lines in a [library](crates/lang/std) that all films share; `pool` and the lamps were
added to it while this film was made. The piano, the strings, the birds and the crickets
are computed like the picture: [no recording is in it](#the-sound-is-rust-too).

To see it work, paste this on Linux or a Mac:

```sh
curl -fsSL https://raw.githubusercontent.com/derekblair/emulsion/main/install.sh | sh
~/.local/bin/em example lastlight > lastlight.em
~/.local/bin/em look lastlight.em --shot 3 --size 640 --spp 2 -o wood.png
```

That is the wood above, quick and small: about 45 processor seconds and 2 GB of memory. The
whole film is `em render lastlight.em --size 640 -o lastlight.mp4`. It needs ffmpeg, 5 GB of
memory and, on 8 cores, about a quarter of an hour, or 9 to 11 GB and about an hour
[in full HD](https://github.com/derekblair/emulsion/releases/download/films/last-light-1080p.mp4)
(130 MB). [Windows, and more to try](#try-it).

The pictures are made to pass for photographs, and [are not there yet](#where-it-stands): on
31 December 24 AI judges saw one pair each, a picture of lamps at night, out of focus, beside
a photograph that no version had met before, and 16 of them picked out ours. Guessing would
have given 12. AI agents wrote the renderer, the language and the
texts of the films; no AI runs when a film is rendered.

No agent? [Install it and try it by hand](#try-it). Otherwise paste this to your coding
agent, with your film in the last line:

```text
Make a short, realistic film with Emulsion. A film is a small text file in its own
language. The renderer is written in Rust, but you never need to touch the Rust code.
It has no people, no animals but fireflies, and a car and a ship only to be seen from
afar: if the film needs more, tell me instead of building it from shapes.

1. Get it, a single program called em. Films need ffmpeg as well.
   Linux, macOS: curl -fsSL https://raw.githubusercontent.com/derekblair/emulsion/main/install.sh | sh
   If em is not found afterwards, call it as ~/.local/bin/em
   Windows: irm https://raw.githubusercontent.com/derekblair/emulsion/main/install.ps1 | iex
2. Learn the language, one page: em card
   Every thing, material, place and light it knows: em words
   What some of them are and take: em words mug oak kitchen
   Finished films to start from: em example
3. Write film.em. Say little: whatever you leave out gets a sensible default.
4. After every change read what each shot shows, in words: em check film.em
   Go on when the last line says ok. A landscape you have to look at.
5. See whether everything is where you want it, at once and without light:
   em look film.em --plain --names
   Things from four sides, with a scale: em look film.em --views
   A sketch has the light too: em look film.em --quick --size 640 -o look.png
   (An em older than 0.2.0 knows none of these: put --spp 1 in the place of --quick.)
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

For agents that work with skills the same is in
[`skills/emulsion`](skills/emulsion/SKILL.md), with six short films to start from.

Nine of the short films in [`scenes`](scenes), one still each, and how long the
whole text of the film is. The stills are cleaner than the films: each got 57 times as
many light paths as a frame of a film gets at the least.

| ![Sunlight in a swimming pool](docs/stills/pool.jpg) | ![Lamps in trees at night, out of focus](docs/stills/lamps.jpg) | ![The sun going down over the sea](docs/stills/sunset.jpg) |
|:---:|:---:|:---:|
| [`pool.em`](scenes/pool.em), 91 tokens | [`lamps.em`](scenes/lamps.em), 202 tokens | [`sunset.em`](scenes/sunset.em), 82 tokens |
| ![Pines in winter fog with the sun behind them](docs/stills/pines.jpg) | ![Raindrops on a window, the lights of a street behind it](docs/stills/window.jpg) | ![A little whisky in a tasting glass](docs/stills/whisky.jpg) |
| [`pines.em`](scenes/pines.em), 131 tokens | [`window.em`](scenes/window.em), 99 tokens | [`whisky.em`](scenes/whisky.em), 70 tokens |
| ![A red candle in the dark](docs/stills/candle.jpg) | ![A forest in the morning, sunbeams in the mist](docs/stills/forest.jpg) | ![Calm water in the evening sun](docs/stills/calm.jpg) |
| [`candle.em`](scenes/candle.em), 86 tokens | [`forest.em`](scenes/forest.em), 74 tokens | [`calm.em`](scenes/calm.em), 81 tokens |

## Try it

One line puts `em`, a single program, into `~/.local/bin`:

```sh
curl -fsSL https://raw.githubusercontent.com/derekblair/emulsion/main/install.sh | sh
```

On Windows it is `irm https://raw.githubusercontent.com/derekblair/emulsion/main/install.ps1 | iex`
in PowerShell, which puts `em` into `%LOCALAPPDATA%\Programs\emulsion` and that folder on
your PATH.

Both fetch a ready-built program: there is one for Linux on x86-64 and on ARM, for Macs
with an Apple chip and for Windows. Those for x86-64 need a processor with AVX2. Elsewhere,
as on a Mac with an Intel chip, the line builds `em`, which takes [Rust](https://rustup.rs)
and a few minutes. Version 0.1.0 was installed this way on fresh machines of all these
kinds. Films need ffmpeg: `brew install ffmpeg`, `sudo apt install ffmpeg` or `winget
install ffmpeg`.

```sh
em example coffee > coffee.em
em look coffee.em --quick --size 640 -o sketch.png
em look coffee.em --size 640 --spp 2 -o quick.png
em look coffee.em -o coffee.png
em render coffee.em --size 640 -o coffee.mp4
```

`--quick` is new in version 0.2.0, which is being built for all these systems since 31
December. As long as `em --version` says 0.1.2, take `--spp 1` in its place.

This film is one second long. The sketch costs about 1.5 processor seconds, the quick
picture 14, the good one about 95 and the film about 215. With two threads on each of 8 cores
the good picture takes some 10 seconds and the film some 30.

What `em` can do:

| Command | What it does |
|---|---|
| `em render film.em -o film.mp4` | the film in full HD, with sound; `--size 640 --draft` for a quick try |
| `em look film.em -o sheet.png` | one picture of every shot; `--quick` for a sketch |
| `em look film.em --plain` | the shapes at once, without their light; `--views` from four sides with a scale, `--cut x` cut open, `--names` with names |
| `em check film.em` | what each shot shows, in words |
| `em hear film.em -o film.wav` | the sound alone, and what is heard when |
| `em save film.em mug.glb --only mug` | a thing of the film, or all of it, as a model for other programs, or a cut through it as a drawing |
| `em card` | the language on one page |
| `em example sunset` | a finished film to start from; without a name, the list of them |
| `em words` | every thing, material, place and light there is |
| `em words mug oak` | what these are, and what can be set on them |
| `em help look` | the options of a command, with an example |

## How it works, in simple terms

You write down what is in a shot and where the camera stands, in a small language
made for that. The program does the rest:

1. **Build.** It makes every object out of maths. Words such as `watch` and `study`
   come from a library written in the same language
   ([`crates/lang/std`](crates/lang/std)).
2. **Move.** Physics moves what is dropped, poured or draped, what floats in a glass
   and what steams.
3. **Light.** It is a path tracer: it follows rays of light through the scene to find
   the colour of every pixel. Most of the realism comes from this.
4. **Clean.** Few rays leave noise, so each frame is cleaned with the help of the
   frames around it.
5. **Finish.** Exposure, lens and grain are checked against measured photographs.
6. **Sound.** It computes the noise of what knocks together, splashes or is poured, the
   weather, the room and the music from the same description.

The same program makes the same film from the same text every time.

All of that is Rust written for this project on the standard library alone: no
other crates, no C, no GPU. ffmpeg packs the finished frames and sound into a
video file; stills and sound files do not even need that. There are no 3D model files,
textures, photographs, recordings or sound samples in it, no Blender, no game engine,
and no AI that generates pictures, sound or music.

## A shot is a few lines

![A watch on a desk, from above](docs/stills/watch.jpg)

This watch, from [the film further down](#another-film), is 60 tokens:

```
look kodak
shot 5s 100mm f11 on watch.face up 48 fill 62% orbit 12
  study
  watch turn 25
  notebook at 15,-9 turn 60
  pen at 6,3.5 turn 38
```

A 100 mm lens at f/11 looks down on the dial at 48 degrees, the dial fills 62 % of the
height of the picture, and the camera circles it by 12 degrees. `study` brings the desk,
the room and its light. Whatever a film does not say, such as exposure, focus, wear and
sound, gets a sensible default.

## The sound is Rust too

Every sound is computed from what makes it, by some 2,500 lines in
[`crates/sound`](crates/sound/src):

- **Things that meet.** The physics knows what hits what, and how hard. Size, walls
  and material decide which tones ring. [`dominoes.em`](scenes/dominoes.em) makes 93
  knocks and has not a word about sound in it.
- **Weather, water and places.** Rain is single drops close by and a wash of them
  farther off. Poured water is the bubbles that ring in it. A café is people talking,
  without words. The rain was tuned to field recordings, the surf to published
  measurements.
- **Music.** `music piano strings calm warm tempo 72` is composed by rule: chords from the
  mood, a melody grown from one short motif, the tempo bent until the cuts of the film
  fall on the beat or close to it. Piano and strings are computed from how strings
  vibrate.
- **Echo and loudness.** The echo is computed from the size and the walls of a space: a
  living room, a café or a clearing, picked for the whole film by what is heard in it, and
  a concert hall for the music. At the end the loudness is measured and set.

`em hear film.em -o film.wav` writes the sound alone and says what is heard when.

## Another film

29 seconds from [`scenes/goodnight.em`](scenes/goodnight.em), 725 tokens. The dice
fall by physics, and what they knock on is what you hear.

https://github.com/user-attachments/assets/c4b8da5e-a37d-4511-881d-b37c09b4c742

## Where it stands

**Its pictures have not passed for photographs yet.** To find out, an AI judge gets one of our
stills beside a photograph of the same kind of thing and says which of the two was
rendered. Guessing would name ours in half of the pairs. Since 28 December these are lamps
at night, wholly out of focus: nothing in the picture is sharp, and nothing but lights can
be recognised.

| Lamps at night | Ours named at a glance | After a closer look |
|---|---|---|
| Rounds one to six, a dozen pairs to a judge | 83 of 84 | 83 of 84 |
| The 24 pairs of round six again, one pair to a judge | 13 of 24 | 15 of 24 |
| Round seven, 24 new scenes of a later version, one pair to a judge | 20 of 24 | 19 of 24 |
| Round eight, 39 new scenes of a still later one, one pair to a judge | 29 of 39 | 32 of 39 |
| Round nine, 39 new scenes of the next one, one pair to a judge | 21 of 39 | 23 of 39 |
| Round ten, 39 new scenes of the next one, one pair to a judge | 19 of 39 | 20 of 39 |
| **The first gate**, 24 new scenes, photographs that nobody had seen | 16 of 24 | 16 of 24 |

Round ten was as good as guessing, but with photographs that we had studied. The gate had
sealed ones, and there two of three were named. That is within the bounds that we had set for
going on to the big test with 96 pairs, but at that rate the test would almost surely fail, so
we mend first.

A dozen pairs at once let a judge learn what ours have in common. With one pair each they
have only the picture, and that is how the test will be held; the answer after the closer
look counts. After round eight other sessions counted what photographs of such lamps show
and ours did not: dust, rings and streaks in the discs, rims brighter on one side, lamps half
hidden. We built that. In round nine 23 were named, and guessing gives 19 or 20. That proves
nothing yet: with 39 pairs any share from 43 to 73 in 100 fits. No scene had been set like 21
of the photographs, which both rounds share, though for round nine they had helped to say how
often dust or rings come; beside them 18 of ours were named in round eight and 10 in round
nine.

Before a round we write down what will follow: on to the next step with 21 or fewer named,
back to work with 27 or more, and in between twelve pictures of the round before beside
photographs of this one, to see whether our pictures have changed or only the luck. Of those
twelve 8 were named, and of the new ones beside the same photographs 5. So this subject got
one more round, the tenth. In an older round with five subjects judges named lamps in trees in 3 of 6
pairs at a glance and in 4 after a closer look, the pool and the sunset in 5 of 6, and two
other pictures of the sea every time.

The judges are fresh sessions of Claude Opus 5.6, the model that also wrote most of the
program. All rounds before the gate were rehearsals, most of them with photographs that earlier
versions had met, and with renders of versions that are not released yet. Nobody chose the
pictures, but a program draws some of them again when they lie outside of what photographs
show: five of twelve in the fifth round, two of the twelve new ones in the sixth, three of
24 in the seventh, 21 of 39 in the eighth, 11 of 39 in the ninth. Those of the ninth were
made anew several times before a judge saw any, after other sessions had counted twice what
is in them. No person and no model of another maker has judged yet, and the judged
pictures are not in this repository. [The rules](evals/README.md)
say what has to happen before we claim that judges cannot tell.

What gives it away most, say the judges: things are too clean and too much alike. Of two
pictures of lamps they take the one with the cleaner, more equal discs on the emptier ground
for ours; a speck of dust that moves a little from disc to disc speaks for a photograph.
Nothing lies on the floor of the pool, waves come in even rows, and the bark looks the same
on every trunk.

| | Now |
|---|---|
| **Speed** | 18 to 56 processor seconds per full HD frame for the six shots of the film on top, and 6.8 processor hours for all 792 frames, measured on 29 December 2026 on 8 cores of an AMD EPYC of the Milan generation, in a virtual server. It has 16 threads to share that among. A frame of the film gets from half a path of light per pixel to a few; a filter that uses the frames around it does the rest |
| **Memory** | 9 to 11 GB for full HD frames of that film, several of which are worked on at once. A small picture of a landscape takes up to 4 GB |
| **What is missing** | people, animals other than fireflies, and vehicles seen from near. It cannot read models made elsewhere, and it is far from real time |

AI agents improve it step by step, measured by picture error, speed and token count, and
by judges who say what still looks rendered. [`bench/ledger.jsonl`](bench/ledger.jsonl)
records what was tried, failures included.

## Evals

What decides whether it gets better: [`evals`](evals/README.md). Anybody can run them, with
photographs of their own; only for the judges' pairs in the first row there is no command
yet.

| Question | Latest result |
|---|---|
| Can a judge tell its pictures from photographs? | lamps at night, out of focus, in 16 of 24 pairs on 31 December, beside photographs that no version had met, where guessing gives 12; in 20 of 39 in the round before, beside photographs that we had studied; in all 24 of the sixth round by judges who saw a dozen pairs; five subjects in 25 of 30 at a glance and in 26 after a closer look. [More above](#where-it-stands) |
| Can an agent use it that has never seen it? | two made their film in 12 and 15 minutes; one of the films missed its brief. Measured on 27 December, before the first release and the one-line install, and not since |
| What do others do better? | beside [Sculta](https://github.com/wrong-nebula/sculta), which makes exact solid models from short texts, and [Jolteon](https://github.com/wrong-nebula/jolteon), which lights and renders them, it lost four of nine comparisons and won three, in both of two full runs. Above all, a first look takes them less than a quarter of our time, with their quickest settings far less still, and less than a third of our memory. [The board](evals/duel/BOARD.md) has all nine |
| How far are its pictures from its own exact ones, made with very many light paths? | 39.5 dB (PSNR, more is closer) on average over ten small test scenes with 16 light paths per pixel, on 29 December 2026 |
| What if a film is wrong? | of 4,000 films with mistakes put in by chance, on 31 December 2026, 3,274 were told what is wrong and where, and 719 could still be shown. None broke the program off or filled the memory; 7 took longer than they may, five of them large landscapes, which take about that long as they are |
| How long is a film? | the 37 in [`scenes`](scenes) have 149 tokens on average, counted with `cl100k_base`, a tokenizer of OpenAI. For the film on top `o200k_base` gives the same number |

## Find your way

- [`docs/LANGUAGE.md`](docs/LANGUAGE.md): the language
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md): how the parts fit together, and how to work on them
- [`scenes`](scenes): short films to start from
- [`crates`](crates): the renderer, the simulations, the sound and the language

## Licence

[MIT](LICENSE)
