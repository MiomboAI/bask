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

// The stem of a flower.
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

// Dull leaves with veins to both sides.
mat stalkleaf : strapleaf color=rgb(.090,.145,.036)
  line = 0
  side = abs(fract(uv.x)-.5)
  vein = max(smooth(.05,.01,side),.6*smooth(.14,.03,abs(fract(uv.y*7-side*4)-.5)))
  color = color*(1+.35*vein+.25*sfbm(uv*9,3))
  bump = .005*vein
  rough = .5
  spec = .25

// The leaves of a rose, dark and firm.
mat rosegreen : leafage color=rgb(.060,.115,.032) young=0
  rough = .3

// Florets packed in a disc.
mat floret color=rgb(.66,.40,.015)
  c = cells(p*13)
  color = color*mix(.42,1.2,smooth(.55,.1,c))
  bump = .05*smooth(.6,0,c)
  rough = .75
  spec = .2

// Fine hairs on a stem.
mat stemhair color=rgb(.94,.95,.86)
  through = .78
  rough = .36
  spec = .45
  sheen = .25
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

// A daisy with a few leaves: white around yellow.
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
    florets 140 s*.29 dome s*.11 tall s*.045 open 0 flare .45 lean 26 coarse coarse seed 0..99999 floret at 0,-.03*s,0
    if coarse<4
      ball s*.30 seg 14/coarse greenstem scale 1,.5,1 at 0,-.23*s,0

// A seed head, pale with bloom, with velvet rays on its lid.
mat poppypod color=rgb(.205,.250,.125)
  ray = smooth(.38,.05,abs(fract(angle(p)*1.5915)-.5))*smooth(.75,.95,up)
  color = mix(color*(1+.3*sfbm(p*9,3)+.25*sfbm(p*(2,.4,2),2)),rgb(.055,.028,.034),max(ray,.55*smooth(.75,.95,up)))
  rough = .7
  spec = .3

// Petals of crumpled silk, thin enough for the sun to shine through. They keep
// the creases of the bud: fine ones run out from the foot like a fan, others
// break across. A few are already faded. Most have a black blotch at the foot.
mat poppypetal : petal color=rgb(.54,.024,.0012) foot=rgb(.20,.004,.003) deep=.30 veins=.13
  one = hash(id*37+4)
  side = 2*abs(fract(uv.x)-.5)
  fan = ridge((uv.x*7,uv.y*.8,id),4)
  across = ridge((uv.x*4,uv.y*4.5,id+3),3)
  fresh = mix(color,rgb(.56,.075,.012),.6*one^4)
  color = mix(foot,fresh*(1+.35*line+.22*(who-.5))*(.70+.42*fan+.18*across),smooth(0,deep,uv.y+.07*line))
  blotch = smooth(.35,.75,hash(id*53+1))*smooth(.23,.12,uv.y+.10*side^2+.07*line)
  color = mix(color,rgb(.020,.008,.012),.88*blotch)
  through = .56-.25*blotch
  bump = .020*line+.055*fan+.045*across
  rough = .5
  spec = .12
  sheen = .10

// The dark threads around the heart of a poppy.
mat poppyheart color=rgb(.028,.020,.034)
  through = .15
  thin = 1
  rough = .6
  spec = .2

// Wiry: no stem of a poppy is straight.
def _poppystem h=50 r=.12 bow=h*.055 coarse=1 : greenstem color rgb(.205,.275,.090)
  a = -1..1
  b = -1..1
  c = -1..1
  d = -1..1
  w = bow
  if coarse<3
    tube 0,-.3,0,r*1.3 w*a,h*.24,w*b,r*1.15 w*1.5*c,h*.48,w*1.5*d,r w*1.2*b,h*.72,w*1.2*a,r*.9 w*.5*d,h*.91,w*.5*c,r*.8 0,h,0,r*.85 seg 8/coarse
    if coarse<2
      bristles 0,h*.02,0,r w*a,h*.24,w*b,r*1.15 w*1.5*c,h*.48,w*1.5*d,r w*1.2*b,h*.72,w*1.2*a,r*.9 w*.5*d,h*.91,w*.5*c,r*.8 0,h,0,r*.8 count h*34 long .40 width .024 seed 0..99999 stemhair
  else
    tube 0,0,0,r*1.2 w*1.5*c,h*.48,w*1.5*d,r 0,h,0,r straight seg 3

