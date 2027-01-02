# Bask: how it is put together

A film is a text file. `em` compiles it to one `Scene` per frame, path-traces
the scene on the CPU, filters the noise, develops the picture and pipes it to
ffmpeg, which only encodes. No models, textures, HDRIs, libraries or GPU:
everything is computed from source.

Three numbers decide every change: **processor seconds per frame** at equal
error, **how photographic** the result looks, and **tokens** an author spends.

## Crates, in dependency order

| crate | job | knows nothing about |
|---|---|---|
| `em-base` | vectors, 8-wide SIMD, hashing, sampling, colour, threads, packed PNG | everything else |
| `em-field` | expressions over a point -> optimised 8-wide programs, noise, exact gradients, what a program stays between in a box; fields given on a net | geometry, light |
| `em-geo` | mesh generators, implicit surfaces, displacement, ray tracing | materials, light |
| `em-body` | meshes -> closed solids that face outwards, and their true faces, flat, round and smooth, with the lines between them; what of them is there more than once; what of a thing cannot be made | materials, scenes, formats of files |
| `em-sim` | things that move by physics, baked in fixed ticks: distance to meshes, rigid bodies, poured liquid (thread, coil, film, drips, what soaks in, skin), liquid in vessels (waves, swirl, bubbles, fizz) and bodies in it (buoyancy, splashes), steam and smoke (air on a net, motes, the fog they make), cloth | materials, light, the language |
| `em-solid` | closed bodies joined, cut, or what they share, exactly: on a net of whole numbers, where nothing is rounded; meshes in and out | materials, scenes, the language |
| `em-type` | lettering: two faces drawn with a pen from one skeleton, optical spacing, clean outlines | everything else |
| `em-scene` | plain data handed from language to renderer: items, materials, lights, camera, look, titles | how it is made or used |
| `em-files` | what stands in a scene -> model files for other programs, and drawings of a cut through it: a tree of names, one file for each format | the language, pictures |
| `em-shade` | surface scattering | scenes, geometry |
| `em-render` | `render(&Scene, &mut ShotCache, &Settings) -> Frame` | the language |
| `em-paint` | `Painter::new(&Scene, View, w, h)`: the shapes of a scene at a glance | light, the language |
| `em-post` | denoise, meter, develop, titles, metrics | the language |
| `em-sound` | cues -> stereo: voices by physical model, score, rooms, loudness | pictures |
| `em-lang` | source -> `Film` -> `Stage` -> `Scene`; standard library in `std/*.em` | the renderer |
| `em-cli` | the `em` command | |
| `em-web` | one picture of a film in a browser, as WebAssembly | files, threads, clocks |
| `em-evals` | the `evals` command, no part of the product: blind tests, briefs, lengths of films, damaged films ([`evals`](../evals/README.md)) | the renderer |

`em-lang` and `em-render` meet only in `em-scene`. Keep it that way.

## Conventions

- Centimetres, seconds, y up, right-handed. The camera looks from +z: left is
  -x, front is +z. Radians in Rust, degrees in the language.
- Light is photometric linear Rec.709: the luma of a radiance is cd/m^2.
- Objects are modelled standing on y = 0, centred in x and z, front to +z.
- A frame is a pure function of its number. All randomness is hashed from
  stable identities (object, pixel, sample, dimension), never from thread
  order or time. The same frame rendered twice is bit-identical.
- Items keep their `id` from frame to frame; motion is the pair of transforms
  at shutter open and close. A mesh that changes shape also has
  `Mesh::motion`: how far each vertex travels while the shutter is open.
- No external crates, no `unsafe` outside `em-base::simd`, no global state but the
  number of threads and buffers that wait to be used again (`em_base::spare`):
  no result can depend on either.

## Language pipeline (`em-lang`)

`lexer` -> `parse` (syntax tree) -> `idiom` (many phrasings to one) -> `film` (definitions, shots) -> `build`
(statements to placed objects) with `args` (sorting words and values),
`skin` (which parts of a thing a remark about its material reaches),
`place` (relations to positions), `arrange` (rows, scatterings, heaps),
`cover` (copies set into a surface), `prims`, `forms` and `machines` (shapes), `curve`
(points by formula), `worked` (twisting and the like of a whole thing), `shape` (fields
compiled for shapes, bending, relief, sharing),
`lamps` (emitters, vapour, liquids), `material` (bodies to field programs) ->
`sims` (physics) -> `stage` (light, air), `look` (exposure, film stock),
`title` (lettering) and `view` (camera, moved by `motion`; what its statement
leaves open is judged by `compose`, and it steps aside where `outlines` of two
things run along each other) -> `Scene`.
A film pays only for what it uses of the library: `index` finds all definitions
in the files of `std` while the program is built, and `shelf` has one read when
its name is first looked up. What a film defines itself comes before that.
`scenery` builds the set around a shot once and divides it: what is near the
subject or sharp in the picture stays geometry, the rest becomes a `Backdrop`.
It is divided object by object; a `def` is one object, a `set` within a set is
not. The lights a film sets up (`stage`) stay real; hidden copies in the backdrop
light the rest of the place. Only what a set has in the way of its light (`shade`)
is built for every instant, unseen by the camera, so that light can move.
`survey` tells of a shot what the camera sees of each thing and what that is made
of, and what lights it, and `survey/footing` what hangs in the air or is sunk in
what it should stand on: how far each thing would have to be lifted to rest on
what is under it. What the library itself draws in the air is meant so. The picture
that is judged is a coarse grid of rays (`survey/grid`), sent eight at a time and only
where a question needs them; one does for all of a shot in which nothing moves. How much
of a thing is beyond the edge of the picture counts as a mistake only where the
camera looks at a point and most other things are whole. `events` tells what
happens in it, from what the simulations did (`sims/acts`) and from what is
elsewhere later. Both go by the
names of `listed`, which tells many copies of one thing as one. `proofread`
collects every mistake of a film. `lexicon` explains a word of the library from
its definition, the comment above that, which every word has, and the thing
itself as built. `em` turns all this into lines (`report`, `words`), of which only
those with `!` are mistakes: without any, `em check` ends with `ok`. Its commands
and options stand in one table (`commands`) that parsing, help and refusals read.

`vista` holds land, water and what is sown until the camera is known, and then
builds them for it: levels of detail by what its `Viewpoint` shows at a distance
(pixels, blur, haze), a few beds of plants repeated and turned. Definitions may
take `coarse` or `crowd` and draw themselves with less; everything else is made
coarser from without (`em-geo::coarser`), its smallest parts by lot over a whole
bed, so that far fields keep their colours.

