// Flowers. Their petals carry a number of their own in the whole part of uv.x,
// which runs across in the rest; uv.y runs from foot to tip.
//
// All stand on their stem with the `head` on top. Put into a vase, the lowest
// part of the stem, `cut` cm, is hidden and bare, and the rest as long as goes
// well with that. `coarse` leaves out what cannot be seen from afar.

// Petals pass on as much light as they reflect: `color` is both together.
// `foot` tints where they grow from the heart, as far up as `deep`.
mat petal color=rgb(.80,.79,.75) foot=rgb(.62,.66,.40) deep=.22 veins=.10
  who = hash(floor(uv.x)+id*91)
  line = sfbm((uv.x*34,uv.y*1.6,id),4)
  patch = sfbm((uv.x*3,uv.y*2.5,id+5),3)
  color = mix(foot,color,smooth(0,deep,uv.y+.12*line))*(1+.24*(who-.5)+2*veins*line+.22*patch)
  through = .48
  rough = .5
  spec = .25
  bump = .012*line
  thin = 1

mat greenstem color=rgb(.125,.205,.055)
  color = color*(1+.35*sfbm((p.x*3,p.y*.3,p.z*3),3))
  rough = .5
  spec = .4

// Broad smooth leaves with lines along them, and duller ones.
mat strapleaf color=rgb(.115,.190,.070)
  line = sfbm((uv.x*40,uv.y*1.5,id),3)
  color = color*(1+.25*line+.3*(hash(floor(uv.x)+id*7)-.5))
  through = .42
  rough = .40
  spec = .5
  bump = .008*line
  thin = 1

mat stalkleaf : strapleaf color=rgb(.085,.145,.040)
  line = 0

mat rosegreen : leafage color=rgb(.060,.115,.032) young=0
  rough = .3

// Florets packed in a disc.
mat floret color=rgb(.66,.40,.015)
  c = cells(p*13)
  color = color*mix(.42,1.2,smooth(.55,.1,c))
  bump = .05*smooth(.6,0,c)
  rough = .75
  spec = .2

mat stemhair color=rgb(.62,.60,.40)
  through = .6
  rough = .6
  spec = .2
  thin = 1

def _stem h=20 r=.12 bow=1 cut=0 hairy=0 coarse=1 : greenstem
  a = -1..1
  b = -1..1
  c = -1..1
  s = max(cut,h*.02)
  if coarse<2
    tube 0,-.3,0,r*1.2 0,s,0,r*1.15 bow*a,s+(h-s)*.4,bow*b,r*1.05 bow*.7*c,s+(h-s)*.75,bow*.6*b,r 0,h,0,r seg 10
    if hairy
      bristles 0,s,0,r bow*a,s+(h-s)*.4,bow*b,r bow*.7*c,s+(h-s)*.75,bow*.6*b,r 0,h,0,r count h*10 long hairy width .025 seed 0..99999 stemhair
  else
    tube 0,0,0,r*1.2 bow*a,s+(h-s)*.4,bow*b,r 0,h,0,r straight seg 3

def daisy h=22..38 r=2.4 cut=0 crowd=1 coarse=1 kinds=8 : petal
  long = if(cut>0,max(14,cut*(1.7..2.1)),h)
  few = max(8,floor(21/coarse))
  s = r*crowd
  _stem long .11*crowd bow long*.05 cut cut coarse coarse
  if coarse<4
    for i 3
      leaf long*(.13..0.2) 1.1*crowd widest .75 tip .6 teeth 5 depth .3 droop 40..80 seg 8/coarse at 0,max(cut*1.15,long*(.02+.13*i)),0 turn i*137 strapleaf
  head = group at 0,long,0 turn 0..360 tilt 4..34
    bloom few s*.80 width s*.27*21/few widest .72 core s*.24 open 84 closed 76 curl 6..26 cup 16 tip .12 notch .03 seg 12/coarse seed 0..99999
    ball s*.29 seg max(4,28/coarse) floret scale 1,.52,1 at 0,-.10*s,0
    if coarse<4
      ball s*.30 seg 14/coarse greenstem scale 1,.5,1 at 0,-.23*s,0

