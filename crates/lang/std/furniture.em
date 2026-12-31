// Furniture and fittings for the sets. They are seen from afar, mostly out of
// focus or bent in glass, so size, colour and outline count. Low things
// matter most: a camera that looks down on a table sees the lowest metre of
// the wall behind it.

// A floor of brown oak boards, `w` cm wide and laid end to end along its longer
// side, their edges taken off a little. The oak is spelled out, for a film whose
// own `oak` is another thing still wants a floor.
mat floorboards color=#7a5a3c w=13 : wood board=w piece=190 uneven=0 seam=.05 gloss=.34 vary=.3 grow=.27 ring=.5 late=.5 pore=.8 fill=.42 rows=1 streak=.25 dull=.08 knot=.1 fibre=.7

// A woven rug with diamonds, `color` and `ground` in turn.
mat rug color=#8c3f33 ground=#c9b48f
  a = abs(p.x)%24-12
  b = abs(p.z)%24-12
  d = abs(a)+abs(b)
  color = mix(color,ground,step(d,8)+step(10,d)*step(d,11.5))*(.8+.35*sfbm(p*.4,3))
  rough = .95
  sheen = .6

// Thin white cloth that lets most of the light through.
mat sheer
  fabric = 45,.02
  color = rgb(.86,.85,.82)
  rough = .9
  through = .55
  opacity = .72
  thin = 1

// Leaves from afar, with the light coming through.
mat foliage color=#4d6b2e
  color = color*(.55+.9*cellid(p*.09))*(1+.3*sfbm(p*.02,2))
  rough = .5
  through = .4
  thin = 1

