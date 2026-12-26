// Places. A set stands on y = 0 around an empty middle, dressed on all sides
// because polished things reflect all of it. The camera usually looks from
// +z towards -z. `stand` is furniture for small subjects, left out when the
// film brings its own. `lux` is what the set's light gives the subject.

// No place at all: an even, dim glow from everywhere.
set void

// The living room that others build on, without the light outside: a tall
// window in the left wall, a door behind the camera, and along the dark wall
// opposite to it, low, where a camera looking down on a table sees them,
// lamps, books and plants.
set parlour lux=400 shade=350
  box 1200,4,1200 round 0 floorboards at 0,-4,60
  box 480,4,760 round 0 paint color=#e4e2dc at 60,260,0
  _holedwall w=760 x=35 hw=150 hh=165 sill=82 paint color=#dad7cf turn -90 at -172,0,10
  box 480,260,12 round 0 paint color=#3a444a at 60,0,-346
  box 12,260,760 round 0 paint color=#cfcbc2 at 296,0,0
  _holedwall w=480 x=-60 hw=70 hh=205 sill=2 paint color=#c9c4b9 turn 180 at 60,0,380
  casement 150 165 cols=3 rows=3 paint color=#eceae4 turn -90 at -176,82,-25
  drapes 46 200 turn -90 at -162,52,-116
  drapes 34 200 turn -90 at -162,52,64
  sideboard h=34 paint color=#46524c at -20,0,-318
  tablelamp shade=shade at -86,34,-316
  bookrow 9 at -40,34,-314
  _shelfthings 3 at 14,34,-316
  picture 90 64 at -30,112,-338
  potplant at -132,0,-262
  fairylights 5 w=60 sag=16 rise=34 turn 60 at -124,13,-240
  fairylights 8 w=190 sag=18 rise=14 turn 164 at 36,9,-280
  sofa color=#a89f92 turn -38 at 196,0,-232
  cushion color=#b0793a turn -30 at 158,53,-203
  cushion color=#5f7484 turn -46 at 222,53,-250
  box 210,1,150 round 0 rug at 90,0,-190
  // Behind the camera, for whatever mirrors it.
  floorlamp shade=shade at 236,0,150
  shelves 120 210 turn -90 at 276,0,230
  picture 50 70 turn 180 at -90,110,373

// Where a film is that names no place and no light. The big window, slightly
// behind the table, faces away from the sun; the door to a bright balcony
// softens the shadows.
set room lux=1400
  stand = table walnut
  sun front right 38
  sky clear hazy
  parlour shade=1200
  panel 68,203 nits 2800 kelvin 5400 turn 180 at 120,3,389
  for i 3
    box 4,205,5 round .4 paint color=#eceae4 at 88+i*32,2,383
    box 70,4,5 round .4 paint color=#eceae4 at 120,2+i*100.5,383
  drapes 30 222 turn 180 at 164,6,366
  drapes 24 222 turn 180 at 74,6,366
  // The floors above and the houses beside. Trees behind them stand in their
  // shade: in the sun they would be a light that nothing in here can aim at.
  box 480,1300,2600 round 0 paint color=#b9b2a4 at 60,264,700
  // Trees outside.
  for i 7
    tree h=420..640 coarse=3 kinds=3 at -960+rnd(-160,160),-120,(i-3)*230

// Where a film is that sets up its own lights: the same room at dusk, dim
// enough to leave them the work.
set den lux=400
  stand = table oak
  sun dusk back left
  parlour
  casement 70 205 cols=2 rows=2 paint color=#eceae4 turn 180 at 120,2,384
  drapes 96 222 turn 180 at 120,6,366

set livingroom
  room

