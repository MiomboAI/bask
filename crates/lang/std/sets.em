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
set parlour lux=400
  box 1200,4,1200 round 0 floorboards at 0,-4,60
  box 480,4,760 round 0 paint color=#e4e2dc at 60,260,0
  holedwall w=760 x=35 hw=150 hh=165 sill=82 paint color=#dad7cf turn -90 at -172,0,10
  box 480,260,12 round 0 paint color=#3a444a at 60,0,-346
  box 12,260,760 round 0 paint color=#cfcbc2 at 296,0,0
  holedwall w=480 x=-60 hw=70 hh=205 sill=2 paint color=#c9c4b9 turn 180 at 60,0,380
  casement 150 165 cols=3 rows=3 paint color=#eceae4 turn -90 at -176,82,-25
  drape 46 200 turn -90 at -162,52,-116
  drape 34 200 turn -90 at -162,52,64
  sideboard h=34 paint color=#46524c at -20,0,-318
  tablelamp at -86,34,-316
  bookrow 9 at -40,34,-314
  shelfthings 3 at 14,34,-316
  picture 90 64 color=#8a6f55 at -30,112,-338
  potplant at -132,0,-262
  fairylights 5 w=60 sag=16 rise=34 turn 60 at -124,13,-240
  fairylights 8 w=190 sag=18 rise=14 turn 164 at 36,9,-280
  sofa color=#a89f92 turn -38 at 196,0,-232
  cushion color=#b0793a at 150,50,-228
  cushion color=#5f7484 at 205,50,-262
  box 210,1,150 round 0 rug at 90,0,-190
  // Behind the camera, for whatever mirrors it.
  floorlamp at 236,0,150
  shelves 120 210 turn -90 at 276,0,230
  picture 50 70 color=#6f7f8c turn 180 at -90,110,373

// Where a film is that names no place and no light. The big window, slightly
// behind the table, faces away from the sun; the door to a bright balcony
// softens the shadows.
set room lux=1400
  stand = table walnut
  sun front right 38
  sky clear hazy
  parlour
  panel 68,203 nits 2800 kelvin 5400 turn 180 at 120,3,389
  for i 3
    box 4,205,5 round .4 paint color=#eceae4 at 88+i*32,2,383
    box 70,4,5 round .4 paint color=#eceae4 at 120,2+i*100.5,383
  drape 30 222 turn 180 at 164,6,366
  drape 24 222 turn 180 at 74,6,366
  // Trees outside.
  for i 7
    ball 100 seg 40 crown scale 1.2..1.9 at -900+rnd(-200,200),rnd(-60,100),(i-3)*230

// Where a film is that sets up its own lights: the same room at dusk, dim
// enough to leave them the work.
set den lux=400
  stand = table oak
  sun dusk back left
  parlour
  casement 70 205 cols=2 rows=2 paint color=#eceae4 turn 180 at 120,2,384
  drape 96 222 turn 180 at 120,6,366
