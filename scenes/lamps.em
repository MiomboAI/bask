// Strings of little lamps in the trees of a yard, behind what the lens looks at.
sky night
moon -20
tree 520 at -60,0,-210 crowd .8
tree 560 at 240,0,-520 turn 80 crowd .7
for i 9
  treelights mixed at -60..90,190..262,-200..-20
for i 6
  treelights mixed w 210 at -160..180,160..330,-560..-380
// What light there is comes from the lamp of the yard, behind the camera.
bulb 12 lumens 500 kelvin 2100 at 420,420,520
wind 1.5
sound crickets
look digital grain .12 white 3700K ev .1
shot 8s 85mm f1.4 from 0,196,330 to 4,215,0 focus 172
