// A dandelion clock lets go of its seeds. Written by GPT-6.3-Astra, the wind calmed by Claude.
mat down : petal
  color = #fffdf8
  rough = .52
  sheen = .36
mat scape : greenstem
  color = mix(#6b772d,#98a65a,noise(p*(38,1,38)))
  bump = .002*fbm(p*(90,4,90))
mat achene : matte
  color = mix(#442c17,#a38054,fbm(p*49))
  bump = .0017*noise(p*(120,11,120))
def pappus kinds=21 flier=0
  h = mix(rnd(1.138,1.38),1.246,flier)
  dx = rnd(-.08,.06)
  dz = rnd(-.06,.075)
  tube 0,-.025,0,.012 0,.15,0,.035+.009*flier 0,.29,0,.026+.006*flier 0,.36,0,.007 seg 7 achene
  tube 0,.31,0,.0105+.002*flier dx*.29,h*.65,dz*.32,.0061+.003*flier dx,h,dz,.009 seg 6 haystalk #e2d3aa
  size = rnd(.38,.537)+.047*flier
  spread = rnd(.087,.256)
  count = 46+20*flier
  for j count
    a = 6.283*(j+rnd(-.34,.34))/count
    q = size*rnd(.64,1.15)
    v = spread+rnd(-.082,.07)
    b = a+rnd(-.075,.11)
    k = rnd(.43,.86)
    tube dx,h,dz,.00286+.0006*flier dx+cos(a)*q*.42,h+v*k,dz+sin(a)*q*.42,.00205+.00052*flier dx+cos(b)*q,h+v,dz+sin(b)*q,.00068 seg 5 down

def release start=0 free=1 pitch=60 yaw=0 level=24 speed=3 rise=.3 phase=0
  a = pitch*0.01745329252
  b = yaw*0.01745329252
  age = max(0,t-free)
  pry = ease(start,start+.72)
  swing = ease(start+.06,start+.87)
  gust = ease(free,free+.43)
  pendulum = 7.4*sin(5.3*t+phase)+3.9*sin(3.4*t+.43*phase)
  lean = mix(pitch,-12+pendulum+gust*16,swing)
  revolve = mix(yaw,9*sin(5*t+phase)+age*34,swing)
  drift = speed*age*age/(age+.32)/(1+.184*age)
  lift = age*rise+gust*(.15*sin(age*4.2+phase)-.073*age*age)
  hx = mix(1.616*sin(a)*cos(b),1.94-.25*max(0,level-24),pry)
  hy = mix(24.11+1.616*cos(a),level,pry)
  hz = mix(1.616*sin(a)*sin(b),.66+.17*sin(phase),pry)
  side = 1.246*sin(lean*0.01745329252)
  px = hx+drift-side*cos(revolve*0.01745329252)
  py = hy+lift-1.246*cos(lean*0.01745329252)
  pz = hz+.18*sin(age*2+phase)*gust-side*sin(revolve*0.01745329252)
  pappus flier 1 at px,py,pz tilt 0,-lean turn revolve

def clockplant
  tube 0,0,0,.19 -.81,17,.32,.15 0,24,0,.103 scape
  for i 110
    y = rnd(20.63,23.7)
    a = rnd(6.283)
    rr = rnd(.124,.178)
    x = (y-24)*.141
    z = (24-y)*.056
    tube x+.046*cos(a),y,z+.046*sin(a),.0032 x+rr*cos(a),y+rnd(.013,.073),z+rr*sin(a),.0005 seg 5 stemhair
  for i 15
    a = i*2.4
    f = rnd(.3,.46)
    e = rnd(.34,.61)
    tube 0,23.95,0,.052 f*.77*cos(a),23.84,f*.77*sin(a),.055 f*cos(a),23.86-e,f*sin(a),.007 stalkleaf #68602d
  ball .39 at 0,23.72,0 haystalk
    cover 132 pappus spiral where (p.y>.069)&(p.x+.4*p.z<.394)
  release -.06 1.22 55 20 25.08 3.26 .42 .3
  release .48 1.87 109 22 23.56 2.07 .16 2.2
  release 1.97 3.29 75 12 24.34 2.74 .34 4.6
ground moss #183323 bare
sow tuft h 25 lush every 22 to 86 where p.z<-21
bush h 74 at -43,-211
bush h 54 at 50,-194
bush h 45 at 5,-373
gust = ease(.42,1.07)-ease(1.3,1.9)+.91*(ease(2.65,3.24)-ease(3.32,4.16))
sway = .14*sin(t*4.6)+.29*sin(1.65*t+.24)+.089*sin(t*7.7)
clockplant at 0,0,0 tilt .2*sin(3.2*t),-sway-.52*gust
sun up 10.5 around 158
look digital white 5580K ev -.61 contrast 1.23 grain .12
wind .7 right
haze 170m
sound birds -7
sound wind -10
shot 5.5s 100mm f16 from 0,25.35,28.5 on 1.44,24,.87 still
