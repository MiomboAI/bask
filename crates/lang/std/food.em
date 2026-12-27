// Food. Shapes come in a few kinds that copies share; size, turn and colour
// differ from copy to copy.

// ---- From the pan.

// Browned where it lay in the pan: a freckled face that ends in wavering, broken
// lines of darker fat, one inside the other, and from there turns gold and then
// pale. The sides are a fine sponge, full of small holes along the middle, with
// a few bubbles torn open, and hang over a crease.
mat batter kind=0 high=1.6 brown=1 done=.5 color=rgb(.79,.63,.335)
  q = p+kind*37
  d = len(p.x,p.z)
  // How far in from where the face bends down to the side.
  gap = min(high-p.y,p.y+.06)
  in = 5.65-d-1.5*max(gap-.08,0)+.42*sfbm(q*(.45,0,.45),4)
  skin = smooth(-.12,.22,in+.10*sfbm(q*(3,1,3),3))
  gold = smooth(-.95,.05,in+.3*sfbm(q*(.7,.7,.7),2)+.14*sfbm(q*(2.2,1,2.2),3))
  side = smooth(.02,-.4,in)
  // There it crept outwards in the pan as it set, and burnt line by line.
  line = in-.10+.22*sfbm(q*(.8,0,.8)+9,3)
  inner = in-.52+.45*sfbm(q*(.6,0,.6)+21,3)
  seam = max(smooth(.13,.02,abs(line))*smooth(-.45,.2,sfbm(q*(.55,0,.55)+5,3)),.75*smooth(.09,.015,abs(inner))*smooth(-.12,.3,sfbm(q*(.5,0,.5)+33,3)))
  // Freckles, where the skin touched the pan or did not.
  tone = .5*sfbm(q*(.35,.1,.35),3)+.55*sfbm(q*(2.6,.4,2.6),5)
  c = cells(q*(.8,.2,.8))
  lace = .45*smooth(.3,.12,c)*step(.55,cellid(q*(.8,.2,.8)))
  // Bubbles torn open on the side: a few wide ones, many fine ones that run
  // together along the middle.
  belt = smooth(.75,.1,abs(p.y-.72+.12*sfbm(q*.4,2)))
  b = q*(1,1.25,1)+.10*sfbm(q*3,3)
  u = cellid(b*1.15)
  torn = smooth(.10+.20*u,.02+.13*u,cells(b*1.15))*step(.8,u)
  v = cellid(b*4.2)
  hole = smooth(.30*v,.30*v-.12,cells(b*4.2))*step(.54-.3*belt,v)
  w = cellid(b*9.5)
  pore = smooth(.40*w,.40*w-.16,cells(b*9.5))*step(.45-.3*belt,w)
  open = max(torn,.85*hole,.6*pore)*side
  fold = smooth(.2,0,abs(p.y-.42-.16*sfbm(q*.35+3,2)))*smooth(-.2,.35,sfbm(q*.3+5,2))
  pale = color*(1+.12*sfbm(q*1.2,4)+.09*sfbm(q*8,3))*mix((1,1,1.08),(1,.95,.80),smooth(.2,1.2,p.y))
  face = mix(rgb(.57,.275,.09),rgb(.43,.165,.042),done)*(1+.6*tone)*(1+.7*lace)
  color = mix(mix(pale,rgb(.68,.36,.075),.85*gold*gold),face,skin)
  color = mix(color,rgb(.20,.045,.008),min(.9*seam,.9)*brown)*mix((1,1,1),(.60,.44,.26),max(open,.35*fold*side))
  rough = mix(.9,.72,skin)
  spec = .25
  sss = .8*(1-skin)
  radius = (.06,.045,.03)
  displace = .62*sfbm(q*(.2,.12,.2),2)*(1-.8*abs(n.y))+.04*sfbm(q*(.9,1.3,.9),3)-.13*fold*side-.26*torn*side-.10*hole*side
  bump = (.022*sfbm(q*7,4)-.045*pore)*side+(.009*sfbm(q*(6,1,6),4)-.012*smooth(.09,.03,cells(q*(1.7,.1,1.7))))*skin
  soaks = .1

// One pancake; `stack 5 pancake` piles them up. No two spread alike in the pan:
// each has lobes where it ran out, a thick side and a thin one, and a rim that
// sags over what it lies on.
def pancake k=floor(0..6) done=0..1 : batter
  lathe 0,0 4.9,0 5.75,.2 6.05,.55 6.08,1.02 5.7,1.42 5,1.59 0,1.6 smooth kind k done done scale .85..1.06,.74..1.2,.85..1.06 warp (p.x,p.y*(1+.14*sin(atan(p.z,p.x)+k*1.9)*smooth(0,5,len(p.x,p.z)))+smooth(2.5,6,len(p.x,p.z))*(.16*sin(2*atan(p.z,p.x)+k*2.4)+.12*sin(3*atan(p.z,p.x)+k*4.1)+.07*sin(5*atan(p.z,p.x)+k*1.7)),p.z)

// ---- Dairy.

// Butter: pale and soft, melting where it stands on something warm.
mat buttery color=rgb(.85,.69,.33)
  foot = smooth(.2,.03,p.y+.08*sfbm(p*1.5,2))
  color = color*(1+.04*sfbm(p*.8,3)+.03*sfbm(p*6,3))*mix((1,1,1),(1,.9,.6),.75*foot)
  rough = mix(.36+.12*sfbm(p*1.7,3),.1,foot)
  sss = .9
  radius = (.045,.035,.02)
  bump = (.010*sfbm(p*(.7,9,.7),3)+.012*sfbm(p*(1.1,5,1.1),3))*(1-foot)