// Grass from far away.
mat lawn : matte
  color = mix(#39521c,#7c8a45,sfbm(p*.013,4)*.7+sfbm(p*.3,2)*.4)

// Twigs in leaf before a window, as the sun sees them: what falls through is
// a tenth of it, or it would outshine all that the window lights by itself.
mat _leaves : matte color=rgb(.01,.014,.006)
  a = cells(p*.045+.35*sfbm(p*.03,2)+3)
  b = cells(p*.075+9)
  opacity = mix(.86,1,smooth(.40,.30,min(a,b)-.22*sfbm(p*.006,2)))

// Lit from within, brightest where the bulb is, darker where the cloth is
// folded over the wire. Cloth lets most light straight through, so that the
// bulb is a warm spot in the middle from wherever one looks, and the sides stay
// dim. The glow is all that comes through; what the bulb adds goes out above
// and below. Cloth that lets half of the light through cannot throw much of it
// back.
mat lampshade nits=350 mid=11 h=25
  stock = .3,1,2
  color = #a8977a
  rough = .9
  hem = smooth(.75,.6,min(p.y,h-p.y))
  glow = kelvin(2600)*nits*(.3+1.1*exp(-((p.y-mid)/6.5)*((p.y-mid)/6.5)))*(.35+.65*facing*facing)*(1-.45*hem)

// --- Walls and windows

// A wall seen from its +z side, with a hole of size hw,hh at x,sill.
def _holedwall w=400 h=260 hw=110 hh=150 x=0 sill=86 d=16 : paint color=#d8d2c6
  box w/2+x-hw/2,h,d round 0 at -w/2+(w/2+x-hw/2)/2,0,-d/2
  box w/2-x-hw/2,h,d round 0 at w/2-(w/2-x-hw/2)/2,0,-d/2
  if sill>0
    box hw,sill,d round 0 at x,0,-d/2
  box hw,h-sill-hh,d round 0 at x,sill+hh,-d/2

// Window frame with a sill, seen from inside. It stands free, without wall or
// glass. On the sill stands what has a place in its block: `candle at 20,6`.
def casement w=110 h=150 cols=2 rows=3 : paint color=#d8d2c6
  for i 2
    box 6,h,8 round .5 at (i-.5)*(w-6),0,0
    box w,6,8 round .5 at 0,i*(h-6),0
  for i cols-1
    box if(cols<3,7,2.6),h,5 round .4 at ((i+1)/cols-.5)*(w-6),0,0
  for i rows-1
    box w,2.6,4 round .3 at 0,(i+1)*h/rows-1.3,0
  box w+16,3.5,20 round .8 at 0,-3.5,8

// A curtain, held at the top by a rail; it moves with the air of the room.
// `full` is how many times wider the cloth is than the rail.
def curtain w=120 h=220 full=1.9 : linen
  cloth = hang w,h full full
  tube .9 -w*.5-7,h+1.2,0 w*.5+7,h+1.2,0 steel
  ball 1.7 steel at -w*.5-8,h-.5,0
  ball 1.7 steel at w*.5+8,h-.5,0

// A flag on its pole, off with the wind; `pole` is how high that is.
def flag w=90 h=60 pole=260 : cotton
  cloth = hang w,h side at 1.3,pole-h-5,0
  cyl 1.3 pole steel
  ball 2.6 brass at 0,pole-1,0

// A curtain for the background, cheap and still: gathered on a rail, no two
// folds alike, some of them running into one another on their way down.
def drapes w=50 h=190 fold=1 kinds=6 : sheer
  k = floor(rnd()*6)*9
  height w,h (sin(p.x*.5+7*sfbm((p.x*.03,p.z*.003,k),2)+1.6*sfbm((p.x*.05,p.z*.012,k+3),2))*(1.5+1.6*fbm((p.x*.06,p.z*.005,k+5),2))+.9*sin(p.x*1.37+2.5*sfbm((p.x*.07,p.z*.008,k+7),2)))*fold*(.75+.35*smooth(-h*.5,h*.4,-p.z)) res 1.2 tilt 90,0 at 0,h/2,0

// --- Seats

// A wooden chair, its front towards +z.
def chair h=84 : oak
  box 43,3.5,42 round 1.2 at 0,43,0
  for i 4
    cyl 1.5 44 round 0 seg 14 at (i%2-.5)*35,0,(floor(i/2)-.5)*34
  for i 6
    cyl .8 h-48 round 0 seg 10 at (i-2.5)*6.4,45,-18.5
  box 42,6,2.4 round 1 at 0,h-6,-18.5

// What seats are covered with: thick soft yarn, two threads in shades of one
// colour, woven so loosely that from across the room it is just cloth.
mat upholstery color=rgb(.40,.335,.245) count=4.5 fabric=(420,.4)
  q = uv*count
  weft = snoise((q.x*.35,q.y*1.6,id*50))
  warp = snoise((q.x*1.6,q.y*.35,id*50+9))
  lint = sfbm(uv*count*4,3)
  color = color*(1+.16*weft-.12*warp+.10*lint)
  rough = .95
  spec = .2
  sheen = .45
  bump = .035*max(weft,warp)+.012*lint

// Loose upholstery: full in the middle, dented and creased by who sat there,
// and drawn together along its seams.
def _squab w=70 h=17 d=62 kinds=4
  k = floor(rnd()*4)
  box w,h,d round h*.32 warp (p.x*(1-.03*(1-(2*p.z/d)^2)),h/2+(p.y-h/2)*(1+.42*(1-(2*p.x/w)^2)*(1-(2*p.z/d)^2)-.10*exp(-156*(abs(2*p.x/w)-.93)^2))+1.5*sfbm((p.x*.04,k*7,p.z*.05),3)+.7*ridge((p.x*.09+k,p.y*.05,p.z*.03),2)*smooth(.45,1,abs(2*p.x/w)),p.z+1.0*sfbm((p.x*.05,p.y*.08,k*9),3))

// A sofa, one cushion for everybody who has room on it: `sofa w 95` is an
// armchair. The covers are loose: arms and backs bulge and sag, no edge is
// straight.
def sofa w=190 : upholstery
  n = max(1,floor((w-20)/75))
  seat = (w-44)/n
  box w-8,17,80 round 2.5 at 0,14,-1
  box w-16,40,16 round 7 warp (p.x,p.y+1.6*sfbm((p.x*.03,2,1),2),p.z+1.2*sfbm((p.x*.04,p.y*.05,4),3)) at 0,32,-35
  for i n
    _squab seat-.6 17 68 at (i-(n-1)/2)*seat,30,8
    _down 50 22 .025 tilt -20,-3..3 turn -5..5 at (i-(n-1)/2)*seat,43,-14
  for i 2
    box 22,46,86 round 9 warp (p.x*(1+.10*sin(clamp(p.y/46)*3.14))+1.4*sfbm((p.x*.04,p.y*.05,p.z*.035+i*9),3),p.y+1.2*sfbm((p.x*.05,1,p.z*.04+i*5),3)*step(20,p.y),p.z+.8*sfbm((p.x*.05,p.y*.06,i*7),2)) at (i-.5)*(w-22),13,0
    cyl 2.2 14 walnut at (i-.5)*(w-24),0,36

// Stuffed with down: four blunt ears, sides drawn in between them, a dent where
// a hand has knocked it in on top, and creases that run from the ears.
def _down size=45 thick=15 drawn=.08 kinds=5
  k = floor(rnd()*5)
  s = size/2
  dent = (cellid((k,3,1))-.5)*.5
  box size,size,thick round .7 warp (p.x*(1-drawn*(1-(p.y/s-1)^2)),s+(p.y-s)*(1-drawn*(1-(p.x/s)^2))-drawn*(12+44*cellid((k,5,2)))*exp(-11*(p.x/s-dent)^2)*smooth(0,1,p.y/s-1),p.z*(.08+1.0*(clamp(1-(p.x/s)^4)*clamp(1-(p.y/s-1)^4))^.55)+1.6*sfbm((p.x*.05,p.y*.05,k*7),3)+.8*sfbm((atan(abs(p.x/s)-1.15,abs(p.y/s-1)-1.15)*4,k*3,1),2)*smooth(1.0,.3,len(abs(p.x/s)-1,abs(p.y/s-1)-1)))

// A cushion for a sofa: it leans back and has sunk into what it stands on.
def cushion size=45 : cloth
  _down size tilt -24,-4..4 turn -10..10 at 0,-2.5,0

// --- Cupboards and what stands on them

// A low cupboard with `doors` doors, to stand along a wall.
def sideboard w=180 h=46 d=40 doors=3 : walnut
  box w,h-11,d round .6 at 0,11,0
  for i 4
    cyl 1.6 11 top 2.2 at (i%2-.5)*(w-16),0,(floor(i/2)-.5)*(d-10)
  for i doors
    box w/doors-1.4,h-14.5,1.6 round .3 at (i+.5-doors/2)*w/doors,12.8,d/2
    ball 1 seg 16 brass at (i+.8-doors/2)*w/doors,h*.62,d/2+2

mat _binding color=rgb(.10,.06,.04)
  color = color*(1+.12*sfbm(p*.8+id*30,3))
  rough = .55
  spec = .5

// Bindings are mostly the colours of leather and paper, some blue, few green.
// Many backs carry a title in gold or a label, and most a line at both ends.
def _volume kinds=24 : _binding
  hue = if(rnd()>.25,rnd(.0,.13),rnd(.35,.68))
  w = 1.8..4.2
  h = 17..25
  d = 13..17
  box w,h,d round .12 color=hsv(hue,rnd(.1,.75),.03+.5*rnd()^2)
  gold = rgb(.50,.36,.14)
  said = rnd()
  if said>.4
    box w*if(said<.7,.34,.78),h*(.10..0.28),.05 round 0 paper color=if(said<.7,gold,if(said<.87,rgb(.47,.41,.30),rgb(.09,.015,.012))) at 0,h*(.52..0.62),d/2
  if said>.15
    for i 2
      box w*.94,.2,.05 round 0 paper color=gold at 0,h*(.07+.84*i),d/2

// A row of `n` books, standing.
def bookrow n=20
  for i n
    if rnd()>.1
      _volume at (i+.5-n/2)*3.5,0,0 tilt 0,-3..3

// A bookcase with `rows` shelves, all full.
def shelves w=90 h=190 d=28 rows=5 : walnut
  for i 2
    box 2.4,h,d round .2 at (i-.5)*(w-2.4),0,0
  box w-4,h,1 round 0 at 0,0,-d/2+.5
  for i rows+1
    box w-4,2.2,d round .2 at 0,i*(h-2.2)/rows,0
  for i rows
    bookrow floor((w-14)/3.5*rnd(.6,1)) at rnd(-6,2),i*(h-2.2)/rows+2.2,2

// What gathers on a shelf: pots, a bowl, a small picture that leans.
def _keepsake kinds=12 : stoneware
  kind = rnd()
  h = 12..24
  r = h*(.26..0.40)
  glaze = hsv(rnd(.02,.60),.15..0.5,.10..0.55)
  if kind<.5
    lathe 0,0 r*.5,0 r*.9,h*.16 r,h*.38 r*.78,h*.64 r*(.28..0.45),h*.84 r*.5,h shell .5 smooth seg 32 color glaze
  else if kind<.7
    lathe 0,.5 r*.5,.5 r*.55,0 r*.65,.4 r*1.5,h*.4 r*1.7,h*.55 shell .5 smooth seg 32 color glaze
  else
    group tilt -8,0 turn -16..16
      box h*.8,h*1.1,1.4 round .2 oak
      box h*.8-2.4,h*1.1-2.4,.2 round 0 paper color rgb(.62,.58,.50) at 0,1.2,.7
      box h*.8-7,h*1.1-7,.2 round 0 paper color glaze at 0,3.5,.8

def _shelfthings n=7
  for i n
    _keepsake at (i-(n-1)/2)*15+(-3..3),0,-2..2 turn -20..20

// --- Kitchens and counters

// Things that have been put away: plates on edge, bowls in one another, cups.
def _crockery w=90 : stoneware
  for i floor(w/16)
    k = rnd()
    x = (i+.5-floor(w/16)/2)*16+(-2..2)
    glaze = hsv(rnd(.05,.60),.08..0.4,.25..0.75)
    if k<.4
      for j 2..5
        lathe 0,.4 6.5,.6 8,1.6 shell .4 smooth seg 28 color glaze at x,j*1.1,0
    else if k<.7
      for j 1..3
        lathe 0,0 2.6,0 3,.4 6.2,4 7,6.4 shell .4 smooth seg 28 color glaze at x,j*2.2,0
    else
      for j 2
        cyl 3.9 8.5 top 4.2 hole 3.6 seg 24 color glaze at x+(j-.5)*8.6,0,0

// Spoons and spatulas in a crock.
def _utensils kinds=3 : earthenware
  lathe 0,0 5.4,0 5.8,1 6,14 shell .6 smooth seg 28 color=#b9b0a0
  for i 7
    tube 0,3,0 rnd(-4,4),16,rnd(-4,4) rnd(-8,8),25..31,rnd(-5,5),.5..1.8 radius .5 seg 8 oak color hsv(.08,rnd(.3,.6),rnd(.15,.5))

// Records on edge in a crate, some leaning, a few pulled up.
def _crate n=22 : pine color rgb(.36,.22,.11)
  for i 2
    box 37,31,1.4 round .2 at 0,0,(i-.5)*33
    box 1.4,31,33 round .2 at (i-.5)*36,0,0
  box 36,1.4,33 round .1
  for i n
    box .5,31.4,31 round 0 paper color hsv(rnd(),rnd(.1,.8),.05+.6*rnd()^2) tilt 0,(-2..3) at (i+.5-n/2)*33/n,1.5+(0..1.2)*step(.7,rnd()),0

// A run of cupboards under a worktop, doors towards +z.
def units w=240 h=90 d=62 n=4 slab=oak : paint color=#41504b
  box w,h-14,d-5 round 0 at 0,10,-2
  box w,10,d-12 round 0 matte color=#141414 at 0,0,-4
  top = box w+2,4,d round .3 slab used at 0,h-4,0
  traces 24 breadcrumb on top
  traces 30 saltgrain on top radius 12
  traces 8 waterdrop on top
  for i n
    box w/n-1,h-17,2 round .3 at (i+.5-n/2)*w/n,11.5,d/2-4
    cyl 1.3 2.4 round .3 seg 14 brass tilt 90,0 at (i+.5-n/2)*w/n-(i%2-.5)*(w/n-9),h*.68,d/2-3

// A kitchen oven, still warm: its lamp is on.
def oven w=60 : steel brushed
  box w-4,10,48 round 0 matte color=#141414
  box w,78,58 round .6 at 0,9,0
  box w-8,42,1 round .4 matte color=#0a0908 at 0,15,29.2
  panel w-18,30 nits 110 kelvin 2350 fade .75 at 0,21,29.9
  cyl 1.1 w-10 seg 12 tilt 0,0,90 at (w-10)/2,62,33

// One of many bottles on a shelf, lit from behind where there is a light.
def flask kinds=9 : glass
  r = rnd(3.3,4.4)
  h = rnd(24,32)
  lathe 0,0 r,0 r,h*.55 r*.36,h*.74 r*.34,h*.97 0,h smooth seg 18 glass tint hsv(rnd(.03,.36),rnd(.35,.95),rnd(.35,.95))
  if rnd()>.3
    cyl r+.1 h*.24 seg 18 paper color hsv(rnd(),.3,rnd(.3,.8)) at 0,h*.14,0

// `n` bottles in a row, all different.
def flasks n=14 w=150
  for i n
    flask at (i+.5-n/2)*w/n+rnd(-1,1),0,rnd(-1.5,1.5)

// Baking under glass, with a lamp along its top.
def pastrycase w=150 h=44 d=46 : walnut
  box w,3,d round .4
  box w,2,d round .4 at 0,h-2,0
  for i 4
    box 1.4,h-4,1.4 round 0 brass at (i%2-.5)*(w-1.4),2,(floor(i/2)-.5)*(d-1.4)
  box w-4,.8,d-8 round 0 window at 0,h*.5,0
  panel w-8,5 nits 5200 kelvin 2900 tilt 90,0 at 0,h-2.6,d*.2
  for i floor(w/9)
    ball 3.4..4.8 seg 14 matte color=#a8703a scale 1.25,.72,.9 turn 0..360 at (i+.5-floor(w/9)/2)*9+rnd(-1,1),3,rnd(-9,12)
    ball 2.8..4 seg 14 matte color=hsv(rnd(.05,.1),.7,rnd(.2,.55)) scale 1,.8,1 at (i+.5-floor(w/9)/2)*9+rnd(-1,1),h*.5+.8,rnd(-9,12)

// A small round table on an iron foot; `slab` is what its top is made of.
def cafetable r=36 slab=marble : castiron
  top = cyl r 2.4 round .6 slab used at 0,72,0
  traces 14 breadcrumb on top
  traces 16 saltgrain on top radius 10
  traces 4 waterdrop on top
  cyl 2.6 70 seg 20 at 0,2,0
  cyl 20 2.4 top 17 seg 32

// A high stool with four legs, as at a bar.
def stool h=66 : oak
  cyl 17 3 round 1 seg 32 at 0,h-3,0
  for i 4
    cyl 1.5 h-3 round 0 seg 10 tilt (floor(i/2)-.5)*13,0,(.5-i%2)*13 at (i%2-.5)*32,0,(floor(i/2)-.5)*32

// Paper from a roll, curving up behind.
def _sweep color=#b7b1a6 : paper
  band 130,0 -70,0 -118,3 -146,19 -160,49 -166,105 -168,225 width 270 thick .3 smooth paper color=color turn 90

// --- Out of doors

// To be seen from afar, its nose towards +z; `lit=0` parks it.
def car lit=1 : paint color=hsv(rnd(),.35,.14)
  group turn -90
    extrude -214,-26 -216,-74 -150,-90 128,-94 200,-82 214,-60 212,-26 height 172 round 6 tilt 90,0 at 0,0,-86
    extrude -140,-88 -70,-136 52,-138 118,-92 height 150 round 4 lacquer black tilt 90,0 at 0,0,-75
    extrude -76,-135 -66,-142 48,-144 58,-136 height 146 round 1 tilt 90,0 at 0,0,-73
  for i 4
    cyl 31 20 round 3 seg 24 rubber tilt 0,0,90 at (i%2-.5)*140+10,31,(floor(i/2)-.5)*262
  if lit
    for i 2
      bulb 8 lumens 1500 kelvin 4300 at (i-.5)*134,66,216
      bulb 6 lumens 45 color=#ff1a10 at (i-.5)*140,74,-218

// --- Plants and lamps

// A young rubber tree: leathery leaves on stems, most of them near the top.
def potplant h=95 coarse=1 : terracotta
  k = min(1,h/90)
  lathe 0,0 9,0 12,20 13,21 13,24 11.5,24 11.5,22 0,22 scale k,k,k
  growth h-34*k .8*k bare .15 spread .5 widest .6 forks 3 limbs 14 twigs 3 sprigs 2 each 4 angle 48 lift .5 hang .25 gnarl .35 leaf 13*k slim .5 coarse coarse seed 0..99999 leaves foliage at 0,21*k,0

// A lamp with a foot of china and a shade of cloth, switched on. `shade` is how
// brightly it glows; 0 is off.
def tablelamp h=46 shade=350 : celadon
  k = min(1,(h-18)/28)
  lathe 0,0 6,0 7,1.5*k 4.5,4*k 7.6,11*k 7.4,15*k 3,21*k 1.2,23*k 1.2,h-18 0,h-18 smooth
  cyl 1.7 3 round .3 rubber at 0,h-19,0
  lathe 15,0 11,21 shell .12 seg 48 lampshade nits=shade mid=8 h=21 at 0,h-21,0
  bulb 2.4 lumens .9*shade kelvin 2650 hidden at 0,h-13.4,0

// A lamp on a tall stand, switched on. `shade` is how brightly it glows; 0 is
// off.
def floorlamp h=152 shade=350 : steel color=#2a2826
  cyl 13 2 round .4
  cyl .9 h-20 at 0,2,0
  cyl 1.8 3.2 round .3 rubber at 0,h-19.2,0
  lathe 21,0 16,25 shell .12 seg 48 lampshade nits=shade mid=13 at 0,h-26,0
  bulb 2.6 lumens 1.5*shade kelvin 2650 hidden at 0,h-13.2,0

// A lamp that hangs by its cord, the rim of the shade at the origin.
def pendant r=17 cord=90 power=640 : enamel color=#23413c
  cyl .35 cord round 0 seg 8 rubber at 0,r*.86,0
  lathe 0,r*.88 2.4,r*.88 r*.5,r*.68 r*.93,r*.22 r,0 shell .3 smooth seg 40
  bulb 3.1 lumens power kelvin 2650 at 0,r*.05,0

// Two tubes under a white tray, shining down.
def tubelight l=120 : paint color=#d9dad6
  box l+6,3,18 round .4 at 0,1,0
  for i 2
    panel l,3 nits 6500 kelvin 3900 tilt 90,0 at 0,0,i*9-6

// Small bulbs of all sizes on a cord, most of them faint, a few bright.
def fairylights n=12 w=150 sag=12 rise=0 : rubber
  tube (u-.5)*w,5+rise*u+sag*(1-4*u*(1-u)),0 radius .16
  for i n
    k = (i+rnd(.1,.9))/n
    b = rnd()^4
    bulb .5+1.7*b lumens .05+5*b kelvin 1850..2500 at (k-.5)*w,rise*k+sag*(1-4*k*(1-k))+rnd(0,4),rnd(-3,3)

// Little lamps on a wire that hangs over twigs as it comes, `w` cm of it and a
// fifth as deep. Some of those that are `mixed` are blue to teal. Each throws its
// light its own way, so one looks ten times brighter than another.
def treelights n=24 w=170 mixed=off
  s = 0..999
  up = -.8..0.8
  for i n
    x = (i/n-.5)*w
    who = rnd()
    k = .3+.7*rnd()
    row 1 at x+9*snoise(i*.8,s)+rnd(-7,7),x*up+22*snoise(i*.21,s+20)+12*snoise(i*.9,s+40)+rnd(-6,6),.2*w*snoise(i*.17,s+60)+rnd(-9,9)
      if who>.42*mixed
        bulb .2 lumens .04*k color=rgb(1,.36,.10)
      else
        bulb .2 lumens .0043*k*k color=rgb(.01,.07+.4*rnd()^1.5,.5)