Low plants lean in the wind as a whole, every stem at a pitch of its own. Some
meshes also bring `springs`: a tree's branches and leaves are each held by the
one they grow on and bend from there, a flower's petals by its heart.
`vista::stir` bends them once per frame, and only where one would see it: what
leans one by one, since its stem curves too, and all copies of a tree alike.

A line is answered for as a whole. `args` keeps every remark about a material with
its place on the line; what the surfaces of the finished thing say (`Worn`) is
compared with it, and a remark that is true of none of them is refused. What goes
wrong in a definition of the library is told of the author's line that used it.
`idle` finds the lines about camera and place that another line outdoes.

Whatever takes time or room without end has its most in `limits`, for one statement
or for a shot, and is refused before the work begins. Heaps and laid cloths come to
rest while a shot is laid out; where a row or the like looks like too many of them
they are counted first (`sims::busy`). `sizes` knows what a size can be. The author is
told where one stands that cannot be, while a definition of the library that comes to
one gives way: a cup of any size is a cup. Shapes are kept as long as there is room;
then those go that nothing shows any more.

`names` holds every object of a block; a word stands for the latest object it
was used for. Values are looked up from the inside out: the block's own, the
inputs of a field (`p`, `n`), the film's, the built-in ones. The film's values
reach the author's own definitions and materials but not the library's: `eval`
knows whose text it is running (`Voice`), and what a cached result has read is
part of its key.

Chance goes by what a line makes and how many of these its block has had before
(`Builder::block`), not by where it stands: other lines may come and go, and
the same line makes the same thing in every shot.

Something small that is not said to stand on anything goes on the table of the
film, if there is one, as if it were indented under it (`Builder::table_under`).
All that needs a support asks there: `placed` for single things, `arrangement`
for what is scattered or piled up, `asked` for what is set going.

The whole shot is re-evaluated for every instant. What does not read the
clock is cached: statements per shot, definition calls by arguments, shapes
and materials by content. Finished opaque objects are fused into one mesh, and
equal ones have it between them.

Relief (`em-geo::relief`) refines a mesh only where the function has detail and
keeps creases, so a displaced body stays one closed mesh with exact normals.
Bodies given by formulas (`em-geo::nets`) are put together from surfaces without
edges: `em-field` takes a formula apart at every max, min, abs and step, and says
between what each part of it stays in a box, eight boxes at a time. So space is
only cut into small boxes where a surface bends, a wall is found however thin,
edges are sharp and a flat face is one piece. Every face knows which function
made it, which is how a cut shows a second material. Where two functions meet in an
arc (`em-field::edge`), that is one surface more, which counts only between the
lines at which it touches the two.
What is round has as many sides as a close-up needs, and never more than any lens
shows (`profile::pieces`).
A body becomes hollow (`em-geo::hollow`) by its own surface, moved in by the wall. Only
where that is too tight for it, `nets` puts one around what lies deeper than the wall.

Natural phrasings are accepted in `idiom.rs`, one table line each, never by
special cases further down. Errors are one line and name the author's own line
and column. What a word was meant to be that nothing goes by is worked out in
`meant.rs` and nowhere else: whoever comes upon one asks there, `em` too. It offers
a word only where the hand may have slipped. A word that is right and stands in the
wrong place is told where it goes (`whereabouts.rs`, from the lists that the
statements themselves read), and for one that there is not `instead.rs` has what
comes nearest in meaning. That table is written by hand, from films that failed.

Whoever shows errors passes them through `mend`, which adds to each the line as it
should stand there. `foreign/` turns a line step by step into what it may mean here,
each step for one way of writing: brackets and keys of other languages, units, colours
of style sheets, plain English, the order of words. Every line that comes out is then
tried in the film, together with the lines it needs and no others, since a whole film
takes seconds. Only if a single one compiles, and has all numbers and texts of the old
one in it, is it offered, and as the line to write only where the hand slipped in the old
one; what was said in another way, or has several meanings, is told as what it may be. Of
free English that the steps were not made for, four readings in ten are wrong. A wrong line
is worse than none, so a step leaves alone what it does not know. Words alone are not
enough: elsewhere a ball is where its middle is, the height may come last and lengths be
in metres (`space`, `dwarfed`). Where no line comes out `advice` says what the line as a
whole was about, if the first wrong word in it does not lead there. A new way of writing
is a row in a table or a step of its own, and both kinds of lines belong in
`tests/mending.rs`: those that are put right and those that must not be.

Nothing that is accepted may be without effect: a word or value that would be ignored is
an error. The card (`LANGUAGE.md`, printed by `em card`) is all an author reads: its
first page for any film, the page of a topic when it is needed. `tests/card.rs` runs
what it says.

Statements about physics only leave an `Order` in their group. `Physics` plays
all orders of a shot out against everything else in it, once, from scene time
0, and every instant looks up its state. Bakes are cached by what went in: a shape
by its `key`, since another one can lie at its address in the next shot.
Cloth, smoke and steam have too much of it to keep all: they keep the last few
ticks, and eight moments of their way to go on from when somebody asks for an
earlier one.
What changes its shape gets a new mesh for every picture, with the way each
vertex travels while the shutter is open.

Anything that can be written in the language belongs in `std/*.em`, not in
Rust. Rust gets a new primitive only when the language cannot express it.

## Renderer (`em-render`)

Wavefront path tracer: 32x32 tiles, all paths of a tile advance together,
one stage at a time (trace, shade per material, sample lights, shadow rays),
so every stage is 8-wide. All tiles add to one set of buffers (`path/record`),
each to a stretch of its own, and these become the picture where they lie. Next-event
estimation with multiple importance sampling. A `Backdrop` is path-traced once per shot into a panorama with the
distance of every texel (`scenery`, `env`), so that it shifts with the viewer,
as finely as a small share of the shot's paths (`ShotCache::paths`) allows;
its windows stay area lights, sampled by what is seen through them
(`openings`), and its geometry still blocks the sun. Between walls, `sunshine`
is one look at what the picture shows from the sun: where it surely cannot
reach, no samples ask for it.
Clear bodies nest by `rank`. `Frame` carries the light in parts (`Air`, `Body`,
`Gloss`, `Shine`) that are smooth in different ways, and averaged guides
(reflectances, normal, depth) of the first surface that shows itself through
glass and mirrors, for `em-post`. At a clear surface a path from the lens does not choose: it goes
the way that more of the light takes, and a companion (`Paths::split`) goes the
other. Both make one sample, so what is seen in a glass and what is seen through
it are there in every pixel.

