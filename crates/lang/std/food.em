// Food. Shapes come in a few kinds that copies share; size, turn and colour
// differ from copy to copy.

// ---- From the pan.

// Browned where it lay in the pan: flat faces up to a dark, wandering line of
// fried edge. The sides stay pale, with a crease halfway and burst bubbles.
mat batter kind=0 high=1.6 brown=1 color=rgb(.66,.42,.13) crust=rgb(.36,.135,.034)
  q = p+kind*37
  c = len(p.x+1.3,p.z-.6)
  gap = min(high-p.y,p.y+.06)+.05*sfbm(q*(1.1,0,1.1),3)
  skin = smooth(.17,.1,gap)
  line = smooth(.02,.08,gap)*smooth(.19,.1,gap)*(.7+.6*sfbm(q*(.8,0,.8)+9,4))
  ring = sfbm((c*1.4,sfbm(q*.3,2),kind),3)*smooth(.8,3,c)
  v = cellid(q*(1.6,3.4,1.6))
  w = cellid(q*(4.3,6,4.3))
  pore = max(smooth(.12+.42*v*v,.02,cells(q*(1.6,3.4,1.6)))*step(.35,v),.5*smooth(.1+.3*w,.02,cells(q*(4.3,6,4.3)))*step(.55,w))*smooth(.25,.4,gap)
  pin = smooth(.12,.05,cells(q*(2.3,.1,2.3)))*skin
  waist = smooth(.3,0,abs(p.y-.78-.2*sfbm(q*.35+3,2)))*smooth(-.35,.3,sfbm(q*.3+5,2))
  side = color*(1+.1*sfbm(q*2.5,4))
  top = crust*(1+.16*sfbm(q*(1.3,.3,1.3),5)+.12*ring)*mix((1,1,1),(.42,.25,.12),clamp(line*brown))
  color = mix(mix(side,side*side*.75,max(smooth(.15,.8,pore),.4*waist)),top,skin)*(1-.4*pin)
  rough = mix(.75,.46+.1*ring,skin)
  sss = .8*(1-skin)
  radius = (.08,.055,.035)
  displace = .22*sfbm(q*(.27,.2,.27),2)*(1-.7*abs(n.y))+.03*sfbm(q*(1.2,1.6,1.2),3)-.17*waist-.24*pore
  bump = .008*sfbm(q*7,4)-.012*pin

def pancake k=floor(0..4) : batter
  lathe 0,0 4.9,0 5.75,.2 6.05,.55 6.08,1.02 5.7,1.42 5,1.59 0,1.6 smooth kind k scale .94..1.06,.9..1.1,.94..1.06

// ---- Dairy.

mat buttery color=rgb(.80,.65,.25)
  foot = smooth(.25,.02,p.y+.06*sfbm(p*1.5,2))
  color = color*(1+.05*sfbm(p*.8,3))
  rough = mix(.36+.12*sfbm(p*1.7,3),.07,foot)
  sss = .9
  radius = (.06,.05,.03)
  bump = .012*sfbm(p*(1.1,5,1.1),3)*(1-foot)

// A pat, softened at the foot and standing in what has melted; the puddle
// reaches into what it lies on, so that it follows every dip.
def butter kinds=4 melt=.4 : buttery
  k = rnd()*50
  r = .05+.35*melt
  solid 4,1.4,3.4 -smin(-boxed(p-(0,.6,0),(3.28,1.12,2.58)-2*r)+r-.07*sfbm(p*.9+k,3)-.16*smooth(.4,0,p.y),p.y,.05) res .035
  if melt>0
    solid 7,.5,6.4 p.y-.32*smooth(-.4,.5,1.5*melt-.6*sfbm(p*(.45,0,.45)+k,3)-boxed(p,(3.2,3,2.5))) oil color rgb(.9,.62,.12) depth .3 res .07 at 0,-.2,0

// ---- Berries.

mat blueberry_skin kind=0 bloom=.85
  q = p+kind*37
  d = len(p.x,p.z)
  a = atan(p.z,p.x)
  up = step(.9,p.y)
  rim = .27+.03*sin(a+kind)+.02*sfbm(q*4,2)
  lobes = .45+.55*pow(abs(cos(2.5*a+.5*sfbm(q*2,2)+kind)),.7)
  crown = up*smooth(rim+.15,rim,d)*smooth(rim-.07,rim-.01,d)*lobes
  pit = up*smooth(rim,rim*.55,d)
  rub = smooth(.1,.4,sfbm(q*(2.3,.8,1.4),4))
  wax = bloom*smooth(-.35,.2,sfbm(q*1.3+id*50,5)+.25*sfbm(q*9,3))*(1-.6*rub)*(1-pit)
  color = mix(mix(rgb(.018,.013,.034),rgb(.105,.155,.29),wax),rgb(.045,.03,.03),.75*pit+.4*crown*lobes)
  rough = mix(.27,.66,wax)
  displace = .085*crown-.15*pit+.03*sfbm(q*1.3,2)
  bump = .0025*sfbm(q*12,3)