// A bowl or a disc of four petals around a green heart in a ring of stamens.
// One in ten has lost half of them.
def _poppyflower s=4 coarse=1 : poppypetal
  wide = 32+48*rnd()
  left = rnd()
  bloom if(left<.1,2,if(left<.2,3,4)) s width s*1.75 ring 2 inner .93 widest .72 foot .34 core s*.05 seat 44 open wide closed wide-9 curl -(6+44*rnd()) lip -8..44 cup 8 wave .15 crumple .12 loose 40 seg max(3,20/coarse) seed 0..99999
  if coarse<4
    lathe 0,0 s*.06,0 s*.10,s*.10 s*.12,s*.20 s*.15,s*.225 s*.14,s*.245 0,s*.26 seg 24/coarse poppypod
    blades 110/coarse s*.27 width s*.014*coarse radius s*.09 lean 40 curl 10 seg 2 seed 0..99999 poppyheart
    for i floor(70/coarse^2)
      ball s*.018*coarse seg 6/coarse scale 1,1.6,1 at cos(i*2.4)*s*(.13+.13*hash(i)),s*(.13+.12*hash(i+9)),sin(i*2.4)*s*(.13+.13*hash(i)) poppyheart

// The bud nods on its hook until it opens, hairy all over.
def _poppybud h=40 coarse=1 : greenstem color rgb(.205,.275,.090)
  a = -1..1
  b = -1..1
  c = .9..1.8
  w = h*.06
  r = .42..0.62
  tube 0,-.3,0,.12 w*a,h*.35,w*b,.11 -w*b,h*.68,w*a,.095 0,h*.93,0,.085 c*.35,h,0,.08 c,h-.2,0,.075 c*1.25,h-1.3,0,.08 seg max(3,7/coarse)
  group at c*1.25,h-1.3-r*1.65,0
    ball r seg 20/coarse scale 1,1.7,1 greenstem color rgb(.175,.235,.095)
    if coarse<2
      bristles 0,-1.6*r,0,.3*r 0,-.9*r,0,.85*r 0,0,0,r 0,.9*r,0,.85*r 0,1.6*r,0,.3*r count 380 long .34 width .024 seed 0..99999 stemhair
  if coarse<2
    bristles 0,h*.05,0,.12 w*a,h*.35,w*b,.11 -w*b,h*.68,w*a,.095 0,h*.93,0,.085 c*.35,h,0,.08 c,h-.2,0,.075 c*1.25,h-1.3,0,.08 count h*34 long .40 width .024 seed 0..99999 stemhair

// What is left when the petals have fallen: a barrel with a flat lid, on the
// tallest stems.
def _poppyhead h=44 coarse=1 : greenstem
  r = .34..0.6
  k = r*2.5
  _poppystem h h r .10 coarse coarse
  lathe 0,0 .12,0 .28,.10*k r*.86,.42*k r,.66*k r*.92,.84*k r*1.12,.88*k r*1.14,.93*k r*.4,k 0,1.02*k at 0,h,0 tilt -14..14 seg 20/coarse poppypod color mix(rgb(.205,.250,.125),rgb(.27,.19,.095),rnd()^3)

