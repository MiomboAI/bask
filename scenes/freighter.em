// A freighter off the point, the sun low over the sea. Written by GPT-6.3-Astra.
mat spindrift : matte
  color = #fcfeff
  through = .78
  rough = .43
  opacity = .45+.45*noise(p/44)
def coaster : paint
  ship at 0,0,0
  box 868,37,1220 ivory at -2736,1380,0
  for i 6
    box 94,86,12 #0e2730 at -3040+123*i,1240,581
  cyl 27 80 at -2405,1415,201
  ball 61 ivory at -2405,1462,201
  cyl 22 408 at -2860,1416,202
  box 361,36,66 at -2860,1808,202 turn t*142
  for j 2
    box 504-90*j,24,40 at -2584,1790+j*230,0
    box 315-84*j,22,38 at 3190,1260+j*212,0
  tube -3320,390,490 -2580,2070,0 -1720,380,460 radius 6 straight
  tube 2820,520,314 3190,1480,0 3690,610,0 radius 6 straight
  cyl 88 550 at -1950,380,-192
  box 250,265,226 #a9956b at -1935,916,-192
  tube -1950,1040,-192,85 -1390,981,-192,71 -150,690,-192,42 straight
  tube -1760,1060,-192 -1410,837,-192 -1030,900,-192 radius 19 straight
  box 63,200,94 at -247,530,-192
  for k 20
    cyl 6 100 at k*190-1230,379,545
  tube -1230,477,545 2380,477,545 radius 7
  height 1350,1380 (129+75*sfbm((p.x+t*390,0,p.z)/112))*smooth(675,100,abs(p.x))*smooth(1,0,abs(abs(p.z)-318+p.x*.5)/190) spindrift at 3200,68,0
  height 8250,2630 (74+55*sfbm((p.x+t*400,0,p.z)/85))*smooth(4125,2800,abs(p.x))*(1-abs(p.z)/1315) spindrift at -7260,52,0
  height 6750,420 31+48*sfbm((p.x+t*395,0,p.z)/144) #a4b1b8 at -310,64,539
height 115000,129000 smooth(63000,18000,abs(p.z))*max(0,1650+3500*sfbm(p/47000)+740*sfbm(p/6200)-(p.x-18000)*.108) rockface at -87200,-519000
sea fetch 6.4 swell .35
wind 4.3 right back
coaster at -10200+430*t,-78+11*sin(t*1.84),-126000-60*t turn 8
sun 6.4 around 175.8
sky torn 1.24
haze 4180m
look digital white 4690K saturation .89 grain .19 ev -1.29 contrast 1.06
sound sea
sound wind soft
shot 5.5s 103mm f11 from 0,790,0 on 0,0,-18000 still