def blueberry kinds=6 : blueberry_skin
  ball .75 kind rnd()*9 scale .86..1.12,.8..1,.86..1.12 tilt 0..150,0..60

mat strawberry_flesh kind=0
  ripe = smooth(4.2,3,p.y+.3*sfbm(p*.8,2))
  color = mix(rgb(.72,.30,.13),rgb(.52,.016,.011),ripe)*(1+.18*sfbm(p*.9+id*20,3))
  rough = .33
  coat = .9
  coatrough = .1+.06*sfbm(p*2,3)
  sss = .6
  radius = (.3,.05,.035)
  displace = .12*sfbm(p*.6+kind,2)

mat pip color=rgb(.60,.34,.07)
  stock = 1.1,1.5,5
  color = color*(.75+.5*rnd())
  rough = .35

mat sepal color=rgb(.10,.19,.035)
  vein = smooth(.05,.01,abs(p.x))
  color = color*(1+.35*sfbm(p*2.5+id*20,3))*(1+.5*vein)
  rough = .55
  sss = .3
  bump = .01*vein+.006*sfbm(p*9,3)

def _leaflet long=1.5 wide=.3 curl=.5 : sepal
  extrude 0,0 wide*.8,long*.22 wide,long*.5 wide*.5,long*.8 0,long -wide*.5,long*.8 -wide,long*.5 -wide*.8,long*.22 height .035 smooth warp (p.x,p.y+curl*p.z*p.z/long+.6*p.x*p.x-.1*p.z,p.z)

def _strawberry_up kinds=4
  h = .9+.2*rnd()
  lathe 0,0 .55,.08 1.15,.75 1.6,1.8 1.66,2.75 1.25,3.5 .5,3.72 0,3.6 smooth strawberry_flesh kind rnd()*50 scale .92..1.08,h,.85..1.05
    cover 180 spiral press .05 where step(p.y,3.5) ball .075 pip seg 8 scale .75,.45,1.25
  for i 9
    _leaflet 1.2..1.9 .24...36 -.1...5 at 0,3.7*h+.03,0 turn i*40+(-14..14)
  tube 0,3.5*h,0 .1,4.1*h,.05 .3,4.7*h,.1 radius .09 sepal

def strawberry
  _strawberry_up tilt 75..108,0 turn 0..360 scale .9..1.12

// ---- Citrus.

mat rind color=rgb(.76,.45,.008) kind=0
  g = cells(p*4.2+kind)
  color = color*(1+.10*sfbm(p*.5+id*30,3))*(1-.16*smooth(.32,.05,g))
  rough = .4+.06*sfbm(p*2,3)
  coat = .4
  coatrough = .25
  sss = .25
  radius = (.12,.07,.02)
  displace = .1*sfbm(p*.6+kind,3)
  bump = -.02*smooth(.4,.05,g)+.01*sfbm(p*2.4,3)

// A cut face seen along the fruit's axis: juice sacs in segments, walls,
// pith and the edge of the rind.
mat pulp r=2.7 parts=9 kind=0 color=rgb(.80,.60,.10) skin=rgb(.76,.45,.008)
  d = len(p.x,p.z)
  a = atan(p.z,p.x)/6.2832*parts+.25*sfbm(p*.7+kind,2)
  i = floor(a)
  wall = (.5-abs(fract(a)-.5))*6.2832*d/parts
  pith = r*(.875+.03*sfbm(p*1.3+kind,3))-d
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
  displace = .05*flesh*sac-.03*flesh+.02*sfbm(p*2,3)*(1-flesh)

def _citrus kinds=4 r=2.75 long=7.4 parts=9 cut=0 skin=rgb(.76,.45,.008) flesh=rgb(.80,.60,.10) : rind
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
  _citrus cut half+2*slice tilt (half+slice<.5)*(82..98)+half*(2..14),0 turn 0..360

def orange half=off slice=off
  _citrus r 3.7 long 7.1 parts 10 cut half+2*slice skin rgb(.62,.20,.008) flesh rgb(.86,.21,.006) tilt (half+slice<.5)*(20..98)+half*(2..14),0 turn 0..360

def lime half=off slice=off
  _citrus r 2.3 long 5.6 parts 10 cut half+2*slice skin rgb(.09,.16,.012) flesh rgb(.42,.52,.10) tilt (half+slice<.5)*(82..98)+half*(2..14),0 turn 0..360

// ---- Bread.