The filter has to make do with one path per pixel or less, of which nobody can
say how far off it is. So it always asks the pixels around: a sample is a spark
if it is far brighter than the sixth brightest of some 75 samples near it
(`outlier`), and light may be as far off as that of the pixels around is from
what their reflectance explains (`chance`). Highlights and shades a few pixels
wide would pass for noise that way, however many paths there are. So it is also
asked how far the samples of single pixels go apart, and the lower answer counts.
Only a pixel that stands out alone is not taken at the word of its few samples:
they may all have met the same small lamp, or all have gone into the water that
mirrors a bright sky. `regain` gives every surface back what it lost with its sparks,
which in a picture of few paths are the indirect light itself.

What an eye sees of noise goes by the paths there are to a piece of the
picture, not by how many pixels it is cut into. With less than one path per
pixel, squares of four share them (`Settings::side`). Every pixel is still
looked at twice, so that edges and textures are those of the whole picture. The
light of a path stays at the pixel that it went through; the others have no
sample, and nobody makes one up for them. So the frames of the window are laid
over each other first: they take turns, and what one has not seen another has.
Every step after that counts light by its samples. To share it out among the
four, or to clean a picture of half the size and enlarge it, costs the finest
shadows for good.

One window of the filter cannot tell blotches wider than itself from light. The
fit is therefore repeated on the picture at half and at a quarter of its size,
and each smaller answer corrects the next larger one, but by no more than the
noise explains: what is off by more is an edge that the small picture misses.
Out of focus the finer answer has less to say, the wider the blur: nothing there
can be finer than its disc, and what still is, is noise (`denoise/focus`). That holds
for what light is divided by as well: where all around is blurred over six pixels or
more, colours and gloss are first averaged over a good part of the smallest disc there.
And it holds for how much brighter a pixel is whose samples happened on more of the wall
behind a tree than others: that line is drawn through all samples within half a disc, since
in a small window none may have got past the leaves.

Frames are compared patch by patch, but at half a path per pixel a patch is too
noisy to show that half of its light has gone. A shadow that passes would be
washed out by the frames before and after. So whole regions are compared as well
(`denoise/regions`): hundreds of samples can tell. What is far out of focus is
given more leave, as its places are wrong together. Pixels on the outline of a
thing go with it and not with what moves behind (`denoise/motion`).

`lights` answers three questions: where to look for light, how likely that
was, and what comes from there. Lamps, sun, sky and windows are leaves of one
tree that weighs eight children at a time, so two lamps and two hundred cost
about the same. So is what glows without being a lamp, such as a lampshade or a
screen: it is cut into patches that face one way each (`luminous`). Lights are
weighed by what the surface would send on of them (`Facing`): its body of all,
its gloss of those that it mirrors. Light from outside belongs to the window it
comes in by, or else to the sky: every direction has one way of being asked for.
No author says where the windows are. `gaps` looks around from a few places in
front of the lens, takes what shows the sky and has walls around it for a gap,
and fits a rectangle into the wall there; in the open and under trees it finds
none. A surface looks at four points on lights and sends a shadow ray to one of
them, chosen by the light it is likely to add (between walls, the sky is not:
`openness`), or to two if it is the first that the path meets. Paths with little
light left to carry are thinned out.

What a light would send with nothing in the way says little about a room: in
the shade of a window nine of ten shadow rays went to the sun or to openings
round the corner, in vain, and the light that the tenth found was ten times too
bright. So before a picture scouts find out where lights will be asked for, some
lines of sight are tried from there to each of the eight branches of the tree,
and paths go by the share of its light that got through (`outlook`). Places are
a tenth of the picture wide; finer ones gain nothing. This only guides: what
paths find is weighed by how likely they were to ask, so a path keeps what it
went by (`Facing::sees`) until it knows whether its next ray meets a light.

A quarter of the paths, but at least one, goes to every pixel; `plan` spreads
the rest by how much these disagreed and how much work they were, so
`Settings::spp` is an average, of squares if these share their paths. Pixels are
judged by squares of four, and by the squares around their own, not by what they
have found themselves: otherwise a rare glint would be watered down where it was
met and given up where it was missed. There are two kinds of samples: paths,
which bring light, and glances (`Errand::Glance`), which end at the first rough
surface and tell what is there. Where leaves are finer than a pixel or things
out of focus, this is most of what paths disagree about, and a glance settles it
for a tenth to a half of the work: light goes along with the reflectance that
the few paths have met (`Guides::met`), and is moved to the one that all samples
have seen (`denoise/chance`). Work is counted in nanoseconds, but from what a
path did (`path::work`, fitted to 19 scenes), never by a clock: the same film
has to be the same picture. Pixels that may show the sun get enough samples for
some dozens to meet it (`bokeh/sun`), because how much of it leaves let through
decides about the glare over half of the picture; far out of focus it is drawn
like any lamp. How many a shot gets is found by trial (`effort` in `em-cli`):
one of its frames is taken twice with the fewest paths that a picture gets, half
a million or half a one per pixel, and cleaned with the help of every other
frame around it, once the even and once the odd ones. What is not the same in
both would crawl from frame to frame. If so few paths turn out to be enough, those
frames are the film's own. Narrow lobes that a path meets after a wide one
are blurred a little, less the more samples there are, and at no loss of light:
lamps seen by way of glossy things are then found by asking them instead of by
accident. `Settings::exact` leaves both out, for references; `ShotCache::exact`
does the same for the pictures of scenery behind them.

Light can be shown on its way (`flight 1ns`): a second of the film is then some
nanoseconds, and `late` traces one picture for all of it. Every place that adds
light to a path (`path/`) hands on how far it has come, from the lamp to the lens,
in centimetres of air: what light goes through counts by `Material::slows`, its
group index, for one colour that stands for all. Beams of caustics carry their
ways too, and a cell of them keeps six that stand for the light of lamps in it, and
which share of it all is the sun's. Paths note
what they find only if somebody asks (`path/late::Log`), so other pictures stay as
they are to the bit. What was found is kept by pixel and by step, one for every
picture of the film, as three colours in four bytes; any moment is a sum over
steps, exact because so few bits are added in many. Where that would take more than
8 GB, light that has been thrown on shares a step among two pictures, or four. Sky and
sun have always been
there. Stores that know light but not its age (`glow`, `bounced`, `outlook`) are out
of use, as with `Settings::exact`. Roulette goes on as ever if lamps go on, but
spares what comes late if they go out: after that there is no other light. What
comes straight from a lamp or from something that glows, through glass and by mirrors
too, is kept as a list of its own (`path/late::Edge`), since its edge is what the film
is about; what a path comes upon only later, thrown back by the glass around a lamp, is
not, for few do, and it would be white dots. Lamps far out of focus are drawn as ever, each in the steps in which its
light comes (`late::discs`). And here a path does not end at a lamp: one that is out is
a thing like others, of white glass (`opal`) unless its line names a material.

