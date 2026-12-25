// Places. A set stands on y = 0 around an empty middle, dressed on all sides
// because polished things reflect all of it. The camera usually looks from
// +z towards -z. `stand` is furniture for small subjects, left out when the
// film brings its own. `lux` is what the set's light gives the subject.

// No place at all: an even, dim glow from everywhere.
set void

mat paint color=#d8d2c6
  color = color*(1+.04*fbm(p*.03,3))
  rough = .62
  bump = .004*fbm(p*1.5,3)

mat floorboards color=#7a5a3c w=13
  i = floor(p.x/w)
  j = floor(p.z/190+cellid((i,3,1))*7)
  e = min(min(fract(p.x/w),1-fract(p.x/w))*w,min(fract(p.z/190+cellid((i,3,1))*7),1)*190)
  g = fbm((p.x*.5+i*9,1,p.z*.02+j*5),4)
  color = color*(.72+.5*cellid((i*3,j*5,2)))*(1+.25*g)*smooth(0,.25,e)
  rough = .34+.12*g

mat sheer
  color = rgb(.86,.85,.82)
  rough = .9
  through = .55
  opacity = .72
  thin = 1

mat leaves color=#5d7a35
  c = cellid(p*.09)
  color = color*(.5+c)*(1+.3*fbm(p*.02,2))
  rough = .5
  through = .45
  opacity = step(fbm(p*.045,4)*.8+cells(p*.11)*.6,.36)
  thin = 1

// A wall seen from its +z side, with a hole of size hole at x, sill.
def holedwall w=400 h=260 hw=110 hh=150 x=0 sill=86 d=16 : paint
  box w/2+x-hw/2,h,d round 0 at -w/2+(w/2+x-hw/2)/2,0,-d/2
  box w/2-x-hw/2,h,d round 0 at w/2-(w/2-x-hw/2)/2,0,-d/2
  box hw,sill,d round 0 at x,0,-d/2
  box hw,h-sill-hh,d round 0 at x,sill+hh,-d/2

// Window frame with glazing bars, seen from inside; the light comes through
// an opening in its plane.
def casement w=110 h=150 cols=2 rows=3 : paint
  for i 2
    box 6,h,8 round .5 at (i-.5)*(w-6),0,0
    box w,6,8 round .5 at 0,i*(h-6),0
  for i cols-1
    box if(cols<3,6,2.6),h,5 round .4 at ((i+1)/cols-.5)*(w-6),0,0
  for i rows-1
    box w,2.6,4 round .3 at 0,(i+1)*h/rows-1.3,0
  box w+16,3.5,20 round .8 at 0,-3.5,8
  opening w,h at 0,0,-3

def drape w=50 h=190 fold=1 : sheer
  height w,h (sin(p.x*.62+sin(p.z*.02+2)*.8)*2.2+sin(p.x*1.31+1)*1.1)*fold res 1.6 tilt 90,0 at 0,h/2,0

def shelfthings n=7
  for i n
    if rnd()>.35
      cyl 2..5 8..24 stoneware color=hsv(rnd(),.25,.45) at (i-(n-1)/2)*15+rnd(-3,3),0,rnd(-2,2)
    else
      box 5..10,14..22,9..13 matte color=hsv(rnd(.02,.12),.4,.3) at (i-(n-1)/2)*15,0,0

// Where a film is that names no place and no light: a living room with a
// tall window to the left, slightly behind the table, late in the morning.
set room lux=900
  stand = table oak
  sun back left 24
  sky clear
  // Shell.
  box 1200,4,1200 round 0 floorboards at 0,-4,60
  box 560,4,760 round 0 paint at 40,262,0
  holedwall w=760 x=48 hh=160 paint color=#b9ab95 turn -90 at -200,0,10
  box 560,262,12 round 0 paint color=#4b3c31 at 40,0,-346
  box 12,262,760 round 0 paint color=#8d7b66 at 316,0,0
  box 560,262,12 round 0 paint color=#a08c74 at 40,0,386
  casement 110 160 paint color=#e6e2d8 turn -90 at -204,86,-38
  drape 42 200 turn -90 at -191,58,-108
  drape 34 200 turn -90 at -191,58,30
  // Trees outside.
  for i 7
    ball 100 seg 40 leaves size 1.2..1.9 at -900+rnd(-200,200),rnd(-60,140),(i-3)*230
  // Along the back wall.
  box 150,72,42 round .6 walnut at 95,0,-316
  shelfthings 6 at 80,72,-316
  box 70,95,2.5 round .3 walnut at -40,120,-338
  cyl 13 34 top 10 sheer at 150,108,-316
  bulb 3 lumens 600 kelvin 2600 at 150,116,-316
  cyl 1.2 36 steel at 150,72,-316

// Where a film is that sets up its own lights: the same kind of room in the
// evening, dim enough to leave them the work.
set den lux=1500
  stand = table oak
  sky overcast
  box 1200,4,1200 round 0 floorboards color=#5a4030 at 0,-4,60
  box 560,4,760 round 0 paint color=#8a8074 at 40,262,0
  box 12,262,760 round 0 paint color=#5a4a3c at -206,0,0
  box 560,262,12 round 0 paint color=#3b2f27 at 40,0,-346
  box 12,262,760 round 0 paint color=#5a4a3c at 316,0,0
  box 560,262,12 round 0 paint color=#4a3d33 at 40,0,386
  for i 16
    bulb 1.6..2.4 lumens 40..130 kelvin 2300..2900 at -150+i*26+rnd(-6,6),195-18*sin(pi*fract(i/5.3))+rnd(-5,5),-300+rnd(-20,40)
