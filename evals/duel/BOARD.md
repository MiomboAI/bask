# The board

Measured on 31 December 2026: Emulsion at commit `d68855d`, which is not a released
version, beside Sculta v0.6.0 and Jolteon v0.1.0, the newest there were
([pins](/evals/duel/pins)). Four threads of an AMD EPYC of the Milan generation,
which had other work to do as well; mistakes planted with the seed 2026. The
[README](/evals/duel/README.md) says how it is done, and what lost, even and won
mean.

This is the third full run. [The first](/evals/duel/results/2026-12-28/BOARD.md)
and [the second](/evals/duel/results/2026-12-30/BOARD.md) were made with older
versions of Emulsion. New since the second: both sides may bring their quickest
pictures, ours a sketch (`em look --quick`) and the plain shapes (`em look
--plain`), theirs Jolteon at half the size inside and Sculta's own drawing. A
picture without the light of the scene stands only beside another without it.

Three things to know when reading it:

- A sketch of ours costs about an eighth of what our cheapest picture did in the
  second run. Half the size inside makes Jolteon more than twice as quick as it was
  there, and it stays ahead for any first picture.
- Jolteon's quick pictures do not show the hall as its own final picture does: too
  bright, with light where the roof keeps it out. There it needs its path tracer,
  which is the 3.4 seconds in the row for a picture that shows it.
- In the yard our sketch is within 35 dB of our own exact picture by itself, which
  is the .084 seconds in the row for a clean picture. That is one bare scene in the
  sun; with paths of light a clean picture there takes about 1 second, theirs 1.2.

Where there are 4 numbers they belong to the scenes studio3, hall, yard, bench.

| | What | Emulsion | Sculta, Jolteon | Ours by theirs |
|---|---|---|---|---|
| **lost** | Memory for the first picture that shows it, MB | 27, 26, 26, 24 | 12, 28, 11, 12 | 1.8 |
| **lost** | Memory for the clean picture, MB | 185, 174, 26, 172 | 96, 95, 28, 96 | 1.6 |
| **lost** | Any first picture in the light of the scene, processor seconds | 0.11, 0.10, 0.084, 0.069 | 0.077, 0.058, 0.069, 0.069 | 1.3 |
| unsteady | The shapes alone, without the light of the scene, processor seconds | 0.009, 0.005, 0.006, 0.006 | 0.014, 0.004, 0.011, 0.010 | 0.76 |
| unsteady | A first picture that shows what the final one will, processor seconds | 0.11, 0.10, 0.084, 0.069 | 0.077, 3.4, 0.069, 0.069 | 0.48 |
| even | False alarms on scenes without a mistake | 0 of 12 | 3 of 12 |  |
| even | Memory for the shapes alone, MB | 9.9, 8.7, 8.9, 9.2 | 12, 8.5, 11, 11 | 0.88 |
| won | Planted mistakes that the check tells | 31 of 32 | 23 of 32 |  |
| won | A spotless picture (40 dB), processor seconds | 3.8, 4.0, 1.1, 1.3 | 5.3, 25, 2.2, 3.0 | 0.40 |
| won | Tokens to read when there is no mistake | 308 | 1247 | 0.26 |
| won | A clean picture (35 dB from the exact one), processor seconds | 2.1, 1.8, 0.084, 0.83 | 3.3, 5.3, 1.2, 3.0 | 0.25 |
