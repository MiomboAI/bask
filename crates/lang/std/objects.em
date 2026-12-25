// Everyday things in their real sizes.

// --- Furniture

def table w=150 d=90 h=74 : oak
  box w,3.2,d round .25 at 0,h-3.2,0
  for i 4
    box 6,h-3.2,6 round .4 at (i%2-.5)*(w-14),0,(floor(i/2)-.5)*(d-14)

// --- Tableware

def mug h=9.6 r=4.1 : stoneware
  lathe 0,0 r*.6,0 r*.8,.15 r*.94,h*.09 r,h*.28 r*.99,h*.65 r*1.03,h shell .38 smooth
  tube r*.93,h*.8,0 r+1.7,h*.83,0 r+3,h*.62,0 r+2.7,h*.36,0 r*.93,h*.24,0 radius .62 flat .62

def cup h=6.2 r=4.5 : porcelain
  lathe 0,.3 r*.4,.3 r*.44,0 r*.5,0 r*.54,.45 r*.8,h*.3 r*.95,h*.62 r,h shell .26 smooth
  tube r*.86,h*.78,0 r+1.2,h*.88,0 r+2.2,h*.64,0 r+1.5,h*.36,0 r*.74,h*.3,0 radius .44 flat .5

def espresso_cup : porcelain
  cup 5.4 3.2

def saucer r=7.6 : porcelain
  lathe 0,.3 r*.38,.3 r*.42,0 r*.48,0 r*.5,.4 r*.75,.9 r,2 shell .34 smooth

def plate r=13 : stoneware
  lathe 0,.25 r*.5,.25 r*.54,0 r*.6,0 r*.63,.4 r*.73,1 r,2.2 shell .42 smooth

def bowl r=8 h=6.5 : stoneware
  lathe 0,.35 r*.38,.35 r*.42,0 r*.48,0 r*.52,.6 r*.82,h*.45 r,h shell .42 smooth

def jug h=16 r=5.2 : porcelain
  lathe 0,0 r*.7,0 r*.86,.3 r,h*.25 r*.94,h*.5 r*.66,h*.78 r*.76,h shell .36 smooth warp (p.x*(1-.42*smooth(h*.8,h,p.y)*clamp(-p.x/r)),p.y+.5*smooth(h*.8,h,p.y)*clamp(-p.x/r),p.z*(1-.3*smooth(h*.8,h,p.y)*clamp(-p.x/r)))
  tube r*.68,h*.86,0 r+2.2,h*.88,0 r+3,h*.62,0 r*.96,h*.26,0 radius .6 flat .6

// --- Glass

def tumbler h=11 r=3.7 : glass
  lathe 0,0 r*.86,0 r*.88,.3 r,h shell .28 round .25

def wineglass h=21.5 r=4.2 : glass
  lathe 0,.1 r*.7,.02 r*.86,.08 r*.84,.2 r*.4,.42 .75,1 .37,2.2 .33,h*.36 .5,h*.42 r*.42,h*.455 r*.82,h*.53 r,h*.65 r*.95,h*.82 r*.8,h r*.79-.06,h+.03 r*.79-.12,h r*.93-.06,h*.82 r-.12,h*.65 r*.81-.1,h*.535 r*.4,h*.475 0,h*.46 smooth

// --- Cutlery

def spoon : steel polished
  extrude 0,-9.8 1.3,-9.2 2.05,-7.3 1.95,-5.2 1.1,-3.7 .42,-2.8 .36,0 .55,4 .9,8 .75,9.5 0,9.9 -.75,9.5 -.9,8 -.55,4 -.36,0 -.42,-2.8 -1.1,-3.7 -1.95,-5.2 -2.05,-7.3 -1.3,-9.2 height .17 round .07 smooth warp (p.x,p.y+1.1*min(p.x*p.x/4.4+(p.z+6.6)*(p.z+6.6)/10.6,1)+.35*smooth(-4,-1,p.z)-1.2*smooth(-1,9.8,p.z),p.z)

def fork : steel polished
  extrude .84,-9.8 1.02,-9.8 1.17,-5.6 1.12,-4.4 .75,-3.5 .38,-2.6 .34,0 .5,4 .88,8.3 .8,9.5 .35,9.95 -.35,9.95 -.8,9.5 -.88,8.3 -.5,4 -.34,0 -.38,-2.6 -.75,-3.5 -1.12,-4.4 -1.17,-5.6 -1.02,-9.8 -.84,-9.8 -.77,-5.5 -.62,-5.25 -.47,-5.5 -.4,-9.8 -.22,-9.8 -.15,-5.5 0,-5.25 .15,-5.5 .22,-9.8 .4,-9.8 .47,-5.5 .62,-5.25 .77,-5.5 height .2 round .07 corner .3 warp (p.x,p.y+.09*min(p.z+6.4,0)*min(p.z+6.4,0)+1.35*smooth(-6.4,-1.5,p.z)-1.2*smooth(-1,9.8,p.z),p.z)

def knife : steel polished
  extrude -.75,-10.8 -.3,-11 .4,-10.2 .85,-8.4 .9,-1.4 .55,-.6 .5,.2 -.5,.2 -.75,-.8 -.8,-8 height .2 corner .4 warp (p.x,.32+(p.y-.1)*(1.08-.95*smooth(-.4,.95,p.x)*smooth(0,-1.5,p.z)),p.z)
  tube 0,.32,0 0,.36,2,.62 0,.36,7,.72 0,.34,10.4,.7 radius .52 flat .62

