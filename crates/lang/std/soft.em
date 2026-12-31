// What is soft: paper that was folded or crumpled, bags, cushions, cloths that
// somebody hung up or dropped. Paper and film are bent by formula, and a
// `seed` gives every sheet creases of its own; cloth falls by itself.

// --- Paper

// A sheet that somebody crumpled up and pulled flat again; `crumpled 1.6` still
// stands up, `crumpled .4` was only handled. It goes on any `sheet`: `sheet
// 21,29.7 paper crumpled seed 3`. Paper does not stretch, so all of it is turned
// and mirrored: tipped, and whatever then stands above one level or below
// another is folded back, several times over. The creases of thick paper are
// rounder: `soft 6`.
mod crumpled much=1 soft=1 seed=0
  q = warp+(0,.5*sfbm(p*.09+seed*7,2),0)
  yaw = 0
  for i 6
    a = 6.283*hash((seed,i,1))
    tip = much*(.13+.30*hash((seed,i,2)))
    gap = .9+.8*hash((seed,i,3))
    u = q.x*cos(a)+q.z*sin(a)
    v = q.z*cos(a)-q.x*sin(a)
    h = (q.y*cos(tip)-u*sin(tip))/gap+hash((seed,i,4))
    h = (h+1)%2-1
    q = (u*cos(tip)+q.y*sin(tip),gap*(h*h+.004*soft)^.5,v)
    yaw = yaw+a
  warp = (q.x*cos(yaw)-q.z*sin(yaw),q.y,q.z*cos(yaw)+q.x*sin(yaw))
  bump = bump+.03*crack(uv*.55+.3*sfbm(uv*.4,2)+seed*31)+.022*crack(uv*1.5+.3*sfbm(uv,2)+seed*17)
  through = .2

// Folded in three across its length, as for an envelope, and opened again:
// `sheet 21,29.7 paper folded long 29.7`. Both ends rise from their creases
// and bend back.
mod folded k=1 long=29.7 seed=0
  s = max(abs(p.z)-long/6,0)
  a = k*(.18+.5*hash((seed,if(p.z>0,1,2))))*(1+.12*sin(p.x*.13+seed*9))
  o = (s*s+.004)^.5
  m = max(min(p.z,long/6),-long/6)
  warp = (p.x,p.y+a*11*(1-exp(-o/11))+.35*fbm((p.x*.08,0,p.z*.08)+seed*4,2),(p.z-m)*(1-.25*a*a)+m)
  through = .2

// A sheet pressed into a ball `r` in radius: planes that cut it off bend it
// inwards there, and between sharp ridges it has fallen in, large and small.
mod _balled k=1 r=3 seed=0
  q = p-(0,r,0)
  for i 8
    n = norm((hash((seed,i,1))-.5,hash((seed,i,2))-.5,hash((seed,i,3))-.5))
    deep = dot(q,n)-r*(.70+.24*hash((seed,i,4)))
    q = q-.7*(deep+(deep*deep+.0006)^.5)*n
  o = q+.3*(sin(q.y*1.1+seed),sin(q.z*1.3+seed),sin(q.x*1.2+seed))
  q = q*(1.14-.42*k*crack(o*.50+seed*3)-.22*k*crack(o*1.05+seed*5))
  warp = (q.x,max(q.y,-.74*r)+.74*r,q.z)
  bump = bump+.06*crack(o*1.9+seed*11)+.02*crack(p*3.4+seed*17)
  through = .1

// A sheet of paper that was crumpled up and smoothed out again.
def crumpledpaper w=21 d=29.7 : paper
  sheet w,d crumpled seed rnd(0,99)

// A letter as it comes out of its envelope: two creases, both ends in the air.
def letter w=21 d=29.7 : paper
  sheet w,d folded long d seed rnd(0,99)

// A sheet of paper crumpled into a ball: `drop 5 wastepaper`.
def wastepaper r=2.8..3.6 kinds=5 : paper
  s = rnd(0,99)
  ball r seg 40 _balled r r seed s turn 0..360

// --- Bags