// A field poppy with a few of its stems: beside the flower stand buds, seed
// heads, smaller flowers and, up to half their height, leaves cut like
// feathers.
def poppy h=42..60 r=3..4.9 cut=0 crowd=1 coarse=1 kinds=16 : poppypetal
  long = if(cut>0,max(14,cut*(1.7..2.1)),h)
  s = r*crowd
  _poppystem long .12*crowd bow long*if(cut>0,.02,.055) coarse coarse
  if cut<1&coarse<5
    for i floor(6..10)
      leaf long*(.20..0.42) long*(.09..0.16) widest .6 tip .4 lobes 4..6 depth .74 fold .35 droop 20..80 wave .25 seg max(3,24/coarse) seed 0..99999 at 0,long*(.02+.055*i),0 turn i*137+(-30..30) tilt -(8..64) stalkleaf
    for i 3
      group at -8..8,0,-8..8 turn 0..360
        k = rnd()
        if k<.42
          _poppybud long*(.5..0.98) coarse coarse
        else if k<.68
          _poppyhead long*(.7..1.12) coarse coarse
        else if k<.84
          _poppystem long*.80 .10 coarse coarse
          _poppyflower s*(.62..0.9) coarse coarse at 0,long*.80,0 turn 0..360 tilt 10..80
  head = group at 0,long,0 turn 0..360 tilt 6..78
    _poppyflower s coarse coarse

// Pale and juicy.
mat tulipstem color=rgb(.190,.270,.085)
  color = color*(1+.14*sfbm((p.x*2,p.y*.12,p.z*2),3))
  rough = .42
  spec = .4

// Six broad petals: deep along the middle, pale to white towards their edges,
// cream or green at the foot, silky along the grain. No two flowers of a bunch
// have the same tone: one is flamed all over, the next hardly, and some have
// begun to fade.
mat tulipetal young=0 : petal color=rgb(.74,.045,.035) foot=rgb(.80,.72,.40) deep=.17 veins=.10
  who = hash(floor(uv.x)+id*91)
  one = hash(id*37+4)
  side = 2*abs(fract(uv.x)-.5)
  line = sfbm((uv.x*34,uv.y*1.6,id),4)
  broad = sfbm((uv.x*9,uv.y*1.3,id+7),3)
  pale = min(min(color.x,color.y),color.z)/max(max(color.x,color.y),color.z)
  strong = .30+.90*hash(id*23+6)
  faded = .5*hash(id*59+2)^3
  flame = smooth(1.02,.22,side+.55*uv.y^2+.16*broad+.10*line)
  rich = color^(1.25+(2.2+one)*pale)
  rim = mix(color,(.93,.86,.80),.25+.75*pale)
  color = mix(rim,rich,min(1,flame*strong*(.75+.35*who)))*(1+.10*line)*(.80+.34*one)
  color = mix(color,rgb(.88,.74,.62),faded*smooth(.1,.9,uv.y+.3*side))
  color = mix(foot,color,smooth(0,deep,uv.y+.05*line-.03*flame))
  color = mix(color,rgb(.34,.46,.15),(.25+.75*young)*smooth(.34,.05,side+.10*line)*smooth(.95,.25,uv.y))
  through = .50
  rough = .36
  spec = .45
  sheen = .10
  bump = .010*line+.012*broad-.028*smooth(.16,0,side)

// Broad and blunt, grey with bloom in places, a channel along the middle and
// lines that run beside it.
mat tulipleaf : strapleaf color=rgb(.135,.188,.050)
  side = 2*abs(fract(uv.x)-.5)
  line = sfbm((uv.x*46,uv.y*1.2,id),3)
  who = hash(floor(uv.x)+id*7)
  bloomy = smooth(-.4,.7,sfbm((uv.x*3,uv.y*2,id+3),4))
  color = mix(color*(.75+.5*who),rgb(.19,.27,.17),.25*bloomy)*(1+.16*line+.12*smooth(.07,0,side))
  color = mix(color,rgb(.34,.40,.12),.8*smooth(.10,0,uv.y)+.4*smooth(.965,1,side))
  rough = .40
  spec = .5
  through = .40
  bump = .016*line-.02*smooth(.10,0,side)

