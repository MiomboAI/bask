---
name: bask
description: Make realistic pictures and short films with sound from a small text file, on the processor alone: products, food, rooms, water, weather, landscapes. Use it when somebody wants a realistic render, product shot or short film made by code, without Blender or an AI video model.
---

`em` turns a text file into a film. It has no people, no animals, no streets and no cars from near: say so and offer the nearest that holds.

1. Write film.em. `em card` is the language, [recipes](references/recipes.md) are films to start from.
2. `em check film.em` until its last line is `ok`.
3. `em look film.em --quick --size 640`, then open look.png. Show the first one at once, as a draft. Change it until it [looks filmed](references/filmed.md).
4. `em render film.em --size 640 -o film.mp4`. Before full HD, or if something is wrong with the film: [rendering](references/render.md).

No `em`? [Install it](references/install.md).
