// Strings of little lamps in the trees of a yard, before what the lens looks at.
sky night
moon -20
tree 420 at 30,0,-210 crowd .9
tree 560 at 240,0,-620 turn 80 crowd .7
for i 14
  treelights mixed at -60..60,175..245,-120..-60
for i 4
  treelights mixed w 210 at -160..180,160..330,-420..-300
// What light there is comes from the lamp of the yard, behind the camera.
bulb 12 lumens 800 kelvin 2100 at 420,420,520
wind 1.5
sound crickets
look digital grain .15 white 5600K ev100 -.2
shot 8s 85mm f1.4 from 0,205,190 to 2,212,-90 focus 120
