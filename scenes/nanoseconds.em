// A lamp goes out over a table, and in the mirror behind it still burns; then it goes on
// again, and in the mirror it is still dark. A second is a nanosecond: light goes 30 cm.
sun up -4.9 left
sky clear
look white 3250K contrast .85
sound clock

def barelamp cord=120 : rubber
  tube 0,9,0 .4,cord*.5,.3 0,cord,0 radius .28
  lathe 0,9.4 1.2,9.2 1.75,8 1.8,2.9 1.6,2.7 smooth seg 32 plastic color=#14110f
  bulb 3.4 lumens 700 kelvin 2650 at 0,-3.4,0

def switch run=110 : plastic color=#e9e6dc
  box 8,8,.9 round .35 at 0,0,.45
  box 3.4,5.6,.6 round .2 tilt -5,0 at 0,1.2,1
  tube 0,-.2,.5 .1,-run*.5,.5 0,-run,.5 radius .45

// 3 m wide and 2.25 m deep; the wall with the mirror stands at z=0. The window and what
// else is behind the lens is seen in the mirror.
def walls : paint color=#dcd2bd
  box 340,4,300 round 0 tile square=30 color=#7d5644 at 0,-4,110
  box 340,4,300 round 0 paint color=#e6e3dc at 0,250,110
  box 310,250,10 round 0 at 0,0,-5
  box 10,250,235 round 0 paint color=#e6e0d2 at -160,0,112
  box 10,250,235 round 0 paint color=#e6e0d2 at 160,0,112
  _holedwall w=310 h=250 x=69 hw=100 hh=120 sill=90 paint color=#dcd2bd turn 180 at 0,0,225
  casement 100 120 cols=2 rows=1 paint color=#efede8 turn 180 at -69,90,233
  box 94,114,.4 window round 0 at -69,93,241
  box 12000,4,14000 round 0 soil at 0,-94,8000
  picture 36 46 at 28,122,223 turn 180
  chair turn 180 at 4,0,112
  chair turn 250 at 66,0,162
  switch at 101,112,0
walls at 0,0,0

box 92,98,3 round .4 oak at 4,74,1.6
glass = box 84,90,.6 round 0 mirror at 4,78,3.4
t = table 170 76 oak at -20,0,44
bowl r=11 h=7.5 porcelain at -62,74,38
orange at -65.5,78.2,40.6
orange at -58.2,78.6,37.2
lemon at -61.4,82.3,36.6
bottle full .5 at 38,74,26
tumbler with water 70% at 4,74,46
board 34 22 turn -14 at -26,74,58
bread at -28,76.1,58 turn 60
napkin turn 24 at 14,74,66
mug red at 34,74,52
barelamp at -38,128,56

camera 22mm f11 from 40,118,185 on glass shift .04,.05
shot 12s
  flight 1ns off after 1s
  sound clink stone 1s
  look ev key(6,0, 12,.4)
  title "1 second = 1 nanosecond" top right small 1.4..5s
shot 18s
  flight 1ns
  sound clink stone 0s
shot 18s
  flight 1ns
  haze 30m
  sound clink stone 0s
