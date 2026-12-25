# Emulsion on one page

One statement per line, blocks by indentation, `//` comments. No spaces inside
an argument: `at 3,h*2`, or parenthesise. Whatever is not said gets a
photographic default: exposure, focus, wear, handling, layout.

```
film 1920x1080 24fps          // optional, this is the default
table walnut                  // outside a shot: present in every shot
  mug with coffee 85%         // indented: stands on the table
  plate behind mug
    scatter 9 blueberry       // on the plate
light window left
shot 4s 85mm f2 on mug close low push 10%
shot 3s 35mm on table wide high left orbit 20
  sun 18:10                   // only in this shot
```

**Conventions** Lengths are cm unless marked (`mm m km`); `deg s K % f2.8 17:30
#a33` as expected. y is up, x to the right, z towards the camera. `t` is
seconds from the start of each shot. `turn 30` is clockwise from above,
`tilt 10` leans to the right, both about the object's own origin. `sin cos`
take radians, or `cos(30deg)`. A value set at the top (`w = 12`) reaches your
own objects and materials too; a shot may set its own.
**Objects** `name [value..] [material] [colour] [key value..] [where]`, in any
order. `cup = mug blue` names it. Any material fits any object: `mug glass`.
`em words` lists objects, materials, treatments, looks and places.
**Where** `on in under above left right front behind beside X`, `gap 2` or
`gap x,z`; `at x,z` from the support's centre, `at x,y,z` with y above its top;
`turn 30 tilt 5 scale 1.2 tall 20 wide 30`. Unplaced objects find a free spot.
`with water 70%` fills any vessel.
**Many** `row 5`, `grid 4x3`, `ring 8 radius 20`, `stack 4`, `scatter 30`,
`pile 12`, each followed by an object or a block: `row 5 gap 3 cup turn 40`
turns every cup, `row 5 turn 40 cup` the row. What is indented under `row 3
plate` lies on each plate, under `stack 4 pancake` or a `pile` on top of it
all. `bunch 9 tulip in vase` stands flowers, pencils or spoons in a vessel.
`cover 90 seed` sets copies
into the surface of the object it is indented under, on all sides (`press .05`
deep, `spiral` as plants grow, `where EXPR(p)`). `group turn t*20` moves the
things in its block, placed by coordinates, as one. `for i 10`, `if a>b`,
`else`.
**Outdoors** `ground grass` (or `sand soil snow moss leaves gravel shingle
asphalt`, any material) reaches to the horizon; landforms are treatments:
`ground sand dunes`, `ground grass hills`, `mountains` (around an open valley);
`ground grass lake`, `ground sand beach` and `ground grass cliffs` have water
ahead of the origin, `ground leaves brook` a stream that passes on the right,
and with `waterfall` it comes over a ledge ahead, 3 m high;
`ground asphalt puddles .5` is wet, and `rained` leaves rings of rain on it, as
on a `sea rained`.
`meadow` is grass with flowers, `forest` (or `forest birch|pine|fir`) a wood
with ferns, bushes and what fell. By themselves: `tree birch|pine|fir|palm 12m`,
`bush fern tuft litter`, `rock 30 mossy .5` (radius, cm) and `stones`;
`cover 1600 dewdrop` under a `tuft h 18` for dew; flowers
`daisy poppy tulip rose cornflower buttercup sunflower` in any colour, with a
`head` to look at (`close on f.head`).
`land EXPR(p) [material]` is the bare surface, with `eroded(p/40000)` for worn
heights. `sow tuft every 6 where EXPR(p) to 50m` covers it with copies of any
object (`vary .6` for old and young, `sway 0` out of the wind), fine near the
lens and coarse far away. `wind fresh left` (or m/s). `sea` is open water with
waves for that wind (`sea fetch 5 swell 0`: 5 km of water upwind, no old waves),
at height 0 (`at 0,-300,0`: lower); land stands out of it, whose origin is at 0.
`snowfall rainfall leaffall motes fireflies` fill the air around the camera
(`thick 2`: twice as many), `fall ball .4 gold every 40 speed 90` does so with any
object: cm between neighbours and cm/s, optional `flutter 8` (cm to the sides),
`spin .5`, `to 20m`, `where EXPR(p)`. The wind takes them along.
`rainpane 60 40` (cm, `thick 1.5`) is a window to look out through, with rain
running down its far side.
**Physics** `loose` frees an object until something hits it, `push 90,0,0`
(cm/s) and `spin` set it going, `drop 12 berry on bowl from 20` lets things
fall; optional `after 1s`, `over 2s`, `bounce .6` (else as its material does).
A `pile` has come to rest.
What falls into a drink or a bowl of milk splashes, and floats or sinks by the
weight of its material (`stock .5,1,1`: g/cm3 comes first); with `after -3s` it
is in there when the scene begins.
`pour honey on pancakes` (`syrup chocolate caramel cream batter paint`, or any
material; `visc`, in Pa s, says how thick it is) runs from 14 cm above something
high near the middle, or `from 5,20,0` (drinks arc from there into the cup;
`from 3*sin(t),20,0` swings the spout), as fast as suits the size, or at
`rate 8` ml/s, `after 1s`, `for 3s`; `after -2s` starts under way, and with
`rate 10 after -4s` honey runs down the front from the first frame on. It covers
what was dropped there and lies still, and strings down from what is held in the
air (`honey_dipper tilt -35,0 at 0,14,0`). A cup, bowl or glass fills up, with
waves and bubbles; `pour milk in mug` clouds the coffee in it. `steam on mug`
and `smoke on candle` rise in wisps: `thick 2`, `tall 30`, `draft 20,0,0`
(cm/s), `after`, `for`, `from` a place over the thing, and a colour for smoke.
`drape linen on table` lays a cloth over it (`drape silk 60,40`: its size;
`rumpled 2`; `rumpled 0` is ironed) that hangs, folds and carries what comes
later; any material will do, `fabric 190,.12` is weight (g/m2) and stiffness.
`curtain sheer 150 230` (`full 1.9`) stirs in the draught of a room, `flag silk
90 60` flies in the wind, and `wind 1 back` moves both; `hang linen 120,220` is
the cloth alone, held on top or, with `side`, on its left.
**Materials** take settings (`oak color #a97 rough .3`, `glass tint #3a7`) and
treatments (`steel worn dusty .4`, `stone wet`). `clean` removes the usual
traces of use. Patterns are life size; `marble coarse 2` doubles any of them,
`oak board 20`, `tile square 15` (cm) and `linen count 8` (threads per cm) only
that part.
**Place** one word, furnished and lit: `room` (by the window; the default),
`den` (the same room at dusk; the default once you set up lights of your own),
`livingroom kitchen study bathroom attic cafe workshop garden` by day, `bar
street` at night, `studio` with paper of any `color`, `void` (nothing around).
Small things stand on the set's table unless you bring one. `sun`, `sky` and
`light` lines change what falls into it.
**Light** `sun 17:30`, `sun golden|sunset|dusk|low|high back left`, `sun up 35
around -110`, `moon low`, `sky clear|partly|cumulus|broken|cirrus|overcast
hazy|night`, `haze 80m` (`low`: only near the ground); `light left high soft
warm -1` (words for side, height, size, colour; a number is stops), `light at
x,y,z on mug`. A fixture has a shape to be mirrored: `light window left`,
`softbox strip dish lantern desklamp candles garland chandelier neon tv
fireplace streetlamp headlights`, or any object that shines (`light candle
right`). Lights stay where the shot begins and light the place as well.
**Camera** on the `shot` line, or a `camera` line in its block: lens and stop;
`on X..`, or `on watch.balance` for a part named inside a `def` of your own;
`macro close medium wide far` or `fill 70%` of the picture's height;
`top high eye level low` or `up 25`; `front left right side back` or
`around 40`; moves `push pull orbit truck rise sink pan tip zoom`, each with an
amount (`push 20%`, `truck left 30cm`, `orbit 40`) spread over the shot;
`focus X`, `rack A B 1..2.5`, `shift .2,0`, `handheld`, `still`, `follow`,
`anamorphic`. Exact: `from x,y,z on X`, travelling `from x,y,z to x,y,z on X`.
**Cuts** `fade in 1s` and `fade out 1s` on a `shot` line, or alone for the
whole film, sound included.
**Titles** `title "MORNING" "a film about coffee"` (further lines are smaller),
optional `low top left right`, `small large huge` or `size 8%` (capitals, of
the picture's height), `serif light bold`, a colour, `1..3s`, `fade .5`, and
`on black`. Written between shots it lies over the next one, or `on black 4s`
is a card of its own there, first and last in the film too.
**Look** on a `look` or `shot` line: stocks `kodak fuji cinestill noir vintage
documentary`, leanings `moody bright soft punchy faded warm cool mono clean`,
`ev -.5`, and `contrast saturation grain bloom halation vignette` with a value
(1 is plenty).
**Sound** `sound rain 40%`, `sound clink glass 1.2s 3s`, `sound pour 1..3s`,
`sound drip every .8s`:
`rain sea wind fire stream birds crickets room cafe city clock steps pour
thunder drip splash clink page cloth bell`; a number is dB, plus `soft loud near
far left right muffled`. Written inside an object or `def` it comes from there.
What physics moves or pours is heard without a word; `sound none` stops that.
`music [piano strings guitar bass bells] [calm sad hopeful dark warm playful]`,
optional `tempo 80` and `"Dm9 G13 Cmaj9"`; its beats settle on the cuts.
**Motion** any value may use `t`, `ease(1,3)` (0 to 1 between those
times), `key(0,0, 2,30, 4,10)` (time,value pairs), `osc(hz)`, `wobble(hz)`;
`2..5` is a random value, fixed per object; `.9..1.1,1,.9..1.1` three of them.
Chance is the same in every shot: `bunch 9 tulip in vase` gives one bouquet.

**Own objects** stand on y=0, front towards +z; what lies lower (roots, a
puddle) is let into whatever carries them:
```
def vase h=24 r=7 : porcelain           // default material
  lathe 0,0 r*.5,0 r,h*.4 r*.35,h*.85 r*.5,h shell .4 smooth
```
A parameter may be text: `def crate say="FRAGILE"`, used as `crate say "GLASS"`.
A parameter called `kinds` (`def berry kinds=6`) limits how many different
copies there are; copies of a kind share their shapes, so use it for heavy
things that come in numbers. A setting of the material wins over a variable of
the same name: `ball r ripe ripe`.
`set yard lux=900` in place of `def` makes a place: it stands around an empty
middle, `stand = table oak` in it carries small subjects, its own `sun`, `sky`
and `haze` are what is outside, and `lux` is the light it gives the subject. It may name another place to
build on. `fixture ring` makes one for `light ring left`: modelled behind a subject
at the origin, facing it, at its natural distance; with a setting `up=30` it
hangs that high above the subject, with `unseen=1` the camera sees it only
behind the subject, and mirrors always.
Shapes: `box w,h,d round r`, `ball r`, `cyl r h top r2 hole r`, `disc r`,
`sheet w,d`, `lathe r,y ..`, `extrude x,z .. height h hole r`, `tube
x,y,z[,r] .. radius r flat 1`, `band x,y .. width w thick t` (a strip: folded
cloth, pages, straps), `text "OPEN" 12 depth 2 [serif bold light]` (letters
12 high; `flat` lies down, thin it looks printed; `engraved` is a slab with sunk
letters);
points may be a formula in `u`, 0 to 1: `tube cos(u*50),u*9,sin(u*50) radius .2`
is a spring;
`height w,d EXPR(p)`, `solid w,h,d EXPR(p)` (matter where negative; several
expressions meet in sharp edges; `cut EXPR inner MAT` takes away where positive
and shows MAT there); `boxed(p,(w,h,d))` and `limb(p,(from),(to),r1,r2)` are such
distances, and `smin(a,b,.2)` lets two flow together: figures, handles, horns.
`warp (X,Y,Z)`, in terms of `p`, bends any shape; relief in a material's
`displace` (from `p`, `uv` and `n` only) is real geometry. Emitters `bulb r
lumens 400 kelvin 2700`, `panel w,h nits 4000`; `vapor w,h,d EXPR(p,t)`, with
`nits 9000` a flame.
**Own materials** compute properties from the point `p`, the surface
coordinates `uv` (cm), normal `n`, `up` (1 on top faces), `curve` (1/radius, >0
on edges), `id`, and `grain`: `p` with x along the object's longest side and y
through its thinnest (`endgrain` is 1 where that x comes out):
```
mat rust age=.5 : steel worn            // inherits
  k = smooth(.3,.6,fbm(p*.8)+age-.5)
  color = mix(color,#6b3518,k)
  metal = 1-k
  bump = .02*k*fbm(p*9)
```
Properties: `color rough haze metal rimtint spec aniso coat coatrough sheen
film clear through sss opacity glow bump displace ior thin tint depth radius
rank` (`haze`: share of a wide skirt around the highlight; `film`: nm). Functions:
`noise fbm ridge spots scratch` (p, octaves, gain) `cells crack cellid hash
smooth step mix clamp min max smin abs sin cos len dot norm angle fract floor
pow if`, operators `+ - * / % ^ < >= == & |`.
Patterns too fine for a pixel turn into their mean and into roughness.

**Checking** `em check film.em` tells in words what each shot shows (place,
height in the frame, blur, what hides or cuts through what) in a fraction of a
second; `em look film.em` makes a picture of every shot, `em look film.em --at
1.5,4` of these seconds, and says what sets them apart from photographs. `em
light PLACE` (or a film) tells how much light falls there from each side.