// Brown wrapping paper, ribbed as it leaves the machine.
mat brownpaper color=rgb(.40,.26,.145) : paper
  color = color*(1+.10*sfbm((uv.x*.6,uv.y*7,id*9),3)+.05*sfbm(uv*.5+id*7,3))
  bump = bump+.0011*sin(uv.x*40)
  through = .12

// The panels of a bag, `w` wide and `d` deep, drawn together upwards: the sides
// fold inwards, and what stands over `h` is rolled towards the front.
mod _bagged k=1 w=18 d=11 h=22 long=30 roll=1.1 seed=0
  // Once round it from the middle of the back, and up along it.
  full = 2*(w+d)
  a = (warp.x/full+2.5)%1*full
  c = min(a,full-a)
  side = if(a<full/2,1,-1)
  y = max(long/2-warp.z,0)
  s = clamp(y/h)
  // Half as deep as it is there. The crease in the middle of a side goes in as
  // front and back come together.
  z = .5*d*(1-.94*smooth(.2,1.02,s)^1.3)
  deep = max(.25*d*d-z*z,.0004)^.5
  q = clamp((c-w/2)/d)
  back = step(c,w/2)
  front = step(w/2+d,c)
  // Nobody has filled it, so no panel is flat.
  out = warp.y*(.15+.85*smooth(0,.25,s))+(.8*sfbm((warp.x*.09,y*.07,seed*3),1)+.35*sfbm((warp.x*.2,y*.2,seed*5),1))*smooth(0,.35,s)*smooth(1.05,.75,s)
  px = side*(if(back,c,if(front,full/2-c,w/2-deep*(1-abs(2*q-1))+out)))
  pz = if(back,-z-out,if(front,z+out,z*(2*q-1)))
  // The roll is a flat spiral.
  f = max(y-h,0)/roll
  r = roll*(1-.03*f)
  warp = (px,min(y,h)+1.35*(r*sin(f)-pz*sin(f)),pz*cos(f)*(1-.35*smooth(0,1,f))+.65*r*(1-cos(f))+1.4*s*s)

// Film drawn together at `neck`, over what fills it up to `fill`: a tube as wide
// as `w` and as deep as `d` that stands on its closed end. What it has too much
// of there lies in pleats. With `lies 1` it lies on its side and is empty and
// flat behind what fills it.
mod _tied k=1 w=12 d=11 fill=14 neck=26 long=34 tight=1.1 lies=0 seed=0
  a = 6.2832*warp.x/(w+d)/1.5
  s = max(long/2-warp.z,0)
  end = min(s/(mix(.08,.14,lies)*d),1)
  end = (1-(1-end)^2+.0004)^.5
  shut = smooth(fill,neck,s)^.8
  sunk = mix(shut,smooth(fill-1,fill+.5*(neck-fill),s),lies)
  flare = max(s-neck,0)
  // Three round things and three more in the gaps between them: it bulges where
  // they are and falls in where they are not.
  hugs = (1-lies)*(.10*cos(3*a-1.5)*cos((s/fill-.3)*7.3)-.05*(s/fill)^2)*(1-shut)
  x = .5*w*end*(1+hugs)*(1-sunk)+tight*sunk+.42*flare
  z = .5*d*end*(1+hugs)*(1-shut)+tight*.8*shut+.20*flare
  // More film than way round goes to and fro.
  more = clamp((w+d)*.5/(x+z)-.96,0,3.2)
  t = a*11+2.2*sfbm((cos(a)*1.3,sin(a)*1.3,s*.09+seed*3),1)
  fold = .05*more^.5*(sin(t)+.4*sin(.63*t+seed))*(1+.4*sin(3*a+seed))*(1+.6*lies)
  slack = (.05+.13*ridge((cos(a)*2.2,sin(a)*2.2,s*.07+seed*5),1))*smooth(0,3,s)*(1+(.4+1.2*lies)*smooth(fill-3,fill+3,s))
  out = 1+fold+slack-.05
  c = cos(a)
  e = sin(a)
  b = 2.4+2.2*lies
  r = 1/(abs(c)^b+abs(e)^b)^(1/b)
  wave = (.3*sin(s*.31+seed),.4*sin(s*.23+seed*3))*shut
  xx = x*r*c*out+warp.y*c+wave.x*(1-lies)
  warp = (if(lies,min(xx+.5*w-x,.5*w)+.25*warp.y,xx),s-.25*flare,z*r*e*out+warp.y*e+wave.y*(1+2*lies))

