// A wristwatch, laid down with its strap open. One centimetre of it may fill
// the picture, so everything is there: turned, brushed and bevelled steel,
// thread in its holes, an applied index that is a little roof.

// Flat faces are brushed from lug to lug, flanks and bevels are polished.
mat watchcase : steel
  flat = smooth(.75,.9,abs(n.y))
  s = sfbm((uv.x*.10,uv.y*30,id*30),4,.8)
  aniso = .8*flat
  rough = mix(.05,.24+.08*s,flat)
  haze = .06+.2*flat
  color = color*(1+.16*s*flat)
  bump = .0005*s*flat

// A strap `half` as wide as it is at the lugs, growing narrower by `taper`,
// with a seam at `sew` from each edge that starts at `start`: the thread pulls
// a furrow, and each stitch, `pitch` long, sinks into two holes.
mat strap half=1 taper=.02 start=.45 pitch=.31 sew=.17 holes=0 : leather color=rgb(.120,.052,.022) nub=.04
  s = uv.y
  c = half-taper*s-abs(uv.x)
  face = smooth(.6,.8,n.y)
  a = abs(fract((s-start)/pitch+.5)-.5)*pitch
  hole = face*smooth(.045,.02,len(c-sew,a-pitch*.5))*step(start-.6*pitch,s)
  line = face*smooth(.07,.02,abs(c-sew))*step(start-.1,s)
  edge = smooth(.035,.0,c)
  punched = face*holes*smooth(.10,.085,len(uv.x,(fract((s-3.8)/.6+.5)-.5)*.6))*step(3.5,s)*step(s,8.6)
  color = color*(1-.35*line)*(1-.6*hole)*(1-.9*punched)
  color = mix(color,rgb(.036,.016,.009),max(edge,1-face)*.85)
  rough = mix(rough,.34,edge)
  bump = bump-.018*line-.03*hole

// The end with the holes and the tip, or else that with the buckle. Leather and
// thread share one bend: thick and arched where it is padded, down from the
// lugs and up again towards its end.
def _strap long=7 tip=1 : strap
  t = .15/(long-.435)
  extrude -1,-.265 -.8,-.165 -.55,-.076 -.3,-.022 0,0 .3,-.022 .55,-.076 .8,-.165 1,-.265 .85,long-.7 .85-.23*tip,long-.18 .85-.65*tip,long -.85+.65*tip,long -.85+.23*tip,long-.18 -.85,long-.7 height .4 round .07 strap taper t holes tip warp (p.x,p.y*(.5+.5*smooth(3.6,.2,p.z)*(1-.35*p.x*p.x))+.36*max(1-p.z/2.1,0)^2+.03*max(p.z-4.5,0)^2,p.z+2.02)
  for i floor((long-1.6)/.31)
    for j 2
      s = .45+i*.31+rnd(-.008,.008)
      x = (j*2-1)*(1-t*s-.17)
      lean = rnd(.002,.014)
      half = rnd(.125,.142)
      tube x-lean,.34,s-half x-.7*lean,.405,s-.085 x,.42,s x+.7*lean,.405,s+.085 x+lean,.34,s+half radius .028 cotton color rgb(.60,.50,.35) warp (p.x,p.y*(.5+.5*smooth(3.6,.2,p.z)*(1-.35*p.x*p.x))+.36*max(1-p.z/2.1,0)^2+.03*max(p.z-4.5,0)^2,p.z+2.02)
  if tip<1
    group at 0,.12+.03*(long-4.5)^2,long+2.02 steel polished
      tube -.95,.02,-.1 -1.02,.06,.35 -.98,.1,.78 -.7,.12,.92 .7,.12,.92 .98,.1,.78 1.02,.06,.35 .95,.02,-.1 radius .11 flat .7
      tube -.95,.02,-.05 .95,.02,-.05 radius .07
      box .15,.07,1.1 round .03 tilt -4,0 at 0,.08,.42
      box 2.0,.36,.6 round .1 leather color rgb(.105,.045,.020) at 0,-.06,-1.5

def _baton l=.3 w=.08 : steel polished
  extrude -w*.5,0 w*.5,0 0,-.035 height l tilt 90,0 at 0,0,-l*.5

