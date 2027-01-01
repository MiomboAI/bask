# How real is it?

The aim is that nobody can tell its pictures from photographs. To find out, an AI judge gets
one of our stills beside a photograph of the same kind of thing and says which of the two
was rendered. Guessing would name ours in half of the pairs.

| Test | Ours named |
|---|---|
| Swimming pools by DeepSeek V4 Pro, Qwen4 Max and Kimi K3.2 Flash, quick test, 1 January 2027 | 16 of 41 |
| Lamps at night, out of focus, strict test, 31 December 2026 | 16 of 24 |
| Snow, waterfalls, forest floors, meadows, quick tests, 1 January 2027 | nearly always |

The quick test is the one we steer by: fresh sessions of Gemini, one pair each, and photographs
that we used again and again while the water got better. The strict one has photographs that
nobody here had seen and fresh sessions of Claude. **No subject has passed the strict test
yet**, and no person has judged. [The rules](../evals/README.md) say what has to happen before we
claim that judges cannot tell, and [`evals/results.jsonl`](../evals/results.jsonl) has every
strict round, the bad ones too.

| | Now |
|---|---|
| **Good at** | water, sunlight, glitter, mist, silhouettes, glass, lamps, things on a table |
| **Not yet** | people, animals other than fireflies, cars seen from near, leaves and bark close by in even light. It cannot read models made elsewhere |
| **Time** | far from real time: a full HD frame of the pool takes about 96 processor seconds (four threads of an older four-core machine: 38 seconds), a frame of "Last light" 18 to 56 |
| **Memory** | 6 to 7 GB for the pool in full HD, 9 to 11 GB for "Last light"; a small picture of a landscape takes up to 6 GB, of a table under 1 GB |

AI agents wrote the renderer and the language and improve both step by step, measured by picture
error, speed and token count. [`bench/ledger.jsonl`](../bench/ledger.jsonl) records what was
tried, failures included. No AI runs when a film is rendered.

## Evals

What decides whether it gets better: [`evals`](../evals/README.md). Anybody can run them, with
photographs of their own; only for the judges' pairs in the first row there is no command
yet.

| Question | Latest result |
|---|---|
| Can a judge tell its pictures from photographs? | quick test: pools named in 16 of 41 pairs; strict test: lamps at night in 16 of 24. Guessing gives half. [More above](#how-real-is-it) |
| Can an agent use it that has never seen it? | two made their film in 12 and 15 minutes; one of the films missed its brief. Measured on 27 December, before the first release and the one-line install, and not since |
| What do others do better? | beside [Sculta](https://github.com/wrong-nebula/sculta), which makes exact solid models from short texts, and [Jolteon](https://github.com/wrong-nebula/jolteon), which lights and renders them, it lost three of eleven comparisons on 31 December and won four, with a version that is newer than the released one. A first picture in the light of the scene still takes us 1.3 times their processor time, and pictures up to 1.8 times their memory. A clean picture takes a quarter of their time. [The board](../evals/duel/BOARD.md) has all eleven |
| How far are its pictures from its own exact ones, made with very many light paths? | 39.5 dB (PSNR, more is closer) on average over ten small test scenes with 16 light paths per pixel, on 29 December 2026 |
| How long is a film? | the 44 [`scenes`](../scenes) have 178 tokens on average, the pool by DeepSeek has 92, counted with `cl100k_base`, a tokenizer of OpenAI. "Last light", 33 seconds, has 573 |