Sun and moon in ripples, metal and varnish are a few dots, far brighter than all
around them. Paths that come upon one by chance look like sparks, and the filter
took them out: water lost its glitter. But a surface that is known tells what it
sends on of the sun, so every sample works that out and asks only whether
something is in the way, glances too (`path/shine`, `Part::Shine`). A sample
stands for an area, across which relief turns the normal: `Bsdf::glint` spreads
the lobe by that, and by the size of the sun. Where most of the light is such
glitter, pixels are looked at up to eight times for every path (`plan::GLITTER`),
or the strokes of light on waves would fall apart into dots. The filter takes this
light as it is and lays it over other frames only where these show the same dots.

Haze between two surfaces is lit at a few points of the way (`path/air`). On
the way from the lens two things are looked after apart, each read at eight
places on every line of sight without a ray. `shafts` are pictures of the scene
as the sun sees it, near the lens and wider; their texels are anchored in the
world, so what is wrong with a sunbeam does not flicker. `airlight` knows how
much light sky and windows send into the haze, by place. Haze hangs in wisps that
the wind carries along (`media::Way`). They change how much light it scatters
here and there, but not how much of it gets through: over a long way that evens
out.

A path is scattered in haze once. What light does beyond that is told by formulas
(`Phase::wandered`, and `Phase::around_lamp` for one that stands in the haze
itself), fitted to light that was followed all the way through several hundred
layers: without it a fog is three times too dark. In a view of a
kilometre or less, haze is made of droplets, which bend half of the light round
their edge by a few degrees (`Phase::rounds`): the glow of a sun in mist. Only the
lens can see that. For all else such light has gone straight on (`Haze::blunt`),
or every surface would have to look for a sun of twenty degrees.

Under trees and in meadows most of the time goes into waiting for memory. So
whatever a ray puts aside for later is asked for at once (`simd::fetch`). Leaves
in the wind move, but hardly turn while the shutter is open: for them the way
back from the world is blended instead of inverted for every ray (`Placed`).
Rays from the lens go through the trees in eights and look at every box once
(`bvh/bundle`). They are held by the ranges of their starts and directions,
counted from where they come closest to each other, which is where the lens is
focused; rays that do not belong together must go singly. What leaves its place
while the shutter is open is in a tree of its own, whose boxes go along with it
(`bvh/moving`): boxes around all of the way of the 170 seeds of a falling
strawberry lie on top of each other, and a ray would have to look into them all.

The best of trees takes longer to make than a few thousand rays take to come back.
Whoever lays out a scene or tells of it asks a `PlainWorld` instead: triangles hang in
it eight by eight as they come in the mesh, sorted along a curve through space
(`bvh/order`), and find their corners there. It gives the very hit that a `World` finds
(`same`, or `far` for no more than the distance), and for eight rays at a time the same
thing and material (`hit_together`): where two things have a side in the very same place,
or a ray runs right along an edge, it counts which triangles a tree comes by, and in what
order. The box around a triangle mostly tells already that no tree can miss it
(`bvh/sure`). Where it does not, the ray goes through the full trees of the few things
close by, or through a `World` of all, and so does every ray if a film has divided by
nothing and something is nowhere, or once there were so many that a `World` would have been
ready by then. The tree of a `Shape` is made when the first ray asks for it, also that of a
shape that has moved, which takes it over from what it was before.

Light through glass and liquid and off mirrors is followed from the lamps
(`caustics`), because paths from the camera find it only by accident. A regular
lattice of beams goes from every lamp to every such body; a beam knows how its
neighbours run (ray differentials), so it knows the size of its patch where it
lands. A patch lights what lies between the place where its beam was last bent
and the surface it ends on, not what is behind either. Rough surfaces read the
sum of the patches from `cells`, a table of values over space at the size of a
pixel (or of a square, if pixels share their paths), each worked out when first
asked for; paths leave out what is held there
(`Caustics::owns`). Chance has no part in it: caustics are free of noise and
move as smoothly as the glass.

Water and glass bend blue light more than red, so that every bright line on
the floor of a pool has a blue edge and a yellow one. The blue light of a ray
is one more such neighbour of its red (`Hues`), made where the ray is bent. A
beam whose colours have parted lands as three patches, one for every channel of
a picture. The view parts them too: paths know how much farther on they see
blue light than red, and look the three up apart. Things seen through glass or
water do not get such edges, only patterns of light.

Lamps seen in drops, glass and mirrors are asked for by paths in place of
their neighbours (`path/cone`): first order tells how these part where the
surface bends. On ripples it tells far too much, as they bend to and fro. So
the eight paths of a packet compare their normals with what the bend of each
has them be, and trust it only as far as that holds (`Curve::trusted`).

More light that paths would find late or by accident is worked out before a
picture and left out by them. `glow` follows lamps into translucent bodies and
keeps what comes out far from where it went in. `spots` are places that lamps
light up, found by rays from the lamps; rough surfaces ask them like lamps,
weighed against meeting them by chance. Each place keeps its surface (`Skin`)
and answers with what that sends to the one who asks, but for narrow highlights,
which paths find better. `bounced` is light that has been around: a few rays
find out where scattered paths will end up, each of these places is lit once,
and a path that meets one knows what the body there gets. It goes on only for
the gloss. `blurred` does the same for what the lens shows out of focus, for all
of its light: a pixel sees a dozen such places, so they may be lit by few paths
each, all in all as many as the sharp parts of the picture get, and settle the
rest among themselves (`pooled`). What one of them alone has got is spread over
those around it, as far as nobody sees it, and in the end every region has as
much light as its paths have found: luck is rare, but it is light. Of a single
path it gets no more than would go unnoticed, or a dark wall would flash up in
one frame of ten. `clouds`
reads the density of smoke and steam from a net. None of them knows the seed, so
what is left of their errors stands still instead of flickering.

The sky is solved once for as long as it stays the same. `sky/air` follows sunlight through the air into
tables, at eight wavelengths, for a low sun loses its blue, its green and most of
its red one after the other (`matter`). Rays that rise equally steeply meet the same
air all around the horizon, so they are followed together (`ring`), and only the sun
stands differently for each. What is scattered for the first time it keeps apart and
turns to every ray by itself: close around the sun it changes faster than a table can
hold. All light scattered again comes from columns of the atmosphere, in which it goes
up and down, haze throwing it forward, until nothing changes any more (`column`). A
test holds all that against random walks of light through the same air. The tables are
those of an eye at two metres; where a ray from there meets the ground they go on along
it, because from a hill one sees further. What the air `before` things adds and takes
away is worked out for an elevation when somebody first sees something far away there.
`sky/canvas` paints what is slow to find out in tiles, each as fine as the lens asks for, when
somebody looks there: the stars, and the `clouds`, of which only edges and texture
are looked up at every corner of a tile. Those are layers of droplets: `heaps` and
the torn `sheet` say where these are, `light` how much of the light of sun and sky
gets to a place among them (half of it only bends round droplets, by a degree or
two: hence the bright lining next to the moon), `march` what an eye sees of all
that, and `ice` draws the streaks high above. The wind carries the picture along,
and what passes before the sun or the moon dims it.