// A wristwatch lying on its strap. The hands go, eight steps a second; `on
// watch.face` leaves the strap out.
def watch hour=10 minute=8 dial=rgb(.012,.028,.085) brand="MERIDIAN" say="AUTOMATIC" date="26" : steel polished
  sec = 36+floor(t*8)/8
  silver = rgb(.72,.72,.70)
  _strap 11
  _strap 7 0 turn 180
  face = group at 0,.44,0
    lathe 0,-.14 1.45,-.14 1.55,-.11 1.6,0 1.6,.02 0,.02 round .02
    // A disc and four lugs that grow out of it in one curve, bending down;
    // what is cut off their upper edge is the polished bevel.
    solid 5.1,.8,4.1 (smin(len(p.x,p.z)-1.97,-smin(smin(1.595-.13*abs(p.x)-abs(p.z),2.45-abs(p.x),.1),abs(p.z)-1.02,.04),.22),p.y-.66+.3*clamp(abs(p.x)-1.45)^2,.2-p.y-.16*clamp(abs(p.x)-1.45)^2) cut (smin(len(p.x,p.z)-1.97,-smin(1.595-.13*abs(p.x)-abs(p.z),2.45-abs(p.x),.1),.22)+p.y-.66+.3*clamp(abs(p.x)-1.45)^2)*.7+.02 inner steel polished watchcase res .03 turn 90 at 0,-.2,0
    lathe 1.7,.455 1.87,.455 1.87,.485 1.7,.485 matte color rgb(.012,.012,.012)
    // The bezel: a mirror cut flat around it, which takes in a window here and
    // a dark wall there, a brushed ring, and a lip that holds the crystal.
    lathe 1.63,.48 1.935,.48 1.945,.49 1.945,.52 1.937,.53 1.795,.655 1.63,.655
    lathe 1.796,.650 1.69,.688 1.68,.64 steel brushed scratched .12
    lathe 1.692,.688 1.655,.672 1.655,.6 1.692,.6
    lathe 1.63,.635 1.60,.60 1.555,.50 1.63,.50 steel color rgb(.16,.16,.165) brushed
    cyl 1.6 .02 anodised color dial brushed at 0,.48,0
    ring 60 radius 1.475 box .010,.003,.085 paint color silver at 0,.5,0
    ring 12 radius 1.25 _baton .30 .075 at 0,.5,0
    box .33,.035,.25 round .01 at 1.21,.5,0
    box .275,.04,.195 round 0 paint color rgb(.75,.75,.72) at 1.21,.5,0
    text date .145 depth .002 flat paint color rgb(.02,.02,.02) at 1.21,.54,0
    text brand .09 depth .002 track .28 flat light paint color silver at 0,.5,-.66
    text say .056 depth .002 track .16 flat paint color silver at 0,.5,.62
    hand .90 .22 at 0,.55,0 turn (hour+minute/60)*30
    hand 1.36 .17 at 0,.59,0 turn minute*6+sec*.1
    group turn sec*6
      box .016,.010,1.95 round .004 at 0,.635,-.50
      cyl .05 .012 at 0,.635,0
    lathe 0,.5 .085,.5 .085,.65 .07,.665 0,.665 round .01
    // The crystal: a dome over the dial, its edge ground to a slope that bends
    // the light. A few motes lie on it, and a fibre.
    lathe 1.65,.66 1.65,.76 1.62,.785 1.2,.835 .8,.865 .4,.882 0,.888 smooth window
    lathe 1.648,.62 1.648,.755 1.62,.782 1.555,.79 1.555,.745 1.585,.735 1.61,.71 1.61,.62 1.648,.62 crystal
    for i 18
      a = rnd(0,6.28)
      d = 1.5*sqrt(rnd())
      ball .0025...007 seg 6 matte color rgb(.32,.31,.29) scale 1.6,.5,1 turn 0..360 at d*cos(a),.888-.041*d*d,d*sin(a)
    tube 0,0,0 .12,.006,.05 .22,.002,.16 .27,.004,.31 radius .0013 seg 5 cotton color rgb(.4,.38,.35) at -.62,.855,.48
    group at 1.95,.25,0 tilt 0,-90
      cyl .2 .12 matte color rgb(.02,.02,.02)
      extrude (sin(u*tau),cos(u*tau))*(.275+.016*cos(u*tau*28)) height .30 round .035 at 0,.05,0
