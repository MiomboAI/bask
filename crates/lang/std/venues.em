// Places to go out to, and to work in. See sets.em for how a set is made.

// By the front window of a café on an ordinary day, the counter at the far
// end: cakes under glass, lamps, bottles.
set cafe lux=1000
  stand = cafetable r=38 slab=oak
  sun front right 34
  sky partly overcast
  box 1600,4,1800 round 0 floorboards color=#6a4c35 at 0,-4,-200
  box 700,4,1200 round 0 paint color=#e6e0d3 at 160,300,-200
  _holedwall w=1200 h=300 x=-200 hw=310 hh=205 sill=48 paint color=#23332f turn -90 at -150,0,-200
  casement 310 205 cols=3 rows=2 paint color=#1d2a27 turn -90 at -154,48,0
  box 700,300,12 round 0 paint color=#2b3a36 at 160,0,-806
  box 12,300,1200 round 0 brick color=#a8988a mortar=#b5aa9c at 512,0,-200
  box 700,300,12 round 0 paint color=#c9c0ae at 160,0,400
  panel 190,210 nits 900 kelvin 5600 turn 180 at 230,4,392
  for i 3
    box 7,216,7 round .4 paint color=#1d2a27 at 133+i*97,2,386
  // The counter.
  units 330 h=100 d=70 n=5 slab=walnut paint color=#20443c at 60,0,-440
  pastrycase 150 at -20,100,-440
  box 62,44,46 round 2 steel brushed at 120,100,-444
  flasks 5 w=46 at 190,100,-440
  for i 4
    pendant at -70+i*88,168+rnd(-6,6),-430
  for i 3
    box 300,3,24 round .3 oak at 60,130+i*42,-780
    flasks 22 w=290 at 60,133+i*42,-780
    panel 290,3 nits 2600 kelvin 2700 at 60,126+i*42,-768
  box 150,90,2 round .4 matte color=#15191a at -40,170,-470
  // Other tables, with small lamps on them.
  for i 4
    cafetable r=34 slab=oak at -40+i*118,0,-190-(i%2)*120
    bulb 1.2 lumens 30 kelvin 2100 at -50+i*118,80,-184-(i%2)*120
    cyl 3.4 9 round .3 seg 24 window at -50+i*118,74,-184-(i%2)*120
    if i%2
      tablelamp h=32 at -20+i*118,74,-318
    chair turn rnd(-40,40) at -40+i*118+rnd(-8,8),0,-245-(i%2)*120
    chair turn 180+rnd(-30,30) at -36+i*118+rnd(-8,8),0,-130-(i%2)*120
  potplant h=130 coarse=2 at -108,0,-226
  sofa w=220 leather color=#5b3420 turn -90 at 470,0,-150
  picture 70 90 turn -90 at 504,120,-60
  picture 50 60 turn -90 at 504,130,-190
  // Across the street.
  box 20,900,3000 round 0 brick color=#8f6a55 at -1500,-20,0
  for i 21
    box 6,190,110 round 0 window at -1488,(floor(i/7))*290+60,(i%7-3)*260
  for i 5
    tree h=560..760 coarse=3 kinds=3 at -960+rnd(-80,80),0,(i-2)*420
  for i 3
    car lit=0 paint color=hsv(rnd(),.5,.3) at -640,0,(i-1)*560+rnd(-60,60)

// Late. Bottles in lit cupboards behind the bar, a sign, a lamp overhead.
set bar lux=90
  stand = box 320,110,64 round 1.2 walnut polished
  box 1400,4,1400 round 0 floorboards color=#33241a at 0,-4,100
  box 760,4,1000 round 0 paint color=#1d1a19 at 0,280,140
  box 760,280,12 round 0 brick color=#4a2a20 at 0,0,-250
  box 12,280,1000 round 0 paint color=#27201d at -380,0,140
  box 12,280,1000 round 0 paint color=#27201d at 380,0,140
  box 760,280,12 round 0 paint color=#27201d at 0,0,640
  // The cupboards: bottles before a pale light, below the edge of the bar.
  for i 3
    k = (i-1)*128
    panel 116,78 nits 45 kelvin 4000 fade .4 at k,16,-243
    flasks 13 w=114 at k,24,-222
    flasks 13 w=114 at k,65,-222
    box 118,1.4,30 round 0 window at k,63.5,-222
    for j 2
      box 7,98,44 round .4 ebony at k+(j*2-1)*62,0,-222
  box 400,5,50 round .6 ebony at 0,98,-222
  // Shelves in amber above.
  panel 380,84 nits 90 kelvin 2600 fade .5 at 0,112,-243
  for i 2
    flasks 26 w=360 at 0,108+i*46,-226
    box 384,2,26 round .3 ebony at 0,152+i*46,-228
  neon at 0,0,0
  pendant r=14 cord=70 power=1500 brass at -66,206,46
  pendant r=14 cord=70 brass at 190,210,30
  // Guests' side: candles on tables, the street through a window.
  for i 5
    cafetable r=30 slab=walnut at (i-2)*140+rnd(-20,20),0,330+(i%2)*120
    bulb .9 lumens 26 kelvin 2000 at (i-2)*140+rnd(-20,20),82,330+(i%2)*120
  for i 4
    stool h=76 at (i-1.5)*86,0,82
  panel 150,120 nits 26 kelvin 9000 turn 180 at -190,100,630
  casement 156 126 cols=3 rows=2 ebony turn 180 at -190,97,624
  floorlamp at 330,0,540