`Matter` is what rays meet: geometry with its materials, of the scene or of
its scenery. `Matter::dim` answers shadow rays with a share of light: panes,
cut-outs and sheer cloth (`veils`) take some of it and turn nothing; anything
solid hides a light, a lamp too, but not its own (`Goal`). A studio light's gear
throws no shadow, so lamps and sky shine through it; but it hides lit places, as
a path that looks for one ends on the gear. `View` is what the
camera sees: rays from it pass what is off camera, and whoever wants to know
what matters to the picture asks it for points there.

`camera` aims rays through `lens`: a pupil cut by iris and barrel, spherical
aberration as usual for the focal length (`MAKES`: an ordinary 50 mm has soft discs in
front of the focus and pencilled ones behind it), field curvature. `Make` says how a
lens differs from the ordinary one; `lens 7` draws one of 99 from the spread found in
photographs of lamps, three of four as far open as they go: who wants large discs opens a
lens. Then its barrel cuts the discs at the sides of the picture, at f/8 as at f/2. Four lenses
in ten have a glass from a turned mould, whose grooves show as fine rings, whole or in pieces
(`ridges`), one in ten a glass from a polished mould with a few broad ones (`zones`). One in six
draws a line all around its discs (`zone` of a `Make`), one in four has a hair or a scratch on it
(`strokes`), and the blades of an iris are not quite alike (`iris`). Lamps that are small against their blur or a
pixel are not left to chance: `bokeh` works out through which patch of the pupil
each pixel sees them and draws their discs without noise; paths walk through
these lamps until they have met a surface. Raindrops, flakes, dust and fireflies are drawn the
same way, as is anything that throws no shadow and is small against its blur, a
pixel or the way it comes during the exposure. Such specks stand apart from the
tree, so no ray meets them but those inside of a drop, and a few paths aimed at
each find what it sends to the lens. All this is laid over the filtered picture
(`Frame::overlay`). A disc is drawn at sixteen instants, four in every row of the
picture, or at one per pixel of its way if that is more, and in all rows; inside a disc
that stands still one look does for all four. A window as large as its blur is no disc,
and paths find it too seldom for an even picture: it is drawn as up to 128 small lamps
next to each other (`bokeh/parts`), while the thing itself stays there, dark, and hides
what is behind it. What the lens leaves in a disc (`Marks`:
rings, polish, dust, strokes) is worked out once for all of it, and so is whether anything at all
can stand before the lamp (`World::between`: whatever meets the hull of all lines from
the pupil to it). That one side of a disc is brighter is the lamp's own (`uneven`), as no two on a
string look the same way; that nearly all are a little brighter in the middle is the
lens's (`Dome` in `lens/marks`). If something stands before it, 32 lines a pixel ask what, 160 more along edges, and again more where only
a sliver of it shows. Those go to points of the lamp that all pixels share, or a disc
behind twigs would be torn: each pixel would find another part of the same sliver.
An edge is sharp in a disc only if it is almost in focus. Where nothing stands in that
stretch of the lines, only every 4th to 16th pixel asks, and those between get what lies
between theirs. If all lines of such a stretch miss a lamp of which the next one sees
some, far more of them are asked again. Then every pixel takes the mean of those around it
that found as much (`bokeh/hidden`). In the end light bends around what is there, as it does at
the iris: the edge of a twig close to the lens has a soft shadow and a bright fringe beside it,
as wide as Fresnel's integrals say for that distance (`bokeh/bent`). Where a lamp comes close to the focus it is left to
the paths, and nobody should see where: its disc is as soft at the rim as two discs that
overlap, that of the lens and that of the lamp, and the errors of the lens average out
over a wide lamp.

Every small bright thing has one owner, and the others leave it out. What is seen
straight is drawn by `bokeh`. Sun and moon in a sharp surface are `shine`, lamps in
one that bends are asked for by `cone`. What lamps throw through glass and off
mirrors is `caustics`, through a translucent body `glow`, onto a rough one `spots`.
The rest is found by chance.

Such are lamps that show in drops, glass or mirrors out of focus: blurred to discs
as well, and any one point of the lens leads to them from one pixel of their disc
only. So a path that comes upon one (`path/spark`) notes how its place in the
picture moves with that point (`Shift`), and `sparks` looks for it again by way of
points all over the lens and shares the light among all that found it: on average
that changes nothing, and a disc is as even after 16 paths as after a thousand.
Finds that do not say where else they show, a lamp behind a smear or in mist,
settle with the pixels around that show the same surface (`strays`). Either helps
only where finds are rare, and by itself it cannot know. So the first round
measures (`Limits::settle`): where its paths agree about a disc, or many of them
come upon what a smear scatters, that light stays in the sums, and `plan` goes by
the noise that it has there. In `lens`, `rings` is how light bends around the edge of the
iris (Fresnel's integrals, blurred by the lamp's own image), `ridges` what a tool has left
in the mould of a glass (fine bright lines, all the way round or not), `zones` what is left of them
once the mould has been polished (broad rings around a dot, which one in five has in the
dark), `polish` how uneven a surface is, and `dust` and `strokes` what lies on it or was
scratched into it: rings if that is small, spots and lines if not. Glass that is uneven keeps no light back but
bends it, wide waves so little that it is still in place on the film; so the larger a disc,
the finer the grain that it shows. Coma and a glass that sits askew make a disc
brighter on one side; what a lens has left of spherical aberration makes it a dome or a
bowl.

What flies or tumbles so fast that its outline is smeared over four pixels or
more while the shutter is open is no part of the picture either (`rush`): a pixel
of a smear would show the thing or what lies behind it as luck will have it, and
no other frame shows the same. The camera looks through it, though it throws its
shadow and stands in mirrors as ever, and it is taken by itself
(`Frame::rush`), in the part of the picture that it sweeps over (`trail`), with up
to 16 looks and 8 paths per pixel, or as many as the picture has. A record on its
turntable stays in the picture, since its outline gets nowhere, and so does what
gets less than a sixth or so of its own size far: most of it is the same in the
frames around.