// Bubbles of every size, stretched and run together, thin walls between.
mat crumb kind=0 color=rgb(.74,.60,.39)
  q = (p+kind)*(1,1.2,.8)+.3*sfbm(p*.9+kind,2)
  big = cellid(q)
  mid = cellid(q*2.3+5)
  holes = max(smooth(.5*big,.26*big,cells(q))*step(.62,big),.6*smooth(.6*mid,.25*mid,cells(q*2.3+5))*step(.15,mid))
  fine = smooth(.5,.2,cells(q*5))+.4*smooth(.42,.15,cells(q*11))
  color = color*(1+.05*sfbm(q*.5,3))*mix((1,1,1),(.78,.62,.42),max(holes,.36*fine))
  rough = .9
  sss = .85
  radius = (.12,.08,.05)
  displace = -.3*holes+.05*sfbm(q*1.6,3)
  bump = .03*sfbm(q*9,3)-.05*fine

// Baked dough: darkest on top and on edges, dusted with flour, torn open
// where it was slashed.
mat crust kind=0 color=rgb(.40,.165,.045) flour=.5 slash=1
  q = p+kind
  s = p.z*.8+p.x*.55
  k = s-6.2*floor(s/6.2+.5)
  far = smooth(8.6,7,abs(p.x*.8-p.z*.55))*smooth(.35,.6,n.y)*slash
  gash = far*smooth(1.15,.8,abs(k)+.35*sfbm(q*.7,3))
  lip = far*smooth(.35,0,abs(k-1.15))
  bake = clamp(.45+.55*n.y+.6*sfbm(q*.35,4)+.5*lip)
  dust = flour*smooth(-.15,.45,sfbm(q*.6,6)+.35*n.y-.1)*(1-gash)
  skin = mix(rgb(.50,.27,.10),color*mix(1,.5,smooth(.6,1,bake)),bake)
  color = mix(mix(skin,rgb(.60,.40,.20)*(1+.2*sfbm(q*2,4)),gash*.85),rgb(.80,.72,.60),dust*.8)
  rough = mix(.55,.92,max(dust,gash))
  coat = .25*(1-max(dust,gash))
  coatrough = .35
  displace = .3*sfbm(q*.22,2)+.05*sfbm(q*1.1,4)+.35*lip-.5*gash+.12*gash*sfbm(q*1.6,4)
  bump = .02*sfbm(q*5,4)-.03*smooth(.06,.01,crack(q*.9+.3*sfbm(q*2,2)))*(1-gash)

// The cut face of a slice is browned towards the crust around it.
mat slice : crumb
  brown = smooth(-.4,-.08,boxed(p-(0,p.y,.8),(7.6,20,8.2))-1.2-.5*smooth(1,-4,p.z)+.25*sfbm(p*(.4,.1,.4)+kind,3))
  color = mix(color,rgb(.42,.19,.06),brown)

def bread kinds=3 : crust
  lathe 0,0 7.6,0 9.3,.9 10.2,3 9.6,5.6 6.9,7.9 3,8.8 0,9 smooth kind rnd()*50 scale 1.25,1,.72

// From a tin loaf, lying on its cut face.
def bread_slice kinds=3 thick=1.3 : crust
  k = rnd()*50
  solid 11.5,thick,12.5 boxed(p-(0,0,.8),(7.6,20,8.2))-1.2-.5*smooth(1,-4,p.z)+.25*sfbm(p*(.4,.1,.4)+k,3) cut max(p.y-thick+.02,.02-p.y) inner slice kind k slash 0 flour 0

// ---- Coffee.

mat roasted color=rgb(.058,.026,.013)
  stock = .7,1.6,7
  crease = smooth(.055,.015,abs(p.z-.05*sin(p.x*6)))*step(.55,n.y)
  color = mix(color*(1+.3*sfbm(p*3+id*50,3)),rgb(.20,.11,.055),crease*.7)
  rough = .60+.10*sfbm(p*5,3)
  spec = .55
  coat = .12
  coatrough = .36+.12*sfbm(p*4+id*30,3)
  displace = -.11*crease+.018*sfbm(p*4,3)
  bump = .003*sfbm(p*(9,9,14),3)

def coffee_bean kinds=5 : roasted
  solid 1,.42,.74 -smin(.36-.36*len(p.x/.47,(p.y-.36)/.35,p.z/.345),.395-p.y-.5*p.z*p.z-.16*p.x*p.x,.04) res .02 tilt 0..180,0..60 scale .9..1.1

// ---- More fruit.

mat drupe color=rgb(.31,.006,.016)
  color = color*(1+.25*sfbm(p*2+id*30,2))
  rough = .34+.1*sfbm(p*5+id*9,2)
  coat = .4
  coatrough = .2
  sss = .7
  radius = (.16,.03,.035)