// Thin clear film that has been handled.
mat _film color=rgb(.96,.97,.97)
  thin = 1
  clear = .96
  rough = .03
  ior = 1.5
  bump = .02*sfbm((uv.x*.9,uv.y*.3,id*9),2)+.045*crack((uv.x*.8+.5*sfbm(uv*.3,2),uv.y*.28,id*9))+.02*crack((uv.x*1.9,uv.y*.8,id*7))

// The bag of a loaf, printed at its closed end.
mat _breadfilm ink=rgb(.05,.12,.33) long=38 : _film
  s = uv.y+38-long
  k = max(smooth(29.5,29.6,s)*smooth(35.1,35,s),max(smooth(28.6,28.7,s)*smooth(29.1,29,s),smooth(35.6,35.7,s)*smooth(36.3,36.2,s)))
  color = mix(color,ink,k)
  clear = clear*(1-.94*k)

// A brown paper bag, half full, its top rolled down.
def paperbag w=18 d=11 h=22 : brownpaper
  s = rnd(0,99)
  sheet 2*(w+d)*1.05,h+9 crumpled .5 soft 7 seed s _bagged w w d d h h long h+9 seed s

// Bread from a tin, sliced: brown round the edge.
mat _sliced color=rgb(.74,.60,.39)
  face = smooth(.54,.64,abs(p.y-.66))
  rim = .85*smooth(4.8,5.5,max(abs(p.x),abs(p.z)))+.3*sfbm(p*.9+id*9,3)
  hole = smooth(.3,.16,cells(p*2+id*9))+.6*smooth(.36,.2,cells(p*4.6+id*5))
  color = mix(rgb(.36,.16,.05)*(1+.3*sfbm(p*1.2+id*9,3)),color*(1-.22*hole)*mix((1,1,1),(.6,.36,.2),clamp(rim)),face)
  rough = .8
  sss = .4*face
  radius = (.12,.08,.05)
  bump = -.06*hole*face+.03*sfbm(p*3,3)
// One slice, lying; the side at -x was its top in the oven.
def _toast kinds=2 : _sliced
  k = rnd(0,99)
  box 10.4,1.32,10.6 round .3 warp (p.x*(1+.09*step(p.x,0)*(1-(p.z/5.3)^2))+.15*sfbm(p*.25+k+5,2),p.y,p.z*(1+.11*smooth(1,-3,p.x)-.05*smooth(3.5,5.3,abs(p.z))*smooth(-3,-5,p.x))+.15*sfbm(p*.3+k,2))
// One that all of a bag share, upright.
def _orange kinds=1 : rind
  _citrus r 3.7 long 7.1 parts 10 color rgb(.62,.20,.008)

// What is left of a sliced loaf, in its bag; it lies along x.
def breadbag n=8 w=11.6 h=12.2
  s = rnd(0,99)
  neck = max(27,n*1.42+12)
  for i n
    _toast tilt 0,-86..-81 at -15.2+i*1.42,5.5,0
  group tilt 0,-90 at -17,h/2,0
    sheet (w+h)*1.5,neck+11 _breadfilm long neck+11 _tied w h d w fill n*1.42+3 neck neck long neck+11 lies 1 seed s

// Fruit from the market in a thin bag, knotted.
def fruitbag w=15.8
  s = rnd(0,99)
  k = w/15.8
  group turn 0..360
    for i 3
      group tilt 30+i*50,0 turn i*77 scale k at 4.2*k*cos(i*2.094+.5),3.9*k,4.2*k*sin(i*2.094+.5)
        _orange at 0,-3.55,0
    for i 3
      group tilt 80-i*50,0 turn i*50+20 scale k at 4.1*k*cos(i*2.094+1.55),9.5*k,4.1*k*sin(i*2.094+1.55)
        _orange at 0,-3.55,0
    sheet w*3,34*k _film _tied w w d w fill 13*k neck 21*k long 34*k seed s

// --- Sponges and cushions