What such a thing looks like is known from the samples that have met it. How much
of a pixel it covers takes more, or its outline comes out as dots, and so pixels
that differ from their neighbours get 32 samples that only see whether it is there
(`path/touch`), eight at once.

`sketch` is a second way to a picture, for whoever wants to see at once what a scene
looks like (`em look --quick`, and its meter). No path is followed and no noise is
filtered. Light and colour are worked out at one place for every 4x4 pixels (`places`):
one look at the lamps (`lamps`), one at the windows (`windows`), one all around
(`around`, and `outside` for what windows show). The looks follow a pattern that repeats
every four places, so that neighbours on one surface have together looked everywhere,
and their mean (`smooth`) has no grain. Light that comes in a second time round is one
number for the whole picture. A pixel takes its light from the places around it that show
the same surface; where they do not speak for it, at outlines, patterns, edges of shadows,
in mirrors and glass, it is drawn by itself (`draw`, `edges`, `brush`), eight at a time,
as fine as places show it. Blur is a mean over its disc (`blur`); lamps out of focus and
the sun are drawn as ever (`bokeh`, `sun`). `small` is what the meter reads of all that,
without what is mirrored: a highlight taken for light on a body would make the picture
far too dark. What no sketch shows it says (`Lack`) before the work begins, and `em look`
traces that picture with a quarter of a path per pixel. A film is built more coarsely for
it (`Cache::coarse`), with nothing of a place turned into a panorama.

## Plain
 pictures (`em-paint`)

`em look --plain` asks for the shapes and not for the light, and has to be there at once: the scene of one instant goes
straight from its triangles to a packed file. Pieces of surfaces with three or four corners (`piece`; two triangles in turn
are one piece where they lie flat) wait for the band of eight rows in which they begin (`raster`), what is nearest first and
of every thing its near half before its far one, and are made ready only if something of them shows there. A row is told in
blocks of eight pixels: as long as one piece fills a block, its number and between which depths it lies are all that is
written down, eight blocks at a time. Only where edges run are four samples per pixel laid out, no two of them below one
another. `ink` turns that into a row of the picture: every thing has one colour, shaded by the way it faces, and a dark line
runs where one thing ends, where a surface bends and where a part of it lies behind another. What turns as far from one pixel
to the next as it did a pixel before is round, and has no line on it. The back of a surface is painted only if one can see
it: a mesh knows whether it is the whole surface of a body (`em-geo::whole`). Where lines lie so close that they would be one
dark spot, as in grass, they fade: how much ink there is on a block is counted, and blocks with too much of it are painted
again with thinner ink. Things and their materials go by numbers (`numbers`), all of which have to go into two bytes: where
there are more than that, as in a large wood, the copies of a thing share theirs.

The one colour of a thing is that of its material (`tones`), asked at eight places on the part of the surface that has it,
each of which stands for as much as lies around it. The lightest and the darkest of them do not count, or a birch would be as
dark as the marks on it. Through a liquid light goes there and back. How far that is follows from the volume of the body and
its surface, or, where it lies open on something, from a few rays down to that. Open water is as good as black by itself, and
gets a little blue.

What has no plain shape is given one. What one sees through lies in layers over what hides everything (`shown`). Two such things
in the same part of the picture have different ones, be it the water in a glass or a glass behind a pane; there are up to eight,
and each block lays what it has of them over one another, the farthest first. However clear a thing is a veil shows that it is
there, and a liquid that hides more than half is painted as if it were solid, in the colour of what gets through it. What is cut
out by its opacity hides as much as the mean of that, and cloth all of it. Flames, smoke and vapour get a body that ends where a
seventieth of their density is left (`clouds`): one net finds out where they are, and another one is as fine there as it is seen.
It is painted three steps of that net farther away than it is, so that nothing of what the net blurs comes through the wall of a
mug. Haze, and what the camera is not to see, are left out.

From a side (`sides`: front, right, back, left, top, bottom, or a corner) the lines of sight run side by side, and the picture is
fitted to what the film makes and to its flames, without its place and without floors and walls that reach far beyond the rest
(`Film::bare`), with a scale; smoke goes out of it. Pictures that stand below others are painted in the memory of those. From a
corner the ground has a soft shadow (`shadow`), as if the sky were equally bright all over: a net of the ground asks what is right
above it (`lowest`), and the higher that is the wider and paler is what it takes away. So one sees what stands and what hangs in
the air. `cut` takes away what lies on one side of a plane, and fills what bodies it goes through: the edges that it leaves are
closed by a sweep over their heights, where the winding is not zero. Where bodies lie in one another the one with the smaller
outline is seen, in one mesh and between things: their faces all lie in that plane, so the smaller ones are painted a little
nearer. Triangles get lines by taking different numbers in turn.
Names stand on what is large enough for them, beside the rest, and never over one another (`names`); they are the names that
`em check` tells. Letters are strokes laid over the finished rows (`marks`). A clear ground comes from painting twice, on black and
on white: what differs is what is clear.

Here every tree of a wood has corners of its own, and they all wait in memory until their rows are painted. A hundred thousand of
them would take 90 GB, so what is in the picture is counted first (`Painter::weight`), and refused if there is no room for it. To
lay things out only when the first of their rows comes would do without that.

Making shapes as fine as a film has them would take much longer than painting them. So `Film::shapes` lays a film out twice.
At first every surface is within 2 mm of its place: that tells where the camera goes and how near everything is. Then
whatever would show to be off its place is made again, each statement with a leeway of a quarter of a pixel where it comes
nearest (`em-lang::grain`). Round things get as many sides as hide their corners, outlines lose the points that nobody would
miss, relief and formulas get wider nets. The few rays that ask how things stand need no index: they go through boxes around
runs of triangles (`em-geo::few`), and only what is asked again and again gets a tree. Which lines of sight an outline lies
between is asked of its triangles (`em-geo::sight`). What falls, hangs or flows is let go as fine as in the film, or it would
come to lie elsewhere. Steam and smoke carry nothing along: for them `em-sim::plume` has a glance that tells how far they
rise and which way they drift, on a wider net, with longer ticks and fewer motes, and that begins only as long before the
moment as what rises can be seen. Land, sea and what is sown wait for the second time: which stone lies where depends on how
fine the stone is and on where the camera stands, so there both are what they are in the film. Water gets a net for larger
points and as many triangles for each of them as in a film. So does land, but only for how it is shaded: it stays as true to
its height as in a film, or leaves on it would lie under it.

## Finish (`em-post`)