def _raspberry_up kinds=4 : drupe
  lathe .35,.75 .75,.4 .98,.75 .92,1.45 .6,2 0,2.25 0,1.6 .3,1.3 .35,.75 smooth at 0,-.18,0
    cover 88 spiral where step(.43,p.y)
      ball .21..0.25 seg 20 at 0,-.2,0
      tube 0,.2,0 .02..0.07,.27,0 .06..0.18,.26...38,.03 radius .004 seg 5 color rgb(.42,.20,.08)

def raspberry
  _raspberry_up tilt 60..125,0 turn 0..360 scale .88..1.08

mat glossy_skin color=rgb(.22,.008,.012) wax=.15
  color = color*(1+.35*sfbm(p*.8+id*50,4))
  rough = .3
  coat = .9
  coatrough = .06+wax*smooth(-.2,.5,sfbm(p*.9+id*20,4))
  sss = .35
  radius = (.15,.03,.03)
  bump = .002*sfbm(p*3,3)

mat stalk color=rgb(.16,.17,.045)
  color = mix(color,rgb(.16,.08,.035),smooth(-.2,.5,sfbm(p*(1.5,.5,1.5)+id*20,3)))
  rough = .6
  bump = .012*sfbm(p*(9,1.5,9),3)

def _cherry_fruit kinds=4 long=3.6..5 : glossy_skin
  lathe 0,.03 .4,0 .95,.35 1.18,1.05 1.08,1.65 .7,2 .3,1.95 0,1.72 smooth scale 1,1,.93..1
  tube 0,1.7,0 .05,long*.4,.05 .25,long*.75,.1 .7,long+1.2,.1 .72,long+1.25,.1,.1 radius .055 stalk

def cherry
  _cherry_fruit tilt 60..110,0 turn 0..360 scale .9..1.1

mat apple_skin kind=0 color=rgb(.36,.022,.016) pale=rgb(.50,.36,.055)
  a = atan(p.z,p.x)
  l = p.y/7
  streak = sfbm((cos(a)*9+kind,sin(a)*9,p.y*.14),5)
  blush = smooth(-.45,.5,.45*cos(a-kind)+.5*streak+.45*sfbm(p*.22+kind,3)+.25-.4*smooth(.28,.05,l))
  dots = smooth(.13,.06,cells(p*(1.6,1.2,1.6)+kind))
  color = mix(pale*(1+.12*streak),color*(1+.5*streak),blush)*(1+.6*dots)
  color = mix(color,rgb(.20,.13,.04),smooth(1.1,.5,len(p.x,p.z)+.5*streak))
  rough = .34
  coat = .5
  coatrough = .16+.1*sfbm(p*.7,3)
  sss = .2
  radius = (.2,.1,.04)
  displace = .13*cos(5*a+kind)*(1-.7*smooth(1,5,p.y))+.16*sfbm(p*.2+kind,2)
  bump = .003*sfbm(p*2.5,3)

def apple kinds=4 color=rgb(.36,.022,.016) pale=rgb(.50,.36,.055) : apple_skin
  lathe 0,.9 .5,.55 1.3,0 2.4,.35 3.5,2.1 3.85,3.9 3.45,5.6 2.4,6.7 1.3,6.75 .55,6.2 .2,5.5 0,5.35 smooth kind rnd()*50 color color pale pale scale .94..1.06,.92..1.06,.94..1.06
  tube 0,5.2,0 .08,6.3,0 .3..0.6,7.3,.1 .5..0.9,7.7,.15,.17 radius .11 stalk

mat pear_skin kind=0 color=rgb(.42,.38,.055)
  dots = smooth(.16,.07,cells(p*2.6+kind))
  russet = smooth(.1,.5,sfbm(p*.5+kind,5)+.9*smooth(7.5,9.6,p.y)+.7*smooth(1,0,p.y)-.1)
  blush = smooth(0,.5,sfbm(p*.2+kind+9,3)+.2*sin(atan(p.z,p.x)+kind))
  color = mix(mix(color,rgb(.42,.17,.04),.55*blush),rgb(.26,.15,.055),max(.8*russet,.55*dots))
  rough = mix(.38,.7,russet)
  coat = .3*(1-russet)
  coatrough = .25
  sss = .2
  radius = (.2,.12,.04)
  displace = .22*sfbm(p*.22+kind,3)
  bump = .006*sfbm(p*3,4)-.01*dots

def pear kinds=4 : pear_skin
  lathe 0,.35 .6,.1 1.5,0 2.9,1.1 3.45,2.9 3.05,4.7 2,6.3 1.5,7.7 1.25,8.9 .75,9.6 .3,9.6 0,9.45 smooth kind rnd()*50 scale .94..1.06,.92..1.06,.94..1.06 warp (p.x+.012*p.y*p.y,p.y,p.z)
  tube .9,9.3,0 1.05,10.4,0 1.5,11.6,.2,.16 radius .13 stalk