// The rough side of a sponge.
mat _scourer color=rgb(.035,.095,.045)
  t = sfbm(p*9+id*30,4)
  color = color*(1+.5*t)*(1-.5*smooth(.25,.05,cells(p*7+id*9)))
  rough = .95
  bump = .06*t+.05*ridge(p*14,2)

// Foam full of holes of all sizes.
mat _pores color=rgb(.72,.50,.11)
  a = cells(p*2.1+id*30+.3*sfbm(p*3,2))
  b = cells(p*6+id*50)
  c = cells(p*13+id*70)
  hole = max(smooth(.26,.16,a)*step(.45,cellid(p*2.1+id*30+.3*sfbm(p*3,2))),smooth(.33,.22,b)*.8*step(.3,cellid(p*6+id*50)),smooth(.4,.25,c)*.5)
  color = color*(1-.72*hole)*(1+.06*sfbm(p*.7+id*9,3))
  rough = .9
  sheen = .3
  bump = -.09*hole-.02*smooth(.5,.2,cells(p*24+id*20))-.03*smooth(.45,.2,c)
  through = .15

// A kitchen sponge, squeezed often: yellow foam on something green and rough.
def sponge w=9 d=6 h=3
  k = rnd(0,99)
  b = .5..1
  box w,h-.7,d round .35 _pores warp (p.x*(1-.05*b*cos(p.z*.9)),p.y+.7+b*.012*(p.x*p.x-.7*p.z*p.z)*(p.y+.4)/h+.12*sfbm(p*.35+k,2),p.z*(1-.09*b*(1-(p.x/w*2)^2))+.1*sfbm(p*.5+k+9,2))
  box w+.05,.8,d+.05 round .12 _scourer warp (p.x*(1-.05*b*cos(p.z*.9))+.11*sfbm(p*(2.4,0,2.4)+k,1),p.y+b*.004*p.x*p.x*(p.y+.1)+.08*sfbm(p*(1.7,0,1.7)+k,1),p.z*(1-.06*b*(1-(p.x/w*2)^2))+.11*sfbm(p*(2.6,0,2.6)+k+9,1))

// A slab `span` wide and `h` high as a cushion sewn round its middle, dented
// where somebody sat: thread puckers the cloth along the seam, and the sides of
// the dent are drawn into folds.
mod _sat k=1 span=41 h=6 seed=0
  s = span/2
  seam = h*.42
  // Corners as round as they can be turned.
  m = max(abs(p.x),abs(p.z))
  round = mix(1,m/max((abs(p.x)^6+abs(p.z)^6)^.16667,.001),(m/s)^3)
  // How far in from the seam, and where along it.
  far = s-m
  along = if(abs(p.x)>abs(p.z),p.z,p.x)
  pucker = sin(along*3.6+6*sfbm((along*.25,seed,1),2))*exp(-far*(.3+.5*fbm((along*.5,seed,9),2)))*smooth(0,.5,far)*(.1+2.2*fbm((along*.35,seed,5),2)^1.6)
  full = (1-(1-clamp(far/s*1.9))^2.6+.0004)^.55
  r = len(p.x-1.5,p.z+1.5)
  dent = k*(.62*exp(-r*r/120)+.05*sfbm((p.x*.11,p.z*.11,seed),3)+.22*ridge((atan(p.z+1.5,p.x-1.5)*1.5,r*.03,seed),2)*smooth(3,11,r)*smooth(20,13,r))
  y = 2*p.y/h-1
  warp = (p.x*round,seam+y*if(y>0,(h-seam)*full*(1-dent)+.16*pucker,seam*full+.08*pucker),p.z*round)

// A flat cushion for a chair, piped along its seam. Somebody has just got up.
def seatcushion size=41 h=6 : canvas
  box size,h,size round .2 _sat span size h h seed rnd(0,99)
  tube size*.503*cos(u*6.2832)/(abs(cos(u*6.2832))^6+abs(sin(u*6.2832))^6)^.16667,h*.42,size*.503*sin(u*6.2832)/(abs(cos(u*6.2832))^6+abs(sin(u*6.2832))^6)^.16667 radius .3

// --- Cloths

