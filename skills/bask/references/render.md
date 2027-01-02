# Rendering

1. `em render film.em --size 320 --draft -o first.mp4` moves and sounds: show it and go on. `em hear film.em` writes the sound alone and says what is heard when.
2. `em render film.em --size 640 -o film.mp4` takes on 4 cores about a minute for each second. Run it in the background and pass on the minutes it says are left.
3. Without `--size` it is full HD: 4 to 20 times as long, up to 12 GB.

Then take frames out of it, `ffmpeg -ss 2 -i film.mp4 -frames:v 1 f.png`, and see them in full size: the first, the last and where most moves. The film is done when these leave nothing to change.

| What is wrong | What helps |
|---|---|
| Blotches in a soft distance that moves | `--spp 8`, 4 times as long |
| White specks that crawl in cut glass in the sun | More paths hardly help: stand further off or soften the sun |
| Fur or seeds smear on a shape that changes fast | Let it change slowly, or not at all |