// A tulip with its leaves. `stage` runs from the bud, 0, to a flower that has
// opened in a warm room, 1; then one sees its yellow foot and the stamens. In a
// vase leaves hide most of the stems, one in three hangs over, and now and then
// a petal has gone.
def tulip h=26..36 r=1.9..3.1 cut=0 crowd=1 coarse=1 stage=pow(rnd(),1.3) kinds=12 : tulipetal
  long = if(cut>0,max(14,cut*(1.35..2.4)),h)
  s = r*crowd
  o = stage^1.3
  bud = smooth(.35,0,stage)
  lost = floor(rnd()*7)
  up = long-cut
  _stem long .32*crowd bow long*.07 cut cut coarse coarse tulipstem
  if cut>0
    for i 2
      bloom 1 up*(.85..1.3) width 4.2..6.8 widest .36 foot .5 tip .42 core .34 open 3..20 curl 2..48 cup 24 fold .16 twist 40 wave .07 seg 20 seed 0..99999 tulipleaf at 0,cut*(.93..1.02),0 turn i*160+(-50..50)
    if rnd()<.3
      bloom 1 up*(.8..1.15) width 3.4..5.2 widest .4 foot .5 tip .5 core .34 open 14..34 curl 50..110 lip 0..70 cup 22 fold .16 twist 50 wave .09 seg 22 seed 0..99999 tulipleaf at 0,cut*.99,0 turn 0..360
  else
    bloom 3 long*.92 width 5.2*crowd ring 3 widest .42 foot .5 tip .45 core .55 open 16..30 curl 28 cup 30 fold .14 twist 30 wave .06 seg max(3,16/coarse) seed 0..99999 tulipleaf
  head = group at 0,long,0 turn 0..360 tilt 0..18
    for i 2
      bloom if(lost==i,2,3) s*(2.12-.06*i) width s*(1.66-.12*i) ring 3 widest .54 foot .22 tip .20 core s*(.15-.03*i) open 23+34*o-4*i closed 23+34*o-4*i seat 60 curl -62+30*o+4*i lip -12+44*o cup 10-6*o fold .05 loose 34*stage^2 wave .045+.06*o seg max(3,26/coarse) seed 0..99999 young bud*.6 turn i*60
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

// A garden rose with stem and leaves, red unless it has another colour.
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

// A cornflower on its thin stem, blue.
def cornflower h=34..56 r=1.5..2.2 cut=0 crowd=1 coarse=1 kinds=12 : petal color rgb(.075,.095,.46) foot rgb(.10,.05,.33) deep .3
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

// A buttercup: small, yellow and shining.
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

