---
name: emulsion
description: Make photorealistic pictures and short films with sound from a small text file, on the processor alone. Knows rooms, tables, food, drinks, glass, cloth, water, plants, weather, landscapes, physics and cameras. Use it when somebody wants a realistic render, a product shot, a scene or a short film made by code, without Blender and without an AI image or video model.
---

`em` renders films written in a small language of its own. If it is missing:

- Linux, macOS: `curl -fsSL https://raw.githubusercontent.com/derekblair/emulsion/main/install.sh | sh`
- Windows: `irm https://raw.githubusercontent.com/derekblair/emulsion/main/install.ps1 | iex`

Where there is no ready-built program for the system yet, the same line builds it, which takes Rust and a few minutes. Films need ffmpeg; pictures do not.

1. `em card` is the language on one page. `em words` lists every thing, material, place and light, `em words mug oak` says what these take, `em example` lists finished films and `em example sunset` prints one.
2. Write film.em. Say little: whatever is left out gets a sensible default.
3. `em check film.em` says in words what every shot shows. Change the film until the last line is `ok`.
4. `em look film.em --size 640 --spp 1 -o look.png` is a quick picture of every shot. Open it, be critical, change the film and look again. For the final picture leave out both options.
5. `em render film.em --size 640 -o film.mp4` is a small film with sound. Without `--size` it is full HD and takes several seconds a frame.
