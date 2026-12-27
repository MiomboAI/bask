# Emulsion

**Photorealistic films from a few lines of text. Pure Rust, and the only
dependency is ffmpeg.**

https://github.com/user-attachments/assets/67470747-a0a2-4f5a-8a80-ca3cb7d5d939

In a small language of its own, you write down what is in a shot and where the
camera stands. Emulsion builds the things, moves them by physics, follows the
light through the scene, finishes the picture like film and makes the sound.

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

![A forest in fog, pancakes with syrup, tulips, a glass of sparkling water, dice, and a turntable](docs/stills.jpg)

## How it works

1. **Build.** Words such as `watch` and `study` come from a library written in
   the same language ([`crates/lang/std`](crates/lang/std)). It makes every shape
   and material out of maths.
2. **Move.** Things that fall, pour, float, steam or drape are simulated.
3. **Light.** For every pixel, rays of light are followed as they bounce through
   the scene. That is where most of the realism comes from.
4. **Clean.** Few rays leave noise, so each frame is cleaned with the help of the
   frames around it.
5. **Finish.** Exposure, lens and film grain follow measured photographs, and the
   sound is synthesised from the same description.

## A longer film

*One day*: 75 seconds, 15 shots, 930 tokens. This is an earlier version, whose
blacks and whites are still a little grey.

https://github.com/user-attachments/assets/1603fa05-cc55-4839-b46d-f3d95d11aaa2

## Where it stands

Three numbers decide every change, and [`bench/ledger.jsonl`](bench/ledger.jsonl)
records what was tried, failures included.

| | Now |
|---|---|
| **Speed** | 4 to 11 seconds per full HD frame, depending on the scene, on one 8-core server processor |
| **Realism** | nothing passes for real footage yet: AI judges, shown stills mixed with real photographs, picked out every one |
| **Length of a film** | 60 tokens for the watch, 930 for the 75 seconds |

What gives it away most: things that move fast or are out of focus are smeared by
the noise filter, and liquids and steam still behave too simply.

## Find your way

- [`docs/LANGUAGE.md`](docs/LANGUAGE.md): the language
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md): how the parts fit together, and how to work on them
- [`scenes`](scenes): short films to start from
- [`crates`](crates): the renderer, the simulations, the sound and the language