// A pat of butter on something warm; `melt` is how far it has melted, 0 to 1.
// The more, the rounder its edges, the lower its corners and the wider it sags
// at the foot, in a puddle that reaches into what it lies on, so that it follows
// every dip.
def butter kinds=4 melt=.5 : buttery
  k = rnd()*50
  r = .04+.32*melt
  solid 4.2,1.7,4 -smin(-boxed(p-(0,.56+.05*p.x-.04*p.z-.09*melt*(p.x*p.x+p.z*p.z),0),(3.1,1.2,2.8)-2*r)+r-(.04+.05*melt)*sfbm(p*.8+k,3)-melt*(.6*smooth(.6,0,p.y)+.35*smooth(.12,0,p.y)),p.y,.04) res .035
  if melt>0
    solid 7,.5,6.4 p.y-.30*smooth(-.4,.5,1.5*melt-.6*sfbm(p*(.45,0,.45)+k,3)-boxed(p,(2.9,3,2.7))) oil color rgb(.95,.74,.22) depth .3 res .07 at 0,-.2,0

// ---- Berries.

// Dark skin under a bloom of pale wax that rubs off where berries touch, and
// at the top the pit that the flower left.
mat blueberry_skin kind=0 bloom=.9
  q = p+kind*37
  d = len(p.x,p.z)
  up = step(.3,p.y)
  pit = up*smooth(.21,.13,d)
  rub = smooth(.02,.3,sfbm(q*(2,.8,1.3),3)+.25*sfbm(q*(7,3,5),3))
  wax = bloom*smooth(-.55,.15,sfbm(q*1.2+id*50,5)+.35*sfbm(q*11,4))*(1-.85*rub)*(1-pit)
  color = mix(rgb(.010,.012,.036),rgb(.095,.165,.40),wax)*mix(1,.35,pit)
  rough = mix(.2,.62,wax)
  coat = .6*(1-wax)
  coatrough = .12
  displace = .035*smooth(.36,.2,d)*up-.2*pit+.035*sfbm(q*1.1,2)
  bump = .004*sfbm(q*14,3)*wax

// What is left of the flower: five torn, dry lobes around the pit.
mat _crown : blueberry_skin
  dry = smooth(.24,.36,len(p.x,p.z)+.05*sfbm(p*9,2))
  color = mix(rgb(.03,.035,.075),rgb(.055,.036,.03),dry)*(1+.4*sfbm(p*12,2))
  rough = .7
  displace = 0

def _blueberry_up kinds=9
  k = rnd()*9
  s = .7..1.1
  group scale s*(.96..1.04),s*(.83...93),s
    ball .74 blueberry_skin kind k
    for i 5
      extrude -.10,.13 -.13,.2 -.10,.27 -.02,.29+.09*rnd() .05,.26 .11,.24 .13,.18 .10,.13 height .025 _crown warp (p.x,p.y+1.475+(.05...14)*smooth(.12,.3,p.z)-.75*p.z*p.z,p.z) turn i*72+(-9..9)

// A blueberry with its bloom, each lying another way.
def blueberry : blueberry_skin
  _blueberry_up tilt -100..100,-60..60 turn 0..360

// Ripe from the tip up: that is deepest. Some have stayed pale at the shoulder,
// and white under the leaves, where no sun came. Between the seeds the flesh
// swells into cushions, each with a glint of its own.
mat strawberry_flesh kind=0 pale=0
  q = p+kind
  up = p.y/3.6+.10*sfbm(q*(.9,.35,.9),3)
  blush = smooth(-.4,.5,sfbm(q*(.45,.3,.45)+7,2))
  ripe = mix(rgb(.175,.0025,.0035),rgb(.34,.0075,.0065),smooth(.05,.85,up+.25*blush))
  ripe = mix(ripe,rgb(.52,.055,.02),smooth(.60,.98,up)*(.12+.8*pale)*(.4+.6*blush))
  color = mix(ripe,rgb(.66,.42,.24),smooth(.96,1.07,up+.05*sfbm(q*(4,.4,4),2))*(.3+.7*pale))*(1+.10*sfbm(q*2.1,3))
  rough = .28
  coat = 1
  coatrough = .025+.05*smooth(-.1,.5,sfbm(q*1.3,3))
  sss = .7
  radius = (.11,.02,.015)
  displace = .22*sfbm(q*(.42,.3,.42),2)+.035*sfbm(q*1.5,2)
  bump = .003*sfbm(q*5,3)

// Straw-coloured on the sunny side, green and red-brown elsewhere.
mat pip color=rgb(.62,.40,.10)
  stock = 1.1,1.5,5
  k = cellid(p*2.7)
  color = mix(mix(color,rgb(.40,.40,.08),step(.55,k)),rgb(.26,.075,.022),step(.78,k))*(.7+.6*cellid(p*2.7+40))
  rough = .3
  coat = .5

// Limp and light: it bends aside for whatever is heavier.
mat sepal color=rgb(.085,.195,.034)
  stock = .8,.1,1
  vein = smooth(.045,.012,abs(p.x))
  side = smooth(.035,.01,abs(fract(p.z*2.6-1.6*abs(p.x))-.5)*.4)*smooth(.02,.1,abs(p.x))
  below = step(n.y,0)
  dry = smooth(.75,1.25,p.z/1.6+.6*sfbm(p*1.2+id*30,3))*step(.6,rnd())
  color = mix(mix(color,rgb(.21,.30,.12),.6*below)*(1+.4*sfbm(p*2.2+id*20,3))*(1+.45*vein+.25*side),rgb(.26,.15,.06),.8*dry)
  rough = .42
  sheen = .2
  through = .3
  bump = .012*vein+.008*side+.006*sfbm(p*9,3)