// A bench, tools on the wall, drawers, tubes overhead, a dusty window.
set workshop lux=700
  stand = box 200,88,80 round .8 pine scratched
  sky overcast
  box 1200,4,1200 round 0 concrete at 0,-4,0
  box 640,4,760 round 0 paint color=#b9b8b2 at 40,290,0
  _holedwall w=760 h=290 x=30 hw=180 hh=100 sill=112 brick color=#9a8f86 turn -90 at -210,0,0
  casement 180 100 cols=5 rows=3 steel worn turn -90 at -214,112,-30
  box 640,290,12 round 0 brick color=#8f8780 at 40,0,-346
  box 12,290,760 round 0 paint color=#a9ada6 at 356,0,0
  box 640,290,12 round 0 paint color=#c9ccc6 at 40,0,386
  panel 220,190 nits 420 kelvin 6200 turn 180 at 150,4,378
  tubelight turn 6 at -50,206,-30
  tubelight at 70,240,170
  // Tools on a board.
  box 230,96,2.4 round .2 planks color=#8a7350 at -50,96,-337
  for i 13
    box 2..4,22..44,1.6 round .5 steel at -150+i*16,120+rnd(0,22),-334
    box 3..5,10..14,3 round 1.2 oak color=hsv(rnd(.01,.1),.7,.3) at -150+i*16,108+rnd(0,8),-333
  // A chest of drawers, tins, a vice, timber.
  box 96,92,48 round 1.6 enamel color=#a3231b at -92,0,-310
  for i 5
    box 90,13,2 round .5 enamel color=#8f1d17 at -92,8+i*16.5,-285
    box 60,1.6,2.4 round .5 steel at -92,17+i*16.5,-283.4
  for i 9
    cyl 7..9 14..20 seg 28 enamel color=hsv(rnd(),rnd(.2,.8),rnd(.2,.7)) at 14+(i%5)*22,if(i<5,0,46),-308
  box 126,3,40 round .3 pine at 58,42,-310
  box 126,3,40 round .3 pine at 58,86,-310
  for i 7
    box 9,230..262,3 round .3 pine tilt -6,0 at 150+i*11,0,-316
  shelves 150 210 turn -90 at 330,0,-60
  parcel 50 40 40 turn 14 at 180,0,-240
  lamp h=44 at -150,92,-306
  chair turn 200 at 120,0,200

// Paper from a roll, a big soft light, a strip, black flags. `color` is the
// paper's.
set studio lux=1600 color=#b7b1a6
  stand = _sweep color=color at 0,75,0
  box 1600,4,1600 round 0 concrete color=#3b3b3b at 0,-4,0
  box 900,5,900 round 0 paint color=#2b2b2c at 0,340,0
  box 900,340,12 round 0 paint color=#1d1d1e at 0,0,-456
  box 900,340,12 round 0 paint color=#6b6a68 at 0,0,456
  box 12,340,900 round 0 paint color=#262627 at -456,0,0
  box 12,340,900 round 0 paint color=#262627 at 456,0,0
  group tilt 34,0 turn -112 at -118,150,40
    panel 110,140 nits 2100 kelvin 5400 fade .6 at 0,-70,0
    box 116,146,6 round .6 matte color=#0b0b0c at 0,-73,-4
  group turn 118 at 206,60,-84
    panel 16,130 nits 1500 kelvin 5600 fade .5
    box 20,134,5 round .6 matte color=#0b0b0c at 0,-2,-4
  // A white card on the shadow side, two flags, stands.
  box 100,90,1 round 0 card color=#e9e7e2 turn 70 at 128,78,70
  box 60,150,1 round 0 matte color=#0a0a0a turn 32 at -158,70,-120
  box 60,150,1 round 0 matte color=#0a0a0a turn 60 at 180,70,120
  for i 3
    cyl 1.6 210 seg 12 steel at -190+i*206,0,60-(i%2)*250
  tubelight turn 90 at 300,300,250

