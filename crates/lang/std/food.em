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
  v = cellid(q*(1.6,3.4,1.6))
  w = cellid(q*(4.3,6,4.3))
  pore = max(smooth(.12+.42*v*v,.02,cells(q*(1.6,3.4,1.6)))*step(.35,v),.5*smooth(.1+.3*w,.02,cells(q*(4.3,6,4.3)))*step(.55,w))*smooth(.25,.4,gap)
  pin = smooth(.12,.05,cells(q*(2.3,.1,2.3)))*skin
  waist = smooth(.3,0,abs(p.y-.78-.2*fbm(q*.35+3,2)))*smooth(-.35,.3,fbm(q*.3+5,2))
  side = color*(1+.1*fbm(q*2.5,4))
  top = crust*(1+.16*fbm(q*(1.3,.3,1.3),5)+.12*ring)*mix((1,1,1),(.42,.25,.12),clamp(line*brown))
  color = mix(mix(side,side*side*.75,max(smooth(.15,.8,pore),.4*waist)),top,skin)*(1-.4*pin)
  rough = mix(.75,.46+.1*ring,skin)
  sss = .8*(1-skin)
  radius = (.08,.055,.035)
  displace = .22*fbm(q*(.27,.2,.27),2)*(1-.7*abs(n.y))+.03*fbm(q*(1.2,1.6,1.2),3)-.17*waist-.24*pore
  bump = .008*fbm(q*7,4)-.012*pin

def pancake k=floor(0..4) : batter
  lathe 0,0 4.9,0 5.75,.2 6.05,.55 6.08,1.02 5.7,1.42 5,1.59 0,1.6 smooth kind k scale .94..1.06,.9..1.1,.94..1.06

// ---- Dairy.

mat buttery color=rgb(.80,.65,.25)
  foot = smooth(.25,.02,p.y+.06*fbm(p*1.5,2))
  color = color*(1+.05*fbm(p*.8,3))
  rough = mix(.36+.12*fbm(p*1.7,3),.07,foot)
  sss = .9
  radius = (.06,.05,.03)
  bump = .012*fbm(p*(1.1,5,1.1),3)*(1-foot)

// A pat, softened at the foot and standing in what has melted.
def butter kinds=4 melt=.4 : buttery
  k = rnd()*50
  solid 4,1.4,3.4 -smin(-boxed(p-(0,.6,0),(3.2,1.04,2.5))+.04-.05*fbm(p*.9+k,3)-.12*smooth(.3,0,p.y),p.y,.05) res .035
  if melt>0
    solid 7,.25,6.4 p.y-.16*sqrt(max(1.5*melt-.6*fbm(p*(.45,0,.45)+k,3)-boxed(p,(3.2,3,2.5)),0)) oil color rgb(.9,.62,.12) depth .3 res .045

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

// ---- Citrus.

mat rind color=rgb(.76,.45,.008) kind=0
  g = cells(p*4.2+kind)
  color = color*(1+.10*fbm(p*.5+id*30,3))*(1-.16*smooth(.32,.05,g))
  rough = .4+.06*fbm(p*2,3)
  coat = .4
  coatrough = .25
  sss = .25
  radius = (.12,.07,.02)
  displace = .1*fbm(p*.6+kind,3)
  bump = -.02*smooth(.4,.05,g)+.01*fbm(p*2.4,3)

// A cut face seen along the fruit's axis: juice sacs in segments, walls,
// pith and the edge of the rind.
mat pulp r=2.7 parts=9 kind=0 color=rgb(.80,.60,.10) skin=rgb(.76,.45,.008)
  d = len(p.x,p.z)
  a = atan(p.z,p.x)/6.2832*parts+.25*fbm(p*.7+kind,2)
  i = floor(a)
  wall = (.5-abs(fract(a)-.5))*6.2832*d/parts
  pith = r*(.875+.03*fbm(p*1.3+kind,3))-d
  in = min(min(wall-.022,pith),d-r*.07)-.1*smooth(.35,0,wall)*smooth(.35,0,pith)
  flesh = smooth(0,.04,in)
  q = (d*1.25+3*cellid((floor(fract(a)*4),i,kind)),fract(a)*4,i*7+kind)
  sac = smooth(.02,.3,crack(q))
  white = mix(rgb(.72,.62,.38),color,.25)
  color = mix(mix(white,skin,smooth(.1,.04,r-d)),color*(.72+.28*sac)*(.8+.4*cellid(q)),flesh)
  rough = mix(.55,.12,flesh)
  coat = flesh
  coatrough = .05
  sss = mix(.6,1,flesh)
  radius = (.4,.3,.08)
  displace = .05*flesh*sac-.03*flesh+.02*fbm(p*2,3)*(1-flesh)

def citrus kinds=4 r=2.75 long=7.4 parts=9 cut=0 skin=rgb(.76,.45,.008) flesh=rgb(.80,.60,.10) : rind
  k = rnd()*50
  m = long*.5
  if cut==0
    lathe 0,0 r*.13,.02 r*.24,m*.08 r*.6,m*.26 r*.93,m*.65 r,m r*.94,m*1.38 r*.62,m*1.75 r*.25,m*1.9 r*.16,m*2 0,m*1.99 smooth color skin kind k
  if cut==1
    lathe 0,0 r*.13,.02 r*.24,m*.08 r*.6,m*.26 r*.93,m*.65 r,m smooth color skin kind k
    lathe 0,m r,m pulp r r parts parts kind k color flesh skin skin
  if cut==2
    lathe r*.99,0 r,.25 r*.99,.5 color skin kind k
    lathe 0,.5 r*.99,.5 pulp r r parts parts kind k color flesh skin skin
    lathe r*.99,0 0,0 pulp r r parts parts kind k color flesh skin skin