// A seed head with velvet rays on its lid.
mat poppypod color=rgb(.115,.145,.055)
  ray = smooth(.35,.05,abs(fract(angle(p)*1.5915)-.5))*smooth(.8,.95,up)
  color = mix(color,rgb(.030,.020,.022),ray)*(1+.3*sfbm(p*9,3))
  rough = .7
  spec = .3

// Petals of crumpled silk with a black blotch at the foot.
mat poppypetal : petal color=rgb(.80,.045,.006) foot=rgb(.015,.004,.010) veins=.10
  blot = smooth(.30,.20,uv.y+.10*line+.10*abs(fract(uv.x)-.5))
  color = mix(color*(1+.25*line),foot,blot)
  through = mix(.62,.2,blot)
  bump = .035*line+.02*sfbm((uv.x*13,uv.y*9,id),3)
  rough = .45
  spec = .2
  sheen = .15

// The bud nods on its hook until it opens.
def _poppybud h=40 coarse=1 : greenstem
  a = -2..2
  b = .8..1.6
  r = .45..0.6
  tube 0,-.3,0,.11 a,h*.45,a*.4,.1 0,h*.9,0,.085 b*.3,h,0,.08 b,h+.1,0,.075 b*1.35,h-1,0,.08 seg max(3,7/coarse)
  group at b*1.35,h-1-r*1.7,0
    ball r seg 20/coarse scale 1,1.7,1 greenstem color rgb(.13,.19,.07)
    if coarse<2
      bristles 0,-1.6*r,0,.3*r 0,-.9*r,0,.85*r 0,0,0,r 0,.9*r,0,.85*r 0,1.6*r,0,.3*r count 110 long .22 width .025 seed 0..99999 stemhair
  if coarse<2
    bristles 0,h*.05,0,.1 a,h*.45,a*.4,.1 0,h*.9,0,.085 b*.3,h,0,.08 b,h+.1,0,.075 b*1.35,h-1,0,.08 count h*10 width .025 seed 0..99999 stemhair

// What is left when the petals have fallen: a barrel with a flat lid.
def _poppyhead h=44 coarse=1 : greenstem
  r = .42..0.58
  _stem h=h r=.10 bow=h*.06 hairy .2 coarse coarse
  lathe 0,0 .12,0 .32,.18 r,.7 r*1.02,1.15 r*.9,1.45 r*1.1,1.5 r*1.12,1.56 r*.4,1.7 0,1.74 at 0,h,0 seg 20/coarse poppypod

// Where it grows, buds and seed heads stand beside the flower.
def poppy h=42..58 r=3.4..4.4 cut=0 crowd=1 coarse=1 kinds=16 : poppypetal
  long = if(cut>0,max(14,cut*(1.7..2.1)),h)
  s = r*crowd
  wide = 22..64
  _stem h=long r=.11*crowd bow=long*.07 cut cut hairy .22 coarse coarse
  if cut<1&coarse<4
    fronds 6 length long*.42 width long*.16 pairs 7/coarse slim .32 lean 34 curl 45 bare .2 seed 0..99999 stalkleaf
    if rnd()<.7
      _poppybud long*(.6..0.92) coarse coarse at -5..5,0,-5..5 turn 0..360
    if rnd()<.4
      _poppyhead long*(.75..1.02) coarse coarse at -6..6,0,-6..6
  head = group at 0,long,0 turn 0..360 tilt 4..38
    bloom if(rnd()<.12,3,4) s width s*1.5 ring 2 inner .94 widest .68 foot .42 core s*.06 seat 48 open wide closed wide-9 curl -12..6 lip 8..34 cup 6 wave .10 crumple .10 seg max(3,24/coarse) seed 0..99999
    if coarse<4
      lathe 0,0 s*.06,0 s*.10,s*.10 s*.12,s*.20 s*.15,s*.225 s*.14,s*.245 0,s*.26 seg 24/coarse poppypod
      blades 110/coarse s*.27 width s*.014*coarse radius s*.09 lean 40 curl 10 seg 2 seed 0..99999 matte color rgb(.012,.010,.016)
      for i floor(90/coarse^2)
        ball s*.017*coarse seg 8/coarse scale 1,1.6,1 at cos(i*2.4)*s*(.13+.13*hash(i)),s*(.13+.12*hash(i+9)),sin(i*2.4)*s*(.13+.13*hash(i)) matte color rgb(.018,.013,.028)