mat grape_skin color=rgb(.10,.012,.028)
  bloom = smooth(-.2,.45,sfbm(p*1.1+id*50,4))
  color = mix(color*(1+.5*sfbm(p*.7+id*9,3)),rgb(.22,.22,.27),.45*bloom)
  rough = mix(.2,.6,bloom)
  coat = .5*(1-bloom)
  coatrough = .1
  sss = .55
  radius = (.35,.12,.1)

// Hidden stalks under two layers of berries.
def grapes kinds=2 n=90 : grape_skin
  solid 12,7,18 (len(p.x/(3.1-.15*p.z),(p.y-3.2)/1.3,p.z/7.4)-1)*1.5 stalk
    cover n*.6 gap -.7
      ball .86..1.05 seg 40 scale .95..1.03,1.02..1.15,.95..1.03 at 0,-1.5,0
    cover n gap -.35
      ball .86..1.05 seg 40 scale .95..1.03,1.02..1.15,.95..1.03 at 0,-.6..0,0
  tube 0,3.6,-6.6 0,4.6,-8.6 .5,4.9,-10.2 radius .22 stalk

mat tomato_skin kind=0 color=rgb(.47,.020,.007)
  a = atan(p.z,p.x)
  top = smooth(1.9,.4,len(p.x,p.z)+.6*sfbm(p+kind,2))*step(3,p.y)
  fleck = smooth(.10,.05,cells(p*3.4+kind))
  color = mix(color*(1+.2*sfbm(p*.35+kind,4)),rgb(.38,.19,.03),max(top,.16*fleck))
  rough = .3
  coat = .9
  coatrough = .05+.05*smooth(0,.5,sfbm(p*.6+kind,4))
  sss = .45
  radius = (.3,.05,.03)
  displace = .2*cos(5*a+2*sfbm(p*.2+kind,2))*smooth(4,.6,len(p.x,p.z))+.16*sfbm(p*.25+kind,2)

def tomato kinds=4 : tomato_skin
  lathe 0,.25 1.2,0 2.7,.7 3.55,2.5 3.2,4.3 2.1,5.15 .9,4.95 0,4.6 smooth kind rnd()*50 scale .94..1.06,.92..1.06,.94..1.06
  for i 5
    _leaflet 2..2.9 .26...36 .3...65 at 0,5.2,0 turn i*72+(-12..12)
  tube 0,4.6,0 .1,5.4,0 .35,6.1,.1,.2 radius .16 stalk

// ---- Herbs.

// Side veins leave the midrib slanting forward and bend towards the tip.
mat leaf color=rgb(.085,.215,.022) long=5
  s = (p.z-.9*abs(p.x)+.35*p.x*p.x/long*2)/long*5.4
  side = smooth(.09,.02,abs(fract(s)-.5))*smooth(.02,.25,abs(p.x))
  vein = max(smooth(.05,.015,abs(p.x)),.55*side)
  color = mix(color,rgb(.21,.33,.07),.6*vein)*(1+.25*sfbm(p*.8+id*30,4))
  rough = .38+.08*sfbm(p*3,3)
  coat = .3
  coatrough = .28
  through = .3
  bump = -.02*vein+.02*sfbm(p*3,3)

// Puffed up between the veins, the midrib sunk, the rim turned down.
def _basil_leaf kinds=4 long=3.4..5 : leaf
  w = long*.36
  extrude 0,0 w*.55,long*.04 w*.98,long*.24 w,long*.46 w*.76,long*.7 w*.34,long*.9 0,long*1.02 -w*.34,long*.9 -w*.76,long*.7 -w,long*.46 -w*.98,long*.24 -w*.55,long*.04 height .03 smooth long long warp (p.x*.92,p.y+w*.34*sin(min(abs(p.x)/w,1)*2.5)+.075*w*pow(abs(sin(3.1416*(p.z-.9*abs(p.x)+.7*p.x*p.x/long)/long*5.4)),.7)*smooth(.02,.5,abs(p.x)/w)+.8*sin(p.z/long*2.6)-.35*p.z/long,p.z)

def basil : leaf
  for i 4
    _basil_leaf long i*.35+(3..4) at 0,.35*i,0 turn i*95+(-15..15)
  tube 0,0,0 .1,.8,0 0,1.7,.05 radius .11 color rgb(.16,.27,.06)

// ---- Eggs and cheese.

