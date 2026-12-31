---
name: emulsion
description: Make realistic pictures and short films with sound from a small text file, on the processor alone. Knows rooms, tables, food, drinks, glass, cloth, water, plants, weather, landscapes, physics and cameras. Use it when somebody wants a realistic render, a product shot, a scene or a short film made by code, without Blender and without an AI image or video model.
---

`em` renders films written in a small language of its own. There are no people, no animals but fireflies, and a car and a ship only to be seen from afar: if the film needs more, say so instead of building it from shapes. If `em` is missing:

- Linux, macOS: `curl -fsSL https://raw.githubusercontent.com/derekblair/emulsion/main/install.sh | sh`
- Windows: `irm https://raw.githubusercontent.com/derekblair/emulsion/main/install.ps1 | iex`

Where there is no ready-built program for the system yet, the same line builds it, which takes Rust and a few minutes. If `em` is not found afterwards, call it as `~/.local/bin/em`. Films need ffmpeg; pictures do not.

1. `em card` is the language on one page. `em words` lists every thing, material, place and light, `em words mug oak` says what these take, `em example` lists finished films and `em example sunset` prints one.
2. Write film.em. Say little: whatever is left out gets a sensible default.
3. `em check film.em` says in words what every shot shows. Change the film until the last line is `ok`. It tells of things and light; a landscape has to be looked at.
4. `em look film.em --quick --size 640 -o look.png` is a sketch of every shot. (An em older than 0.2.0 does not know `--quick`: put `--spp 1` in its place.) Open it, be critical and change the film until all stands where it should. `em look film.em --size 640 --spp 2 -o look.png` is a quick picture. Change and look again, at one shot alone with `--shot 2`. Frayed edges and specks come from the quick setting. A landscape can cost 80 processor seconds a shot and 4 GB of memory, and the picture is written only at the end: give it time. For a final picture leave out `--spp 2` and say how wide it shall be: `em look film.em --shot 1 --size 1920 -o shot1.png`.
5. `em hear film.em -o film.wav` writes the sound alone and says what is heard when.
6. `em render film.em --size 640 -o film.mp4` is a small film with sound. On 4 cores it takes about a minute for each second of film: run it in the background. Without `--size` it is full HD and takes several seconds a frame on 8 cores.