`denoise` works on a `Plate` per frame and a window of four frames either side
(`cli/window.rs` traces ahead, cut at the ends of a shot; `still` does without):
fireflies down, `merge` along the motion of items and camera as far as light has
not changed on the way, light freed of the `chance` of which surfaces the samples
of a pixel have met and divided by reflectance, `fit` by local linear regression
on the guides. What rushes by is cleaned by itself (`denoise/rush`), as if it
covered all of every pixel, so that its light knows nothing of its outline, and
then laid over the rest as far as it is there. Along its way nothing in a smear is
finer than the way is long, so means over a part of the way take the place of
pixels, but for places where something else is in front. A frame
stays a function of its number: it gets the same window wherever a rendering
starts. Nine frames with more than forty numbers for every pixel wait in a window,
in 16 bits each (`denoise/kept`), which changes nothing that can be measured; a
picture by itself is not packed, and has nothing to be merged with.

Light on its way has a filter of its own (`denoise/sieve`). All pictures of such a
film are sums over the same paths, so its noise stands still, and the one with
all light in it knows best what belongs together: it tells the weights, once, and
every moment goes through the same ones. Light that few paths find is first brought down
to what the pixels around it have (as `outlier` does it for other pictures), and how
unsure a pixel is these tell too: one that found nothing seems to be sure of it, and
would stay a dark stain. A pixel on an outline keeps its own light, a part of both sides,
as far as it is sure of it, or outlines would be stairs. Light straight from a lamp does not go
through it moment by moment. Only the end of it does, when all has come, by as much as
its paths differ: with thirty lamps in a room every pixel has asked others. Which part
of that is there by now a pixel tells from its own paths, so edges do not move. And
nothing runs ahead of them: until light can have come to what a pixel shows, straight
from the nearest lamp that its paths asked, be there something in the way or not
(`Come::first`), it keeps the light that it had. The meter reads the picture with all
lamps on.

`expose` meters three small frames of a shot, once, or only one if nothing
moves; a look at such a shot meters its own picture. What counts is the light on
whatever is in focus, the brightness of the picture, the highlights; and where lamps out of
focus are what there is to see, their discs, which just reach white. Its colour is set to
neutral if it is that of sun or window, and only partly so for lamps, shade and
dusk, which are to look like what they are. `develop` then goes
the way of the light: `optics` (red and blue images of unequal size, dark
corners), `glare` (scatter in the lens, halation in the film base) with `star`
(spikes from the iris, stopped down only), `burnt` (grains fill up one by one,
so that the rim of a lamp is an edge like any other), `grain` in stops of exposure
(by moonlight that of a faster, fogged film), `print` (one measured curve for
negative and print, crosstalk, tints that burnt-out light has lost, and black and
white where a photograph has them). Light that comes in from beside the picture
is taken to go on as its edge is (`around`). With `look digital` there is a
`sensor` in place of film: photosites whose colours overlap, balanced before these
are told apart by what a maker has measured for daylight and for lamps, full at
1.6 times what is white, three stops above grey, so that a strong colour does not turn white
at once, with the noise of counted light, which every photosite has for itself, and some
that grows with the light itself, very little, as no two photosites are alike; it throws a faint ghost of every lamp across the middle; and `print` has a camera's
curve. A `black` of its look is light that lay on it everywhere, as haze and glare do (`veil`),
and is counted like all other light, so that ground has noise too. If the look
says `sharpen`, the finished picture is sharpened as cameras for snapshots do it (`crisp`), as fine
as pixels are. Unsaid it is not, nor do cinema cameras: it makes motion flicker. `title`
lays lettering over the developed picture with exact coverage; `page` finds the
calm part of a shot's metered pictures for what nobody has put anywhere. It comes from
`Stage::titles`, not with the scene, so that frames under a black card are
never rendered. Constants are checked against the statistics of 48 photographs: tone, grain, edge widths.

From the light to the bytes a picture is changed where it lies, line by line and in eights of
pixels (`develop/lines`), and a frame is read in the same way (`em-render::Lines`): fresh memory
for each step of a large picture takes as long as the step.

## Sound (`em-sound`)

All sound is synthesised here, on the standard library alone like the picture:
there are no recordings, samples or sound libraries. ffmpeg only packs the result
into the film's file, and `em hear` writes it as WAV without ffmpeg.

`sound` and `music` statements become `Cue`s that belong to groups like lights
do, so a definition carries its own noise and position. What the physics moves or
pours becomes cues by itself: every impact wakes the tones of both bodies, which
follow from their size, walls and material (`knock`), and every place has a quiet
air of its own. `Track` lays the cues
of all shots on one timeline (a bed shared by two shots runs over the cut),
`mix` renders every voice, places it in a room (`space`) and sets the loudness
(`master`). The voices are models of what makes a sound: drops, bubbles and
breakers in `nature`, vowels in `people`, contact and rebound in `foley`, strings
and bars in `instrument`. `score` writes the music by rule and lets its beats fall on
the cuts. The rain was tuned to field recordings with `examples/texture.rs`, the
surf to published measurements.

## Bodies (`em-body`)

A mesh for pictures becomes a `Body` in `mend`: corners at one place are one, `sides`
pairs the faces around an edge by the matter between them, every solid gets corners of
its own, and what is inside out is turned round.

Solids of one body that stand in each other, as the spokes of a wheel end within its
rim, are joined when they go into a file of triangles (`whole`, with `em-solid`), if it is
certain that they fill what they did; pictures and true faces have them as they are. `lines` go through a body side by
side and tell where each goes in and out, and along them `overlap` counts how much is
there more than once.

`making` tells what about a thing cannot be made or will break. The same lines go through
it along all three axes, .15 mm apart or closer, and leave `spans` of matter with a face
at both ends. A short one is a wall that may be too thin (`thick`), between two there may
be a gap that is too narrow (`gaps`), what begins over nothing may `hang`, and where two
solids have a span in common they hold together or else come `apart`. The lines only find
a place: how thick or wide it is there is measured between the two faces, so it does not
depend on where they go. Most of them would find nothing, so a `tree` of boxes around the
faces first tells which are `close` to each other, and only the `cells` of the grid are
laid in which a line may tell something. `holes` are `round` faces, and `corners` edges
from which a ray finds no way out for a cutter.

A `Solid` has the true faces of a body. A mesh does not say them, so they are found
again: `pieces` puts together the triangles in one plane, and `faces` looks among those
between which there is no edge for a `surface` that is round about an axis and goes
through a few that lie side by side. It stays if enough others are on it, to a
thousandth of a millimetre at least, or as near as single precision knows a place on
what is larger than a room. From there on what goes round about the same axis is looked
for, ring after ring, since most things that are round were turned, and all of them
together tell where that axis is.