def _leaflet long=1.5 wide=.3 curl=.5 : sepal
  extrude 0,0 wide*.8,long*.22 wide,long*.5 wide*.5,long*.8 0,long -wide*.5,long*.8 -wide,long*.5 -wide*.8,long*.22 height .035 smooth warp (p.x,p.y+curl*p.z*p.z/long+.6*p.x*p.x-.1*p.z,p.z)

// Lance-shaped, folded along the middle, with a tooth here and there. The outer
// ones lie over the shoulder of the berry and past it, the inner ones stand up
// and curl back.
def _calyx_leaf kinds=12 inner=0 : sepal
  l = mix(1.75..2.6,1.2..1.8,inner)
  w = l*(.17...23)
  roll = mix(-.12...3,.3...9,inner)
  extrude 0,0 w*.7,l*.14 w,l*.36 w*1.12,l*.44 w*.86,l*.47 w*.62,l*.7 w*.2,l*.9 0,l -w*.25,l*.88 -w*.7,l*.66 -w*.92,l*.52 -w*1.1,l*.4 -w*.94,l*.32 -w*.66,l*.12 height .028 smooth warp (p.x+.25*(-1..1)*p.z*p.z/l,p.y+(.1...5)*abs(p.x)+roll*p.z*p.z*p.z/(l*l),p.z-.45*max(roll,0)*p.z*p.z*p.z*p.z/(l*l*l))

// A cone, a wedge or a heart, by kind; the seeds crowd at the tip, each at the
// bottom of a pit that meets the next.
def _strawberry_up kinds=6
  s = .84..1.1
  k = rnd()*50
  group scale .98..1.2,.88..1.25,.84..1
    lathe 0,0 .42,.06 .98*s,.7 1.46*s,1.75 1.68,2.7 1.45,3.35 .8,3.62 .3,3.5 0,3.45 smooth strawberry_flesh kind k pale smooth(.55,.95,rnd())
      cover 210 spiral press .08,.2 where step(p.y,3.4)*(1+1.2*smooth(2.2,.2,p.y)) ball .062 pip seg 8 scale .78,.6,1.3
    for i 13
      _calyx_leaf inner step(8,i) at 0,3.5+.012*i,0 turn i*if(i<8,45,72)+(-14..14)
    tube 0,3.4,0,.15 .06,3.8,.03,.09 .2...4,4.4,.1,.075 .4...8,4.7..5.2,.2,.07 radius 1 sepal

// A ripe strawberry with its leaves, lying on its side.
def strawberry : strawberry_flesh
  _strawberry_up tilt 75..108,0 turn 0..360 scale .8..1.12

// ---- Citrus.

// The peel of a lemon or an orange, full of pores.
mat rind color=rgb(.76,.45,.008) kind=0
  c = p*7+kind+.3*sfbm(p*2,2)
  dip = smooth(.42,.10,cells(c))*(.5+.7*cellid(c))
  color = color*(1+.12*sfbm(p*.5+id*30,3))*(1-.10*dip)
  rough = .42+.05*sfbm(p*2,3)
  coat = .5
  coatrough = .22+.06*sfbm(p*.7+kind,2)
  sss = .25
  radius = (.12,.07,.02)
  displace = .09*sfbm(p*.6+kind,3)+.02*sfbm(p*1.7+kind,2)
  bump = -.022*dip+.006*sfbm(p*3,3)

// A cut face seen along the fruit's axis: slim sacs of juice that hang from the
// pith towards the core, clear enough to glow; thin walls, pith and the edge of
// the rind.
mat pulp r=2.7 parts=9 kind=0 color=rgb(.87,.69,.065) skin=rgb(.76,.45,.008)
  d = len(p.x,p.z)
  a = atan(p.z,p.x)/6.2832*parts+.3*sfbm((p.x*.35,kind,p.z*.35),2)
  i = floor(a)
  f = fract(a)
  wall = (.5-abs(f-.5))*6.2832*d/parts
  pith = r*(.885+.03*sfbm(p*1.3+kind,3))-d
  in = min(min(wall-.006-.012*cellid((i,kind,3)),pith),d-r*(.05+.05*sfbm(p*4+kind,2)))-.05*smooth(.22,0,wall)*smooth(.22,0,pith)
  flesh = smooth(0,.022,in)
  // Sacs of juice, drawn out from the rind to the middle, no two rows alike.
  q = (d*1.3+3*cellid((floor(f*5),i,kind))+.25*sfbm(p*1.5,2),f*5+.35*sfbm(p*1.1+kind,2),i*7+kind)
  sac = smooth(0,.30,crack(q))
  deep = cellid(q)
  white = mix(rgb(.86,.80,.60),color,.10)
  zest = smooth(.17,.10,r-d+.03*sfbm(p*5,2))
  color = mix(mix(white,skin*(1-.25*smooth(.3,.1,cells(p*8))),zest),color*(1.12-.22*sac)*(.55+.55*deep),flesh)
  // Under a film of juice flesh has no gloss of its own: both bend light alike.
  spec = mix(.3,0,flesh)
  rough = mix(.6,.2,flesh)
  coat = flesh+.25*(1-flesh)
  coatrough = mix(.25,.03,flesh)
  sss = mix(.6*(1-.8*zest),.8,flesh)
  radius = (.42,.34,.09)
  displace = .05*flesh*sac*(.5+deep)-.05*flesh+.03*sfbm(p*1.1+kind,3)+.012*sfbm(p*5,2)*(1-flesh)
  bump = flesh*(.035*sac+.025*deep*sac+.012*sfbm(p*9,2))