// --- Table linen

// A square folded twice, its layers not quite in line.
def napkin w=17..19 d=17..19 : linen
  k = rnd()*50
  m = w*.5
  band m-.3,.12 0,.1 -m+.5,.12 -m+.05,.27 -m+.5,.42 0,.36 m-.9,.4 m-.35,.56 m-.8,.7 0,.66 -m+.8,.7 -m+.4,.87 -m+.9,1 0,.98 m-.6,.94 width d thick .13 smooth warp (p.x+.35*fbm((p.z*.12,p.y*.8,k),2),p.y*(1+.35*fbm((p.x*.1,k,p.z*.1),2))+.12*(1+fbm((p.x*.25,k,p.z*.25),3))*p.y,p.z+.5*fbm((p.x*.1,p.y*1.3,k+9),2))

// --- Books and paper

mat pages color=rgb(.70,.66,.55) edge=.012
  l = fbm((p.x*.15,p.y/edge,p.z*.15),3)
  color = color*(1+.10*l)*(1+.05*fbm(p*.3,3))
  rough = .85
  bump = .004*l

mat bookcloth color=rgb(.055,.10,.13) foil=rgb(.91,.72,.35) w=13 d=20
  x = abs(abs(p.x)-w*.5+1.3)
  z = abs(abs(p.z)-d*.5+1.3)
  frame = max(smooth(.05,.03,x)*step(abs(p.z),d*.5-1.26),smooth(.05,.03,z)*step(abs(p.x),w*.5-1.26))
  bar = smooth(.05,.03,abs(abs(p.z)-d*.28))*step(p.x,-w*.5+.2)
  gilt = max(frame*step(.7,n.y),bar)*smooth(-.45,-.2,fbm(p*3,4))
  weave = sin(p.x*170)*sin(p.z*170)*step(.5,abs(n.y))
  rub = smooth(.3,.9,.45*fbm(p*.7+id*30,4)+.7*smooth(.45,.02,min(w*.5-abs(p.x),d*.5-abs(p.z))))
  color = mix(color*(1+.12*weave)*(1+.5*rub),foil,gilt)
  metal = gilt
  rough = mix(.75,.25,gilt)
  sheen = .3*(1-gilt)
  bump = .002*weave-.006*gilt

def book w=13 d=20 h=2.2..3.6 cover=bookcloth
  box w-.5,h-.5,d-.6 pages at .15,.25,0 round .01 warp (p.x-.5*(1-4*(p.y/(h-.5)-.5)*(p.y/(h-.5)-.5))+.3,p.y,p.z)
  for i 2
    box w,.24,d cover w w d d round .05 at 0,i*(h-.24),0 warp (p.x,p.y-(1-2*p.y/.24)*0-.07*smooth(.35,.1,abs(p.x+w*.5-.75))*step(.1,p.y),p.z)
  band -w*.5+.1,.12 -w*.5-.25,.3 -w*.5-.42,h*.5 -w*.5-.25,h-.3 -w*.5+.1,h-.12 width d thick .22 smooth cover w w d d

// --- Candles

mat candlewax h=10 r=3.6 kind=0 color=rgb(.86,.80,.66)
  d = len(p.x,p.z)
  a = atan(p.z,p.x)*r
  pool = step(d,r-.35)*step(h-1.6,p.y)
  c = floor(a/2.1)
  run = step(.45,cellid((c+.5,3,kind)))*smooth(.5,.25,abs(a-(c+.5)*2.1)+.12*fbm(p*.6+kind,2))*smooth(0,1,p.y-h*(.95-.8*cellid((c+.5,7,kind))))
  color = color*(1+.03*fbm(p*.3,3))*mix((1,1,1),(1,.93,.72),pool)
  rough = mix(.42+.1*fbm(p*.9,3),.03,pool)
  coat = pool
  coatrough = .02
  sss = 1
  radius = (.5,.4,.28)
  displace = (.09*fbm(p*.4+kind,3)+.16*run)*(1-pool)

def flame h=2.8 : 
  vapor h*.5,h*1.1,h*.5 smooth(1,.55,len(p.x,p.z)/(h*.17*sqrt(max(p.y/h*4*(1-p.y/h)*(1.15-.55*p.y/h),.0001))))*(.25+.75*smooth(.1,.5,p.y/h)) thick 8 dark 1 nits 16000 kelvin 1950
  bulb h*.09 lumens 13 kelvin 1900 at 0,h*.4,0

def candle h=8..12 r=3.2..3.7 lit=1 : candlewax
  k = rnd()*50
  lathe 0,0 r-.1,0 r,.12 r,h-1 r-.03,h-.1 r-.15,h+.05 r-.35,h-.25 r-.6,h-.75 r-1,h-.9 0,h-.92 smooth h h r r kind k warp (p.x,p.y+.3*smooth(h-1.5,h,p.y)*fbm((atan(p.z,p.x)*1.2,k,0),2),p.z)
  tube 0,h-1,0 .04,h-.3,0 .16,h+.15,.05 radius .085 cotton color rgb(.02,.017,.015)
  if lit
    flame 2.6..3.1 at .1,h-.1,.03