// Six broad petals that overlap, cream at the foot, with a deeper line up the
// middle and paler towards their edges, silky along the grain.
mat tulipetal young=0 : petal color=rgb(.74,.045,.035) foot=rgb(.80,.68,.34) deep=.20 veins=.13
  side = 2*abs(fract(uv.x)-.5)
  flame = smooth(1,.1,side+.45*uv.y+.10*line)
  color = color*(1-.26*smooth(.10,.02,side)*smooth(1,.5,uv.y))*mix((1,1,1),(1.14,1.30,1.26),smooth(.25,1,side)*smooth(.1,.5,uv.y))*(1-.13*flame)
  color = mix(color,rgb(.40,.52,.20),young*smooth(.9,.1,side+.7*uv.y))
  rough = .40
  spec = .5
  sheen = .12
  bump = .010*line-.020*smooth(.14,0,side)

// Broad, blunt and grey-green with bloom, a channel along the middle.
mat tulipleaf : strapleaf color=rgb(.105,.180,.095)
  side = 2*abs(fract(uv.x)-.5)
  bloomy = smooth(-.5,.7,sfbm((uv.x*3,uv.y*2,id+3),4))
  color = mix(color,rgb(.21,.29,.215),.42*bloomy)*(1+.10*smooth(.06,0,side))
  rough = .52
  bump = .012*line

// `stage` runs from the bud, 0, to a flower that has opened in a warm room, 1;
// then one sees its yellow foot and the stamens.
def tulip h=26..36 r=2.6..3 cut=0 crowd=1 coarse=1 stage=0..1 kinds=8 : tulipetal
  long = if(cut>0,max(14,cut*(1.6..2.15)),h)
  s = r*crowd
  o = stage^1.3
  bud = smooth(.35,0,stage)
  _stem long .33*crowd bow long*.07 cut cut coarse coarse
  if cut>0
    bloom 1 (long-cut)*(.72..1.02) width 4.4..5.6 widest .42 foot .5 tip .26 core .36 open 6..16 curl 4..44 cup 34 wave .07 seg 16 seed 0..99999 tulipleaf at 0,cut*1.05,0
    if rnd()>.4
      bloom 1 (long-cut)*(.6..0.86) width 3.4..4.8 widest .45 foot .5 tip .26 core .36 open 14..30 curl 40..125 cup 30 wave .08 seg 16 seed 0..99999 tulipleaf at 0,cut*1.05,0
  else
    bloom 3 long*.92 width 5.2*crowd ring 3 widest .42 foot .5 tip .45 core .55 open 16..30 curl 28 cup 34 wave .06 seg max(3,16/coarse) seed 0..99999 tulipleaf
  head = group at 0,long,0 turn 0..360 tilt 0..16
    for i 2
      bloom 3 s*(2.1-.05*i) width s*(1.62-.10*i) ring 3 widest .56 foot .22 tip .16 core s*(.15-.03*i) open 27+20*o-4*i closed 27+20*o-4*i seat 58 curl -60+22*o+3*i lip -6+30*o cup 10-6*o wave .035+.03*o seg max(3,22/coarse) seed 0..99999 young bud*.6 turn i*60
    if coarse<4
      cyl s*.09 s*.66 top s*.075 greenstem at 0,-.02*s,0
      ball s*.12 seg 12/coarse color rgb(.72,.66,.20) scale 1,.5,1 at 0,s*.63,0
      for i 6
        tube cos(i*1.0472)*s*.12,0,sin(i*1.0472)*s*.12 cos(i*1.0472)*s*.24,s*.34,sin(i*1.0472)*s*.24 radius s*.022 seg 5 color rgb(.66,.60,.28)
        ball s*.05 seg 8/coarse scale 1,3.4,1 matte color rgb(.045,.028,.040) at cos(i*1.0472)*s*.25,s*.30,sin(i*1.0472)*s*.25

