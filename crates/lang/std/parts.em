// Parts of machines and instruments. The size of a wheel is its pitch radius
// `r`: two wheels mesh when their centres lie r1+r2 apart and their teeth are of
// one size, r1/n1 = r2/n2; they turn at speeds of -n2 to n1.

// The red stone that the wheels of a watch turn in.
mat ruby : crystal
  tint = #b80a2c

// Steel heated until it is blue, for the hands and screws of a watch.
mat blued : steel polished
  color = #3048b0

// A toothed wheel lying flat: `n` teeth, `r` its radius, `bore` the hole in the
// middle. `gear 20 2 turn t*30` turns it, and `gear 30 3 beside 20 at 5,0 turn
// -t*20` on its right runs in it, teeth in gaps, with a `play` of a tenth of r/n.
def gear n=32 r=4 h=.5 spokes=5 bore=.12 beside=0 play=.1*r/n : brass brushed
  m = 2*r/n
  inner = r-1.25*m-max(.09*r,.8*m)
  // The hub is always a wall round its hole, however wide that is.
  hub = max(.2,bore*.5+.08)*r
  group turn if(beside>0,90-(90*beside-180)/n,0)
    cog n r h hole inner play play round min(m,h)*.09
    if n<13
      cyl inner+.01 h round .02*h
    if n>=13
      for i spokes
        extrude -.075*r,0 -.045*r,inner+.01*r .045*r,inner+.01*r .075*r,0 height .72*h round .05*h at 0,.14*h,0 turn (i+.5)*360/spokes
      lathe bore*r*.5,0 hub,0 hub,h*1.25 bore*r*.5,h*1.25 bore*r*.5,0 round .06*h
    cyl bore*r*.5 h*1.7 steel polished

// A ring with `n` teeth inside, lying flat, for a gear of `mate` teeth to run
// in: `gear 20 2 at 0,4` in `ringgear 60 6 mate 20 at 0,0`; both turn the same way.
def ringgear n=60 r=6 h=.5 mate=20 wide=.08*r play=.1*r/n : brass brushed
  cog n r h mate mate rim wide play play round min(2*r/n,h)*.09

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

// A nut with six sides, lying flat, its thread cut for a bolt as wide as its
// `bore`: up on one by y it sits in the thread with `turn -360*y/pitch`.
def nut r=.8 h=.65 bore=.45 pitch=.3*bore play=.05*pitch : steel brushed
  extrude (sin(floor(u*5.999)*60deg),cos(floor(u*5.999)*60deg))*r height h round .05 hole bore+.3*pitch
  thread bore h*.96 pitch pitch wall .3*pitch play play at 0,.02*h,0 turn -7.2*h/pitch

// A bolt with its thread, right-handed as nearly all are, standing head up.
def bolt r=.45 h=4 pitch=.3*r : steel
  thread r h pitch pitch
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
