# Evals

How good is Emulsion, and does it get better? Six evals answer that in numbers
that anybody can work out again. What they said so far is in
[`results.jsonl`](results.jsonl).

| Eval | Question | Run with |
|---|---|---|
| [Blind test](#1-blind-test) | Can a judge tell its pictures from photographs? | `evals mix`, `evals score` |
| [Cold start](#2-cold-start) | Can an agent make a film with it that has never seen it? | `evals brief` |
| [Error and speed](#3-error-and-speed) | How far are the pictures from the exact ones, and what do they cost? | `em bench` |
| [Length](#4-length) | How much does one have to write? | `evals tokens` |
| [Damaged films](#5-damaged-films) | Does it say what is wrong, however wrong it is? | `evals damaged` |
| [Beside others](duel/README.md) | What do Sculta and Jolteon do better, and what do we? | `evals/duel/run` |

The first one decides: the aim is that judges do no better than guessing. The
others tell what it costs to get there.

`em` and `evals` are both built by `cargo build --release`, into
`target/release`. `evals` by itself says what its commands take.

## 1. Blind test

Renders and photographs lie side by side under neutral names, and a judge says of
each how likely it is to be rendered. Any model that can see pictures may judge,
and so may people.

1. Take the renders from a finished film, not from `em look`, which spends more on
   a picture, 24 paths on every pixel, where a film begins at half a path:
   `ffmpeg -ss 12.5 -i film.mp4 -frames:v 1 render01.png`. Take them
   from as many different scenes as there are, and all that you took, not the best
   ones.
2. Find photographs of the same kind of subjects in the same kind of light, as
   they come out of a camera: no illustrations, nothing generated, no borders or
   lettering put on them. Renders and photographs should have at least 1280x720
   pixels, and sRGB colours. The photographs of our own tests are not ours to
   publish, so they are not in here.
3. Mix them. The key says which is which and goes to a place that the judge has
   no access to; `evals` refuses to put it beside the pictures.

   ```
   evals mix --photos photos --key secret/key1.json --out set1 --seed 1 render*.png
   ```

   There are as many photographs as renders unless `--photos-count` says
   otherwise. All pictures are scaled and cropped to 1280x720 and encoded by the
   same encoder. Their files have the same header and the same length, and they
   have no metadata.
4. Give a judge the pictures and [`judge.md`](judge.md), say whether to `glance`
   or to `inspect`, and nothing else. It must not know this project or what the
   test is good for: take a fresh session for every judge. Save the answer.
5. Count.

   ```
   evals score secret/key1.json verdict1.json verdict2.json
   ```

   Judges who saw another set go into the same count with the key of that set:
   `evals score key1.json a.json b.json key2.json c.json d.json`.

What it prints, for every judge and for all together:

- **photographs taken for renders** and **renders found**.
- **right**: the share of right answers. One half is guessing. Behind it stands
  the range in which the true share lies with 95 % certainty (Wilson's interval).
- **told apart**: take any render and any photograph; how often did the render get
  the higher number? It is 1 if all renders come before all photographs, and .5 if
  the numbers mean nothing. It also counts what a judge suspected but did not
  dare to say.
- **better than guessing**, yes or no: whether so many right answers would come
  about by guessing in less than 5 % of all tests. A judge who always gives the
  same answer is guessing too, even if there is more of one kind.
- Then all pictures, the most suspicious first, with the reasons. This is the
  list to work on.

"No better than guessing" means little if there are few answers. Out of 30
answers 20 have to be right to count as more than guessing, out of 120 it is 70.
A judge who is right in 6 cases of 10 goes unnoticed in two of three tests with
30 answers, in one of three with 120, and in one of seven with 200. So aim at
200 or more, and always tell the number. And answers from several judges about
the same pictures are not independent of each other, nor are two frames of one
scene: a new set of pictures says more than another judge.

The tests of 26 and 27 December 2026 were mixed by an earlier script. It left the
photographs a header that the renders did not have, and their files were longer
on the whole. The judges gave reasons that can be seen in the pictures, but that
the files helped cannot be ruled out. That is why all files are alike now. And
their sessions held a note that says what this project aims at, though not which
picture was which: the same goes for the pairs below. From now on they start
without it. The second test also counted an answer of exactly 50 as half right; `evals score`
counts it as one for a photograph.

### In pairs

Since 27 December 2026 we ask a harder question: here are two pictures of the same
kind of thing, which one was rendered? Among the pairs are some with two
photographs. A judge first sees both pictures whole, then four parts of each at
three times the size, and says each time how sure it is, from 50 to 100. What
counts is how often the render is named: half of the pairs is guessing. In
[`results.jsonl`](results.jsonl) these rounds are called `pairs`. There is no
command for them yet.

What the first two rounds taught us about the test itself:

- **Like with like.** Of two photographs, one of bare water and one with a boat or
  a shore, judges took the bare one for the render 24 times out of 24. Renders of
  bare water fare the same: 17 of 17 were named beside photographs that show more
  than the subject, 8 of 13 beside plain ones. So a render meets photographs of
  its own class, and classes are counted apart. For these two rounds the
  photographs were sorted afterwards, by a reviewer who knew the answers; from now
  on by somebody who has not seen the renders.
- **Many pairs.** 3 of 6 fits any share between 15 and 85 per cent. More judges on
  the same pair add little: they agreed in 17 of 17 cases.
- **One change at a time.** A new version meets the same photographs as the old
  one, in the same round. In the second round three pictures had one of their six
  photographs changed, and several things about each picture were new.

When may we say that judges cannot tell? For one class at a time. The first is
strings of lamps at night, wholly out of focus: nothing in the picture is in
focus, and nothing but lights can be recognised. Streets and towns are left out
since 28 December: there judges knew the renders by the houses. In this order:

1. A small program writes scenes of the class, each from a number. It and the
   renderer are settled before anything is dealt: the key of a round names the
   commit, the checksums of both and which attempt at the class it is. After any
   change to either all numbers are new.
2. **Set like a photograph.** Every scene follows one of 39 photographs that we have
   studied: how many lamps there are, how large, soft and bright their discs, of what
   colours, and what lies behind. Every number is shaken, the colours often come from
   another photograph, and the lamps hang anew. The program then measures a small
   picture of the scene as it has measured the photographs, in 21 ways, and hangs more
   lamps or fewer and lights them more or less until six of the numbers come near those
   of its photograph, as somebody does who takes a picture again: at most five times.
   If they stay far off, or more than two of the 21 lie beyond what 23 in 25 of the
   photographs show, it draws the scene anew from the same number, at most three times,
   and keeps the best. Nobody looks or chooses, and we say how often that was.
3. **The photographs** come from Flickr, by way of the lists of Open Images, Openverse and
   YFCC100M. A small program throws out what is bright or shows fine detail. Of the
   rest, sorters who know neither the renders nor the project say twice, the second time
   by a written rule, what belongs to the class. Of one scene there is one photograph,
   of one author at most two. A checksum of its number put every one into one of two
   piles before anybody had looked at it: a quarter to study, the others sealed until
   they are dealt, in an order that a checksum gives as well. Beyond that first sieve no
   photograph of the gate or the test has been measured, and nobody who works on the
   program has seen one.
4. **The pairs.** One judge sees one pair, once, at a glance and then from close by. What
   counts is the answer after the closer look; the first one is told as well. One pair
   in five is of two photographs. Both pictures are 1024x576, for that is the size in
   which the web hands out these photographs. A render is a frame of a film by
   `em render --size 1920 --spp 4`, and goes the way that the photographs went: made
   smaller, sharpened a little and compressed as Flickr does it, which we have measured.
   Beside a photograph that has fewer pixels it gets no more than that has.
5. **The gate.** 24 scenes from new numbers, none left out, beside 24 photographs that
   no version has met. If 18 or more of the renders are named, back to work.
6. **The test.** The same with 96 renders and 96 photographs. If 42 to 54 of the renders
   are named, the share that would be named in the long run lies between 35 and 65 per
   cent, with a certainty of 90 per cent. A class gets two such tests at most. One whose
   renders are named 65 times in 100 would pass one attempt in 21 and one of two in 11,
   one with 7 in 10 almost never; but one with 6 in 10 passes every fourth, so with a
   third the certainty would be gone.
7. Every attempt is published, the failed ones too. A pass means that a judge who is
   shown one pair cannot tell, and nothing more: those who saw a dozen of our pictures at
   once have named nearly all of them so far.

Since 31 December, written down before the first gate is dealt:

- **The judge** is `claude-opus-5-6` at effort `max`, a fresh agent for every pair, always
  started in the same way with the same words. The key names all of it, and a round in
  which one judge ran otherwise does not count. The tenth rehearsal was first asked at
  effort `xhigh`, where a judge took 15 seconds instead of four minutes or more, and 19 of
  39 renders were named. So the same pairs were judged again by this rule, together with
  those of the eighth: 20 of 39, and 32 of 39 as the first time. That count stands.
- **The gate opens the test** (the first gate; later ones have the rule further down) if 7 to
  17 of the 24 renders are named. 18 or more is back to
  work, and so is 6 or fewer: then judges take ours for the real ones, and that tells them
  apart too. Who guesses is within these bounds in 98 gates of 100; a class whose renders
  are named 6 times in 10 is so in 90, and one with 7 in 10 in 61. The gate only
  spares the test the hopeless ones.
- **Pairs known to be worse.** In gate and test 18 more judges get pairs of the eighth
  rehearsal, drawn by the seed. They are counted first. If fewer than 13 are named, the
  judges could not see that day: the round does not count, and the other answers are
  not counted at all. Guessing brings 13 or more in 5 rounds of 100, judges like those of
  the eighth rehearsal in 91. The pairs of two photographs are of those we have studied.
- **A border is cut off** the renders since the tenth rehearsal, 16 pixels left and right
  and 9 above and below, before they go the way of the photographs: our noise filter
  leaves a blotchy strip along the edge of dark frames. Photographs are not cut.
- **Which photographs the scenes follow.** The sealed ones are all of the newer
  collections, so from scene 301 on each of the 21 studied photographs of these is dealt
  twice as often as each of the 18 older ones. The rehearsals dealt all 39 once.
- **What the small program throws out**, measured on a copy 360 pixels wide: a median tone
  of 175 or more, fewer than 5 flat bright spots, or more than .07 of fine detail (what is
  lost when the picture is halved and brought back, over its contrast). One collection had
  narrower bounds: a median tone of at most 120, at least 12 spots, at most .065. Those
  were set on photographs of lamps that we knew and keep 28 of 31 of them, so the test
  leans to the kind of picture that our scenes follow.

**The first gate**, 31 December: 16 of 24 renders named, at a glance and after the closer look.
Of the 18 pairs known to be worse 14 were named, so the round counts. By the rule the test
is open. We had meant to hold it at once with the same version, and have changed that after
seeing the number: if 16 of 24 is the true share, the test would pass twice in a hundred
times, and a class has only two. So the version is mended first, and the next one has to go
through a gate of its own, with photographs that nobody has seen. That makes no later pass
easier to get by luck, because a test has pictures and photographs of its own. 126 sealed
photographs are left.

A review of that round found that the bounds were to blame: a class named 17 times in 24
opens a test that it passes once in 600. It also found what decides: beside photographs whose
discs have fine bright lines along their rims ours was named 29 times in 35, beside plain ones
7 times in 28 (this gate and the tenth rehearsal together). Our scenes are more alike than
photographs are.

**From the second gate on**, written on 31 December before a scene for it exists:

- **The gate is the first quarter of the test.** If 9 to 15 of its 24 renders are named, the
  other 72 pairs are dealt at once, with the same version and the same judge, and the class
  passes if 42 to 54 of all 96 are named. One whose renders are named 65 times in 100 passes
  4 times in 100, one with 6 in 10 22 times, one at a true half 72 times.
- Fewer than 9 or more than 15 is back to work, and **nothing is changed after the number**.
- Rich and plain photographs are counted apart and both counts are told. They decide nothing.
  Rich is one with more than 23 fine bright marks, by a measure settled before.
- The judges' own records are read by the program that counts. If one judge was another model
  or had another effort, the round does not count. For the first gate that was checked
  afterwards: all 48 were right.
- One whole attempt takes 96 photographs and leaves 30. Another one needs new sealed ones.

Points 1 to 7 are the rules since 30 December. Up to the seventh round both pictures were shown at
1280x720, a scene was only drawn again when one of 14 numbers lay beyond the photographs, and
up to the sixth a judge saw a dozen pairs.

The pairs of two photographs tell what judges say where nothing was rendered, but not
what a guess looks like: in the sixth rehearsal a judge was at a glance no surer of our
pictures than of those pairs, and named every one of them. Two judges of the same twelve
pairs can also be eleven points apart. So the names count, and how sure the judges are
only tells large steps from none. Before the gate we rehearse with photographs that we
have studied; such rounds are called `rehearsal` in the results and prove nothing. There a
render never stands beside a photograph that its scene has numbers or colours from, and
since 30 December we write down before the round what we shall do after which result.

Judges are asked which of the two was rendered and how sure they are, and are told
nothing about what photographs or renders look like. In the rounds of 27 December
they were still told that noise, blur and the defects of a lens prove nothing
either way, which spared us in pictures that are made of blur.

## 2. Cold start

A new agent gets a brief and has to make the film. It shows whether the language
can be learned from what the project says about itself, and how much of an
agent's time and patience that takes.

There are eight [briefs](briefs), from easy to hard: a still life, something that
falls, something that is poured, a landscape, a night, a small story in four
shots, a move of the camera, and lettering.

1. Take an agent that has never worked with Emulsion: a fresh session without
   memory, on a machine without a copy of this repository.
2. Give it the text at the top of the project's [README](../README.md), from "Make
   a short, realistic film with Emulsion" on, with the brief in place of "say
   here what you want to see". Nothing else, and no help on the way.
3. When it says that it is done, note:
   - **minutes** from the first word to the finished film, building included,
   - **looks**: how often it made a picture (`em look`, `em render`),
   - **tokens** that the session used,
   - what the program finds:

     ```
     evals brief evals/briefs/2-falling-apple.md film.em
     ```

`evals brief` prints every requirement of the brief with yes or no, and what it
found instead. It does not render anything. It asks the language itself what is
in the picture, as `em check` does: at the start of a shot, halfway and at its
end, while something is poured, and just before something lands. What it cannot
tell is whether the film is beautiful, or looks real. That is what the blind test
is for.

The requirements are the list at the end of a brief, and the agent sees them too.
Write your own briefs in the same way:

```
- 2 shots
- 4.5 to 5.5 seconds
- shot 1 shows 3 apples, sharp, whole, 20 to 60 % high
- a shot shows apple falling, at most 50 % hidden
- shot 2 ends with at least 4 apples
- at least 3 shots show cup or mug
- a shot shows tea poured into cup
- every shot is outdoors
- shot 1 is at night
- shot 1 goes round chess by at least 90 degrees
- shot 1 comes closer to chess by at least 20 %
- shot 1 says "THE LAST FERRY"
```

A line begins with `shot 2`, `a shot`, `every shot` or a number of shots. `shows`
is at any of the moments, `starts with` and `ends with` are at the first and the
last. Behind a comma stand `sharp`, `whole` (not cut off by the edges of the
picture), how `high` it is in percent of the picture, and how much of it is
`hidden` behind other things. `falling`, `moving` and `poured` come before the
comma. Numbers are `3`, `2 to 4`, `at least 2` or `at most 4`. A thing is known
by the word that the film uses for it, or by the name that the film gives it.
How far a camera goes round is taken from the start, the middle and the end of the
shot: up to half a turn that is right, beyond it may come out too small.

## 3. Error and speed

`em bench` renders the scenes in [`bench/scenes`](../bench/scenes), compares them
with exact pictures of the same scenes and says what they cost. The scenes bring
their own materials, so that work on the library does not move the numbers. They
are small, 384x216, and two frames of each are looked at, to see what flickers.

```
em bench                     # all scenes, 16 paths per pixel
em bench --only glass,wax    # some of them (--spp 4: with fewer paths)
em bench --zoom 5            # the middle, with details as large as in a film
em bench --alone             # every frame filtered without its neighbours: faster
em bench --refs              # work out the exact pictures anew
em bench -o DIR              # keep the pictures and their difference
```

An exact picture is one of very many paths per pixel. The first run works them
out and keeps them in `bench/refs`, which takes long.

| Column | What it is | Better |
|---|---|---|
| `trace cpu` | processor seconds per frame for tracing the light | lower |
| `post cpu` | processor seconds per frame for the noise filter | lower |
| `raw err` | relative error of the light before the filter | lower |
| `out err` | the same after it | lower |
| `psnr` | the finished picture against the exact one, pixel by pixel, in dB | higher |
| `seen` | the same with pixels blended as an eye does | higher |
| `patch` | the same for broad patches: light that is wrong as a whole | higher |
| `flicker` | error of what changes from one frame to the next, by pixel, of 255 | lower |
| `stir` | the same as an eye sees it | lower |
| `sway` | the same for broad patches | lower |

Compare processor seconds on one and the same machine only, and run the old and
the new version in turns. What has been tried, and what it did to these numbers,
is in [`bench/ledger.jsonl`](../bench/ledger.jsonl), failures included.

This error says how well the program solves the task it has set itself, not
whether that looks real: a perfect picture of a poor model has no error. That is
what the blind test is for.

## 4. Length

Short films are quick to write for a language model, quick to change, and leave
less room for mistakes.

```
evals tokens --vocabulary cl100k_base.tiktoken scenes/*.em
```

counts the tokens of each film, comments and all, as the encoding cl100k_base
does. Its vocabulary is public, but not part of this repository:
<https://openaipublic.blob.core.windows.net/encodings/cl100k_base.tiktoken>.
Other models divide a text differently. The numbers are for comparing films, and
versions of the language, with one another.

## 5. Damaged films

A film with a mistake in it should end with a line that says where and what, not
with a program that broke off, runs on, or takes all the memory there is.

```
evals damaged 1000 scenes/*.em --seed 1 --out bad
```

takes one of the films a thousand times and puts one, three or twelve faults in it:
the end is cut off, a few words are lost, doubled or changed for those of another
film, a line is gone or stands elsewhere, two words change places, a sign becomes
another one, and numbers become `0`, `-1`, `1e30`, `4/0`, `.0001`, `99999999` and the
like. The same seed always makes the same films. `em check` gets each of them, and
`em look` those it is content with, since many a fault leaves a film that is right.
A check may take one thread, 60 seconds of a processor and 6000 MB, and a look five
times as long; `--seconds` and `--megabytes` say otherwise.

It counts how many were told what is wrong and how many were seen. Those that broke
off, ran on or filled the memory are named and stay in the folder, with what was said
until then. There should be none. One that the system ends because others have filled the
machine is tried again, three times in all. But processor seconds are longer on a machine
that has much else to do, where the largest landscapes among the examples take 45 to 110
of them as they are: try a film that ran on once more by itself.

## Results

[`results.jsonl`](results.jsonl) has one line for every run, the oldest first,
with at least a `date`, the `commit` of the version that was measured, the `eval`
(`blind`, `pairs`, `rehearsal`, `cold start`, `bench`, `tokens`, `damaged` or `duel`), and its
numbers. Add a line for every run, whatever comes out.

In the rounds of pairs `sure` is what the judges gave our render on average: how sure they
were where they named it, and 100 less that where they named the photograph. `sure between
photographs` is how sure they were of the picture they named in a pair of two photographs.
The two are not the same measure. Counted alike, the judges of the eighth round were 62
sure after the closer look with one of ours in the pair, and 62 with two photographs.
