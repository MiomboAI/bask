// A room lit by one window: nearly all of its light has bounced. Everything is
// real geometry, nothing is baked.
mod everyday
mat plaster color=#d8d2c6
  color = color*(1+.05*fbm(p*.05,3))
  rough = .7
mat wood color=#9a6b42
  color = color*(1+.2*fbm(p*(.02,.3,.3),3))
  rough = .42
mat cloth color=#7d3f34
  rough = .9
mat metal
  color = rgb(.56,.55,.53)
  metal = 1
  rough = .2
sun back left 30
sky clear
box 620,4,520 round 0 wood color=#8a6a4a at 0,-4,0
box 620,4,520 round 0 plaster at 0,262,0
box 620,262,10 round 0 plaster at 0,0,-265
box 620,262,10 round 0 plaster at 0,0,265
box 10,262,520 round 0 plaster color=#b8876a at 315,0,0
box 10,90,520 round 0 plaster at -315,0,0
box 10,40,520 round 0 plaster at -315,222,0
box 10,132,200 round 0 plaster at -315,90,-160
box 10,132,200 round 0 plaster at -315,90,160
opening 120,132 turn -90 at -311,90,0
box 150,72,80 round 2 wood color=#5d3d28 at 120,0,-120
box 90,45,90 round 6 cloth at -60,0,-150
box 90,60,18 round 6 cloth at -60,45,-186
box 60,190,40 round 1 wood color=#caa57a at 260,0,-230
ball 30 metal at 120,72,-120
box 20,30,14 cloth color=#3f5d7d at 65,72,-105
camera 24mm f8 at 210,150,235 on 0,90,-80
