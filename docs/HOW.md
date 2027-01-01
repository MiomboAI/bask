# How it works, in simple terms

You write down what is in a shot and where the camera stands, in a small language
made for that. The program does the rest:

1. **Build.** It makes every object out of maths. Words such as `watch` and `study`
   come from a library written in the same language
   ([`crates/lang/std`](../crates/lang/std)).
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

![A watch on a desk, from above](stills/watch.jpg)

This watch, from [`goodnight.em`](../scenes/goodnight.em), is 60 tokens:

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
[`crates/sound`](../crates/sound/src):

- **Things that meet.** The physics knows what hits what, and how hard. Size, walls
  and material decide which tones ring. [`dominoes.em`](../scenes/dominoes.em) makes 93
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