mat eggwhite r=4 yolk=1.7 kind=0 fried=1
  d = len(p.x,p.z)+.5*sfbm(p*.5+kind,3)
  lace = fried*smooth(r-.7,r+.1,d)*smooth(-.35,.25,sfbm(p*1.6+kind,4)+.25)
  color = mix(rgb(.84,.82,.74),rgb(.34,.15,.04),lace)
  rough = mix(.28,.5,lace)
  coat = .6*(1-lace)
  coatrough = .12
  sss = 1-.7*lace
  radius = (.35,.3,.22)
  displace = fried*(.10*sfbm(p*.9+kind,4)*smooth(1.2,2.4,d)+.05*lace*sfbm(p*3+kind,3)-.10*smooth(.35,.15,cells(p*1.1+kind))*smooth(r-1.8,r-.6,d))

mat yolk color=rgb(.80,.30,.008) set=0
  color = mix(color,rgb(.82,.50,.06),set)*(1+.06*sfbm(p*1.5,3))
  rough = mix(.2,.8,set)
  coat = 1-set
  coatrough = .04
  sss = .9
  radius = (.25,.1,.02)
  bump = set*.02*sfbm(p*5,4)

def fried_egg kinds=3 : eggwhite
  k = rnd()*50
  lathe 0,0 3.7,0 4,.09 3.8,.22 2.8,.38 1.5,.6 0,.7 smooth kind k warp (p.x*(1+.13*sin(atan(p.z,p.x)*2+k)+.10*sin(atan(p.z,p.x)*3+2*k)),p.y,p.z*(1+.13*sin(atan(p.z,p.x)*2+k)+.10*sin(atan(p.z,p.x)*3+2*k)))
  lathe 1.75,.35 1.68,.85 1.35,1.25 .75,1.5 0,1.58 smooth yolk at .2,0,-.15

mat eggshell color=rgb(.50,.25,.125)
  stock = 1.1,2.5,20
  color = color*(1+.10*sfbm(p*1.1+id*50,4))*(1+.35*smooth(.12,.04,cells(p*2.2+id*30))*step(.6,rnd()))
  rough = .55
  sss = .3
  radius = (.12,.08,.06)
  bump = .004*sfbm(p*7,3)-.003*smooth(.3,.1,cells(p*9))

def egg half=off : eggshell
  if half
    lathe 0,0 .8,.12 1.65,.95 2.05,2.1 2.15,2.2 smooth eggwhite fried 0 scale 1,1,1.28
    lathe 1.24,2.17 2.15,2.2 eggwhite fried 0 scale 1,1,1.28
    lathe 0,2.24 1.0,2.23 1.24,2.17 smooth yolk set .85 scale 1,1,1.28
  else
    lathe 0,0 .8,.12 1.75,1 2.18,2.4 1.85,4.1 1.1,5.3 .5,5.72 0,5.82 smooth tilt 84..96,0 turn 0..360 scale .95..1.05

mat cheese_paste color=rgb(.90,.70,.27)
  color = color*(1+.05*sfbm(p*.35,3))
  rough = .42+.08*sfbm(p*1.3,3)
  sss = .85
  radius = (.16,.12,.05)
  bump = .012*sfbm(p*(.8,4,.8),4)

def cheese kinds=3 : cheese_paste
  k = rnd()*50
  solid 13,6,11 max(boxed(p-(0,2.9,0),(11.6,5.5,9))-.15,.42*p.x+.91*abs(p.z)-2.6)+.08*sfbm(p*.35+k,3) cut if(cellid(p*.42+k)>.5,.42*cellid(p*.42+k)-cells(p*.42+k),-.3)*2.2 inner cheese_paste res .07

// ---- From the oven.

mat pastry color=rgb(.52,.24,.065)
  s = uv.y
  ridge = fract(s/1.9+.02*sin(uv.x))
  high = smooth(0,.75,ridge)*smooth(1,.93,ridge)
  leafy = sfbm((s*3.2,uv.x*.35,3),4)
  bake = clamp(.25+.75*high+.5*sfbm(p*.6,3)+.3*n.y)
  color = mix(rgb(.70,.45,.18),color*mix(1,.5,smooth(.75,1.1,bake)),bake)*(1+.18*leafy)
  rough = .42+.15*leafy
  coat = .4*high
  coatrough = .25
  displace = .3*high+.05*leafy+.1*sfbm(p*.5,3)
  bump = .02*leafy+.01*sfbm(p*4,3)

def croissant kinds=3 : pastry
  tube -5.2,.9,3.4,.35 -4.7,1.2,1.2,1 -3,1.7,-.7,1.75 0,2,-1.5,2.15 3,1.7,-.7,1.75 4.7,1.2,1.2,1 5.2,.9,3.4,.35 flat .82 at 0,.42,0

