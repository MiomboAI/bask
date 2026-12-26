// Furniture and fittings for the sets. They are seen from afar, mostly out of
// focus or bent in glass, so size, colour and outline count. Low things
// matter most: a camera that looks down on a table sees the lowest metre of
// the wall behind it.

mat floorboards color=#7a5a3c w=13
  stock = .65,3,14
  i = floor(p.x/w)
  j = floor(p.z/190+cellid((i,3,1))*7)
  e = min(min(fract(p.x/w),1-fract(p.x/w))*w,min(fract(p.z/190+cellid((i,3,1))*7),1)*190)
  g = sfbm((p.x*.5+i*9,1,p.z*.02+j*5),4)
  color = color*(.72+.5*cellid((i*3,j*5,2)))*(1+.25*g)*smooth(0,.25,e)
  rough = .34+.12*g

mat rug color=#8c3f33 ground=#c9b48f
  a = abs(p.x)%24-12
  b = abs(p.z)%24-12
  d = abs(a)+abs(b)
  color = mix(color,ground,step(d,8)+step(10,d)*step(d,11.5))*(.8+.35*sfbm(p*.4,3))
  rough = .95
  sheen = .6

mat sheer
  fabric = 45,.02
  color = rgb(.86,.85,.82)
  rough = .9
  through = .55
  opacity = .72
  thin = 1

mat foliage color=#4d6b2e
  color = color*(.55+.9*cellid(p*.09))*(1+.3*sfbm(p*.02,2))
  rough = .5
  through = .4
  thin = 1