mat _seed color=rgb(.70,.58,.35)
  color = color*(1+.2*sfbm(p*2+id*9,3))
  rough = .4
  coat = .6
  coatrough = .12
  sss = .4

def _citrus kinds=4 r=2.75 long=7.4 parts=9 cut=0 seeds=2 color=rgb(.76,.45,.008) flesh=rgb(.87,.69,.065) : rind
  k = rnd()*50
  m = long*.5
  if cut==0
    lathe 0,0 r*.13,.02 r*.24,m*.08 r*.6,m*.26 r*.93,m*.65 r,m r*.94,m*1.38 r*.62,m*1.75 r*.25,m*1.9 r*.16,m*2 0,m*1.99 smooth color color kind k
  if cut==1
    lathe 0,0 r*.13,.02 r*.24,m*.08 r*.6,m*.26 r*.93,m*.65 r,m smooth color color kind k
    lathe 0,m r,m r*.94,m-.4 pulp r r parts parts kind k color flesh skin color
    for i seeds
      group turn i*140+(0..100)
        lathe 0,0 .06,.08 .19,.45 .22,.7 .12,.92 0,.97 smooth _seed tilt 86..94,0 at 0,m-(0...12),r*(.2...36)
  if cut==2
    lathe r*.99,0 r,.25 r*.99,.5 color color kind k
    lathe 0,.5 r*.99,.5 pulp r r parts parts kind k color flesh skin color
    lathe r*.99,0 0,0 pulp r r parts parts kind k color flesh skin color

// A lemon. `lemon half` is cut across, `lemon slice` is a round of it.
def lemon half=off slice=off color=rgb(.76,.45,.008) : rind
  _citrus color color cut half+2*slice tilt (half+slice<.5)*(82..98)+half*(38..48),0 turn if(half,-40..40,0..360)

// An orange. `orange half` is cut across, `orange slice` is a round of it.
def orange half=off slice=off color=rgb(.62,.20,.008) : rind
  _citrus r 3.7 long 7.1 parts 10 cut half+2*slice color color flesh rgb(.86,.21,.006) tilt (half+slice<.5)*(20..98)+half*(38..48),0 turn if(half,-40..40,0..360)

// A lime. `lime half` is cut across, `lime slice` is a round of it.
def lime half=off slice=off color=rgb(.09,.16,.012) : rind
  _citrus r 2.3 long 5.6 parts 10 seeds 0 cut half+2*slice color color flesh rgb(.42,.52,.10) tilt (half+slice<.5)*(82..98)+half*(38..48),0 turn if(half,-40..40,0..360)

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
  soaks = .15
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

// An oval loaf with a floured crust, slashed and torn open.
def bread kinds=3 : crust
  lathe 0,0 7.6,0 9.3,.9 10.2,3 9.6,5.6 6.9,7.9 3,8.8 0,9 smooth kind rnd()*50 scale 1.25,1,.72

// From a tin loaf, lying on its cut face.
def bread_slice kinds=3 thick=1.3 : crust
  k = rnd()*50
  solid 11.5,thick,12.5 boxed(p-(0,0,.8),(7.6,20,8.2))-1.2-.5*smooth(1,-4,p.z)+.25*sfbm(p*(.4,.1,.4)+k,3) cut max(p.y-thick+.02,.02-p.y) inner slice kind k slash 0 flour 0

// ---- Coffee.

// Roasted coffee, dark brown.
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

// A roasted coffee bean. `pile 80 coffee_bean` is a heap of them.
def coffee_bean kinds=5 : roasted
  solid 1,.42,.74 -smin(.36-.36*len(p.x/.47,(p.y-.36)/.35,p.z/.345),.395-p.y-.5*p.z*p.z-.16*p.x*p.x,.04) res .02 tilt 0..180,0..60 scale .9..1.1

// ---- More fruit.

// The flesh of a raspberry, full of juice.
mat drupe color=rgb(.31,.006,.016)
  color = color*(1+.25*sfbm(p*2+id*30,2))
  rough = .34+.1*sfbm(p*5+id*9,2)
  coat = .4
  coatrough = .2
  sss = .7
  radius = (.16,.03,.035)

def _raspberry_up kinds=4 : drupe
  lathe .35,.75 .75,.4 .98,.75 .92,1.45 .6,2 0,2.25 0,1.6 .3,1.3 .35,.75 smooth at 0,-.18,0
    cover 66 spiral where step(.43,p.y)
      ball .21..0.25 seg 20 at 0,-.2,0
      tube 0,.2,0 .02..0.07,.27,0 .06..0.18,.26...38,.03 radius .004 seg 5 color rgb(.42,.20,.08)

// A raspberry lying on its side.
def raspberry : drupe
  _raspberry_up tilt 60..125,0 turn 0..360 scale .88..1.08

// The dark skin of a cherry, smooth and wet.
mat glossy_skin color=rgb(.22,.008,.012) wax=.15
  color = color*(1+.35*sfbm(p*.8+id*50,4))
  rough = .3
  coat = .9
  coatrough = .06+wax*smooth(-.2,.5,sfbm(p*.9+id*20,4))
  sss = .35
  radius = (.15,.03,.03)
  bump = .002*sfbm(p*3,3)

// What a fruit hung from.
mat stalk color=rgb(.16,.17,.045)
  color = mix(color,rgb(.16,.08,.035),smooth(-.2,.5,sfbm(p*(1.5,.5,1.5)+id*20,3)))
  rough = .6
  bump = .012*sfbm(p*(9,1.5,9),3)