mat cookie_dough kind=0 color=rgb(.50,.27,.095)
  stock = .7,.8,3
  q = p+kind
  c = crack(q*(.55,.2,.55)+.35*sfbm(q*.8,3))
  edge = smooth(2.2,3.8,len(p.x,p.z))
  color = mix(color,rgb(.30,.125,.035),.7*edge+.25*sfbm(q*.9,3))*(1+.12*sfbm(q*3,3))*(1-.35*smooth(.13,.02,c)*(1-edge))
  rough = .72
  sss = .3
  radius = (.1,.06,.04)
  displace = .10*sfbm(q*.6,3)+.05*sfbm(q*2,3)-.15*smooth(.2,.03,c)*step(.4,n.y)
  bump = .02*sfbm(q*6,4)

mat cocoa color=rgb(.075,.030,.015)
  stock = 1.3,1.4,5
  color = color*(1+.12*sfbm(p*.8+id*20,3))
  rough = .3+.1*sfbm(p*1.2+id*9,4)
  coat = .25
  coatrough = .2
  sss = .25
  radius = (.05,.03,.02)
  bump = .004*sfbm(p*2,3)

def cookie kinds=4 : cookie_dough
  lathe 0,0 3.4,0 3.9,.18 3.85,.5 3.2,.85 1.8,1.08 0,1.15 smooth kind rnd()*50 warp (p.x*(1+.05*sin(atan(p.z,p.x)*3)),p.y,p.z)
    cover 18 where step(.35,p.y)*step(len(p.x,p.z),3.3)
      box .5..0.9,.5..0.8,.5..0.9 cocoa round .14 at 0,-.36,0 turn 0..360 tilt -15..15,-15..15

// Shortbread: a fluted edge and rows of holes pricked before baking.
mat shortbread : cookie_dough color=rgb(.60,.38,.16)
  a = atan(p.z,p.x)
  hole = smooth(.13,.07,len(fract(p.x/1.1+.5)-.5,fract(p.z/1.1+.5)-.5)*1.1)*step(len(p.x,p.z),2.3)*step(.5,n.y)
  color = mix(color,rgb(.40,.19,.055),.6*smooth(2.6,3.3,len(p.x,p.z)))*(1-.4*hole)
  displace = .10*cos(a*22)*(1-abs(n.y))+.05*sfbm(q*.9,3)-.3*hole

def biscuit kinds=3 : shortbread
  lathe 0,0 3.1,0 3.25,.12 3.25,.55 3.05,.72 0,.75 kind rnd()*50

// A bar of squares, two centimetres each.
mat squares : cocoa
  gap = min(abs(fract(p.x/2+.5)-.5),abs(fract(p.z/2+.5)-.5))*2
  displace = -.34*smooth(.3,.04,gap)*step(.4,n.y)

def chocolate w=4 d=6 : squares
  box w*2,.95,d*2 round .12

// ---- Sweet and spice.

mat sugar color=rgb(.80,.79,.75)
  stock = 1.6,2,6
  g = hash(floor(p*17))
  color = color*(.92+.12*g)
  rough = mix(.75,.12,step(.93,g))
  spec = 1.4
  sss = .7
  radius = (.12,.12,.11)
  displace = .035*sfbm(p*2.2,2)
  bump = .02*cells(p*17)

def sugar_cube kinds=4 : sugar
  box 1.55,1.35,1.55 round .07

def ice_cube kinds=4 : ice
  k = rnd()*50
  solid 3.6,3.4,3.6 boxed(p-(0,1.6,0),(2.7,2.5,2.7))-.3+.14*sfbm(p*.7+k,2)+.02*sfbm(p*2.2+k,2) res .05

// Fibres run along the stick; the scraped outside shows paler streaks.
mat bark color=rgb(.22,.082,.030)
  stock = .6,1.5,5
  fibre = sfbm((uv.x*6+.9*sfbm((uv.x,uv.y*.7,id*9),2),uv.y*.45,id*20),4)
  streak = smooth(.25,.6,sfbm((uv.x*1.6+.5*sfbm((uv.x*.7,uv.y*.5,id*3),2),uv.y*.12,id*30),3))
  color = mix(color,rgb(.40,.21,.10),.55*streak)*(1+.4*fibre)*(1+.2*sfbm(p*.6+id*9,3))
  rough = .75
  bump = .022*fibre

// Quills: a strip rolled in from both sides, dried a little crooked.
def cinnamon : bark
  k = rnd()*50
  for i 2
    band (i*2-1)*((.18+.62*u)*cos(u*13)+.62),.95+(.18+.62*u)*sin(u*13) width 7..9 thick .09 warp (p.x+.16*sfbm((p.z*.3,k,i),1),p.y*(1+.14*sfbm((p.z*.3,k,p.x*.3),1)),p.z+.2*sfbm((p.x*1.1,p.y*1.1,k),1))

