// A lamp between two mirrors goes out, and the lamps in the mirrors after it, one by one:
// each shows how it was when its light set out. A second is four nanoseconds.
sun up -4.9 left
sky clear
look white 3250K contrast .85
sound clock

def barelamp cord=120 : rubber
  tube 0,9,0 .4,cord*.5,.3 0,cord,0 radius .28
  lathe 0,9.4 1.2,9.2 1.75,8 1.8,2.9 1.6,2.7 smooth seg 32 plastic color=#14110f
  bulb 3.4 lumens 700 kelvin 2650 at 0,-3.4,0

// A room 3 m wide and 2.25 m deep with a mirror on either side; one is behind the lens.
def between : paint color=#dcd2bd
  box 340,4,300 round 0 tile square=30 color=#7d5644 at 0,-4,110
  box 340,4,300 round 0 paint color=#e6e3dc at 0,250,110
  box 330,260,10 round 0 at 0,-5,-5
  box 330,260,10 round 0 at 0,-5,230
  box 10,260,250 round 0 paint color=#e6e0d2 at -160,-5,112
  box 10,260,250 round 0 paint color=#e6e0d2 at 160,-5,112
  box 92,98,3 round .4 oak at 4,74,1.6
  box 84,90,.6 round 0 mirror at 4,78,3.4
  box 150,128,3 round .4 oak at 10,62,217
  box 142,120,.6 round 0 mirror at 10,66,215
  table 170 76 oak at -20,0,44
  bowl r=11 h=7.5 porcelain at -62,74,38
  orange at -65.5,78.2,40.6
  orange at -58.2,78.6,37.2
  lemon at -61.4,82.3,36.6
  tumbler with water 70% at 4,74,46
  board 34 22 turn -14 at -26,74,58
  bread at -28,76.1,58 turn 60
between at 0,0,0
barelamp at -38,128,56

camera 70mm f16 from 40,104,190 to 14,107.5,0
shot 16s
  flight 4ns off after 1s
  sound clink stone 1s
  look ev key(4,0, 16,1.2)
shot 16s
  flight 4ns
  sound clink stone 0s