// The disc of a sunflower: tight green buds in the middle, a dark ring where
// stamens emerge, and standing golden-orange open florets around the rim.
// `ripe` (0..1) darkens mature open florets toward deep mahogany as pollen sheds.
mat sunheart ripe=.58 : floret color=rgb(.080,.036,.012)
  part = floor(uv.x)
  rad = fract(uv.x)
  who = hash(floor(uv.y)+id*31)
  h = fract(uv.y)
  age = smooth(.58,.96,ripe)
  // Receptacle floor and narrow cracks between pressed buds.
  floorc = rgb(.036,.018,.004)
  // Tight closed buds: fuzzy olive-green tangle at the very centre, flat angular ochre buds outward,
  // brightest along the bevelled shoulder and darker brown-olive on each flat top cap.
  r_mix = rad+.09*(who-.5)
  budinner = mix(rgb(.60,.56,.014),rgb(.58,.26,.006),smooth(.10,.36,r_mix))
  budmid = mix(budinner,rgb(.60,.22,.005),smooth(.30,.50,r_mix))
  budshoulder = mix(budmid,rgb(.46,.16,.004),smooth(.46,.58,r_mix))*(.76+.48*who)
  budshoulder = mix(budshoulder,rgb(.20,.085,.003)*(.75+.50*who),.72*age)
  // Each closed bud has a darker scaly top cap (`h > .76`) while keeping the central tangle luminous olive.
  darktop = mix(budshoulder*.38,rgb(.15,.070,.004),.55)
  budcap = mix(budshoulder,mix(budshoulder*.90,darktop,smooth(.16,.28,rad)),smooth(.74,.96,h))
  budc = mix(floorc,budcap,smooth(.06,.46,h))
  // Open corolla cups: deep mahogany tube interior rising into glowing tangerine-gold star-lobes,
  // deepening to rich chocolate-mahogany in older flowers.
  corollatip = mix(rgb(.96,.33,.003),rgb(1.0,.48,.004),who*.65+.35*smooth(.70,.98,rad))
  corollatip = mix(corollatip,rgb(.28,.090,.002)*(.75+.50*who),.74*age*smooth(.92,.62,rad))
  corollac = mix(rgb(.085,.022,.002),corollatip,smooth(.18,.74,h))
  // Central anther spires: dark mahogany-black at the transition ring, warm golden pollen dusted on outer tips.
  pollen = smooth(.64,.82,rad)*smooth(.56,.90,h)*(1-.62*age)
  antherc = mix(rgb(.042,.011,.002),rgb(1.0,.46,.004),pollen*(.60+.40*who))
  // Coarse fallback disc for distant flowers: darkened to match the self-shadowed
  // crevices of the 3D florets so transitions across LOD bands stay seamless.
  cc = cells(p*4.8)
  farbud = mix(rgb(.095,.075,.004),rgb(.14,.055,.002),smooth(.12,.48,rad))
  fardark = mix(farbud,rgb(.052,.018,.0012),smooth(.38,.56,rad)*smooth(.78,.56,rad))
  faropen = mix(fardark,rgb(.20,.068,.002),smooth(.60,.78,rad))*mix(.56,1.22,smooth(.55,.12,cc))*(1-.35*age)
  c3d = if(part<.5,floorc,if(part<1.5,budc,if(part<2.5,corollac,antherc)))
  color = if(part>3.5,faropen,c3d)
  through = if(part>1.5&part<2.5,.18*smooth(.45,.90,h),if(part>.5&part<1.5,.28*smooth(.26,.12,rad),0))
  bump = if(part>3.5,.14*smooth(.6,0,cc),.018*sfbm(p*22,2))
  rough = .75
  spec = .14
  sheen = .10

// Sunflower ray petals: rich cadmium yellow, deeper golden-amber at the foot
// and in transmitted backlight, with 8 to 12 fine parallel length grooves.
mat sunpetal : petal color=rgb(.95,.525,.0018) foot=rgb(.76,.26,.0015) deep=.24 veins=.14
  who = hash(floor(uv.x)+id*91)
  u_p = fract(uv.x)
  across = 2*u_p-1
  fine = sfbm((uv.x*76,uv.y*1.2,id),4)
  broad = sfbm((uv.x*5,uv.y*2.0,id+5),3)
  // Eight to twelve crisp parallel length grooves per petal plus one or two soft folds.
  ng = 8+floor(5*hash(floor(uv.x)+id*37))
  wander = .028*sfbm((uv.x*5,uv.y*2.2,id+7),2)
  ph = 6.2832*ng*(u_p+wander)
  grooves = cos(ph)*.65+cos(2*ph)*.35
  foldw = cos(6.2832*(u_p+.25*who))*.60+cos(12.566*u_p)*.40
  env = smooth(0,.06,uv.y)*smooth(1,.96,uv.y)
  // Warm pollen flecks scattered near the foot of the petal.
  dust = smooth(.28,.03,uv.y)*smooth(.66,.90,noise((uv.x*90,uv.y*28,id+11)))
  base = mix(foot,color,smooth(0,deep,uv.y+.08*fine))*(1+.14*(who-.5)+.14*fine+.09*broad+(.13*grooves+.09*foldw)*env)
  color = mix(base,rgb(.88,.34,.003),.38*dust)
  through = .62
  rough = .36
  spec = .30
  sheen = .16
  bump = (.038*grooves+.042*foldw)*env+.022*fine
  thin = 1

