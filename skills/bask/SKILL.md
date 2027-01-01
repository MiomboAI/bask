---
name: bask
description: Make realistic pictures and short films with sound from a small text file, on the processor alone: products, food, rooms, water, weather, landscapes. Use it when somebody wants a realistic render, product shot or short film made by code, without Blender or an AI video model.
---

`em` renders films written in a small language of its own. Like filmed: water, weather, land from the air, things on a table, glass, lamps, lettering. Not, even when the check says `ok`: streets or cars from near, woods and meadows in even light, waterfalls. There are no people and no animals but fireflies. If the wish needs one of those, say so and offer the nearest that holds instead of building it from shapes. If `em` is missing:

- Linux, macOS: `curl -fsSL https://raw.githubusercontent.com/MiomboAI/bask/main/install.sh | sh`
- Windows: `irm https://raw.githubusercontent.com/MiomboAI/bask/main/install.ps1 | iex`

If `em` is not found then, it is `~/.local/bin/em`. Films need ffmpeg.

1. `em card` is the language on one page. `em words` lists every thing, material, place and light, `em words mug oak` says what these take, `em example` lists finished films and `em example sunset` prints one.
2. Write film.em, from the recipe below that comes nearest. Say little: what is left out gets a sensible default.
3. `em check film.em` after every change says in words what each shot shows. Go on when the last line is `ok`.
4. `em look film.em --quick --size 640` sketches every shot, `--shot 2` one; `--spp 2` for `--quick` is finer. Open look.png. **Show the first one at once to whoever asked**, as a draft. Change, check and look again until
   - what the shot is about is seen first, sharp and large,
   - nothing floats, sticks in something or is cut off by accident,
   - the light comes from a side, with little quite white or black.

   A landscape can take 4 GB. After eight looks go on and say what is wrong.
5. `em hear film.em` writes the sound alone and says what is heard when.
6. `em render film.em --size 320 --draft -o first.mp4` moves and sounds within minutes: show that too and go on.
7. `em render film.em --size 640 -o film.mp4` is the film: on 4 cores about a minute for each second, landscapes longer. Run it in the background and say how long. Without `--size` it is full HD, 4 to 20 times as long. One picture: `em look film.em --shot 1 --size 1920`.

You are done when the last look left nothing to change and the render has told how many frames film.mp4 has.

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

A landscape:

```
ground grass lake
tree birch 12m at -6m,-14m
sun golden left
haze 80m low
shot 5s 28mm f8 from 0,150,0 to 0,150,-40 on 0,300,-30m
```

Land from the air:

```
ground snow mountains bare
sun sunrise left
sky clear
shot 6s 28mm f8 from 0,900m,2km to 0,1km,1km on 0,700m,-4km
```

A street through a wet pane:

```
street
rainpane 60 40 at 0,120,0
sound rain
shot 6s 50mm f2.8 from 0,138,46 to 3,138,45 on 0,139,0
```

A greeting with music and a title:

```
look kodak
music piano warm
def cake r=11 h=7 : cream
  cyl r h
  ring 7 radius r-3 candle pink r .35 h 6 at 0,h,0
den
  plate r 15
    cake
title "HAPPY BIRTHDAY, MAYA!" low 1..5s
shot 6s 50mm f2.8 on cake fill 50% shift 0,.1
```