// One that a tulip has dropped, lying as it fell.
def petal s=2.5..3 kinds=8 : tulipetal
  bloom 1 s*2 width s*1.5 widest .56 foot .07 tip .16 core .03 open 86 curl -30 cup 30 wave .10 seg 24 seed 0..99999 turn 0..360 at 0,s*.045,0

// Five leaflets on a stalk that leaves the stem at its origin.
def _roseleaf long=12 coarse=1 : rosegreen
  tube 0,0,0 0,long*.16,long*.34 0,long*.17,long*.62 radius .08 seg 6 greenstem
  leaf long*.46 long*.30 widest .42 tip .7 teeth 12 fold .22 droop 34 wave .05 seg 14/coarse seed 0..99999 at 0,long*.17,long*.60
  for i 4
    leaf long*.38 long*.25 widest .42 tip .7 teeth 12 fold .22 droop 34 wave .05 seg 12/coarse seed 0..99999 at 0,long*if(i<2,.14,.17),long*if(i<2,.32,.56) turn if(i%2<1,-74,74)

def rose h=34..46 r=3.2..3.9 cut=0 crowd=1 coarse=1 kinds=8 : petal color rgb(.62,.020,.045) foot rgb(.66,.35,.12) deep .10 veins .05
  long = if(cut>0,max(14,cut*(1.7..2.1)),h)
  s = r*crowd
  low = max(long*.30,cut*1.06)
  _stem long .26*crowd bow long*.04 cut cut coarse coarse
  if coarse<6
    for i 3
      _roseleaf long*.30 coarse coarse at 0,low+(long-low)*(.08+.26*i),0 turn i*137+(-30..30)
  head = group at 0,long,0 turn 0..360 tilt 0..22
    bloom max(12,30/coarse) s*1.22 width s*1.45 inner .74 widest .66 foot .42 tip .16 core s*.09 open 66 closed 0 curl -44 lip 84 cup 8 wave .035 seg max(3,18/coarse) seed 0..99999
    if coarse<4
      bloom 5 s*.62 width s*.26 ring 5 widest .3 tip .9 core s*.12 open 80 closed 80 curl 40 seg 6/coarse seed 0..99999 rosegreen
      ball s*.19 seg 18/coarse greenstem scale 1,1.1,1 at 0,-.36*s,0

def cornflower h=34..52 r=1.9 cut=0 crowd=1 coarse=1 kinds=8 : petal color rgb(.055,.085,.62) foot rgb(.10,.05,.40) deep .3
  long = if(cut>0,max(14,cut*(1.7..2.1)),h)
  s = r*crowd
  _stem long .09*crowd bow long*.08 cut cut coarse coarse
  blades 5/coarse (long-cut)*.55 width .35*crowd radius .2 lean 14 curl 35 seg max(2,5/coarse) seed 0..99999 blade at 0,cut,0
  head = group at 0,long,0 turn 0..360 tilt 0..38
    bloom 11 s*1.05 width s*.60 widest .86 foot .10 notch .34 core s*.18 open 74 closed 56 curl 14 cup 48 wave .16 seg max(2,14/coarse) seed 0..99999
    blades 40/coarse s*.60 width s*.05*coarse radius s*.16 lean 20 curl 22 seg 2 seed 0..99999 petal color rgb(.10,.018,.20) foot rgb(.10,.03,.24)
    if coarse<4
      bloom 9 s*.62 width s*.26 widest .8 foot .3 notch .4 core s*.10 open 44 closed 14 curl 20 cup 40 wave .1 seg 9/coarse seed 0..99999 petal color rgb(.12,.045,.44) foot rgb(.10,.03,.24)
      ball s*.27 seg 18/coarse greenstem scale 1,1.35,1 at 0,-.62*s,0