def _cherry_fruit kinds=4 long=3.6..5 : glossy_skin
  lathe 0,.03 .4,0 .95,.35 1.18,1.05 1.08,1.65 .7,2 .3,1.95 0,1.72 smooth scale 1,1,.93..1
  tube 0,1.7,0 .05,long*.4,.05 .25,long*.75,.1 .7,long+1.2,.1 .72,long+1.25,.1,.1 radius .055 stalk

// A dark cherry on its stalk.
def cherry : glossy_skin
  _cherry_fruit tilt 60..110,0 turn 0..360 scale .9..1.1

// The skin of an apple: `color` in streaks where the sun was, `pale` elsewhere.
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

// An apple on its stalk. `color` is its cheek, `pale` the side that had no sun:
// `apple color #7a9a2a` is a green one.
def apple kinds=4 pale=rgb(.50,.36,.055) : apple_skin
  lathe 0,.9 .5,.55 1.3,0 2.4,.35 3.5,2.1 3.85,3.9 3.45,5.6 2.4,6.7 1.3,6.75 .55,6.2 .2,5.5 0,5.35 smooth kind rnd()*50 pale pale scale .94..1.06,.92..1.06,.94..1.06
  tube 0,5.2,0 .08,6.3,0 .3..0.6,7.3,.1 .5..0.9,7.7,.15,.17 radius .11 stalk

// The skin of a pear, yellow-green with brown dots.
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

// A pear, standing.
def pear kinds=4 : pear_skin
  lathe 0,.35 .6,.1 1.5,0 2.9,1.1 3.45,2.9 3.05,4.7 2,6.3 1.5,7.7 1.25,8.9 .75,9.6 .3,9.6 0,9.45 smooth kind rnd()*50 scale .94..1.06,.92..1.06,.94..1.06 warp (p.x+.012*p.y*p.y,p.y,p.z)
  tube .9,9.3,0 1.05,10.4,0 1.5,11.6,.2,.16 radius .13 stalk

// The skin of a dark grape under its bloom.
mat grape_skin color=rgb(.10,.012,.028)
  bloom = smooth(-.2,.45,sfbm(p*1.1+id*50,4))
  color = mix(color*(1+.5*sfbm(p*.7+id*9,3)),rgb(.22,.22,.27),.45*bloom)
  rough = mix(.2,.6,bloom)
  coat = .5*(1-bloom)
  coatrough = .1
  sss = .55
  radius = (.35,.12,.1)

// A bunch of `n` dark grapes, lying there: hidden stalks under two layers of
// berries.
def grapes kinds=2 n=90 : grape_skin
  solid 12,7,18 (len(p.x/(3.1-.15*p.z),(p.y-3.2)/1.3,p.z/7.4)-1)*1.5 stalk
    cover n*.6 gap -.7
      ball .86..1.05 seg 40 scale .95..1.03,1.02..1.15,.95..1.03 at 0,-1.5,0
    cover n gap -.35
      ball .86..1.05 seg 40 scale .95..1.03,1.02..1.15,.95..1.03 at 0,-.6..0,0
  tube 0,3.6,-6.6 0,4.6,-8.6 .5,4.9,-10.2 radius .22 stalk

// The skin of a ripe tomato.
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

// A tomato with its green star.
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

// The tip of a basil plant: a few leaves on a stem.
def basil : leaf
  for i 4
    _basil_leaf long i*.35+(3..4) at 0,.35*i,0 turn i*95+(-15..15)
  tube 0,0,0 .1,.8,0 0,1.7,.05 radius .11 color rgb(.16,.27,.06)

mat _mint color=rgb(.085,.20,.030) long=4
  t = p.z/long
  s = (t-.55*abs(p.x)/long+.9*(p.x/long)^2)*8+.25*sfbm(p*.9+id*30,2)
  side = smooth(.13,.02,abs(fract(s)-.5))*smooth(.02,.12,abs(p.x))
  net = smooth(.3,.02,crack(p*5.5))
  vein = max(smooth(.045,.012,abs(p.x)),.8*side)
  puff = pow(abs(sin(3.1416*(s-.5))),.6)*smooth(.02,.3,abs(p.x))*(1-.6*net)
  color = mix(color*(.8+.35*sfbm(p*1.1+id*30,3)+.25*puff),rgb(.19,.30,.09),.6*vein)*(1-.12*net)
  rough = .42+.06*sfbm(p*3,3)
  coat = .22
  coatrough = .34
  through = .35*(1-.5*vein)
  sheen = .12
  bump = .075*puff-.05*vein-.012*net+.02*sfbm(p*2.4,3)

// An egg with teeth, folded along the midrib, its tip bent down.
def _mint_leaf kinds=6 long=3.6 lift=.3 : _mint
  w = long*.31
  k = rnd()
  extrude ((sin(u*tau)*(1.10+.35*cos(u*tau))*(1+.16*fract(6.5-6.5*cos(u*tau)))*w),(.5-.5*cos(u*tau))*long) height .02 long long warp (p.x*(.94-.10*k),p.y+(.25+.3*k)*abs(p.x)+lift*long*(sin(p.z/long*2.3)-.34*p.z/long)+.07*sin(p.z*4.5+k*9)*abs(p.x)+.05*sin(p.z*3+p.x*4+k*9),p.z)