// Night, after rain: shop windows, signs, lamps and cars, and all of it again
// in the wet road. The subject stands on a low wall.
set street lux=200
  stand = box 150,92,46 round 1.5 concrete worn
  moon low back
  box 3000,4,9000 round 0 asphalt wet puddles .35 at 0,-4,-3000
  box 380,12,9000 round 2 concrete wet at -420,0,-3000
  box 380,12,9000 round 2 concrete wet at 620,0,-3000
  // House fronts, some windows lit.
  for i 8
    box 500,900..1500,860 round 0 brick color=hsv(rnd(.02,.1),.35,rnd(.2,.4)) at -860,0,200-i*900
    box 500,900..1500,860 round 0 brick color=hsv(rnd(.02,.1),.35,rnd(.2,.4)) at 1060,0,200-i*900
  for i 60
    if rnd()>.45
      panel 90,140 nits 4..40 kelvin 2300..4200 turn -90 at -606,420+(i%4)*290,100-floor(i/4)*430+rnd(-40,40)
    if rnd()>.45
      panel 90,140 nits 4..40 kelvin 2300..4200 turn 90 at 806,420+(i%4)*290,60-floor(i/4)*430+rnd(-40,40)
  // Shops at street level; the first one is open and lights the subject.
  for i 9
    panel 300,190 nits if(i,rnd(50,190),1500) kelvin if(i,rnd(2700,5200),3300) fade .4 turn -90 at -604,60,150-i*620
    panel 300,190 nits 50..190 kelvin 2700..5200 fade .4 turn 90 at 804,60,-100-i*620
    panel 220,36 nits 120..420 color=hsv(rnd(),rnd(.5,.95),1) turn -90 at -598,285,150-i*620
    panel 40,150 nits 150..500 color=hsv(rnd(),rnd(.6,.95),1) at 730,260,-160-i*620
  // Street lamps, and cars coming and going.
  for i 7
    cyl 8 560 seg 12 iron at -270,0,-420-i*900
    bulb 11 lumens 9000 kelvin 2100 at -214,540,-420-i*900
    cyl 8 560 seg 12 iron at 460,0,-800-i*900
    bulb 11 lumens 9000 kelvin 2100 at 404,540,-800-i*900
  for i 5
    car lit=0 at -196,0,-1050-i*560+rnd(-40,40)
    car turn 180 at -40,0,-1500-i*1700+rnd(-300,300)
    car at 250,0,-980-i*1150+rnd(-200,200)
  for i 3
    bulb 11 lumens 160 color=hsv(i*.17,1,1) at 372,330-i*30,-1080

// The end of a branch: leaves in two rows.
def _spray long=62 kinds=4 : leafage young .6
  tube 0,0,0 long*.5,rnd(-3,3),rnd(-5,5) long,-5,rnd(-8,8) radius .3 seg 5 oakbark
  for i 22
    leaf rnd(6.5,9.5) rnd(3.8,5.4) droop 30 seg 4 at long*(.12+.9*i/22),-2*i/22,0 turn (i%2)*180+rnd(-35,35) tilt rnd(-30,20) seed 0..99999

// Out at the back on a fine afternoon, under the trees, the sun behind them.
set garden lux=20000
  stand = gardentable 170 90
  // One of them holds a branch between sun and table, and the air stirs it.
  shade = group at 0,74,0
    for i 13
      high = rnd(80,170)
      sway = 3*sin(t*(1.6..2.6)+i*2)
      group at rnd(-85,35)+1.19*high,high,rnd(-60,45)-.69*high turn rnd(0,360)+.4*sway tilt sway,0
        _spray
  // Past the crowns and the clouds, through a few leaves.
  sun up 36 around 120
  sky partly
  box 4000,4,4000 round 0 lawn at 0,-4,0
  // A border in the shade of the trees, sunny grass behind it, and there a
  // hedge: dark, pale and dark again.
  box 900,1,330 round 0 _canopy at 620,520,-690
  for i 10
    bush h=(24+9*abs(i-4.5))*rnd(.75,1.15) coarse=3 kinds=3 at -330+i*74+rnd(-20,20),0,-350+rnd(-34,34)
  for i 13
    bush h=150..240 coarse=6 kinds=3 at -620+i*104+rnd(-24,24),0,-960+rnd(-40,40)
  for i 34
    if i%3
      tulip h=38..60 coarse=3 color=hsv(if(i%2,.96,.12),rnd(.5,.97),.8) at rnd(-260,260),0,-285+rnd(-22,24)
    else
      daisy h=30..50 coarse=3 at rnd(-260,260),0,-285+rnd(-22,24)
  // Their crowns leave the way free for the sun.
  for i 4
    tree h=560..760 coarse=2 kinds=2 at -480+i*160,0,-420+rnd(-90,10)
  // The garden ends in trees all around.
  for i 15
    tree h=600..900 coarse=4 kinds=3 at sin(i*.42)*rnd(900,1400),0,cos(i*.42)*rnd(900,1400)
  chair oak turn 30 at 120,0,-150
  chair oak turn 200 at -100,0,140
  box 560,130,4 round 0 planks color=#8b8375 at 420,0,-880