// Thick, longitudinally furrowed olive-green sunflower stem with downy sheen.
mat sunstem : greenstem color=rgb(.082,.128,.028)
  rib = sin(angle(p)*24+sfbm(p*.25,2)*1.8)
  grain = sfbm((p.x*10,p.y*.35,p.z*10),3)
  color = color*(.86+.18*rib+.22*grain)
  bump = .024*rib+.010*grain
  rough = .66
  spec = .20
  sheen = .18

// Pointed green involucral bracts cupping the head, velvety and lightly dusted with pollen.
mat sunbract : stalkleaf color=rgb(.135,.195,.036)
  side = abs(fract(uv.x)-.5)
  vein = max(smooth(.04,.008,side),.45*smooth(.12,.03,abs(fract(uv.y*6-side*3)-.5)))
  pebble = sfbm(uv*26,3)
  dust = smooth(.52,.86,noise((uv.x*75,uv.y*45,id+3)))*smooth(.88,.12,uv.y)
  base = color*(.86+.30*vein+.22*pebble)
  color = mix(base,rgb(.86,.46,.008),.50*dust)
  bump = .014*vein+.016*pebble
  rough = .64
  spec = .16
  sheen = .26
  through = .24

// Large rough heart-shaped sunflower leaves: warm yellow-green olive with three-nerved
// radiating veins and a quilted surface that glows warmly in evening backlight.
mat sunleaf : stalkleaf color=rgb(.140,.186,.034)
  side = abs(fract(uv.x)-.5)
  mid = smooth(.038,.008,side)
  // Three-nerved palmate main veins plus branching lateral ribs.
  lat = smooth(.09,.02,abs(fract(uv.y*7.5-side*4.8)-.5))*smooth(.02,.15,side)
  palm = smooth(.045,.01,abs(side-uv.y*.58))*smooth(.75,.05,uv.y)
  vein = max(mid,max(.7*palm,.55*lat))
  quilt = smooth(.15,.75,cells(uv*22))
  color = color*(.84+.28*vein+.16*sfbm(uv*7,3)-.12*(1-quilt))
  bump = .014*vein-.012*(1-quilt)
  rough = .64
  spec = .15
  sheen = .16
  through = .46

