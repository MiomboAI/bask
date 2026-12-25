// Food. Shapes come in a few kinds that copies share; size, turn and colour
// differ from copy to copy.

// ---- From the pan.

// Browned where it lay in the pan: flat faces up to a dark, wandering line of
// fried edge. The sides stay pale, with a crease halfway and burst bubbles.
mat batter kind=0 high=1.6 brown=1 color=rgb(.66,.42,.13) crust=rgb(.36,.135,.034)
  q = p+kind*37
  c = len(p.x+1.3,p.z-.6)
  gap = min(high-p.y,p.y+.06)+.05*fbm(q*(1.1,0,1.1),3)
  skin = smooth(.17,.1,gap)
  line = smooth(.02,.08,gap)*smooth(.19,.1,gap)*(.7+.6*fbm(q*(.8,0,.8)+9,4))
  ring = fbm((c*1.4,fbm(q*.3,2),kind),3)*smooth(.8,3,c)
  v = cellid(q*(1.7,4,1.7))
  pore = smooth(.4*v*v+.06,.3*v*v,cells(q*(1.7,4,1.7)))*step(.3,v)*smooth(.35,.5,gap)
  pin = smooth(.12,.05,cells(q*(2.3,.1,2.3)))*skin
  waist = smooth(.3,0,abs(p.y-.78-.2*fbm(q*.35+3,2)))*smooth(-.35,.3,fbm(q*.3+5,2))
  side = color*(1+.1*fbm(q*2.5,4))
  top = crust*(1+.16*fbm(q*(1.3,.3,1.3),5)+.12*ring)*mix((1,1,1),(.42,.25,.12),clamp(line*brown))
  color = mix(mix(side,side*side*1.3,max(pore,.5*waist)),top,skin)*(1-.4*pin)
  rough = mix(.75,.46+.1*ring,skin)
  sss = .8*(1-skin)
  radius = (.08,.055,.035)
  displace = .22*fbm(q*(.27,.2,.27),2)+.03*fbm(q*(1.2,1.6,1.2),3)-.17*waist-.16*pore
  bump = .006*fbm(q*9,4)-.012*pin

def pancake k=floor(0..4) : batter
  lathe 0,0 4.9,0 5.75,.2 6.05,.55 6.08,1.02 5.7,1.42 5,1.59 0,1.6 smooth kind k scale .94..1.06,.9..1.1,.94..1.06

// ---- Dairy.

mat buttery color=rgb(.80,.65,.25) melt=.5
  foot = smooth(.3,.03,p.y+.06*fbm(p*1.5,2))*clamp(melt*2)
  color = color*(1+.05*fbm(p*.8,3))
  rough = mix(.36+.12*fbm(p*1.7,3),.07,foot)
  sss = .9
  radius = (.06,.05,.03)
  bump = .012*fbm(p*(1.1,5,1.1),3)*(1-foot)

def butter kinds=4 melt=.4 : buttery
  k = rnd()*50
  solid 5.4,1.4,4.6 smin(boxed(p-(0,.6,0),(3.2,1.04,2.5))-.04+.05*fbm(p*.9+k,3),max(p.y-.07,boxed(p,(3.2,1,2.5))-1.2*melt+.5*fbm(p*(.7,0,.7)+k,3)),.25) melt melt

// ---- Berries.

mat blueberry_skin kind=0 bloom=.8
  q = p+kind*37
  d = len(p.x,p.z)
  up = step(.9,p.y)
  rim = .25+.055*cos(5*atan(p.z,p.x)+.6*fbm(q*3,2))
  crown = up*smooth(.1,.02,abs(d-rim))
  pit = up*smooth(rim,rim*.6,d)
  wax = bloom*smooth(-.3,.25,fbm(q*1.1+id*50,5))*(1-.6*smooth(.96,1,1-abs(fbm(q*(2.3,.8,1.4),2))))*(1-pit)
  color = mix(mix(rgb(.02,.012,.032),rgb(.15,.19,.30),wax),rgb(.05,.03,.03),.7*pit)
  rough = mix(.27,.62,wax)
  displace = .1*crown-.17*pit+.03*fbm(q*1.3,2)
  bump = .002*fbm(q*12,3)

def blueberry kinds=6 : blueberry_skin
  ball .75 kind rnd()*9 scale .86..1.12,.8..1,.86..1.12 tilt 0..150,0..60

mat strawberry_flesh kind=0
  ripe = smooth(4.2,3,p.y+.3*fbm(p*.8,2))
  color = mix(rgb(.72,.30,.13),rgb(.52,.016,.011),ripe)*(1+.18*fbm(p*.9+id*20,3))
  rough = .33
  coat = .9
  coatrough = .1+.06*fbm(p*2,3)
  sss = .6
  radius = (.3,.05,.035)
  displace = .12*fbm(p*.6+kind,2)

mat pip color=rgb(.60,.34,.07)
  color = color*(.75+.5*rnd())
  rough = .35

mat sepal color=rgb(.10,.19,.035)
  vein = smooth(.05,.01,abs(p.x))
  color = color*(1+.35*fbm(p*2.5+id*20,3))*(1+.5*vein)
  rough = .55
  sss = .3
  bump = .01*vein+.006*fbm(p*9,3)

def leaflet long=1.5 wide=.3 curl=.5 : sepal
  extrude 0,0 wide*.8,long*.22 wide,long*.5 wide*.5,long*.8 0,long -wide*.5,long*.8 -wide,long*.5 -wide*.8,long*.22 height .035 smooth warp (p.x,p.y+curl*p.z*p.z/long+.6*p.x*p.x-.1*p.z,p.z)

def strawberry_up kinds=4
  lathe 0,0 .55,.08 1.15,.75 1.6,1.8 1.66,2.75 1.25,3.5 .5,3.72 0,3.6 smooth strawberry_flesh kind rnd()*50 scale .92..1.08,.9..1.1,.85..1.05
    cover 180 spiral press .05 where step(p.y,3.5) ball .075 pip seg 8 scale .75,.45,1.25
  for i 9
    leaflet 1.2..1.9 .24...36 -.1...5 at 0,3.68,0 turn i*40+(-14..14)
  tube 0,3.5,0 .1,4.1,.05 .3,4.7,.1 radius .09 sepal

def strawberry
  strawberry_up tilt 75..108,0 turn 0..360 scale .9..1.12
