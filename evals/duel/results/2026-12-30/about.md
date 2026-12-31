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

