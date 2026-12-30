// Places. A set stands on y = 0 around an empty middle, dressed on all sides
// because polished things reflect all of it. The camera usually looks from
// +z towards -z. `stand` is furniture for small subjects, left out when the
// film brings its own. `lux` is what the set's light gives the subject.

// No place at all: an even, dim glow from everywhere.
set void

// The living room that others build on, without the light outside: a tall
// window in the left wall and, along the dark wall opposite to the camera, low,
// where one that looks down on a table sees them, lamps, books and records.
set parlour lux=400 shade=350
  box 1200,4,1300 round 0 floorboards at 0,-4,60
  box 480,4,760 round 0 paint color=#e4e2dc at 60,260,0
  _holedwall w=760 x=-20 hw=150 hh=165 sill=82 paint color=#dad7cf turn -90 at -172,0,10
  box 480,260,12 round 0 paint color=#46545a at 60,0,-346
  box 480,9,3 round .5 paint color=#5a686d at 60,0,-339
  box 12,260,760 round 0 paint color=#cfcbc2 at 296,0,0
  box 480,260,12 round 0 paint color=#c9c4b9 at 60,0,386
  casement 150 165 cols=3 rows=3 paint color=#eceae4 turn -90 at -176,82,30
  drapes 46 200 turn -90 at -162,52,-64
  drapes 34 200 turn -90 at -162,52,122
  // Along the far wall, low enough for a camera at the table to see it.
  sideboard 170 h=42 d=40 oak at -50,0,-316
  bookrow 9 at -112,42,-318
  picture 34 44 tilt -9,0 turn 4 at -66,42,-326
  _shelfthings 2 at -36,42,-310
  tablelamp shade=shade at 14,42,-312
  picture 90 64 at -40,120,-338
  potplant h=104 coarse=2 at 128,0,-306
  sofa color=#948d6b turn 40 at 196,0,-214
  cushion color=#b0793a turn 44 at 168,42,-180
  cushion color=#5f7484 turn 34 at 226,42,-216
  floorlamp shade=shade at 262,0,-306
  box 230,1,170 round 0 rug at 60,0,-170
  _crate at 26,1,-236 turn 12
  _crate 15 at 72,1,-222 turn -9
  shelves 100 200 turn 90 at -156,0,-262
  // Behind the camera, for whatever mirrors it.
  shelves 120 210 turn -90 at 276,0,230
  picture 50 70 turn 180 at -90,110,373

// A living room by day: here a film plays that names no place and no light. All
// light comes from the big window to the left, so that everything has a lit and
// a dark side.
set room lux=800
  stand = table walnut
  // Low, past the corner of the house next door and through the tree before
  // the window: it reaches the far wall and nothing on the table.
  sun around -35 up 13
  sky clear
  parlour shade=100
  box 420,520,1 round 0 _leaves turn 35 at -560,-60,560
  // The house next door, and the trees that stand in its shade.
  box 2600,1500,40 round 0 paint color=#b9b2a4 at -2230,-120,920
  for i 7
    tree h=420..640 coarse=3 kinds=3 at -960+rnd(-160,160),-120,(i-3)*230

// The same room at dusk: here a film plays that sets up its own lights. It is
// dim enough to leave them the work.
set den lux=400
  stand = table oak
  sun dusk back left
  parlour
  tablelamp h=36 shade=300 at 72,33,-222
  fairylights 9 w=190 sag=26 rise=-16 turn 14 at 50,62,-206
  fairylights 9 w=130 sag=14 rise=26 turn 24 at 30,52,-262
  fairylights 9 w=120 sag=10 rise=-22 turn -30 at -92,58,-268

// The same as `room`.
set livingroom
  room

