// Soap bubbles over a garden of poppies. Written by GPT-6.3-Astra, their flight steadied by Claude.
mat gossamer : bubble
  h = .5-.5*n.y
  q = n*3.1+(.2*t,.67*t,4.7*hash(id))
  current = q+.84*snoise(q*.75+(0,0,.15*t))
  film = max(48,162+794*h^1.55-24*t+133*sfbm(current,4,.46))
  ior = 1.43
  rough = .002
def hedge
  bush h 265 at -81,0,-389
  bush h 233 at 132,0,-448
  tree birch 650 at 240,0,501
  tree 540 at -520,0,712
  for i 33
    poppy h 64..101 r 4..6 at rnd(-110,110),0,rnd(-260,-133) tilt .69*sin(2.62*t+i*.19)+.28*sin(t*4.7+i)
  for j 11
    poppy h 69..120 at rnd(-240,240),0,rnd(176,259)
  height 3900,1700 smooth(840,135,abs(p.z))*(548+83*sfbm(p/184)+20*sfbm(p/48)+.04*p.x) grass at 0,0,-2840
ground grass bare
hedge at 0,0,0
def bubbles
  breathe = .006*sin(11.8*t+.34)+.002*sin(18.31*t)
  ball 6.45 gossamer at -8.43+3.05*t+.6*sin(1.5*t),89.81+1.47*sin(1.15*t-.7)+.45*sin(2.3*t),.62*sin(1.3*t) scale 1+breathe,1-2*breathe,1+breathe
  ball 3.5 gossamer at 6+5.2*t,99+2*sin(t),-48+2*t
  ball 1.87 gossamer at -35+6.7*t,85+.9*sin(t),-39
bubbles at 0,0,0
sun 24 around 131
sky clear 1.35
wind .7 right
haze 200m
look digital grain .15 ev -.81 contrast 1.30 saturation .92 white 6060K
sound birds far -2
sound wind -3
shot 5.5s 96mm f14 from 0,96,89 on 0,96,0 focus 87 still
