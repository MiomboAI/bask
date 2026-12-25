// A room by day: light through a window past bars and leaves, sun that only
// reaches the floor, the room itself in polished and glazed things.
mod everyday
mat wood color=#9a6b42
  q = p+(id*71,id*37,id*53)
  a = (q.y*.9+fbm(q*(.02,.1,.1),3)*1.4+3, q.z*.28+fbm(q*(.03,.12,.12)+7,3)*1.2)
  r = fract(len(a)*1.6)
  late = smooth(.35,.9,r)*(1-smooth(.92,1,r))
  fibre = fbm(q*(.5,9,9),4)
  color = color*(1-.38*late)*(1+.1*fibre)
  rough = .42+.12*fibre
  bump = .0035*fibre-.003*late
mat stoneware color=#d8cfbf
  color = color*(1+.07*fbm(p*.25,3))
  rough = .4
  coat = 1
  coatrough = .05+.05*fbm(p*.7+9,3)
  bump = .012*fbm(p*.6,2)+.0015*fbm(p*5,2)
mat polished
  color = rgb(.56,.55,.53)
  metal = 1
  rough = .02
mat glass
  color = #fff
  clear = 1
  rough = 0
  ior = 1.52
  tint = rgb(.93,.97,.95)
  depth = 8
  rank = 2
mat water
  color = #fff
  clear = 1
  rough = 0
  ior = 1.333
  tint = rgb(.985,.995,1)
  depth = 60
mat plaster color=#d8d2c6
  color = color*(1+.05*fbm(p*.05,3))
  rough = .7
mat foliage
  color = rgb(.16,.22,.08)*(.6+cells(p*.08))
  rough = .6
set parlour lux=900
  stand = table wood color=#6b4a30
  sun back left 24
  sky clear
  box 1200,4,1200 round 0 plaster color=#6a4a30 at 0,-4,60
  box 560,4,760 round 0 plaster at 40,262,0
  box 12,86,760 round 0 plaster color=#a89a84 at -206,0,10
  box 12,30,760 round 0 plaster color=#a89a84 at -206,232,10
  box 12,146,330 round 0 plaster color=#a89a84 at -206,86,-205
  box 12,146,340 round 0 plaster color=#a89a84 at -206,86,220
  box 560,262,12 round 0 plaster color=#4b3c31 at 40,0,-346
  box 12,262,760 round 0 plaster color=#77654f at 316,0,0
  box 560,262,12 round 0 plaster color=#a08c74 at 40,0,386
  for i 3
    box 6,146,4 round 0 plaster color=#e6e2d8 at -204,86,-40+(i-1)*42
  box 6,4,90 round 0 plaster color=#e6e2d8 at -204,158,0
  opening 90,146 turn -90 at -209,86,5
  for i 5
    ball 100 seg 40 foliage scale 1.2..1.9 at -900+rnd(-200,200),rnd(-60,140),(i-2)*230
  box 150,72,42 round .6 wood color=#4a3020 at 95,0,-316
  bulb 3 lumens 600 kelvin 2600 at 150,116,-316
parlour
ball 4 polished
tumbler with water 60% right
mug stoneware left ball
camera 85mm f2.8 on ball medium push 5%
