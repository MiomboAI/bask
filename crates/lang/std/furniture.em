// Furniture and fittings for the sets. They are seen from afar, mostly out of
// focus or bent in glass, so size, colour and outline count. Low things
// matter most: a camera that looks down on a table sees the lowest metre of
// the wall behind it.

mat floorboards color=#7a5a3c w=13
  stock = .65,3,14
  i = floor(p.x/w)
  j = floor(p.z/190+cellid((i,3,1))*7)
  e = min(min(fract(p.x/w),1-fract(p.x/w))*w,min(fract(p.z/190+cellid((i,3,1))*7),1)*190)
  g = fbm((p.x*.5+i*9,1,p.z*.02+j*5),4)
  color = color*(.72+.5*cellid((i*3,j*5,2)))*(1+.25*g)*smooth(0,.25,e)
  rough = .34+.12*g

mat rug color=#8c3f33 ground=#c9b48f
  a = abs(p.x)%24-12
  b = abs(p.z)%24-12
  d = abs(a)+abs(b)
  color = mix(color,ground,step(d,8)+step(10,d)*step(d,11.5))*(.8+.35*fbm(p*.4,3))
  rough = .95
  sheen = .6

mat sheer
  color = rgb(.86,.85,.82)
  rough = .9
  through = .55
  opacity = .72
  thin = 1

mat foliage color=#4d6b2e
  color = color*(.55+.9*cellid(p*.09))*(1+.3*fbm(p*.02,2))
  rough = .5
  through = .4
  thin = 1

mat crown : foliage color=#5d7a35
  opacity = step(fbm(p*.045,4)*.8+cells(p*.11)*.6,.36)

// Lit from within, brightest where the bulb is.
mat lampshade nits=1400 mid=11
  stock = .3,1,2
  color = #e9d3b0
  rough = .9
  glow = kelvin(2600)*nits*(.45+.55*exp(-((p.y-mid)/9)*((p.y-mid)/9)))

// --- Walls and windows

// A wall seen from its +z side, with a hole of size hw,hh at x,sill.
def holedwall w=400 h=260 hw=110 hh=150 x=0 sill=86 d=16 : paint color=#d8d2c6
  box w/2+x-hw/2,h,d round 0 at -w/2+(w/2+x-hw/2)/2,0,-d/2
  box w/2-x-hw/2,h,d round 0 at w/2-(w/2-x-hw/2)/2,0,-d/2
  if sill>0
    box hw,sill,d round 0 at x,0,-d/2
  box hw,h-sill-hh,d round 0 at x,sill+hh,-d/2

// Window frame with glazing bars, seen from inside; the light comes through
// an opening in its plane.
def casement w=110 h=150 cols=2 rows=3 : paint color=#d8d2c6
  for i 2
    box 6,h,8 round .5 at (i-.5)*(w-6),0,0
    box w,6,8 round .5 at 0,i*(h-6),0
  for i cols-1
    box if(cols<3,7,2.6),h,5 round .4 at ((i+1)/cols-.5)*(w-6),0,0
  for i rows-1
    box w,2.6,4 round .3 at 0,(i+1)*h/rows-1.3,0
  box w+16,3.5,20 round .8 at 0,-3.5,8
  opening w,h at 0,0,-3

def drape w=50 h=190 fold=1 : sheer
  height w,h (sin(p.x*.62+sin(p.z*.02+2)*.8)*2.2+sin(p.x*1.31+1)*1.1)*fold res 1.6 tilt 90,0 at 0,h/2,0

def picture w=60 h=45 color=#7d8a86 : walnut
  box w,h,2.4 round .3
  box w-7,h-7,.4 round 0 paper color=#e4dfd3 at 0,3.5,1.1
  box w-22,h-20,.4 round 0 paint color=color at 0,10,1.3

// --- Seats

def chair h=84 : oak
  box 43,3.5,42 round 1.2 at 0,43,0
  for i 4
    cyl 1.5 44 round 0 seg 14 at (i%2-.5)*35,0,(floor(i/2)-.5)*34
  for i 6
    cyl .8 h-48 round 0 seg 10 at (i-2.5)*6.4,45,-18.5
  box 42,6,2.4 round 1 at 0,h-6,-18.5