// A sprig of mint that lies there: pairs of leaves, each across the last,
// smaller and closer together towards the tip.
def mint long=6 : _mint color rgb(.12,.15,.05)
  tube 0,.13,0 long*.3,.2,.12 long*.65,.5,-.05 long,1.0,.05 radius .13 seg 6
  for i 3
    for j 2
      group at long*(.34+i*.24),.24+.12*i*i,0 turn 90+(j*2-1)*(58..80)+i%2*24 tilt -(4+i*16..12+i*20),0,(j*2-1)*(4..12)
        tube 0,0,0 0,.05,.35 radius .05
        _mint_leaf long (3.5-i*.55)*(.92..1.08) lift .10..0.34 at 0,.03,.28
  for i 7
    _mint_leaf long (2.3-i*.22)*(.9..1.1) lift .2..0.5 at long,.98,.05 tilt -(24+i*8),0 turn i*137+(-14..14)

// ---- Eggs and cheese.

// White of egg; `fried` browns its edge.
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

// Yolk of egg: liquid and shiny, or hard with `set 1`.
mat yolk color=rgb(.80,.30,.008) set=0
  color = mix(color,rgb(.82,.50,.06),set)*(1+.06*sfbm(p*1.5,3))
  rough = mix(.2,.8,set)
  coat = 1-set
  coatrough = .04
  sss = .9
  radius = (.25,.1,.02)
  bump = set*.02*sfbm(p*5,4)

// An egg from the pan, its yolk up.
def fried_egg kinds=3 : eggwhite
  k = rnd()*50
  lathe 0,0 3.7,0 4,.09 3.8,.22 2.8,.38 1.5,.6 0,.7 smooth kind k warp (p.x*(1+.13*sin(atan(p.z,p.x)*2+k)+.10*sin(atan(p.z,p.x)*3+2*k)),p.y,p.z*(1+.13*sin(atan(p.z,p.x)*2+k)+.10*sin(atan(p.z,p.x)*3+2*k)))
  lathe 1.75,.35 1.68,.85 1.35,1.25 .75,1.5 0,1.58 smooth yolk at .2,0,-.15

// The shell of a brown egg.
mat eggshell color=rgb(.50,.25,.125)
  stock = 1.1,2.5,20
  color = color*(1+.10*sfbm(p*1.1+id*50,4))*(1+.35*smooth(.12,.04,cells(p*2.2+id*30))*step(.6,rnd()))
  rough = .55
  sss = .3
  radius = (.12,.08,.06)
  bump = .004*sfbm(p*7,3)-.003*smooth(.3,.1,cells(p*9))

// A brown egg lying on its side. `egg half` is a boiled one, cut open.
def egg half=off : eggshell
  if half
    lathe 0,0 .8,.12 1.65,.95 2.05,2.1 2.15,2.2 smooth eggwhite fried 0 scale 1,1,1.28
    lathe 1.24,2.17 2.15,2.2 eggwhite fried 0 scale 1,1,1.28
    lathe 0,2.24 1.0,2.23 1.24,2.17 smooth yolk set .85 scale 1,1,1.28
  else
    lathe 0,0 .8,.12 1.75,1 2.18,2.4 1.85,4.1 1.1,5.3 .5,5.72 0,5.82 smooth tilt 84..96,0 turn 0..360 scale .95..1.05

// Firm yellow cheese.
mat cheese_paste color=rgb(.90,.70,.27)
  color = color*(1+.05*sfbm(p*.35,3))
  rough = .42+.08*sfbm(p*1.3,3)
  sss = .85
  radius = (.16,.12,.05)
  bump = .012*sfbm(p*(.8,4,.8),4)

// A wedge of cheese with holes in it.
def cheese kinds=3 : cheese_paste
  k = rnd()*50
  solid 13,6,11 max(boxed(p-(0,2.9,0),(11.6,5.5,9))-.15,.42*p.x+.91*abs(p.z)-2.6)+.08*sfbm(p*.35+k,3) cut if(cellid(p*.42+k)>.5,.42*cellid(p*.42+k)-cells(p*.42+k),-.3)*2.2 inner cheese_paste res .07

// ---- From the oven.

// A strip of dough and butter in layers, wide at one end, rolled up from there
// and bent into a crescent: on both sides of the middle its edge winds outwards
// in a spiral. Darkest is the lip of every lap.
mat pastry kind=0 color=rgb(.40,.145,.032) pale=rgb(.64,.335,.105)
  q = p+kind*37
  // Along the crescent, whose middle lies at z -2, and around its body.
  along = 6*atan(p.x,4-p.z)
  thick = .8+2*(1-pow(min(abs(along)/7.6,1),1.9))
  turn = atan(len(p.x,p.z-4)-6,p.y-.84*thick)/6.2832
  far = abs(along)
  lap = far/2.35+.13*sin(1.5*far+kind+2*step(0,along))*smooth(.2,1.6,far)-turn+.5+.05*sfbm(q*.9,3)
  i = floor(lap)
  f = fract(lap)
  // Over a lap and around the body, in cm.
  o = (2.35*f,turn*6.2832*thick,i*7+kind)
  // Every lap ends in sheets of dough that stop one behind the other, some close
  // together, some with a few millimetres of pale dough between them: thin
  // browned rims all the way around, a few of them torn off early.
  s = 13*f+3.4*sfbm((f*3.1,o.y*.14,o.z+3),3)+.5*sfbm(o*(1.6,.9,1),3)
  sheet = fract(s)
  own = cellid((floor(s),i,kind))
  there = smooth(-.55,.10,sfbm((floor(s)*2.3,o.y*.5,o.z),3)+.3*sfbm(o*(1,1.6,1),2))
  leaves = max(smooth(.30,.42,f+.30*sfbm(o*(.3,.4,1)+9,3)),smooth(6.3,7,far))
  edge = smooth(.35+.35*own,.88,sheet)*smooth(1,.94,sheet)*there
  // Before that lies a smooth skin with blisters, under a wash of egg. It
  // browns most along its lip and at the tips of the crescent.
  c = cells(q*2.1)
  blister = smooth(.42,.1,c)*step(.55,cellid(q*2.1))*(1-leaves)
  wrinkle = sfbm(o*(6,.9,1),4)
  lip = smooth(.13,.02,f)
  bake = clamp(.36+.3*smooth(4.4,7.4,far)+.26*n.y+.45*sfbm(q*.6,2)+.24*sfbm(q*2.4,3)+.25*blister+.5*lip)
  brown = mix(mix(pale,color,smooth(0,.45,bake)),color*(.34,.26,.30),smooth(.4,1.05,bake))
  dough = mix(pale,color*1.25,.85*smooth(.15,.95,bake+.35*wrinkle+.4*(own-.5)))
  rim = edge*(.75+.35*smooth(-.3,.3,wrinkle))
  color = mix(brown*(1+.2*wrinkle),mix(dough,color*(.46,.30,.26),rim),leaves)*mix(1,.42,smooth(.16,0,sheet)*leaves*there)
  rough = mix(.34,.6,leaves*(1-edge))
  coat = mix(.95,.7*edge,leaves)
  coatrough = .05+.15*smooth(-.3,.4,sfbm(q*2.1,3))
  sss = .2
  radius = (.09,.05,.025)
  sole = smooth(-.55,-.9,n.y)
  rise = smooth(-.03,.08,f)*(1-.6*smooth(.25,1,f))
  displace = (.20*thick*rise+.07*blister)*(1-.8*sole)+.14*sfbm(q*.45,2)*(1-sole)
  // Each sheet lifts towards its rim and stands over the next.
  bump = .085*sheet*smooth(1,.95,sheet)*leaves*there+.014*wrinkle+.014*(1-leaves)*sfbm(q*(3,3,3),3)+.007*sfbm(q*9,3)

