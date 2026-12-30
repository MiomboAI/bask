// A lamp goes on in a kitchen at dusk, and goes out again. A second of the film
// is a nanosecond, in which light goes 30 cm: it is seen on its way.
sun up -5.2 left
sky clear
look white 3250K contrast .85
sound clock

def barelamp cord=104 : rubber
  tube 0,7,0 .4,cord*.5,.3 0,cord,0 radius .28
  lathe 0,7.4 1.2,7.2 1.75,6 1.8,2.4 1.6,2.2 smooth seg 32 plastic color=#14110f
  bulb 3 lumens 700 kelvin 2650

// The room, 3.6 m wide, and trees across the field.
box 390,4,490 round 0 tile square=30 color=#7d5644 at 0,-4,-20
box 390,4,490 round 0 paint color=#e6e3dc at 0,262,-20
box 360,262,10 round 0 paint color=#dcd2bd at 10,0,-255
box 10,262,480 round 0 paint color=#e6e0d2 at 195,0,-20
box 360,262,10 round 0 paint color=#cfc8b9 at 10,0,220
_holedwall w=480 h=262 x=10 hw=130 hh=110 sill=98 paint color=#dcd2bd turn -90 at -170,0,-20
casement 130 110 cols=2 rows=2 paint color=#efede8 turn -90 at -170,98,-30
box 124,104,.4 window round 0 turn -90 at -178,101,-30
box 12000,4,14000 round 0 soil at -6500,-94,-4000
_crown 900 at -4100,-90,-3300
_crown 780 at -4000,-90,-3750

// Along the far wall.
units 268 n=4 paint color=#5f7568 at -34,0,-219
box 79,206,60 round .5 paint color=#96604e at 150,0,-220
box 37,192,2 round .4 paint color=#9c6452 at 130,8,-189
box 37,192,2 round .4 paint color=#9c6452 at 169.5,8,-189
box 74,94,3 round .4 oak at 32,110,-248.4
glass = box 66,86,.6 round 0 mirror at 32,114,-246.6
box 120,3,22 round .3 oak at -96,140,-239
_crockery 64 at -116,143,-239
jar at -68,143,-239
jar h=17 at -54,143,-239
_utensils at -146,90,-226
kettle at -84,90,-218
board turn 8 tilt -76,0 at -26,91,-240
_crockery 32 at 60,90,-226
jug yellow at 84,90,-222

// Behind the camera, seen in the mirror.
box 70,86,3 round .4 ebony at 12,108,213.2
box 62,78,.6 round 0 mirror at 12,112,211.3

t = table 136 80 oak at 0,0,20
bowl r=11 h=7.5 porcelain at -20,74,14
orange at -23.5,78.2,16.6
orange at -16.2,78.6,13.2
apple at -22,76.6,9
lemon at -19.4,82.3,12.6
bottle full .5 at 10,74,-2
tumbler with water 70% at 16,74,30
board 34 22 turn -14 at -36,74,42
bread at -38,76.1,42 turn 60
papers at 44,74,4 turn 24
mug blue at 46,74,30
chair turn 170 at -14,0,-46
chair turn 60 at 96,0,-8
barelamp at 0,156,20

camera 27mm f11 from 62,132,190 on glass shift .15,.22
shot 40s
  flight 1ns
  sound clink stone 0s
shot 45s
  flight 1ns off after 4s
  sound clink stone 4s
  look ev key(4,0, 14,0, 45,1)
shot 25s
  flight 1ns
  haze 30m
  sound clink stone 0s
