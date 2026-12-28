# The board

Measured on 28 December 2026: Emulsion at commit `beae4b9`, with the option
`em look --exact` that this needs, beside Sculta v0.5.1 and Jolteon v0.1.0, the
newest there were ([pins](/evals/duel/pins)). Four threads of an AMD EPYC of the
Milan generation, which had other work to do as well; mistakes planted with the
seed 2026. The [README](/evals/duel/README.md) says how it is done, and what lost,
even and won mean.

This is the first full run. We call no row won anywhere else before a second one
agrees.

Where there are 4 numbers they belong to the scenes studio3, yard, bench, hall.

| | What | Emulsion | Sculta, Jolteon | Ours by theirs |
|---|---|---|---|---|
| **lost** | Any first picture, processor seconds | 0.83, 0.66, 0.54, 0.82 | 0.17, 0.14, 0.17, 0.14 | 4.5 |
| **lost** | Memory for the first picture that shows it, MB | 120, 112, 99, 107 | 24, 23, 23, 95 | 3.3 |
| **lost** | Memory for the clean picture, MB | 191, 201, 157, 196 | 96, 28, 96, 95 | 2.6 |
| **lost** | A first picture that shows what the final one will, processor seconds | 0.83, 0.66, 0.54, 0.82 | 0.17, 0.14, 0.17, 3.3 | 2.1 |
| unsteady | A clean picture (35 dB from the exact one), processor seconds | 2.1, 1.2, 1.1, 2.0 | 3.1, 0.92, 3.0, 5.4 | 0.60 |
| even | False alarms on scenes without a mistake | 3 of 12 | 3 of 12 |  |
| won | Planted mistakes that the check tells | 31 of 32 | 23 of 32 |  |
| won | A spotless picture (40 dB), processor seconds | 3.9, 1.4, 1.4, 4.5 | 5.2, 1.9, 3.0, 24 | 0.47 |
| won | Tokens to read when there is no mistake | 324 | 1247 | 0.28 |