// In the morning. The window over the sink is to the left; low sun comes in
// there and crosses the worktop, cut up by the bars. The oven is on.
set kitchen lux=1300
  stand = units 200 h=88 d=86 n=3 slab=marble paint color=#2f3b46
  sun around -108 up 20
  sky clear
  box 1200,4,1200 round 0 tile square=30 color=#8d5a43 at 0,-4,0
  box 560,4,760 round 0 paint color=#e6e3dc at 60,255,0
  _holedwall w=760 h=255 x=20 hw=170 hh=112 sill=106 paint color=#dcd8cd turn -90 at -205,0,0
  casement 170 112 cols=3 rows=2 paint color=#efede8 turn -90 at -209,106,-20
  box 560,255,12 round 0 tile square=11 color=#c9d0c8 at 60,0,-336
  box 12,255,760 round 0 paint color=#d9c9ab at 336,0,0
  box 560,255,12 round 0 paint color=#cfc8b9 at 60,0,386
  units 250 n=4 at -72,0,-298
  oven at 86,0,-300
  units 150 n=2 at 194,0,-298
  units 380 n=6 turn -90 at -172,0,30
  board turn 8 tilt -76,0 at -98,91,-318
  kettle at -52,90,-296
  jar at -20,90,-304
  jar h=17 at -8,90,-300
  jug yellow at 24,90,-302
  bowl r=13 h=9 at 132,90,-296
  for i 6
    ball 3.8 seg 20 glossy color=#d9731a at 132+rnd(-7,7),94+rnd(0,5),-296+rnd(-7,7)
  potplant h=52 n=18 at 214,90,-306
  drapes 30 56 matte color=#8c5a4c at 42,14,-260
  box 12,52,.6 round 0 linen color=#a89a78 at 118,14,-264
  basket r=17 h=26 at -166,0,-228
  pendant at -46,186,-30
  pendant at 52,182,-22
  panel 90,190 nits 1100 kelvin 5300 turn 180 at 190,8,378
  for i 2
    box 5,205,6 round .4 paint color=#efede8 at 145+i*90,2,374
  box 96,5,6 round .4 paint color=#efede8 at 190,100,374
  chair turn 160 at 90,0,250
  for i 6
    tree h=380..560 coarse=3 kinds=3 at -860+rnd(-160,160),-120,(i-3)*220

// Books to the ceiling, an armchair, a fire. An overcast day in the window to
// the right.
set study lux=700
  stand = table 170 84 mahogany
  sky overcast
  box 1200,4,1200 round 0 floorboards color=#5d412c at 0,-4,0
  box 560,4,700 round 0 paint color=#d8d2c4 at -40,270,0
  _holedwall w=700 h=270 x=10 hw=120 hh=175 sill=70 paint color=#8d9a86 turn 90 at 190,0,0
  casement 120 175 cols=2 rows=4 paint color=#e6e3da turn 90 at 194,70,10
  drapes 44 214 matte color=#7a4a34 turn 90 at 180,50,-64
  drapes 44 214 matte color=#7a4a34 turn 90 at 180,50,86
  box 560,270,12 round 0 paint color=#46544a at -40,0,-336
  box 12,270,700 round 0 paint color=#8d9a86 at -318,0,0
  box 560,270,12 round 0 paint color=#8d9a86 at -40,0,350
  shelves 130 250 rows=7 at -74,0,-312
  shelves 130 250 rows=7 at 60,0,-312
  sofa w=98 leather turn 34 at -206,0,-216
  floorlamp at -262,0,-262
  sideboard 90 h=60 d=34 doors=2 at 160,0,-300
  tablelamp at 150,60,-300
  bookrow 6 at 184,60,-298
  box 250,1,170 round 0 rug color=#6e2f2a at -60,0,-190
  box 44,26,34 round .6 walnut at -128,0,-236
  bookrow 7 tilt 0,0,0 at -128,26,-236
  potplant h=120 at 120,0,-250
  // The way out to the hall.
  panel 84,196 nits 2100 kelvin 5000 turn 180 at -120,6,342
  box 100,208,4 round .4 paint color=#e6e3da at -120,0,345
  // The fire, opposite the window.
  box 14,120,150 round .5 marble color=#b9b2a4 at -306,0,30
  box 20,72,80 round 0 matte color=#0c0a09 at -302,8,30
  for i 7
    bulb 2.5..6 lumens 60..220 kelvin 1800..2100 at -286,14+rnd(4,26),30+(i-3)*9
  picture 80 60 turn -90 at -298,150,30