// What came off the crust.
mat flaky : pastry
  color = mix(color*1.5,pale,.7*cellid(p*.5+kind))
  displace = 0
  through = .3
// A flake of what crumbles off a croissant.
def flake kinds=7 size=.2...75 : flaky kind rnd()*50
  extrude 0,-.4*size .5*size,-.3*size .3*size,.1*size .55*size,.4*size -.1*size,.5*size -.45*size,.2*size -.35*size,-.25*size height .02 warp (p.x,p.y+(.3..1.1)*(p.x*p.x+.3*p.z*p.z)/size,p.z)

// A croissant, with `crumbs` flakes of it lying around.
def croissant kinds=4 crumbs=14 : pastry
  tube 6*sin(1.267*(2*u-1)),.84*(.8+2*(1-pow(abs(2*u-1),1.9))),4-6*cos(1.267*(2*u-1)),.8+2*(1-pow(abs(2*u-1),1.9)) flat 1.1 kind rnd()*50 warp (p.x,-smin(-p.y,0,.25),p.z) scale .95..1.06
  // Leaves that have come loose on top.
  for j 9
    a = -.95..1.05
    high = .8+2*(1-pow(abs(a/1.267),1.9))
    flake size .5..1.05 at (6-(-.5...5)*high)*sin(a),1.80*high-.06,4-(6-(-.5...5)*high)*cos(a) turn 0..360 tilt -14..14,0,-14..14
  for j crumbs
    a = -1.4..1.4
    d = if(rnd()<.6,8.7..10.2,1.6..3.6)
    flake at d*sin(a),0,4-d*cos(a) turn 0..360

// A baked cookie: cracked, browner towards its edge.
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

// Dark chocolate that is firm; what is poured is called `chocolate`.
mat cocoa color=rgb(.075,.030,.015)
  stock = 1.3,1.4,5
  color = color*(1+.12*sfbm(p*.8+id*20,3))
  rough = .3+.1*sfbm(p*1.2+id*9,4)
  coat = .25
  coatrough = .2
  sss = .25
  radius = (.05,.03,.02)
  bump = .004*sfbm(p*2,3)

// A cookie with pieces of dark chocolate.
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

// A round shortbread.
def biscuit kinds=3 : shortbread
  lathe 0,0 3.1,0 3.25,.12 3.25,.55 3.05,.72 0,.75 kind rnd()*50

// A bar of squares, two centimetres each.
mat squares : cocoa
  gap = min(abs(fract(p.x/2+.5)-.5),abs(fract(p.z/2+.5)-.5))*2
  displace = -.34*smooth(.3,.04,gap)*step(.4,n.y)

// A bar of dark chocolate, `w` by `d` squares of 2 cm.
def chocolate w=4 d=6 : squares
  box w*2,.95,d*2 round .12

// ---- Sweet and spice.

// Sugar pressed into lumps, that glitters.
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

// A lump of sugar.
def sugar_cube kinds=4 : sugar
  box 1.55,1.35,1.55 round .07

mat _crack kind=0 : air
  bump = .03*sfbm(p*2+kind,2)

// Ice freezes from the outside in and drives the air before it: clear around,
// at heart a cloud of fine bubbles, drawn out along the way the frost took, and
// needles that thin out towards the faces, with a crack or two across.
mat _needle : air
  bump = 0

