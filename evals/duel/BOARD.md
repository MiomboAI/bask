# The board

Measured on 30 December 2026: Emulsion v0.1.2 beside Sculta v0.6.0 and Jolteon
v0.1.0, the newest there were ([pins](/evals/duel/pins)). Four threads of an AMD
EPYC of the Milan generation, which had other work to do as well; mistakes planted
with the seed 2026. The [README](/evals/duel/README.md) says how it is done, and
what lost, even and won mean.

This is the second full run. [The first](/evals/duel/results/2026-12-28/BOARD.md),
two days earlier with older versions of Emulsion and of Sculta, gives every row
the same verdict but one: what a clean picture costs was unsteady then, so that we
do not call it won before a third run agrees.

Two quicker pictures of theirs are not in it yet. Jolteon can work at half the size
inside (`rt_scale=0.5`), which took it about .07 seconds and 12 MB when we tried it,
and what it showed was still like its final picture in three of the four scenes.
Sculta itself draws a scene without its lamps and shadows in about .01 seconds.
With them the first rows are lost by far more. They will be in the next run.

Where there are 4 numbers they belong to the scenes studio3, hall, yard, bench.

| | What | Emulsion | Sculta, Jolteon | Ours by theirs |
|---|---|---|---|---|
| **lost** | Any first picture, processor seconds | 0.84, 0.92, 0.76, 0.58 | 0.19, 0.15, 0.15, 0.18 | 4.6 |
| **lost** | Memory for the first picture that shows it, MB | 119, 107, 112, 98 | 24, 96, 23, 23 | 3.3 |
| **lost** | Memory for the clean picture, MB | 189, 181, 187, 152 | 96, 96, 28, 96 | 2.5 |
| **lost** | A first picture that shows what the final one will, processor seconds | 0.84, 0.92, 0.76, 0.58 | 0.19, 3.4, 0.15, 0.18 | 2.1 |
| even | False alarms on scenes without a mistake | 0 of 12 | 3 of 12 |  |
| won | Planted mistakes that the check tells | 31 of 32 | 23 of 32 |  |
| won | A clean picture (35 dB from the exact one), processor seconds | 2.2, 2.2, 1.2, 0.99 | 3.2, 5.6, 1.2, 3.1 | 0.54 |
| won | A spotless picture (40 dB), processor seconds | 4.2, 5.1, 1.5, 1.5 | 5.3, 26, 2.2, 3.1 | 0.48 |
| won | Tokens to read when there is no mistake | 319 | 1247 | 0.27 |
