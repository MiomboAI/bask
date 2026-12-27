// Parts of machines and instruments. The size of a wheel is its pitch radius
// `r`: two wheels mesh when their centres lie r1+r2 apart, and turn at speeds
// of -r2 to r1.

// The red stone that the wheels of a watch turn in.
mat ruby : crystal
  tint = #b80a2c

// Steel heated until it is blue, for the hands and screws of a watch.
mat blued : steel polished
  color = #3048b0

// A toothed wheel lying flat: `n` teeth, `r` its radius, `bore` the hole in the
// middle. `gear turn t*20` turns it.
def gear n=32 r=4 h=.5 spokes=5 bore=.12 : brass brushed
  m = 2*r/n
  inner = r-1.2*m-max(.09*r,.8*m)
  extrude (sin(u*tau),cos(u*tau))*(r+m*clamp(2.3*cos(u*tau*n)-.12,-1.2,1)) height h round min(m,h)*.09 hole inner
  if n<13
    cyl inner+.01 h round .02*h
  if n>=13
    for i spokes
      extrude -.075*r,0 -.045*r,inner+.01*r .045*r,inner+.01*r .075*r,0 height .72*h round .05*h at 0,.14*h,0 turn (i+.5)*360/spokes
    lathe bore*r*.5,0 .2*r,0 .2*r,h*1.25 bore*r*.5,h*1.25 bore*r*.5,0 round .06*h
  cyl bore*r*.5 h*1.7 steel polished

// A spring standing up, its ends ground flat.
def spring r=1 h=4 turns=8 wire=.12 : steel
  a = tau*(turns+1.5)
  tube r*cos(u*a),wire+(h-2*wire)*clamp((u*(turns+1.5)-.75)/turns),r*sin(u*a) radius wire

// The flat spiral of a clock; `wind` in degrees makes it breathe.
def hairspring r=2 turns=9 wire=.012 h=.12 wind=0 : blued
  a = tau*(turns-wind/360)
  tube (cos(u*a),0,sin(u*a))*r*(.12+.88*u)+(0,h*.5,0) radius h*.5 flat wire/h

// The head of a slotted screw, as one sees it when it is screwed in.
def screw r=.3 h=.18 : steel polished
  solid 2*r,h,2*r len(p.x,p.z)-r p.y-h*(1-.12*(len(p.x,p.z)/r)^4) cut min(r*.13-abs(p.x),p.y-h*.45) res r*.07

// A nut with six sides, lying flat.
def nut r=.8 h=.65 bore=.45 : steel brushed
  extrude (sin(floor(u*5.999)*60deg),cos(floor(u*5.999)*60deg))*r height h round .05 hole bore

// A bolt with its thread, standing head up.
def bolt r=.45 h=4 : steel
  cyl r*.93 h
  tube cos(u*tau*h/(r*.36))*r*.93,u*(h-.1)+.05,sin(u*tau*h/(r*.36))*r*.93 radius r*.13
  extrude (sin(floor(u*5.999)*60deg),cos(floor(u*5.999)*60deg))*r*1.8 height r*1.2 round .06 at 0,h,0

// A ball bearing, lying flat.
def bearing r=2.6 h=.9 balls=9 : steel polished
  lathe r*.38,0 r*.55,0 r*.55,h*.2 r*.51,h*.5 r*.55,h*.8 r*.55,h r*.38,h r*.38,0 round .03
  lathe r,0 r*.82,0 r*.82,h*.2 r*.865,h*.5 r*.82,h*.8 r*.82,h r,h r,0 round .03
  ring balls radius r*.685 ball r*.17 chrome at 0,h*.5-r*.17,0

// A clock hand pointing to -z: two flats that meet in a ridge, so one side
// shines while the other is dark.
def hand l=4 w=.28 h=.04 : steel polished
  for i 2
    extrude 0,-l w*(i-.5),-l*.02 0,l*.32 height h*.3 tilt 0,(.5-i)*44
