<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg">
    <img src="docs/logo.svg" alt="Emulsion" height="60">
  </picture>
</h1>

**Photorealistic films from a few lines of text. Pure Rust, and the only
dependency is ffmpeg.**

[![Tests](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fderekblair%2Femulsion%2Fbadges%2Ftests.json)](tools/test)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-57606a)](LICENSE)
[![Rust, no other crates](https://img.shields.io/badge/Rust-no_other_crates-57606a?logo=rust)](Cargo.lock)
[![Needs only ffmpeg](https://img.shields.io/badge/needs-only_ffmpeg-57606a?logo=ffmpeg)](crates/cli/src/encode.rs)
![No GPU](https://img.shields.io/badge/GPU-none-57606a)

Paste this to your coding agent:

```text
Make a short photorealistic film with Emulsion. A film is a small text file in its own
language. The renderer is written in Rust, but you never need to touch the Rust code.

1. Get it. It needs Rust, ffmpeg and an x86-64 processor with AVX2:
   git clone https://github.com/derekblair/emulsion && cd emulsion && cargo build --release
2. Learn the language, one page: target/release/em card
   Every thing, material, place and light it knows: target/release/em words
   What some of them are and take: target/release/em words mug oak kitchen
   Films to start from: scenes/*.em
3. Write film.em. Say little: whatever you leave out gets a sensible default.
4. Read what each shot shows, in words: target/release/em check film.em
5. Make a picture of every shot: target/release/em look film.em -o look.png
   Open it, be critical, change film.em and look again until it is right.
6. Make a quick version with sound: target/release/em render film.em --size 640 -o film.mp4
   Without --size it is full HD, at 4 to 11 seconds per frame on 8 cores.

The film: (say here what you want to see)
```

https://github.com/user-attachments/assets/58795383-6474-43ec-a2f6-76009bb563d0

29 seconds with sound, from [`scenes/goodnight.em`](scenes/goodnight.em): 37 lines,
376 tokens.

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
5. **Finish.** Exposure, lens and film grain follow measured photographs, and the
   sound is made from the same description.

All of that is Rust written for this project on the standard library alone: no
other crates, no C, no GPU. ffmpeg packs the finished frames and sound into a
video file; stills and sound files do not even need that. There are no models,
textures, photographs or recordings in it, no game engine and no AI image
generator.

## A shot is a few lines

The watch in the video is this, 60 tokens in all:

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

## Try it

You need a recent Rust, ffmpeg, and an x86-64 processor with AVX2. Others should
work, but have not been tried.

```
git clone https://github.com/derekblair/emulsion
cd emulsion
cargo build --release
target/release/em look scenes/coffee.em -o coffee.png
target/release/em render scenes/coffee.em --size 640 -o coffee.mp4
```

On 8 cores the picture takes a few seconds and the small film about a minute.

The program is `target/release/em`:

| Command | What it does |
|---|---|
| `em render film.em -o film.mp4` | the film in full HD, with sound; `--size 640` for a quick try |
| `em look film.em -o sheet.png` | one picture of every shot |
| `em check film.em` | what each shot shows, in words |
| `em card` | the language on one page |
| `em words` | every thing, material, place and light there is |
| `em words mug oak` | what these are and take |
| `em help look` | what a command can be told, with an example |

![A forest in fog, pancakes with syrup, tulips, a glass of sparkling water, dice, and a turntable](docs/stills.jpg)

## A longer film

*One day*: 75 seconds, 15 shots, 930 tokens. This is an earlier version, whose
blacks and whites are still a little grey.

https://github.com/user-attachments/assets/1603fa05-cc55-4839-b46d-f3d95d11aaa2

## Where it stands

Emulsion is hill-climbed by AI agents on picture error, speed and token count,
with blind AI critics pointing out what still looks rendered.
[`bench/ledger.jsonl`](bench/ledger.jsonl) records what was tried, failures
included.

| | Now |
|---|---|
| **Speed** | 4 to 11 seconds per full HD frame, depending on the scene, on one 8-core server processor |
| **Realism** | not there yet: six AI judges, shown stills mixed with real photographs, picked out 88 of 90 renders at a glance. The turntable comes closest |
| **Length of a film** | 60 tokens for the watch, 930 for the 75 seconds |

What gives it away most: edges that are out of focus look grainy, wood lacks its
fine pores, and liquids and steam still behave too simply.

## Evals

What decides whether it gets better, for anybody to run: [`evals`](evals/README.md).

| Question | Latest result |
|---|---|
| Can a judge tell its pictures from photographs? | nearly always: six AI judges named 88 of 90 renders and 90 of 90 photographs right at a glance |
| Can an agent use it that has never seen it? | two made their film in 12 and 15 minutes; one of the films missed its brief |
| How far are its pictures from the exact ones? | 34.3 dB on average over ten small test scenes, last measured in full on 26 December 2026 |
| How long is a film? | the 27 in [`scenes`](scenes) have 133 tokens on average |

## Find your way

- [`docs/LANGUAGE.md`](docs/LANGUAGE.md): the language
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md): how the parts fit together, and how to work on them
- [`scenes`](scenes): short films to start from
- [`crates`](crates): the renderer, the simulations, the sound and the language

## Licence

[MIT](LICENSE)
