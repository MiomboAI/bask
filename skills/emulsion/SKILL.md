---
name: emulsion
description: Make realistic pictures and short films with sound from a small text file, on the processor alone. Knows rooms, tables, food, drinks, glass, cloth, water, plants, weather, landscapes, physics and cameras. Use it when somebody wants a realistic render, a product shot, a scene or a short film made by code, without Blender and without an AI image or video model.
---

`em` renders films written in a small language of its own. There are no people, no animals but fireflies, and a car and a ship only to be seen from afar: if the film needs more, say so instead of building it from shapes. If `em` is missing:

- Linux, macOS: `curl -fsSL https://raw.githubusercontent.com/derekblair/emulsion/main/install.sh | sh`
- Windows: `irm https://raw.githubusercontent.com/derekblair/emulsion/main/install.ps1 | iex`

Where there is no ready-built program, the same line builds it with Rust in a few minutes. If `em` is not found then, it is `~/.local/bin/em`. Films need ffmpeg; pictures do not.

1. `em card` is the language on one page. `em words` lists every thing, material, place and light, `em words mug oak` says what these take, `em example` lists finished films and `em example sunset` prints one.
2. Write film.em, from the recipe below that comes nearest. Say little: what is left out gets a sensible default.
3. `em check film.em` after every change says in words what each shot shows. Go on when the last line is `ok`.
4. `em look film.em --plain --names -o plain.png` paints the shapes of every shot without their light, mostly in a fraction of a second: is everything where it should be? `--views` has the things from four sides with a scale (seen from the corner, what hangs in the air has its shadow apart from it), `--from top` from one, `--cut x` cuts them open.
5. `em look film.em --quick --size 640 -o look.png` is a sketch with the light too, `--shot 2` of one shot. (Before em 0.2.0: `--spp 1` instead, and nothing plain.) `em look film.em --size 640 --spp 2 -o look.png` is a quick picture. Open it. The first is a draft, never the film. Change, check and look again until
   - what the shot is about is seen first, sharp and large,
   - nothing floats, sticks in something or is cut off by accident,
   - the light comes from a side, with little quite white or black.

   Specks come from `--spp 2`. A landscape can take 80 processor seconds and 4 GB. After eight looks go on and say what is still wrong.
6. `em hear film.em -o film.wav` writes the sound alone and says what is heard when.
7. `em render film.em --size 640 -o film.mp4` is a small film with sound: on 4 cores about a minute for each second, so run it in the background. Without `--size` it is full HD, several seconds a frame on 8 cores. One picture: `em look film.em --shot 1 --size 1920 -o shot1.png`.

You are done when the check says `ok`, the last look left nothing to change and the render has told how many frames film.mp4 has.

## Recipes

A thing of your own, in a studio:

```
studio teal
def flask h=24 : orange lacquer
  lathe 0,0 3.6,0 3.6,h-6 2,h-3 2,h 0,h round .5
  cyl 2.4 3 round .3 oak at 0,h-1,0
flask
light left high soft
shot 4s 85mm f5.6 on flask fill 70% push 10%
```

Something poured, and a closer shot:

```
table oak
  mug
  pour coffee in mug for 2.5
  plate right mug
    croissant
steam on mug
light window left
shot 4s 60mm on mug up 20 push 8%
shot 3s 85mm f2.8 on croissant close
```

Something that falls:

```
kitchen
table oak
  bowl celadon
    drop 24 blueberry over 2 from 25
shot 4s 60mm on bowl up 30
```

A landscape:

```
ground grass lake
tree birch 12m at -6m,-14m
sun golden left
haze 80m low
sound birds
shot 5s 28mm f8 from 0,150,0 to 0,150,-40 on 0,300,-30m
```

A street through a wet pane:

```
street
rainpane 60 40 at 0,120,0
sound rain
shot 6s 50mm f2.8 from 0,138,46 to 3,138,45 on 0,139,0
```

An evening with title and music:

```
look kodak
music piano calm tempo 72
den
  candle red
  book turn 20 left candle
title "ONE EVENING" low 1..4s
shot 5s 35mm on candle wide pull
shot 4s 85mm f2 on candle close
  fade out 2s
```