def lemon half=off slice=off
  citrus cut half+2*slice tilt (half+slice<.5)*(82..98)+half*(2..14),0 turn 0..360

def orange half=off slice=off
  citrus r 3.7 long 7.1 parts 10 cut half+2*slice skin rgb(.62,.20,.008) flesh rgb(.86,.21,.006) tilt (half+slice<.5)*(20..98)+half*(2..14),0 turn 0..360

def lime half=off slice=off
  citrus r 2.3 long 5.6 parts 10 cut half+2*slice skin rgb(.09,.16,.012) flesh rgb(.42,.52,.10) tilt (half+slice<.5)*(82..98)+half*(2..14),0 turn 0..360

// ---- Bread.

mat crumb kind=0 color=rgb(.62,.45,.25)
  q = p+kind
  a = cellid(q*(.9,1.15,.9))
  b = cellid(q*2.6)
  holes = max(smooth(.42*a,.2*a,cells(q*(.9,1.15,.9)))*step(.4,a),smooth(.45*b,.2*b,cells(q*2.6))*step(.3,b))
  color = color*(1+.06*fbm(q*.6,3))*mix((1,1,1),(.78,.66,.5),holes)
  rough = .9
  sss = .8
  radius = (.1,.07,.05)
  displace = -.35*holes*(.3+.7*a)+.04*fbm(q*2.2,3)
  bump = .035*fbm(q*7,3)-.03*smooth(.4,.1,cells(q*6))

// Baked dough: darkest on top and on edges, dusted with flour, torn open
// where it was slashed.
mat crust kind=0 color=rgb(.40,.165,.045) flour=.5 slash=1
  q = p+kind
  s = p.z*.8+p.x*.55
  k = s-6.2*floor(s/6.2+.5)
  far = smooth(8.6,7,abs(p.x*.8-p.z*.55))*smooth(.35,.6,n.y)*slash
  gash = far*smooth(1.15,.8,abs(k)+.35*fbm(q*.7,3))
  lip = far*smooth(.35,0,abs(k-1.15))
  bake = clamp(.45+.55*n.y+.6*fbm(q*.35,4)+.5*lip)
  dust = flour*smooth(-.15,.45,fbm(q*.6,6)+.35*n.y-.1)*(1-gash)
  skin = mix(rgb(.50,.27,.10),color*mix(1,.5,smooth(.6,1,bake)),bake)
  color = mix(mix(skin,rgb(.60,.40,.20)*(1+.2*fbm(q*2,4)),gash*.85),rgb(.80,.72,.60),dust*.8)
  rough = mix(.55,.92,max(dust,gash))
  coat = .25*(1-max(dust,gash))
  coatrough = .35
  displace = .3*fbm(q*.22,2)+.05*fbm(q*1.1,4)+.35*lip-.5*gash+.12*gash*fbm(q*1.6,4)
  bump = .02*fbm(q*5,4)-.03*smooth(.06,.01,crack(q*.9+.3*fbm(q*2,2)))*(1-gash)

// The cut face of a slice is browned towards the crust around it.
mat slice : crumb
  brown = smooth(-.4,-.08,boxed(p-(0,p.y,.8),(7.6,20,8.2))-1.2-.5*smooth(1,-4,p.z)+.25*fbm(p*(.4,.1,.4)+kind,3))
  color = mix(color,rgb(.42,.19,.06),brown)

def bread kinds=3 : crust
  lathe 0,0 7.6,0 9.3,.9 10.2,3 9.6,5.6 6.9,7.9 3,8.8 0,9 smooth kind rnd()*50 scale 1.25,1,.72

// From a tin loaf, lying on its cut face.
def bread_slice kinds=3 thick=1.3 : crust
  k = rnd()*50
  solid 11.5,thick,12.5 boxed(p-(0,0,.8),(7.6,20,8.2))-1.2-.5*smooth(1,-4,p.z)+.25*fbm(p*(.4,.1,.4)+k,3) cut max(p.y-thick+.02,.02-p.y) inner slice kind k slash 0 flour 0

// ---- Coffee.

mat roasted color=rgb(.058,.026,.013)
  crease = smooth(.055,.015,abs(p.z-.05*sin(p.x*6)))*step(.55,n.y)
  color = mix(color*(1+.3*fbm(p*3+id*50,3)),rgb(.20,.11,.055),crease*.7)
  rough = .42+.08*fbm(p*5,3)
  coat = .35
  coatrough = .22
  displace = -.11*crease+.012*fbm(p*4,3)
  bump = .003*fbm(p*(9,9,14),3)

def coffee_bean kinds=5 : roasted
  solid 1,.42,.74 -smin(.36-.36*len(p.x/.47,(p.y-.36)/.35,p.z/.345),.39-p.y-.12*p.z*p.z,.04) res .02 tilt 0..180,0..60 scale .9..1.1