// Grass from far away.
mat lawn : matte
  color = mix(#39521c,#7c8a45,sfbm(p*.013,4)*.7+sfbm(p*.3,2)*.4)

// Lit from within, brightest where the bulb is, which shines through a little.
mat lampshade nits=350 mid=11
  stock = .3,1,2
  color = #e9d3b0
  rough = .9
  opacity = .6
  glow = kelvin(2600)*nits*(.45+.55*exp(-((p.y-mid)/9)*((p.y-mid)/9)))

// --- Walls and windows

// A wall seen from its +z side, with a hole of size hw,hh at x,sill.
def _holedwall w=400 h=260 hw=110 hh=150 x=0 sill=86 d=16 : paint color=#d8d2c6
  box w/2+x-hw/2,h,d round 0 at -w/2+(w/2+x-hw/2)/2,0,-d/2
  box w/2-x-hw/2,h,d round 0 at w/2-(w/2-x-hw/2)/2,0,-d/2
  if sill>0
    box hw,sill,d round 0 at x,0,-d/2
  box hw,h-sill-hh,d round 0 at x,sill+hh,-d/2

// Window frame with glazing bars and a sill, seen from inside.
def casement w=110 h=150 cols=2 rows=3 : paint color=#d8d2c6
  for i 2
    box 6,h,8 round .5 at (i-.5)*(w-6),0,0
    box w,6,8 round .5 at 0,i*(h-6),0
  for i cols-1
    box if(cols<3,7,2.6),h,5 round .4 at ((i+1)/cols-.5)*(w-6),0,0
  for i rows-1
    box w,2.6,4 round .3 at 0,(i+1)*h/rows-1.3,0
  box w+16,3.5,20 round .8 at 0,-3.5,8

// Held at the top by a rail; it moves with the air of the room.
def curtain w=120 h=220 full=1.9 : linen
  cloth = hang w,h full full
  tube .9 -w*.5-7,h+1.2,0 w*.5+7,h+1.2,0 steel
  ball 1.7 steel at -w*.5-8,h-.5,0
  ball 1.7 steel at w*.5+8,h-.5,0

// On its pole, and off with the wind.
def flag w=90 h=60 pole=260 : cotton
  cloth = hang w,h side at 1.3,pole-h-5,0
  cyl 1.3 pole steel
  ball 2.6 brass at 0,pole-1,0

// From afar, cheap and still.
def drapes w=50 h=190 fold=1 : sheer
  height w,h (sin(p.x*.62+sin(p.z*.02+2)*.8)*2.2+sin(p.x*1.31+1)*1.1)*fold res 1.6 tilt 90,0 at 0,h/2,0

// --- Seats

def chair h=84 : oak
  box 43,3.5,42 round 1.2 at 0,43,0
  for i 4
    cyl 1.5 44 round 0 seg 14 at (i%2-.5)*35,0,(floor(i/2)-.5)*34
  for i 6
    cyl .8 h-48 round 0 seg 10 at (i-2.5)*6.4,45,-18.5
  box 42,6,2.4 round 1 at 0,h-6,-18.5

// Loose upholstery: full in the middle, dented and creased by who sat there.
def _squab w=70 h=17 d=62 kinds=4
  k = floor(rnd()*4)
  box w,h,d round h*.4 warp (p.x,h/2+(p.y-h/2)*(1+.35*(1-(2*p.x/w)^2)*(1-(2*p.z/d)^2))+1.1*sfbm((p.x*.045,k*7,p.z*.06),4),p.z)

// One cushion for everybody who has room on it: an armchair is a narrow one.
def sofa w=190 : linen
  n = max(1,floor((w-20)/75))
  seat = (w-40)/n
  box w-3,20,82 round 3 at 0,13,-1
  box w-10,44,18 round 8 at 0,32,-33
  for i n
    _squab seat-.8 17 66 at (i-(n-1)/2)*seat,32,8
    _squab seat-3 15 47 tilt 76,0 at (i-(n-1)/2)*seat,73,-22
  for i 2
    box 20,46,86 round 8 warp (p.x+.9*sfbm((p.x*.05,p.y*.06,p.z*.04+i*9),3),p.y,p.z) at (i-.5)*(w-20),12,0
    cyl 2.4 13 walnut at (i-.5)*(w-24),0,36

// Filled with down: thin along the seam, and the corners stand out.
def cushion size=44 kinds=4 : cloth
  k = floor(rnd()*4)
  s = size/2
  box size,size,15 round .7 warp (p.x*(1-.10*(1-(p.y/s-1)^2)),s+(p.y-s)*(1-.10*(1-(p.x/s)^2)),p.z*(.08+1.05*(clamp(1-(p.x/s)^2)*clamp(1-(p.y/s-1)^2))^.45)+.7*sfbm((p.x*.06,p.y*.06,k*7),4)) tilt -20 turn -25..25

// --- Cupboards and what stands on them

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

def bookrow n=20
  for i n
    if rnd()>.1
      _volume at (i+.5-n/2)*3.5,0,0 tilt 0,-3..3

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

// Still warm: its lamp is on.
def oven w=60 : steel brushed
  box w-4,10,48 round 0 matte color=#141414
  box w,78,58 round .6 at 0,9,0
  box w-8,42,1 round .4 matte color=#0a0908 at 0,15,29.2
  panel w-18,30 nits 110 kelvin 2350 fade .75 at 0,21,29.9
  cyl 1.1 w-10 seg 12 tilt 0,0,90 at (w-10)/2,62,33

// Bottles on a shelf, lit from behind where there is a light.
def flask kinds=9 : glass
  r = rnd(3.3,4.4)
  h = rnd(24,32)
  lathe 0,0 r,0 r,h*.55 r*.36,h*.74 r*.34,h*.97 0,h smooth seg 18 glass tint hsv(rnd(.03,.36),rnd(.35,.95),rnd(.35,.95))
  if rnd()>.3
    cyl r+.1 h*.24 seg 18 paper color hsv(rnd(),.3,rnd(.3,.8)) at 0,h*.14,0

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

def cafetable r=36 slab=marble : castiron
  top = cyl r 2.4 round .6 slab used at 0,72,0
  traces 14 breadcrumb on top
  traces 16 saltgrain on top radius 10
  traces 4 waterdrop on top
  cyl 2.6 70 seg 20 at 0,2,0
  cyl 20 2.4 top 17 seg 32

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

def potplant h=95 n=30 : terracotta
  lathe 0,0 9,0 12,20 13,21 13,24 11.5,24 11.5,22 0,22
  for i n
    a = i*2.4+rnd(-.35,.35)
    r = rnd(8,26)
    ball 1 seg 12 foliage scale 5..8,.4,12..19 tilt -50..15 turn a*180/pi at sin(a)*r,rnd(34,h),cos(a)*r

def tablelamp h=46 shade=350 : celadon
  lathe 0,0 6,0 7,1.5 4.5,4 7.6,11 7.4,15 3,21 1.2,23 1.2,h-18 0,h-18 smooth
  cyl 15 21 top 11 lampshade nits=shade at 0,h-21,0
  bulb 2.4 lumens 320 kelvin 2650 at 0,h-25,0

def floorlamp h=152 shade=350 : steel color=#2a2826
  cyl 13 2 round .4
  cyl .9 h-20 at 0,2,0
  cyl 21 25 top 16 lampshade nits=shade mid=13 at 0,h-26,0
  bulb 2.6 lumens 520 kelvin 2650 at 0,h-18,0

// Hung by its cord, the rim of the shade at the origin.
def pendant r=17 cord=90 power=640 : enamel color=#23413c
  cyl .35 cord round 0 seg 8 rubber at 0,r*.86,0
  lathe 0,r*.88 2.4,r*.88 r*.5,r*.68 r*.93,r*.22 r,0 shell .3 smooth seg 40
  bulb 3.1 lumens power kelvin 2650 at 0,r*.05,0

// Two tubes under a white tray, shining down.
def tubelight l=120 : paint color=#d9dad6
  box l+6,3,18 round .4 at 0,1,0
  for i 2
    panel l,3 nits 6500 kelvin 3900 tilt 90,0 at 0,0,i*9-6

// Small bulbs on a slack wire, no two alike. The right end is `rise` higher.
def fairylights n=12 w=150 sag=12 rise=0 : rubber
  tube (u-.5)*w,5+rise*u+sag*(1-4*u*(1-u)),0 radius .1
  for i n
    k = (i+rnd(.1,.9))/n
    bulb .8..1.6 lumens 2..18 kelvin 2200..2900 at (k-.5)*w,rise*k+sag*(1-4*k*(1-k))+rnd(0,4),rnd(-3,3)