What was swept, bent or draped is on nothing of that kind, but it lies in steps, and these
in rows and columns: `grid` puts them together. As much of a grid as is neither flat nor
round is one face, a `net`: its rows and columns are `smooth` lines through all places, and
of these it keeps only as many as it takes. Where nets meet each other, or something flat
or round, `ends` has them agree on the line between them, so that no gap is left. What is
on nothing at all stays flat, or is `loose` and lies as its edges want.

The borders between faces are walked along then, and each of them is a `line`: straight, a
circle, the side of a net, or a curve that is on both. In the plane `curve` does the same
for an outline: it finds in its corners the straight lines and the parts of circles that
they stand for.

## Bodies joined and cut (`em-solid`)

Where two bodies share a plane or an edge, rounding decides wrongly which side something
is on, and what comes out has cracks. So the corners are laid on a net of whole numbers
(`Net`), some millionths of a percent apart, and from there on nothing is rounded (`wide`,
`space`). A plane goes through three corners, a line lies in two planes and a point on a
line and a plane. Planes and lines are kept from cut to cut and never made of points that
came out of a cut, so numbers stay as short after a hundred cuts as after one. What
floating point can tell for sure it tells; only the rest is worked out in full.

`fresh` makes faces of triangles: those in one plane and of one kind are one. `weave`
finds where faces meet (`tree` tells which come near each other) and divides all borders
there, so that afterwards no two of them cross. `levels` counts for both sides of every
face how often each body covers that place: it goes from face to face around the edges,
and one `ray` for each part that hangs together tells where to begin. `settle` keeps the
faces that have matter on one side only, and `fill` makes triangles of them at the end.
Whatever does not agree is a `Fault` with its place, never a body with a gap.

A `Stock` is a mesh out of which bodies are taken: heights that differ only by rounding
are made one, and normals and coordinates go on over what is left of a triangle. In the
language `bodies` makes `join` and `cut` of that. For a plain picture they take the
coarse shapes that it has of everything, and those of a film where that does not work out,
as with a notch less deep than a coarse side is off.

## Files (`em-files`)

`Stage::things` gives what stands there at one moment as a tree of names, and `Model`
turns that into parts with places, each of a `Body` that all its copies share. After
that a format is one function from a model to bytes, with nothing left to decide but
what its description asks for. `space` holds the unit and the axes of each, `text` its
numbers and words, `pack` and `zip` what is packed. `read` reads all of them back, in
tests only.

A `Cut` is what a height meets of a model: the triangles give outlines, and `unite`
makes one of those of solids that overlap. An `Exact` is a model by the true faces of
its bodies, and `step` writes that down, with every copy of a thing only once. `em
save` says of which things the volume comes out too large, since only `voxels` fills
what solids share a single time.

## In a browser (`em-web`)

The [WebAssembly build](../crates/web/src/lib.rs) renders a single frame on the viewer’s
device. The module is about 8 MB (3 MB compressed) and has no imports. `Take::new` sets up
one moment of a film. Each call to `picture` with a different `pass` samples new paths of
light. Averaging the passes reduces noise.

[See the frame](https://miombo.com/bask/#webassembly) two seconds into
[Sunset](../scenes/sunset.em). The site serves the finished still so visitors can see it
without downloading the renderer.

Build the module with

    RUSTFLAGS="-C target-feature=+simd128" cargo build --release --target wasm32-unknown-unknown -p em-web

A module has one thread and at most 4 GB of memory, so the largest landscapes need the program.

## The program (`em-cli`)

`commands` is the table of what there is, `args` reads a command line by it, and each
command is a function in a file of its own. None of them prints. They tell an
`Answer` what they have to say while they work, and each piece says what it is: a line
that was asked for, a remark beside it, progress that nobody needs later, a file that has
been written, or what the lines say once more as numbers and names for a program. `main`
shows it all, lines on one stream and the rest on the other; whoever else runs a command
can keep what is told and give it back. Pieces go out at once and in order, so a long
rendering is not silent, and what was told before a mistake came up is not lost.

A command ends well (`em` with 0), or with something found that looks wrong (3), or it
could not be done because of the film (1) or of what was asked for (2). A word that
`em words` does not know is a 1 as well. `answer::ended`
is the only place that knows these numbers. With `--json`, `json` keeps all that is told
and writes it at the end as one object on one line; its names are in `em help json`, and
a test holds the two together. An error in a film has its place there, as the language
gives it. What ffmpeg complains of is caught and told as a remark.

`em mcp` (`mcp/`) serves a language model by the Model Context Protocol on the standard
streams. Each call runs `em` anew with `--json`, in the folder of the films, so that a
mistake in it or too little memory ends one answer and not the server. The server itself
keeps only what no single run can know: how films were before each change, what `em check`
said of them, so that after a change it can tell what became different, and which files
were made of a film that has changed since. `line` reads the input beside the work, so
that a call can be called off and the end of the input ends all; `protocol` knows the
messages, `tools` the tools, whose descriptions are in `tools.json` and whose options are
those in the table of `commands`. `reader` reads JSON from others.

## Working on it

- One worktree per task under `../worktrees/<name>` on its own branch. The
  main checkout stays on `main` and clean. `tools/land` rebases, tests and
  fast-forwards `main`. `tools/test` runs all tests side by side. To squash first,
  `git reset --soft $(git merge-base main HEAD)`: `main` itself may have moved on, and
  a tree committed on top of it would undo what others have landed.
- A release is a tag on `main`: `git tag -a v0.3.0 -m "What is new"` with the
  version of `Cargo.toml`, and pushed. `.github/workflows/release.yml` builds `em`
  for four systems, tries each on its own (`tools/try`), publishes them with their
  checksums and the message of the tag, and installs them from there with `install.sh`
  and `install.ps1`.
  Processors without AVX2, and arm64, use `em-base/src/simd/portable.rs`.
- The machine is shared. Run renders and benchmarks through `tools/slot`.
- Compare processor seconds, not wall time, and interleave A and B.
- Speed changes must not change the picture: `em bench` error must stay within
  noise. Picture changes are judged by eye on fixed frames, against photographs.
  The bench shows small pictures; blur, edges and texture are as many pixels
  wide as in a film with `--zoom 5`. `psnr`, `seen` and `patch` are the error by
  pixel, blended as an eye does, and of broad patches; `flicker`, `stir` and
  `sway` are the same for what changes from one frame to the next. Frames that
  are clean each by itself may still sway, and then the filter takes it for a
  change of light: look at films, not only at pictures.
- Log every experiment, also the failed ones, in `bench/ledger.jsonl`.
- Code reads like the rest: small modules, one job each, comments say why.
  If a feature does not fit the structure, change the structure first.
