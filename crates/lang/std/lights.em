// Fixtures for the `light` statement. Each is modelled where it stands: the
// subject is at the origin, the fixture behind it and facing it (+z), at its
// natural size and distance. `light softbox left` turns it around the subject.
// Only the proportions between its lamps matter, since the statement sets the
// strength. A fixture with a setting called `up` hangs that many degrees above
// the middle of the subject; one without stands on the same table or floor. One
// with a setting called `unseen` is only shown by mirrors, or behind the subject.

// --- For the studio

// What a plain `light` is: a large soft source that the camera never sees.
fixture softlight up=38
  panel 72,86 nits 1000 kelvin 5200 fade .6 hidden at 0,-43,-130

// What a photographer lights things with: cloth stretched over a black box.
fixture softbox w=70 h=95 up=38 unseen=1 : matte color=#0b0b0c
  panel w,h nits 1000 kelvin 5400 fade .65 at 0,-h/2,-130
  for i 2
    box 2.4,h+4.8,7 round .4 at (i-.5)*(w+2.4),-h/2-2.4,-128
    box w,2.4,7 round .4 at 0,(i-.5)*(h+2.4)-1.2,-128

// A long, narrow softbox: it draws a line of light on whatever is glossy.
fixture strip w=16 h=130 up=30 unseen=1
  softbox w=w h=h

// A shallow white bowl for portraits and food; the disc in front of its lamp
// leaves a ring.
fixture dish up=45 unseen=1 : matte color=#0c0c0d
  panel 56,56 round nits 1000 kelvin 5500 at 0,-28,-110
  lathe 0,0 9,0 9,1 0,1 tilt 90,0 at 0,0,-103
  lathe 28,0 30,5 28.5,5 28,1 smooth tilt 90,0 at 0,0,-109

// --- Daylight

// A window for a place that has none where it is wanted. The sky is brighter
// towards the top, trees cover its lower part, curtains hang to both sides.
fixture window w=130 h=160 cols=3 rows=3 unseen=1 : paint color=#e8e6e0
  for i 4
    panel w*1.5,h*.32 nits 420+i*330 kelvin 5600+i*500 at 0,(i-.6)*h*.32,-215
  for i 9
    bush h=60..105 coarse=4 kinds=3 at (i-4)*w*.17+rnd(-8,8),-40,-198+rnd(-6,6)
  casement w=w h=h cols=cols rows=rows at 0,8,-170
  drapes 40 h+32 at -w*.5-6,-18,-158
  drapes 34 h+32 at w*.5+10,-18,-158

// --- Lamps

// A paper lantern: a ball of paper over bamboo hoops.
fixture lantern r=19 up=28 : bamboo
  bulb r lumens 800 kelvin 2700 at 0,-r,-115
  for i 7
    y = (i-3)*r*.27
    tube sqrt(r*r-y*y)*1.006*sin(u*6.2832),y,sqrt(r*r-y*y)*1.006*cos(u*6.2832)-115 radius .12 seg 6

// The desk lamp of the library, switched on.
fixture desklamp
  lamp h=46 turn 90 at 0,0,-40

// Small bulbs on two strings, one behind the other.
fixture garland n=14 w=230 sag=30
  fairylights n=n w=w sag=sag rise=16 at 0,16,-130
  fairylights n=n w=w*1.2 sag=sag rise=30 turn 180 at 20,30,-175

// A row of `n` burning candles.
fixture candles n=5
  for i n
    candle 6..15 r=2.6..3.6 at (i-(n-1)/2)*9+rnd(-1.5,1.5),0,-52+rnd(-8,8)

// A brass chandelier with `n` bulbs like candles, hanging from above.
fixture chandelier n=7 up=62 : brass
  for i n
    a = i*6.2832/n
    tube 34*u*sin(a),132-16*sin(u*3.1416)+4*u,-70+34*u*cos(a) radius .7 seg 8
    cyl 1.1 9 candlewax at 34*sin(a),136,-70+34*cos(a) seg 20
    bulb 1.5 lumens 300 kelvin 2550 at 34*sin(a),146.6,-70+34*cos(a)
  lathe 0,-9 3,-8 5,-3 2,2 1.5,10 3,14 1,18 1,80 0,80 smooth seg 32 at 0,130,-70

// A neon sign: glass tubes bent to a frame around an arrow.
fixture neon w=84 h=44 color=#ff4a2a up=16 : matte color=#161616
  for i 2
    panel w,1.7 nits 1000 color=color at 0,(i-.5)*h-.8,-150
    panel 1.7,h nits 1000 color=color at (i-.5)*w,-h/2,-150
  panel w*.6,1.7 nits 1000 color=color at -w*.04,-.8,-150
  for i 2
    panel 20,1.7 nits 1000 color=color tilt 0,0,(i*2-1)*40 at w*.2,(.5-i)*12.5,-150
  box w+8,h+8,2 round .5 at 0,-h/2-4,-158

// --- What shines by itself in a room

// A television: pictures that change now and then, and never stand quite still.
fixture tv w=112 h=63 : plastic color=#0a0a0b
  cut = cellid(floor(t*.45))
  panel w,h nits 200+500*cut+90*wobble(1.7) kelvin 5200+5200*cellid(floor(t*.45)+9) fade .3 at 0,4,-190
  box w+3,h+3,4 round .6 at 0,2.5,-192.6
  box 60,2,22 round .5 at 0,-2,-192

// An open fire: logs burning in a brick hearth.
fixture fireplace w=84 h=62 : brick
  for i 2
    box 26,h+30,34 round .5 at (i-.5)*(w+26),0,-205
  box w+52,26,34 round .5 at 0,h,-205
  box w,h,4 round 0 charcoal at 0,0,-224
  box w+70,5,44 round 1 oak at 0,h+26,-200
  for i 4
    cyl 5..7 w*.6 bark tilt 0,0,90 turn -20..20 at rnd(-5,5),4+floor(i/2)*10,-208+(i%2)*12
  for i 9
    bulb 2.5..6.5 lumens (40..160)*(1+.45*wobble(4..9)) kelvin 1750..2100 at (i-4)*7+rnd(-3,3),rnd(12,34),-203+rnd(-5,5)

// --- In the street

// A street lamp on its post, orange, more than 4 m high.
fixture streetlamp : iron
  cyl 7 440 top 4 at 0,0,-300
  tube 0,440,-300 0,462,-290 0,466,-262 0,462,-250 radius 2.6
  lathe 0,14 6,13 22,3 24,0 shell .6 smooth at 0,446,-250
  bulb 9 lumens 6000 kelvin 2100 at 0,436,-250

// A car that waits with its lights on.
fixture headlights : paint color=#1a1d22
  for i 2
    panel 19,19 round nits 1000 kelvin 4600 focus .25 at (i-.5)*128,54,-520
  box 178,44,60 round 12 at 0,34,-556
  box 140,36,60 round 16 at 0,76,-640