// An ice cube, clear around a cloudy heart. It floats in a drink.
def ice_cube size=2.6 kinds=4 : ice
  k = rnd()*50
  m = size*.5
  solid size+.5,size+.4,size+.5 boxed(p-(0,m,0),(size-.6,size-.7,size-.6))-.3+.10*(1.3-len(p.x,p.y-m,p.z)/m)+.10*sfbm(p*.7+k,2)+.012*sfbm(p*2.4+k,2) res .05
  for i 420
    far = m*.62*rnd()^1.6
    a = 0..360
    b = -90..90
    ball (.004...018)*(1.2-far/m) seg 6 _needle scale 1,1..4,1 tilt b,0 turn a at far*sin(a*1deg)*cos(b*1deg)*1.2,m+far*sin(b*1deg),far*cos(a*1deg)*cos(b*1deg)
  for i 60
    d = m*(.2+.5*rnd())
    l = m*(.1...35)
    tube 0,d,0 0,d+l,0 radius .001...005 seg 4 _needle tilt 0..180,0 turn 0..360 at m*(-.2...2),m*(.85..1.15),m*(-.2...2)
  for i 2
    lathe 0,-.004 .5,-.003 .8,0 .5,.003 0,.004 smooth _crack kind k+i*9 warp (p.x*(1+.5*sfbm((atan(p.z,p.x)*1.2,k+i*7,0),3)),p.y+.12*p.x*p.x,p.z*(1+.5*sfbm((atan(p.z,p.x)*1.2,k+i*7,0),3))) tilt 20..160,0 turn 0..360 scale .7..1.4,1,.5..1 at m*(-.3...3),m*(.7..1.3),m*(-.3...3)

// Fibres run along the stick; the scraped outside shows paler streaks.
mat bark color=rgb(.22,.082,.030)
  stock = .6,1.5,5
  fibre = sfbm((uv.x*6+.9*sfbm((uv.x,uv.y*.7,id*9),2),uv.y*.45,id*20),4)
  streak = smooth(.25,.6,sfbm((uv.x*1.6+.5*sfbm((uv.x*.7,uv.y*.5,id*3),2),uv.y*.12,id*30),3))
  color = mix(color,rgb(.40,.21,.10),.55*streak)*(1+.4*fibre)*(1+.2*sfbm(p*.6+id*9,3))
  rough = .75
  bump = .022*fibre

// A stick of cinnamon: a strip of bark rolled in from both sides, dried a
// little crooked.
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

// An almond in its brown skin.
def almond kinds=5 : almond_skin
  solid 1.4,.9,2.8 (len(p.x/.6,(p.y-.42)/.38)-.95*sqrt(max(1+p.z/1.3,0))*pow(max(1-p.z/1.3,.0001),.8))*.38 res .04 scale .88..1.1 turn 0..360 tilt 0..14,0

// A wooden dipper for honey, standing on its ribbed head; `tilt` lays it down
// or holds it.
def honey_dipper : birch
  lathe 0,0 .45,.05 .9,.35 1.12,.6 1.12,.72 .55,.85 .55,.98 1.3,1.1 1.3,1.25 .6,1.38 .6,1.5 1.38,1.62 1.38,1.77 .6,1.9 .6,2.02 1.3,2.14 1.3,2.29 .55,2.42 .55,2.54 1.05,2.66 1.05,2.8 .45,3 .42,3.6 .36,8 .4,13 .5,14.6 .3,15.2 0,15.25 round .05 tilt 88,0

// ---- Sushi.

// Cooked rice, as sushi is made of.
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

// Dried seaweed, nearly black.
mat nori color=rgb(.011,.016,.008)
  stock = .4,1.5,8
  color = color*(1+.5*sfbm(p*2,4))
  rough = .42+.1*sfbm(p*3,3)
  spec = .7
  bump = .02*sfbm(p*(3,1.2,3),4)

// The flesh of a cucumber.
mat cucumber color=rgb(.40,.52,.20)
  stock = 1,1.5,3
  seed = smooth(.35,.2,cells(p*(2.6,1,2.6)+id*9))*smooth(.55,.2,abs(p.z))
  color = mix(color,rgb(.62,.66,.40),.6*seed)
  rough = .3
  coat = .6
  sss = .7
  radius = (.12,.14,.06)

// Sushi: a slice of `fish` on rice, pressed by hand: grains lie close along the
// block, a few stand off.
def nigiri kinds=3 fish=salmon : rice
  k = rnd()*50
  solid 6.4,2.2,3.4 boxed(p-(0,.98,0),(3.9,.9,1.2))-.5+.10*sfbm(p*.8+k,2)
    cover 420 gap -.35
      ball .115 seg 10 scale .95,.8,2.2..2.8 turn 0..360 tilt -14..14,0 at 0,-.03,0
  band -3.05,.7 -2.8,1.65 -1.6,2.24 0,2.4 1.6,2.24 2.8,1.6 3.1,.62 width 2.7 thick .4 smooth fish warp (p.x+.22*p.z,p.y-.11*p.z*p.z+.10*sfbm((p.x*.6,k,p.z*.6),2),p.z+.10*sfbm((p.x*.7,k+9,0),2))

// Sushi: rice around `fish`, rolled in seaweed, cut face up.
def maki kinds=3 fish=salmon : rice
  cyl 2 2.15 round .1
    cover 160 gap -.35 where step(2.1,p.y)*step(len(p.x,p.z),1.84)*step(.05,boxed(p,(2,9,1.1)))
      ball .115 seg 10 scale .95,.8,2.2..2.8 turn 0..360 tilt -20..20,0 at 0,-.04,0
  lathe 2.05,0 2.11,0 2.11,2.36 2.05,2.36 2.05,0 nori
  box .95,2.27,.8 round .14 fish at .42,0,.05 turn 4..16
  box .72,2.24,.85 round .12 cucumber at -.5,0,-.02 turn -12..4

// A pair of chopsticks, square at the back and round at the tip.
def chopsticks : walnut
  for i 2
    tube 0,.36,-11.4,.36 0,.28,3,.27 0,.2,11.4,.17 at (i-.5)*1.1,0,0 turn (i-.5)*3