// White tiles, a frosted window to the left, towels, a tub.
set bathroom lux=1100
  stand = units 150 h=84 d=54 n=2 slab=marble oak
  box 900,4,900 round 0 tile square=7 color=#3f4a4c at 0,-4,0
  box 440,4,620 round 0 paint color=#eceae4 at 20,250,0
  box 12,250,620 round 0 tile color=#dfe3e0 at -176,0,0
  box 440,250,12 round 0 tile color=#c7d6d0 at 20,0,-286
  box 12,250,620 round 0 tile color=#dfe3e0 at 236,0,0
  box 440,250,12 round 0 paint color=#cfcabd at 20,0,306
  panel 104,134 nits 2300 kelvin 6300 fade .35 turn -90 at -168,86,-10
  casement 110 140 cols=2 rows=2 paint color=#f0eee9 turn -90 at -165,83,-10
  // The tub, its rim just below the table.
  box 180,58,78 round 12 porcelain at -40,0,-236
  drapes 52 50 matte color=#b98a45 at -88,10,-193
  cyl 1.3 130 seg 14 brass at 62,0,-262
  cyl 9 3 top 7 seg 24 brass at 62,128,-250
  box 38,70,2 round .6 towel color=#d9d3c4 stripe=#2c4a5e at 150,60,-276
  box 38,54,2 round .6 linen color=#7d9a8c at 196,72,-276
  cyl 1.2 100 seg 12 brass tilt 0,0,90 at 222,131,-274
  stool h=44 at 112,0,-196
  candle at 108,44,-196
  candle 6 at 118,44,-200
  basket r=20 h=32 at 176,0,-220
  potplant h=70 n=22 at -140,0,-196
  pendant r=11 milk at 150,190,-150
  picture 40 50 turn -90 at 226,130,-60
  box 60,90,3 round .5 mirror turn 180 at 0,120,296
  tablelamp at 180,0,250

// Under the roof: light through a pane between the rafters and a small window
// in the gable, over things nobody has looked for in years.
set attic lux=500
  stand = table 140 80 planks worn
  sun left 52
  sky clear hazy
  box 700,4,900 round 0 planks color=#5a4228 at 0,-4,0
  // Two slopes of boards that meet above; the left one has a hole.
  group tilt 0,0,-38 at -250,40,0
    box 6,150,900 round 0 planks at 0,0,0
    box 6,190,900 round 0 planks at 0,240,0
    box 6,90,390 round 0 planks at 0,150,-255
    box 6,90,430 round 0 planks at 0,150,235
    for i 9
      box 12,430,9 round .4 pine color=#7a5a38 at 8,0,(i-4.5)*95+30
  group tilt 0,0,38 at 250,40,0
    box 6,430,900 round 0 planks at 0,0,0
    for i 9
      box 12,430,9 round .4 pine color=#7a5a38 at -8,0,(i-4.5)*95+30
  for i 2
    box 12,46,900 round 0 plaster at (i*2-1)*254,-2,0
  _holedwall w=520 h=330 x=60 hw=64 hh=84 sill=34 planks color=#6b5136 at 0,0,-330
  casement 64 84 cols=2 rows=2 planks at 60,34,-334
  box 520,330,12 round 0 planks color=#6b5136 at 0,0,330
  // Forgotten things.
  box 96,52,54 round 2 leather color=#4a2f1d at -90,0,-232
  box 100,6,58 round 2 brass worn at -90,30,-232
  parcel 62 44 46 turn 12 at 148,0,-250
  parcel 44 30 34 turn -8 at 140,44,-250
  sofa w=100 linen color=#cfc7b4 turn -30 at 200,0,-120
  picture 70 52 tilt -12,0 turn 6 at -20,0,-300
  picture 44 60 tilt -14,0 turn -8 at 14,0,-290
  lamp h=52 lit=0 at -100,58,-236
  bookrow 9 at -70,58,-228
  basket r=22 h=34 at 20,0,-250
  floorlamp at 214,0,-250
  chair turn 40 at -190,0,-150