def sofa w=190 : linen
  box w,22,86 round 4 at 0,14,0
  box w,48,24 round 9 at 0,34,-32
  for i 2
    box 21,44,86 round 8 at (i-.5)*(w-21),14,0
    box (w-44)/2,17,62 round 6 at (i-.5)*(w-43)/2,35,10
    cyl 2.4 14 walnut at (i-.5)*(w-24),0,36

def cushion size=44 : cloth
  box size,size,15 round 7 tilt -20 turn -25..25

// --- Cupboards and what stands on them

def sideboard w=180 h=46 d=40 doors=3 : walnut
  box w,h-11,d round .6 at 0,11,0
  for i 4
    cyl 1.6 11 top 2.2 at (i%2-.5)*(w-16),0,(floor(i/2)-.5)*(d-10)
  for i doors
    box w/doors-1.4,h-14.5,1.6 round .3 at (i+.5-doors/2)*w/doors,12.8,d/2
    ball 1 seg 16 brass at (i+.8-doors/2)*w/doors,h*.62,d/2+2

def volume kinds=9 : bookcloth
  box 2.2..3.6,18..25,13..17 round 0 color=hsv(rnd(),rnd(.15,.65),rnd(.12,.6))

def bookrow n=20
  for i n
    if rnd()>.1
      volume at (i+.5-n/2)*3.5,0,0 tilt 0,-3..3

def shelves w=90 h=190 d=28 rows=5 : walnut
  for i 2
    box 2.4,h,d round .2 at (i-.5)*(w-2.4),0,0
  box w-4,h,1 round 0 at 0,0,-d/2+.5
  for i rows+1
    box w-4,2.2,d round .2 at 0,i*(h-2.2)/rows,0
  for i rows
    bookrow floor((w-14)/3.5*rnd(.6,1)) at rnd(-6,2),i*(h-2.2)/rows+2.2,2

def shelfthings n=7
  for i n
    if rnd()>.35
      cyl 2..5 8..24 stoneware color=hsv(rnd(),.25,.45) at (i-(n-1)/2)*15+rnd(-3,3),0,rnd(-2,2)
    else
      box 5..10,14..22,9..13 matte color=hsv(rnd(.02,.12),.4,.3) at (i-(n-1)/2)*15,0,0

// --- Plants and lamps

def potplant h=95 n=30 : terracotta
  lathe 0,0 9,0 12,20 13,21 13,24 11.5,24 11.5,22 0,22
  for i n
    a = i*2.4+rnd(-.35,.35)
    r = rnd(8,26)
    ball 1 seg 12 foliage scale 5..8,.4,12..19 tilt -50..15 turn a*180/pi at sin(a)*r,rnd(34,h),cos(a)*r

def tablelamp h=46 : celadon
  lathe 0,0 6,0 7,1.5 4.5,4 7.6,11 7.4,15 3,21 1.2,23 1.2,h-18 0,h-18 smooth
  cyl 15 21 top 11 lampshade at 0,h-21,0
  bulb 2.4 lumens 320 kelvin 2650 at 0,h-25,0

def floorlamp h=152 : steel color=#2a2826
  cyl 13 2 round .4
  cyl .9 h-20 at 0,2,0
  cyl 21 25 top 16 lampshade mid=13 at 0,h-26,0
  bulb 2.6 lumens 520 kelvin 2650 at 0,h-18,0

// Small bulbs on a slack wire, no two alike. The right end is `rise` higher.
def fairylights n=12 w=150 sag=12 rise=0 : rubber
  tube (u-.5)*w,5+rise*u+sag*(1-4*u*(1-u)),0 radius .1
  for i n
    k = (i+rnd(.1,.9))/n
    bulb .8..1.6 lumens 6..60 kelvin 2200..2900 at (k-.5)*w,rise*k+sag*(1-4*k*(1-k))+rnd(0,4),rnd(-3,3)