def buttercup h=22..36 r=1.15 cut=0 crowd=1 coarse=1 kinds=8 : petal color rgb(.80,.52,.008) foot rgb(.70,.50,.02) veins .04 rough .28 spec .5
  long = if(cut>0,max(14,cut*(1.7..2.1)),h)
  s = r*crowd
  _stem long .07*crowd bow long*.10 cut cut coarse coarse
  if cut<1&coarse<4
    fronds 4 length long*.34 width long*.24 pairs 4 slim .3 lean 44 curl 40 bare .4 seed 0..99999 stalkleaf
  head = group at 0,long,0 turn 0..360 tilt 0..34
    bloom 5 s width s*1.02 ring 5 widest .66 foot .3 core s*.12 open 62 curl -24 seg max(2,12/coarse) seed 0..99999
    if coarse<4
      blades 40/coarse s*.34 width s*.05*coarse radius s*.16 lean 30 curl 20 seg 2 seed 0..99999 petal color rgb(.72,.50,.02) foot rgb(.6,.42,.02)
      ball s*.16 seg 14/coarse floret color rgb(.35,.42,.03)

// The disc of a sunflower: florets open and yellow outside, buds in the
// middle. `far` is its radius.
mat sunheart far=8 : floret color=rgb(.080,.036,.012)
  c = cells(p*3.4)
  out = 1.95-uv.y/far
  color = mix(rgb(.17,.16,.035),color,smooth(.30,.50,out))
  color = mix(color,rgb(.62,.30,.012),smooth(.5,.2,c)*smooth(.45,.85,out))*mix(.45,1.15,smooth(.6,.1,c))
  bump = .16*smooth(.6,0,c)

def sunflower h=150..190 r=7..9 cut=0 crowd=1 coarse=1 kinds=6 : petal color rgb(.82,.42,.004) foot rgb(.70,.28,.004) deep .3 veins .14
  long = if(cut>0,max(20,cut*(1.7..2.1)),h)
  s = r*crowd
  low = max(long*.24,cut*1.1)
  _stem long (.55+long*.0035)*crowd bow long*.03 cut cut coarse coarse
  for i 5
    leaf long*(.15..0.2) long*.15 widest .32 tip .85 teeth 9 stalk long*.06 droop 60 fold .1 wave .10 seg max(3,14/coarse) at 0,low+(long-low)*.16*i,0 turn i*137 stalkleaf
  head = group at 0,long,0 turn if(cut>0,0..360,-20..20) tilt 40..80,0,0
    bloom 34 s*.95 width s*.33 ring 17 inner .94 widest .45 tip .8 core s*.86 open 84 closed 76 curl 10 lip 14 cup 22 wave .08 seg max(2,14/coarse) seed 0..99999 at 0,.2*s,0
    lathe 0,-.1*s s*.93,-.02*s s*.88,s*.09 s*.62,s*.15 s*.3,s*.11 0,s*.08 smooth seg max(6,48/coarse) sunheart far s at 0,.2*s,0
    ball s*.5 seg max(5,16/coarse) greenstem scale 1,.42,1 at 0,-.2*s,0
    if coarse<6
      bloom 26 s*.55 width s*.36 ring 13 widest .3 tip .9 core s*.8 open 96 closed 90 curl 20 seg max(2,6/coarse) seed 0..99999 stalkleaf at 0,.14*s,0

// A wild flower, whichever grows there.
def flower h=25..50 cut=0 crowd=1 coarse=1 kinds=12
  w = floor(0..3.99)
  if w<1
    daisy h h cut cut crowd crowd coarse coarse
  else if w<2
    buttercup h h cut cut crowd crowd coarse coarse
  else if w<3
    cornflower h h cut cut crowd crowd coarse coarse
  else
    poppy h h cut cut crowd crowd coarse coarse
