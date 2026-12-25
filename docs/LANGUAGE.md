# Emulsion on one page

One statement per line, blocks by indentation, `//` comments. Lengths are cm
unless marked (`mm m km`); `deg s K % f2.8 17:30 #a33` as expected. No spaces
inside an argument: `at 3,h*2`, or parenthesise. Everything unstated gets a
photographic default: exposure, focus, wear, handling, layout.

```
film 1920x1080 24fps          // optional, this is the default
table walnut                  // outside a shot: present in every shot
  mug with coffee 85%         // indented: stands on the table
  plate behind mug
    scatter 9 biscuit         // on the plate
light window left
shot 4s 85mm f2 on mug close low push 10%
shot 3s 35mm on table wide high left orbit 20
```

**Objects** `name [value..] [material] [colour] [key value..] [where]`, in any
order. `cup = mug blue` names it. Any material fits any object: `mug glass`.
**Where** `on in under above left right front behind beside X`, `gap 2`,
`at x,z` (from the support's centre) or `at x,y,z`, `turn 30 tilt 5 scale 1.2
tall 20 wide 30`. Unplaced objects find a free spot. `with water 70%` fills
any vessel.
**Many** `row 5`, `grid 4x3`, `ring 8 radius 20`, `stack 4`, `scatter 30`,
`pile 12`, each followed by an object or a block; `cover 90 seed` sets copies
into the surface of the object it is indented under, on all sides (`press .05`
deep, `spiral` as plants grow, `where EXPR(p)`); `group turn t*20` moves the
things in its block, placed by coordinates, as one; `for i 10`, `if a>b`.
**Outdoors** `ground grass` (or `sand soil snow moss leaves shingle asphalt`,
any material) reaches to the horizon; landforms are treatments: `ground sand
dunes`, `ground grass hills`. `land EXPR(p) [material]` is the bare surface,
`sow tuft every 6 where EXPR(p) to 50m` covers it with copies of any object
(`sway 0` keeps them out of the wind), fine near the lens and coarse far away.
`wind fresh left` (or m/s).
**Physics** `loose` frees an object until something hits it, `push 90,0,0`
(cm/s) and `spin` set it going, `drop 12 berry on bowl from 20` lets things
fall; optional `after 1s`, `over 2s`, `bounce .6`. A `pile` has come to rest.
`pour honey on pancakes` (or any material; `visc`, in Pa s, says how thick it
is) runs from 14 cm above, `from 0,20,0`, `rate 8` ml/s, `after 1s`, `for 3s`;
`after -2s` starts under way.
**Materials** take settings (`oak color #a97 rough .3`) and treatments
(`steel worn dusty .4`, `stone wet`). `clean` removes the usual traces of use.
**Place** one word: `room` (by the window; the default), `den` (dim; the
default once you set up lights of your own), `void` (nothing around). Small
things stand on the set's table unless you bring one.
**Light** `sun 17:30`, `sun golden|sunset|dusk|low|high back left`, `moon low`,
`sky clear|partly|cumulus|broken|cirrus|overcast hazy|night`, `haze 80m`;
`light left high soft warm -1` (words for side, height, size,
colour; a number is stops), `light window left`.
**Camera** on the `shot` line, or a `camera` line in its block: lens and stop; `on X..`; `macro close medium wide far` or `fill 70%`;
`top high eye level low` or `up 25`; `front left right side back` or
`around 40`; moves `push pull orbit truck rise sink pan tip zoom [amount]`;
`focus X`, `rack A B 1..2.5`, `shift .2,0`, `handheld`, `still`, `follow`,
`anamorphic`;
or exact `from x,y,z to x,y,z`.
**Cuts** `fade in 1s` and `fade out 1s` on a `shot` line, or alone for the
whole film, sound included.
**Titles** `title "MORNING" "a film about coffee"` (further lines are smaller),
optional `low top left right`, `small large huge` or `size 8%` (capitals, of
the picture's height), `serif light bold`, a colour, `1..3s`, `fade .5`, and
`on black`. Above the first shot it opens the film.
**Look** stocks `kodak fuji cinestill noir vintage documentary`, leanings
`moody bright soft punchy faded warm cool mono clean`, `ev -.5`, and `contrast
saturation grain bloom halation vignette` with a value (1 is plenty).
**Sound** `sound rain 40%`, `sound clink glass 1.2s 3s`, `sound pour 1..3s`:
`rain sea wind fire stream birds crickets room cafe city clock steps pour
thunder drip splash clink page cloth bell`; a number is dB, plus `soft loud near
far left right muffled`. Written inside an object or `def` it comes from there.
`music [piano strings guitar bass bells] [calm sad hopeful dark warm playful]`,
optional `tempo 80` and `"Dm9 G13 Cmaj9"`; its beats settle on the cuts.
**Motion** any value may use `t` (seconds), `ease(1,3)` (0 to 1 between those
times), `key(0,0, 2,30, 4,10)` (time,value pairs), `osc(hz)`, `wobble(hz)`;
`2..5` is a random value, fixed per object; `.9..1.1,1,.9..1.1` three of them.

**Own objects** stand on y=0, front towards +z:
```
def vase h=24 r=7 : porcelain           // default material
  lathe 0,0 r*.5,0 r,h*.4 r*.35,h*.85 r*.5,h shell .4 smooth
```
A parameter called `kinds` (`def berry kinds=6`) limits how many different
copies there are; copies of a kind share their shapes, so use it for heavy
things that come in numbers. A setting of the material wins over a variable of
the same name: `ball r ripe ripe`.
`set yard lux=900` in place of `def` makes a place: it stands around an empty
middle, `stand = table oak` in it carries small subjects, its own `sun`, `sky`
and `haze` are what is outside, and `lux` is the light it gives the subject.
Shapes: `text "OPEN" 12 depth 2 [serif bold light flat]` (letters 12 high; thin
and `flat` on a surface they look printed), `box w,h,d round r`, `ball r`, `cyl r h top r2`, `disc r`, `sheet w,d`,
`lathe r,y ..`, `extrude x,z .. height h hole r`, `tube x,y,z[,r] .. radius r
flat 1`, `band x,y .. width w thick t` (a strip: folded cloth, pages, straps);
points may be a formula in `u`, 0 to 1: `tube cos(u*50),u*9,sin(u*50) radius .2`
is a spring;
`height w,d EXPR(p)`, `solid w,h,d EXPR(p)` (matter where negative; several
expressions meet in sharp edges; `cut EXPR inner MAT` takes away where positive
and shows MAT there). `warp (X,Y,Z)`, in terms of `p`, bends any shape; relief
in `displace` is real geometry. Emitters `bulb r lumens 400
kelvin 2700`, `panel w,h nits 4000`, `opening w,h` in the wall of a set lets
the outside in; `vapor w,h,d EXPR(p,t)`.
**Own materials** compute properties from the point `p`, the surface
coordinates `uv` (cm), normal `n`, `up` (1 on top faces), `curve` (1/radius, >0
on edges), `id`, and `grain`: `p` with x along the object's longest side and y
through its thinnest (`endgrain` is 1 where that x comes out):
```
mat rust age=.5 : steel                 // inherits
  k = smooth(.3,.6,fbm(p*.8)+age-.5)
  color = mix(color,#6b3518,k)
  metal = 1-k
  bump = .02*k*fbm(p*9)
```
Properties: `color rough haze metal rimtint spec aniso coat coatrough sheen
film clear through sss opacity glow bump displace ior thin tint depth radius
rank` (`haze`: share of a wide skirt around the highlight; `film`: nm). Functions:
`noise fbm ridge spots scratch` (p, octaves, gain) `cells crack cellid hash
smooth step mix clamp min max smin abs sin cos len dot norm fract floor pow if`.
Patterns too fine for a pixel turn into their mean and into roughness.

**Checking** `em check film.em` tells in words what each shot shows (place,
height in the frame, blur, what hides or cuts through what) in a fraction of a
second; `em look film.em` makes a picture of every shot.