// In the morning. The window over the sink is to the left; low sun comes in
// there and crosses the worktop, cut up by the bars. The oven is on.
set kitchen lux=1300
  stand = units 200 h=88 d=86 n=3 slab=marble paint color=#2f3b46
  sun around -108 up 20
  sky clear hazy
  box 1200,4,1200 round 0 tile square=30 color=#8d5a43 at 0,-4,0
  box 560,4,760 round 0 paint color=#e6e3dc at 60,255,0
  // Two windows: one lights the worktop, one the far end of the room.
  _holedwall w=530 h=255 x=135 hw=170 hh=112 sill=106 paint color=#dcd8cd turn -90 at -205,0,115
  casement 170 112 cols=3 rows=2 paint color=#efede8 turn -90 at -209,106,-20
  _holedwall w=230 h=255 x=10 hw=110 hh=130 sill=92 paint color=#dcd8cd turn -90 at -205,0,-265
  casement 110 130 cols=2 rows=2 paint color=#efede8 turn -90 at -209,92,-275
  box 560,255,12 round 0 tile square=11 color=#c9d0c8 at 60,0,-336
  box 12,255,760 round 0 paint color=#d9c9ab at 336,0,0
  box 560,255,12 round 0 paint color=#cfc8b9 at 60,0,386
  units 230 n=4 paint color=#a9b09c at -88,0,-298
  oven at 58,0,-300
  units 90 n=2 paint color=#a9b09c at 133,0,-298
  units 380 n=6 paint color=#a9b09c turn -90 at -172,0,30
  // The larder, and a shelf over the worktop.
  box 74,214,60 round .5 paint color=#98a28e at 216,0,-300
  box 35,150,2 round .4 paint color=#9fa896 at 197.5,58,-269
  box 35,150,2 round .4 paint color=#9fa896 at 234.5,58,-269
  box 190,3,24 round .3 oak at -60,124,-318
  _crockery 84 at -104,127,-318
  jar at -46,127,-318
  jar h=17 at -34,127,-316
  _crockery 48 at 6,127,-318
  board turn 8 tilt -76,0 at -128,91,-318
  _utensils at -96,90,-306
  kettle at -62,90,-296
  jar h=17 at -22,90,-302
  jug yellow at 6,90,-300
  bottle at 22,90,-312
  pot at 58,89,-296
  bowl r=13 h=9 at 116,90,-292
  for i 6
    ball 3.8 seg 20 glossy color=#d9731a at 116+rnd(-7,7),94+rnd(0,5),-292+rnd(-7,7)
  potplant h=46 coarse=2 at 158,90,-308
  drapes 26 52 matte color=#8c5a4c at 42,16,-263
  pendant at -46,186,-30
  pendant at 52,182,-22
  panel 90,190 nits 1100 kelvin 5300 turn 180 at 190,8,378
  for i 2
    box 5,205,6 round .4 paint color=#efede8 at 145+i*90,2,374
  box 96,5,6 round .4 paint color=#efede8 at 190,100,374
  chair turn 160 at 90,0,250
  // Where breakfast is had: in the sun of the second window.
  cafetable r=38 slab=birch at 64,0,-182
  jug h=19 color=#7b8f96 at 76,74.4,-196
  mug color=#9a6a4c at 50,74.4,-178
  chair turn 34 at 112,0,-226
  chair turn -52 at 10,0,-214
  for i 6
    tree h=380..560 coarse=3 kinds=3 at -860+rnd(-160,160),-420,(i-3)*220

// Books to the ceiling, an armchair, a fire. An overcast day in the window to
// the right.
set study lux=700
  stand = table 170 84 mahogany
  sky overcast
  box 1200,4,1300 round 0 floorboards color=#5d412c at 0,-4,0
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
  sofa w=98 leather turn -34 at -206,0,-216
  floorlamp at -262,0,-262
  sideboard 90 h=60 d=34 doors=2 at 160,0,-300
  tablelamp at 150,60,-300
  bookrow 6 at 184,60,-298
  box 250,1,170 round 0 rug color=#6e2f2a at -60,0,-190
  box 44,26,34 round .6 walnut at -128,0,-236
  bookrow 7 tilt 0,0,0 at -128,26,-236
  potplant h=120 coarse=2 at 120,0,-250
  // Beams, and behind the camera more books: polished things mirror them.
  for i 5
    box 560,20,20 round .5 walnut at -40,250,-288+i*140
  shelves 130 236 rows=7 turn 180 at 22,0,318
  shelves 130 236 rows=7 turn 180 at -250,0,318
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
  potplant h=70 coarse=2 at -140,0,-196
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
