# Beside Sculta and Jolteon

[Sculta](https://github.com/wrong-nebula/sculta) makes exact solid models from
short texts that agents write, and [Jolteon](https://github.com/wrong-nebula/jolteon),
by the same maker, lights and renders them. Bask makes films. They are
different tools, but they meet in two places: a picture made from a short text,
and a check that tells an agent what is wrong with its scene. There the two
sides can be measured, and [the board](BOARD.md) says what came out, what we
lose first.

## The scenes

There are four, in [`plans/`](plans): three things in a studio, a concrete hall
lit through a slot in its roof, blocks in the sun, and small things on a slab. A
plan is a list of boxes, balls, cylinders and rings with their measures, matter,
lamps and a camera. `evals` writes it out for both sides, so that nobody
translates a scene by hand. What it writes is in [`scenes/`](scenes). If you know
Sculta or Jolteon and see something there that holds them back, please say so.

The scenes are as plain as that because both sides have to be able to show
exactly the same. A plan counts only if they do. Both pictures are brought down
to a width of 96 pixels, and then their brightness has to agree (a correlation of
at least .85), their outlines (at least .60), and the mean brightness within 5 %.

## The programs

Theirs are the newest there were, at the commits in [`pins`](pins), ours is this
checkout or a released program. All are built for processors with AVX2, which makes theirs about 7 %
faster. Each runs in a sealed box without a network, on the same four processors
with four threads, all pictures at 640x360.

Every row takes the way that is best for each tool. For Jolteon that is the best
of its three engines, `realtime`, `fast` and `pt`, of `realtime` at half the size
inside (`rt_scale=0.5`), and of its noise filters, `atrous`, `oidn3` and none.
`oidn3` needs a file from Intel's Open Image Denoise, which `fetch` brings. Ours is
tried as a sketch (`em look --quick`), and with paths of light, with its filter and
without.

A picture without the light of the scene stands only beside another without it:
ours is `em look --plain`, theirs what Sculta itself draws, with `sculta render
--scene` and the camera of the plan.

No graphics card takes part, because Bask cannot use one. Jolteon can, and is
faster with it than the board says.

## What a picture costs

| Row | What is measured |
|---|---|
| The shapes alone | the cheapest picture of the scene without its lamps and shadows |
| Any first picture in the light of the scene | the cheapest picture that has them, however little it is like the final one |
| A first picture that shows what the final one will | the cheapest that agrees with the tool's own exact picture, by the measures above, with the brightness within a quarter |
| A clean picture | what it takes to come within 35 dB of the tool's own exact picture |
| A spotless picture | the same with 40 dB, about half the error |

- The exact picture of a tool is its own, without a noise filter, made twice with
  different random numbers. It gets 256 paths a pixel, or as many more as it
  takes until the two are 34 dB apart or closer: up to 4,096 in the hall. The
  error of a picture is the mean product of its differences from the two, so that
  the noise which is left in them does not count.
- To reach an aim a tool goes from one path a pixel, ours from a quarter, to 2, 4,
  8 and so on. The cost at the aim is read between the two steps around it. A tool
  that needs more than 200 processor seconds for one picture does not get there.
- Time is processor time, the system's included. Whatever a row is read from runs
  five times, both sides in turns, and the least counts. What is done in less than
  half a second is done again and again for that long each time, and the mean counts.
- Memory is the most that a program held at once, in any of the runs.

## Mistakes in a scene

`faults` plants mistakes: a thing sunk half into the floor, one that hangs a hand
above it, one cut off by the edge of the picture, one wholly hidden behind
another, two in the same place, a picture that is much too dark or much too
bright, and one that is out of focus. There are four scenes of each kind, and
twelve without a mistake, all drawn by a seed.

Each side is asked as its own instructions tell an agent to ask: ours with `em
check` and a sketch (`em look --quick`), theirs with `sculta eval --strict --critique
--scene` and `jolteon eval` with its strict check. Sculta has two profiles for it,
and the better one counts. A mistake is found if a warning names the thing
concerned, or, for the last three kinds, speaks of brightness or sharpness. Any
warning on a scene without a mistake is a false alarm.

When we first ran this, our check missed one of the mistakes, and we mended it.
The scenes on the board were drawn afterwards with another seed. Some of those in
the hall then had a mistake that nobody had planted: the camera stood in a wall,
or a post was out of the picture. Now a scene is changed only as far as its own
picture allows, and both sides were asked again, with the same seed.

## Won and lost

- **Costs.** On every scene our cost is divided by theirs. A row is won if the
  mean of these ratios is at most .80, none is above 1.25 and at most one above
  1. It is lost if the mean is at least 1.25, or half of them are above that.
  Everything else is even. The verdict has to be the same for the best runs of one
  side against the worst of the other, both ways, or the row is unsteady.
- **Counts.** One side is ahead if the scenes on which the two differ speak for it
  so clearly that luck would do it in less than 5 % of all cases (two-sided sign
  test). Fewer than six such scenes decide nothing. More false alarms are a loss,
  however few.

The rules for winning and losing were fixed before anything was measured. Added
after a first run were Jolteon's `oidn3`, which makes it better, and the row for a
spotless picture. Added after the second, and written down before the third began,
were its half size inside, Sculta's own drawings with rows of their own, our sketch
and our plain picture, and that short runs are repeated. Until then our check was
asked together with a small picture of a quarter path, now with the sketch, as our
instructions to agents say today.

## What is not on the board

- **Only they do:** reading models and Blender files; joining bodies so that no
  wall is left inside; drawings with sizes; textures from pictures; graphics cards;
  the web; servers for agents (MCP). Bask has none of these.
- **Both do, and no row says who is better:** writing models. Both write
  the same 17 formats. Sculta itself can open 16 of our files and reads 15 with the
  right volume, all but `.vox`.
- **Only we do:** sound and music; motion blur; things that fall, pour, steam or
  drape; titles; a finished film with one command.
- **Not measured yet:** what an agent makes of the same brief with either; a
  camera that moves through a scene; how real the pictures look.

## Run it

It takes Linux on x86-64, Rust, ffmpeg, git, curl and bubblewrap, and an hour or
two.

```
evals/duel/fetch
evals/duel/run
```

What is on the board follows from the lines in [`results/`](results), one for
every picture that was made: `evals board evals/duel/results` prints it. The first
three full runs are in folders of their own there.