// A tea towel, 45 by 65: off-white, `stripe` along both sides, a hem all round.
mat teacloth stripe=#27406e w=45 d=65 : cloth color=rgb(.70,.68,.62) count=11 slub=.45 fuzz=.35 fabric=(170,.05)
  sx = min(u,w-u)
  sz = min(uv.y,d-uv.y)
  a = (smooth(3.96,4.04,sx)-smooth(5.96,6.04,sx))+(smooth(6.66,6.74,sx)-smooth(7.06,7.14,sx))+(smooth(2.86,2.94,sx)-smooth(3.26,3.34,sx))
  color = mix(color,color*stripe*1.35,a*(.86+.1*fbm(uv*3)))
  edge = min(sx,sz)
  sewn = smooth(.10,0,abs(edge-1.05))*step(.35,fract((if(sx<sz,uv.y,u))*3.2))
  color = color*(1-.12*smooth(.12,.02,abs(edge-1.15)))
  bump = 1.6*bump+.03*smooth(1.25,1.1,edge)-.02*smooth(.14,0,abs(edge-1.05))+.015*sewn
  through = .18

// A tea towel dropped on the table. Any cloth will do: `droppedtowel denim`.
def droppedtowel cloth=teacloth : cloth
  drape 45,65 net 1 held rnd(-12,12),18..26,rnd(-14,14) dropped turn 0..360

// A tea towel over a rail, as somebody left it who had dried a glass. The rail is
// 32 cm above its lower edge and 6 cm off the wall: `railtowel at 0,50,-30` for
// one at -36.
def railtowel cloth=teacloth : cloth
  rail = tube 0,32.6,-6 0,32.6,-1 1,32.6,0 45,32.6,0 46,32.6,-1 46,32.6,-6 radius .7 steel at -23,0
  drape 45,65 net .85 gathered 22..32 rumpled 1 on rail at 0,2.4..3.2 turn -3..3

// A tea towel hung up by a corner, on a hook 58 cm above y 0 that sticks out 5 cm
// from the wall.
def hungtowel cloth=teacloth : cloth
  tube 0,58,-5 0,57.6,-1 0,57.5,.2 0,58.5,.8 radius .3 steel
  drape 45,65 net .85 held 21.5,56.8,-31.5 turn -20..20

// Cotton cut for an apron: narrow over the chest, wide from the waist down,
// bound along its edges, with a pocket. `whole=1` leaves it uncut, for its loop.
mat _aproncloth color=rgb(.10,.14,.17) w=70 d=82 whole=0 : cotton fabric=(230,.09) count=17
  x = abs(u-w/2)
  y = uv.y
  // Half as wide as it is there: the chest ends in a curve under the arms.
  half = mix(14,w/2,smooth(8,31,y)^1.5)
  edge = min(min(half-x,y),d-y)+999*whole
  opacity = step(0,edge)
  seam = smooth(.10,0,abs(edge-1.1))
  sewn = seam*step(.3,fract((x+y)*3))
  px = 15-x
  py = min(y-39,60-y)
  pocket = min(px,py)
  psewn = smooth(.10,0,abs(pocket-.4))*step(.3,fract((x+y)*3))*step(0,pocket)
  hem = smooth(.10,0,abs(y-41.5))*step(0,px)
  color = color*(1-.25*seam)+(.18,.17,.14)*max(sewn,psewn)-color*.3*smooth(.12,0,abs(pocket))*step(-.2,pocket)
  bump = bump+.03*step(edge,1.2)-.02*seam+.04*smooth(0,.12,pocket)-.02*hem
  color = color*(1+.12*sfbm(uv*.06+3,4))

// An apron on a brass hook, 102 cm above its lower edge and 5 cm off the wall.
def apron : _aproncloth
  drape 70,82 net 1.3 held 0,90.3,-40.4 turn -12..12
  tube -.8,88.8,.3 -1.6,94.3,.2 -1.2,100.3,.6 0,101.9,.9 1.2,100.3,.9 1.7,94.3,.5 .8,88.8,.6 radius .45 flat .35 whole=1
  box 3,7,.5 round .25 brass at 0,97.3,-5
  tube 0,100.8,-5 0,100.7,-1 0,100.5,1.2 0,101.9,2.2 0,103.3,2.4 radius .42 brass
  ball .7 brass at 0,102.7,2.4
