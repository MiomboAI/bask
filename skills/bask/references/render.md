# Rendering

1. `em render film.em --size 320 --draft -o first.mp4` moves and sounds: show it and go on. `em hear film.em` writes the sound alone and says what is heard when.
2. `em render film.em --size 640 -o film.mp4` takes on 4 cores about a minute a second. Run in background and pass on the minutes left.
3. Without `--size` it is full HD: 4 to 20 times as long, up to 12 GB.
4. `--on a,b,here` shares a render over ssh and resumes from `.parts/`.

Take frames (`ffmpeg -ss 2 -i film.mp4 -frames:v 1 f.png`) at full size: first, last and where most moves. Stills hide flicker: `-vf crop=iw:2:0:ih/3,tile=1x99` stacks one line of 99 frames, where motion draws curves and flicker stripes. Done when these leave nothing to change.

| What is wrong | What helps |
|---|---|
| Blotches in a soft distance that moves | `--spp 8`, 4 times as long |
| Leaves near or out of focus flicker | `wind .7 right` |
| White specks that crawl in cut glass in the sun | More paths hardly help: stand further off or soften the sun |
| Fur or seeds smear on a shape that changes fast | Let it change slowly, or not at all |