// A drop, flattened, in a dry skin that shrank into fine wrinkles.
mat almond_skin color=rgb(.20,.072,.024)
  stock = 1,1.6,7
  a = atan(p.y-.42,p.x)
  l = sfbm((a*4+.5*sfbm(p*2+id*7,2),p.z*.8,id*20),4)
  color = color*(1+.22*l)*(1+.18*sfbm(p*3+id*30,3))
  rough = .66+.1*l
  sheen = .1
  bump = .03*l*smooth(1.25,.9,abs(p.z))

def almond kinds=5 : almond_skin
  solid 1.4,.9,2.8 (len(p.x/.6,(p.y-.42)/.38)-.95*sqrt(max(1+p.z/1.3,0))*pow(max(1-p.z/1.3,.0001),.8))*.38 res .04 scale .88..1.1 turn 0..360 tilt 0..14,0

def honey_dipper : birch
  lathe 0,0 .45,.05 .9,.35 1.12,.6 1.12,.72 .55,.85 .55,.98 1.3,1.1 1.3,1.25 .6,1.38 .6,1.5 1.38,1.62 1.38,1.77 .6,1.9 .6,2.02 1.3,2.14 1.3,2.29 .55,2.42 .55,2.54 1.05,2.66 1.05,2.8 .45,3 .42,3.6 .36,8 .4,13 .5,14.6 .3,15.2 0,15.25 round .05 tilt 88,0

// ---- Sushi.

mat rice color=rgb(.74,.71,.63)
  stock = 1.1,1.5,3
  color = color*(1+.06*(id-.5)+.05*sfbm(p*3,2))
  rough = .42
  coat = .3
  coatrough = .16
  sss = .8
  radius = (.10,.09,.07)

// Lines of fat bend across the slice.
mat salmon color=rgb(.62,.115,.030)
  stock = 1.05,1.5,2
  s = (uv.x+.5*uv.y+.16*uv.y*uv.y)/.75+.55*sfbm(p*.45+id*20,4)
  fat = smooth(.16+.14*sfbm(p*1.3+id*40,3),0,abs(fract(s)-.5))
  color = mix(color*(1+.22*sfbm(p*1.1+id*9,3)),rgb(.80,.47,.30),.8*fat)
  rough = .4
  coat = .8
  coatrough = .07+.08*smooth(0,.5,sfbm(p*1.5+id*3,3))
  sss = .75
  radius = (.24,.06,.035)
  bump = .02*sfbm((s*3,uv.y*.8,id*9),3)

mat nori color=rgb(.011,.016,.008)
  stock = .4,1.5,8
  color = color*(1+.5*sfbm(p*2,4))
  rough = .42+.1*sfbm(p*3,3)
  spec = .7
  bump = .02*sfbm(p*(3,1.2,3),4)

mat cucumber color=rgb(.40,.52,.20)
  stock = 1,1.5,3
  seed = smooth(.35,.2,cells(p*(2.6,1,2.6)+id*9))*smooth(.55,.2,abs(p.z))
  color = mix(color,rgb(.62,.66,.40),.6*seed)
  rough = .3
  coat = .6
  sss = .7
  radius = (.12,.14,.06)

// Pressed by hand: grains lie close along the block, a few stand off.
def nigiri kinds=3 fish=salmon : rice
  k = rnd()*50
  solid 6.4,2.2,3.4 boxed(p-(0,.98,0),(3.9,.9,1.2))-.5+.10*sfbm(p*.8+k,2)
    cover 420 gap -.35
      ball .115 seg 10 scale .95,.8,2.2..2.8 turn 0..360 tilt -14..14,0 at 0,-.03,0
  band -3.05,.7 -2.8,1.65 -1.6,2.24 0,2.4 1.6,2.24 2.8,1.6 3.1,.62 width 2.7 thick .4 smooth fish warp (p.x+.22*p.z,p.y-.11*p.z*p.z+.10*sfbm((p.x*.6,k,p.z*.6),2),p.z+.10*sfbm((p.x*.7,k+9,0),2))

// Cut face up, the filling in the middle.
def maki kinds=3 fish=salmon : rice
  cyl 2 2.15 round .1
    cover 160 gap -.35 where step(2.1,p.y)*step(len(p.x,p.z),1.84)*step(.05,boxed(p,(2,9,1.1)))
      ball .115 seg 10 scale .95,.8,2.2..2.8 turn 0..360 tilt -20..20,0 at 0,-.04,0
  lathe 2.05,0 2.11,0 2.11,2.36 2.05,2.36 2.05,0 nori
  box .95,2.27,.8 round .14 fish at .42,0,.05 turn 4..16
  box .72,2.24,.85 round .12 cucumber at -.5,0,-.02 turn -12..4

// A pair, square at the back and round at the tip.
def chopsticks : walnut
  for i 2
    tube 0,.36,-11.4,.36 0,.28,3,.27 0,.2,11.4,.17 at (i-.5)*1.1,0,0 turn (i-.5)*3