// A sunflower, as tall as a man; its heavy head nods forward on a thick hairy stem
// wrapped in large rough heart-shaped leaves. `stage` runs from a young head (0) to
// a wide-open mature disc (1).
def sunflower h=150..190 r=7..9 stage=.42..0.72 cut=0 crowd=1 coarse=1 kinds=12 : sunpetal
  long = if(cut>0,max(20,cut*(1.7..2.1)),h)
  s = r*crowd
  low = max(long*.18,cut*1.12)
  sr = (.72+long*.0028)*crowd
  a = -1..1
  b = -1..1
  c = -1..1
  bow = long*.025
  st = max(cut,long*.02)
  if coarse<2
    tube 0,-.4,0,sr*1.22 0,st,0,sr*1.15 bow*a,st+(long-st)*.38,bow*b,sr*1.04 bow*.7*c,st+(long-st)*.76,bow*.5*b,sr*.94 0,long*.97,0,sr*.92 0,long,s*.16,sr*1.02 seg 12 sunstem
    bristles 0,st,0,sr*1.15 bow*a,st+(long-st)*.38,bow*b,sr*1.04 bow*.7*c,st+(long-st)*.76,bow*.5*b,sr*.94 0,long*.97,0,sr*.92 0,long,s*.16,sr*1.02 count long*10 long .82 width .048 seed 0..99999 stemhair
    // Extra-dense stiff silvery-white hairs along the upper neck below the flower head.
    bristles bow*.7*c,st+(long-st)*.68,bow*.5*b,sr*.96 0,long*.97,0,sr*.94 0,long,s*.16,sr*1.02 count 2800 long .90 width .046 seed 0..99999 stemhair
  else
    tube 0,0,0,sr*1.2 bow*a,st+(long-st)*.45,bow*b,sr 0,long,0,sr straight seg 3 sunstem
  leaves = if(cut>0,3,if(coarse<2,10,max(2,floor(10/max(1,coarse*.8)))))
  lwide = if(coarse<2,1,min(1.65,sqrt(10/leaves)))
  for i leaves
    frac = i/max(1,leaves-1)
    span = (1.14-.46*frac)*long*(.19..0.25)*crowd*lwide
    leaf span span*(.80..0.94) widest .27 tip .72 teeth 15 heart .85 stalk span*(.35..0.52)/lwide droop 54..80 fold .16 wave .14 seg max(2,12/coarse) seed 0..99999 at 0,low+(long*.88-low)*frac,0 turn i*137.5+(-22..22) sunleaf
  rays = floor(34..54)
  few = if(coarse<1.5,rays,max(8,floor(rays/max(1,coarse*.85))))
  pwide = if(coarse<1.5,1,min(1.95,sqrt(rays/few)))
  open_at = clamp(.82-.45*stage,.28,.88)
  head = group at 0,long,s*.16 turn if(cut>0,0..360,-14..14) tilt 60..96,0,0
    if stage<.20
      // Unopened or barely cracking green bud cupped tight in pointed bracts.
      if coarse<6
        bfew = max(10,floor(26/max(1,coarse*.85)))
        bloom bfew s*.96 width s*.44*min(1.8,sqrt(26/bfew)) ring max(5,floor(bfew/2)) inner .80 widest .34 foot .48 tip .92 core s*.54 open 50 closed 18 curl -52 lip -14 cup 22 wave .08 seg max(2,8/coarse) seed 0..99999 sunbract at 0,.08*s,0
      else
        ball s*.62 seg 6 sunbract scale 1,.78,1 at 0,-.10*s,0
      if stage>.11
        bloom max(8,floor(22/max(1,coarse*.85))) s*.66 width s*.28 ring max(4,floor(11/max(1,coarse*.85))) inner .88 widest .46 foot .32 tip .52 core s*.44 open 34 closed 18 curl -28 cup 24 seg max(2,8/coarse) seed 0..99999 at 0,.16*s,0
      if coarse<7
        ball s*.52 seg max(5,14/coarse) sunstem scale 1,.46,1 at 0,-.28*s,0
    else
      bloom few s*1.06 width s*.315*pwide ring if(coarse<1.5,max(8,floor(rays/3)),max(4,floor(few/2.5))) inner .94 widest .48 foot .28 tip .44 core s*.90 open 92 closed 76 curl 22 lip 24 cup 22 fold .05 twist 32 wave .13 furrow .145 sweep 16 torn .42 seg max(2,14/coarse) seed 0..99999 at 0,.17*s,0
      florets 2400 s*.94 dome s*.12 dent s*.064 tall s*.090 open open_at flare .85 lean 28 coarse coarse seed 0..99999 sunheart ripe stage at 0,.14*s,0
      if coarse<7
        ball s*.56 seg max(5,16/coarse) sunstem scale 1,.34,1 at 0,-.28*s,0
      if coarse<3.5
        bloom max(12,floor(32/max(1,coarse*.7))) s*1.04 width s*.46 ring max(6,floor(16/max(1,coarse*.7))) inner .76 widest .30 foot .45 tip .92 core s*.84 open 92 closed 82 curl 18 lip 16 cup 16 loose 14 wave .08 seg max(2,8/coarse) seed 0..99999 sunbract at 0,.06*s,0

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
