# The board

Measured on 1 January 2027: Bask 0.3.0, the program as anybody downloads it,
beside Sculta v0.6.0 and Jolteon v0.1.0, the newest there were
([pins](/evals/duel/pins)). Four threads of an AMD EPYC of the Milan generation,
which had other work to do as well; mistakes planted with the seed 2026. Theirs
was measured in the afternoon and ours in the evening. The
[README](/evals/duel/README.md) says how it is done, and what lost, even and won
mean.

This is the fourth full run. [The first](/evals/duel/results/2026-12-28/BOARD.md),
[the second](/evals/duel/results/2026-12-30/BOARD.md) and
[the third](/evals/duel/results/2026-12-31/BOARD.md) were made with older
versions of Bask. Of eleven rows the third run had four won and three lost.

Three things to know when reading it:

- Jolteon's quick pictures do not show the hall as its own final picture does: too
  bright, with light where the roof keeps it out. There it needs its path tracer,
  which is the 3.5 seconds in the row for a picture that shows it.
- In the yard our sketch is within 35 dB of our own exact picture by itself, which
  is the .056 seconds in the row for a clean picture. That is one bare scene in the
  sun; with paths of light a clean picture there takes longer.
- The check says more than in the third run, so there is more to read: 388 tokens
  where it was 308.

Where there are 4 numbers they belong to the scenes studio3, hall, yard, bench.

| | What | Bask | Sculta, Jolteon | Ours by theirs |
|---|---|---|---|---|
| **lost** | Memory for the clean picture, MB | 181, 170, 20, 171 | 96, 96, 28, 96 | 1.4 |
| **lost** | Memory for the first picture that shows it, MB | 20, 21, 20, 20 | 12, 95, 12, 12 | 1.0 |
| even | Any first picture in the light of the scene, processor seconds | 0.076, 0.095, 0.056, 0.064 | 0.077, 0.061, 0.064, 0.074 | 1.0 |
| even | False alarms on scenes without a mistake | 0 of 12 | 3 of 12 |  |
| won | Planted mistakes that the check tells | 31 of 32 | 23 of 32 |  |
| won | The shapes alone, without the light of the scene, processor seconds | 0.009, 0.006, 0.005, 0.007 | 0.013, 0.006, 0.010, 0.011 | 0.70 |
| won | Memory for the shapes alone, MB | 7.8, 6.8, 7.0, 7.0 | 12, 8.3, 11, 11 | 0.68 |
| won | A spotless picture (40 dB), processor seconds | 4.0, 4.6, 1.2, 1.4 | 5.3, 25, 2.2, 3.2 | 0.43 |
| won | A first picture that shows what the final one will, processor seconds | 0.076, 0.095, 0.056, 0.064 | 0.077, 3.5, 0.064, 0.074 | 0.38 |
| won | Tokens to read when there is no mistake | 388 | 1247 | 0.33 |
| won | A clean picture (35 dB from the exact one), processor seconds | 2.1, 1.9, 0.056, 0.88 | 3.2, 5.6, 1.2, 3.2 | 0.23 |
