// Nature. Everything in its real size, colours measured (linear).

// ---- Ground. Each has patterns from millimetres to tens of metres, so that
// something is left of them at any distance. Relief is read off the plan (g).

// Rough ground shades itself where it would shine: hardly any gloss at flat angles.
mat soil color=rgb(.125,.082,.052) damp=.4
  g = (p.x,0,p.z)
  q = g+sfbm(g*.5,3)*1.2
  wet = smooth(.2,.75,.5+.6*sfbm(g*.006+3,4)+.25*sfbm(g*.05,4)+damp-.5)
  clod = sqrt(max(0,pow(.12+.42*cellid(q*.21),2)-pow(cells(q*.21),2)))*4.7
  crumb = sqrt(max(0,pow(.15+.4*cellid(q*.8+7),2)-pow(cells(q*.8+7),2)))*1.25
  color = color*(1-.5*wet)*(1+.35*sfbm(g*.02,4)+.3*(cellid(q*.8+7)-.5))*(.75+.25*smooth(0,.6,clod+crumb))
  rough = .95-.3*wet
  spec = .1+.25*wet
  displace = .9*clod+.8*crumb+3*sfbm(g*.02,3)+.25*sfbm(g*.9,3)
  bump = .05*sfbm(p*5,4)

// The ground under grass, green from afar. What grows on it is `ground grass`
// or `tuft`.
mat grass : soil color=rgb(.050,.042,.024) damp=.3
  green = smooth(-.25,.35,sfbm(g*.07,4)+.4*sfbm(g*.01+5,3))
  color = mix(color,rgb(.070,.092,.028)*(1+.4*sfbm(p*.4,4)),.6+.35*green)
  rough = .9
  spec = .1

// What lies under the leaves of a wood: crumbs of older ones, and moss where
// few come to rest (`ground leaves` strews them by the same noise).
mat leaves : soil color=rgb(.085,.052,.028) damp=.3
  tip = sfbm(g*.9,4)
  green = smooth(.10,.22,sfbm(g*.0045+(11,0,4),4)+.10*sfbm(g*.07,3))
  color = mix(color,mix(rgb(.036,.050,.013),rgb(.105,.128,.034),smooth(-.1,.5,tip+.5*sfbm(g*.05,3))),green)
  displace = displace+green*(1.6+1.5*sfbm(g*.12,3)+.5*tip)

// Ground covered with moss. `mossy` lets it grow on something else.
mat moss color=rgb(.055,.072,.018)
  g = (p.x,0,p.z)
  q = g+1.5*sfbm(g*.12,3)
  cushion = sqrt(max(0,.55-pow(cells(q*.11),2)))
  tip = sfbm(g*.9,4)
  color = mix(color*(1+.45*sfbm(g*.03,4)),rgb(.125,.145,.036),smooth(.1,.5,tip+.5*sfbm(g*.06,3)+.4*sfbm(g*.008,3)))*(.6+.4*smooth(.2,.7,cushion))
  rough = .95
  spec = .1
  sheen = .4
  displace = 5*cushion+.5*tip+4*sfbm(g*.02,3)
  bump = .12*sfbm(p*4,4)

// Pebbles of a beach, lying close.
mat shingle color=rgb(.24,.215,.185)
  stock = 2.6,4,20
  g = (p.x,0,p.z)
  q = g+.35*sfbm(g*.7,2)
  a = sqrt(max(0,pow(.3+.3*cellid(q*.32),2)-pow(cells(q*.32),2)))*3.1
  b = sqrt(max(0,pow(.3+.35*cellid(q*.9+5),2)-pow(cells(q*.9+5),2)))*1.1
  who = mix(cellid(q*.9+5),cellid(q*.32),smooth(-.05,.05,a-b-.25))
  color = mix(color,rgb(.30,.22,.15),.6*(1-who))*(.4+1.2*who)*(1+.2*sfbm(g*.01,4))
  rough = .8
  displace = max(a,b)+2*sfbm(g*.015,3)
  bump = .02*sfbm(p*4,4)

// Open water as `sea` makes it: uv.x is foam, uv.y how ruffled it is. Where the
// net of particles is too wide for waves of some length, they are added here,
// octave by octave (slope: mean square of each) and running with the wind. The
// finest are only `ripples` times as steep. The colour is what the depths send
// back.
mat seawater color=rgb(.001,.012,.017) eye=(0,200,0) wind=(1,0,0) edge=.0025 slope=.003 ripples=1
  g = (p.x,0,p.z)
  far = len(wp-eye)
  gap = edge*far
  a = p.x*wind.x+p.z*wind.z
  c = p.z*wind.x-p.x*wind.z
  // Swell bends their crests.
  b = a+9*sfbm(g*.02,2)
  steep = (slope/1.65)^.5*uv.y
  long = smooth(30,60,gap)/.0055
  mid = (.6+.4*ripples)*smooth(7,15,gap)/.022
  short = ripples*smooth(2,4,gap)/.088
  fine = ripples*ripples
  ripple = fine/.35
  bump = steep*(long*waves((a*.0055,2.3*t,c*.0055),2)+mid*waves((b*.022,4.6*t,c*.022+3),2)+short*waves((b*.088,9.3*t,c*.088+7),2)+ripple*waves((b*.35,18.5*t,c*.35+1),2))
  lace = smooth(.55,.98,.6*ridge(g*.018+(0,t*.05,0),6)+.4*ridge(g*.07+(7,t*.08,3),4))
  white = smooth(1-uv.x,1.35-uv.x,lace)*smooth(0,.3,uv.x)
  color = mix(color,rgb(.50,.52,.53)*(.75+.35*sfbm(g*.12,4)),white)
  // Ripples too fine to be drawn blur what is mirrored; calm water has none.
  rough = mix(((.002+.198*fine)*slope*uv.y*uv.y)^.25,.9,white)
  ior = 1.333

// Weathered stone, its pattern as large as on a boulder of 40 cm or `large`
// times that. Crustose lichen grows only on old, dry tops, moss in damp
// hollows. Whatever stands in or beside water is darkened and given a water
// film by the scene's waters.
mat pebble color=rgb(.175,.165,.150) damp=0 who=0 large=1 lichen=.32
  q = p/large+who+id*170
  tone = sfbm(q*.035+7,4)
  per = .88+.24*hash((who*.13,id*.29))
  shade = mix(rgb(.88,.90,.94),rgb(1.15,1.03,.86),smooth(-.35,.45,tone))*per
  // Tilted anisotropic bedding and domain-warped conchoidal fracture facets.
  w = (q.x*.86+q.z*.51,(q.y*.92+q.x*.28-q.z*.25)*1.7,q.z*.86-q.x*.51)
  warp = .32*sfbm(w*.07+2,3)
  strata = sfbm((w.x*.03,w.y*.14+warp,w.z*.03),4)
  facet = .50*ridge(w*.065+warp,4)+.32*ridge(w*.18+5+warp*.6,4)+.18*ridge(w*.52+9,3)
  // Crystalline mineral grain, weathered pits, and vertical rainwater stains.
  grain = .34*sfbm(q*.70,4)+.28*sfbm(q*3.4,3)+.22*sfbm(q*11,2)+.22*(cellid(q*2.8)-.5)
  pit = smooth(.35,.85,spots(q*1.9+who*.3,3,.7))
  runnel = smooth(.10,.50,sfbm((wp.x*.08,wp.y*.015,wp.z*.08)+who*.1,4))*smooth(.25,.65,1-up)
  base = color*shade*(1+.22*strata+.36*grain)*(.72+.50*facet)*(1-.24*pit)*(1-.28*runnel)
  // Crustose lichen only where old, dry, and facing the sky.
  colony = smooth(.48,.12,cells(q*.40+.45*sfbm(q*.24,3)))*smooth(.22,.50,sfbm(q*.085+5,4))
  pale = lichen*colony*smooth(.45,.82,up)*smooth(.45,.05,damp)
  lich_c = mix(rgb(.28,.29,.22),rgb(.36,.33,.21),smooth(-.2,.4,sfbm(q*.4+9,3)))*(.80+.40*sfbm(q*3.0,3))
  c1 = mix(base,lich_c,.65*pale)*(1-.26*min(1,damp))
  // Cushiony matte moss in damp hollows and tops, with a dark moist halo around each patch.
  mcush = smooth(.68,.10,cells(q*.45+.35*sfbm(q*.32,3)))
  mpatch = sfbm(q*.075+9,4)+.30*sfbm(q*.26+3,3)+.15*sfbm(q*1.2,2)
  green = smooth(.10,.30,.55*up+.85*mpatch+.78*damp-.74+.24*mcush)*min(1,2*damp)
  mhalo = smooth(-.02,.24,.55*up+.85*mpatch+.78*damp-.74+.24*mcush)*min(1,2*damp)*(1-green)
  mfuzz = sfbm(q*5.5,3)
  moss_c = mix(rgb(.022,.042,.008),rgb(.098,.125,.024),smooth(.1,.85,mcush*(.65+.5*sfbm(q*.9+2,3))))*(.70+.58*mfuzz)
  color = mix(c1*(1-.28*mhalo),moss_c,green)
  dry_r = clamp(.74+.18*sfbm(q*1.6,3)-.14*facet+.10*pit,.56,.95)
  rough = mix(dry_r,.96,green)
  spec = .28*(1-green)
  sheen = .50*green
  bump = large*(.82*(facet-.5)+.34*sfbm(q*1.1,4)+.24*sfbm(q*3.6,3)+.12*sfbm(q*11,2)-.38*pit+.18*strata)*(1-.75*green)+green*(.18*mcush+.08*mfuzz)+.04*pale*sfbm(q*3,3)

// The fractured face of a boulder or crag.
mat rockface : pebble
  q = p/large+who
  w = (q.x*.86+q.z*.51,(q.y*.92+q.x*.28-q.z*.25)*1.7,q.z*.86-q.x*.51)
  displace = large*(1.35*(ridge(w*.065,2)-.5)+.65*sfbm(w*.045,3))

// Named field-rock varieties for `rock` and `stones`.
mat _pgranite : pebble color=rgb(.33,.315,.295) lichen=.34
  q = p/large+who+id*170
  g = q*3.2+.25*sfbm(q*4.5,2)
  color = color*(.68+.72*step(.44,cellid(g)))*(1-.60*step(.82,cellid(g*2.1+9)))
mat _rgranite : rockface color=rgb(.33,.315,.295) lichen=.34
  q = p/large+who+id*170
  g = q*3.2+.25*sfbm(q*4.5,2)
  color = color*(.68+.72*step(.44,cellid(g)))*(1-.60*step(.82,cellid(g*2.1+9)))
mat _pbasalt : pebble color=rgb(.090,.094,.102) lichen=.05
mat _rbasalt : rockface color=rgb(.090,.094,.102) lichen=.05
mat _pslate : pebble color=rgb(.12,.13,.15) lichen=.12
  q = p/large+who+id*170
  rift = 3.5*sfbm(q*(.09,.45,.09),2)+.15*sfbm(q*(.8,1.5,.8),3)
  plate = floor(rift)+smooth(0,.14,fract(rift))
  rough = mix(rough,.62,.65)
  bump = bump+large*.18*plate
mat _rslate : rockface color=rgb(.12,.13,.15) lichen=.12
  q = p/large+who+id*170
  rift = 3.5*sfbm(q*(.09,.45,.09),2)+.15*sfbm(q*(.8,1.5,.8),3)
  plate = floor(rift)+smooth(0,.14,fract(rift))
  rough = mix(rough,.62,.65)
  bump = bump+large*.18*plate
mat _plimestone : pebble color=rgb(.46,.43,.375) lichen=.38
mat _rlimestone : rockface color=rgb(.46,.43,.375) lichen=.38
mat _psandstone : pebble color=rgb(.43,.285,.17) lichen=.15
  q = p/large+who+id*170
  band = sfbm((q.x*.04,q.y*.42+.4*sfbm(q*.09,3),q.z*.04),5)
  color = color*(1+.28*band)
  bump = bump+large*(.16*band+.06*sfbm(q*12,2))
mat _rsandstone : rockface color=rgb(.43,.285,.17) lichen=.15
  q = p/large+who+id*170
  band = sfbm((q.x*.04,q.y*.42+.4*sfbm(q*.09,3),q.z*.04),5)
  color = color*(1+.28*band)
  bump = bump+large*(.16*band+.06*sfbm(q*12,2))

// `rock 30`: about twice that wide, a different one each time.
def rock r=20 flat=.7 worn=.45 sunk=.2 mossy=0 granite=off basalt=off slate=off limestone=off sandstone=off coarse=1
  s = floor(0..9999)
  f = flat*if(slate,.58,if(granite,1.06,1))*rnd(.82,1.18)
  w = clamp(worn*if(slate,.55,if(basalt,.65,if(granite,.75,1))),0,1)
  if coarse<2
    if granite
      boulder r flat f deep rnd(.68,.95) worn w sunk sunk seed s _rgranite who s damp mossy large r/40
    else if basalt
      boulder r flat f deep rnd(.68,.95) worn w sunk sunk seed s _rbasalt who s damp mossy large r/40
    else if slate
      boulder r flat f deep rnd(.72,.98) worn w sunk sunk seed s _rslate who s damp mossy large r/40
    else if limestone
      boulder r flat f deep rnd(.65,.95) worn w sunk sunk seed s _rlimestone who s damp mossy large r/40
    else if sandstone
      boulder r flat f deep rnd(.65,.95) worn w sunk sunk seed s _rsandstone who s damp mossy large r/40
    else
      boulder r flat f deep rnd(.65,.95) worn w sunk sunk seed s rockface who s damp mossy large r/40
  else
    if granite
      boulder r flat f deep rnd(.68,.95) worn w sunk sunk seg max(2,20/coarse) seed s _pgranite who s damp mossy large r/40
    else if basalt
      boulder r flat f deep rnd(.68,.95) worn w sunk sunk seg max(2,20/coarse) seed s _pbasalt who s damp mossy large r/40
    else if slate
      boulder r flat f deep rnd(.72,.98) worn w sunk sunk seg max(2,20/coarse) seed s _pslate who s damp mossy large r/40
    else if limestone
      boulder r flat f deep rnd(.65,.95) worn w sunk sunk seg max(2,20/coarse) seed s _plimestone who s damp mossy large r/40
    else if sandstone
      boulder r flat f deep rnd(.65,.95) worn w sunk sunk seg max(2,20/coarse) seed s _psandstone who s damp mossy large r/40
    else
      boulder r flat f deep rnd(.65,.95) worn w sunk sunk seg max(2,20/coarse) seed s pebble who s damp mossy large r/40

// A handful of small stones, for `sow`. Accepts any custom material or colour.
def stones r=2 spread=5.5 granite=off basalt=off slate=off limestone=off sandstone=off crowd=1 coarse=1
  for i 5
    f = rnd(.45,.8)*if(slate,.55,1)
    ang = i*2.399+rnd(-.35,.35)
    rad = spread*crowd*(.18+.22*i+rnd(-.05,.05))
    ox = rad*cos(ang)
    oz = rad*sin(ang)
    if granite
      boulder r*crowd*rnd(.38,1.12) flat f deep rnd(.6,.95) worn rnd(.55,.92) sunk .48 seg max(3,12/coarse) seed 0..9999 _pgranite who i*31 large r/12 at ox,oz
    else if basalt
      boulder r*crowd*rnd(.38,1.12) flat f deep rnd(.6,.95) worn rnd(.55,.92) sunk .48 seg max(3,12/coarse) seed 0..9999 _pbasalt who i*31 large r/12 at ox,oz
    else if slate
      boulder r*crowd*rnd(.38,1.12) flat f deep rnd(.6,.95) worn rnd(.45,.82) sunk .48 seg max(3,12/coarse) seed 0..9999 _pslate who i*31 large r/12 at ox,oz
    else if limestone
      boulder r*crowd*rnd(.38,1.12) flat f deep rnd(.6,.95) worn rnd(.55,.92) sunk .48 seg max(3,12/coarse) seed 0..9999 _plimestone who i*31 large r/12 at ox,oz
    else if sandstone
      boulder r*crowd*rnd(.38,1.12) flat f deep rnd(.6,.95) worn rnd(.55,.92) sunk .48 seg max(3,12/coarse) seed 0..9999 _psandstone who i*31 large r/12 at ox,oz
    else
      boulder r*crowd*rnd(.38,1.12) flat f deep rnd(.6,.95) worn rnd(.6,.95) sunk .48 seg max(3,12/coarse) seed 0..9999 pebble who i*31 large r/12 at ox,oz

// Sand blown into ripples, with gentle broad swells and crisp single-phase
// wind ripples in filtered bump (never aliasing flat or lifting stones off sand).
mod rippled every=14
  g = (p.x,0,p.z)
  c = -p.x*.30+p.z*.95
  w0 = p.x*.95+p.z*.30
  sw = 24*sfbm((c*.0012+.4,0,w0*.0006),2)
  ph = (w0+sw)/every+.55*sfbm((c*.0024+5,0,w0*.0016),2)
  crest = ((1-abs(sin((ph+.06*sin(ph*6.28318))*3.14159)))^1.3)*smooth(-.45,.30,sfbm(g*.0025+9,3))
  color = color*(1+.048*(crest-.4)+.12*sfbm(g*.015,4))
  displace = displace+1.8*sfbm(g*.002,3)
  bump = bump+every*.052*crest+.45*sfbm(g*.055,4)

// Snow as the wind left it.
mod drifted
  g = (p.x*.4,0,p.z)
  displace = displace+16*sfbm(g*.008,4)+5*ridge(g*.02+4,4)

// Water that stands in the hollows: `ground asphalt puddles .6` has more of it.
mod puddles k=.4
  g = (p.x,0,p.z)
  level = 1.15*k-.62-sfbm(g*.006+id*3,5)-.12*sfbm(g*.05,3)
  pool = smooth(0,.03,level)
  damp = smooth(-.35,-.02,level)
  porous = .47*damp*smooth(.25,.6,rough)
  color = color*(1-porous)/(1-porous*color)*(1-.35*pool)
  bump = bump*(1-pool)
  rough = mix(mix(rough,.4,.6*damp),.015,pool)
  spec = mix(spec,.5,pool)

// Rings that drops of rain leave where there is water: three sets of places
// that are struck in turn, each time a little beside the last.
mod rained k=1 every=30
  x = p.x/every+(0,.37,.71)
  z = p.z/every+(0,.59,.23)
  i = floor(x)
  j = floor(z)
  when = t*1.7+(hash((i.x,j.x,1)),hash((i.y,j.y,2)),hash((i.z,j.z,3)))
  n = floor(when)
  age = fract(when)
  u = fract(x)-.3-.4*(hash((i.x,j.x,n.x)),hash((i.y,j.y,n.y+.3)),hash((i.z,j.z,n.z+.6)))
  v = fract(z)-.3-.4*(hash((j.x,n.x,i.x)),hash((j.y,n.y+.3,i.y)),hash((j.z,n.z+.6,i.z)))
  far = (u*u+v*v)^.5*every
  s = (far-13*age)/1.5
  ring = cos(s*6.283)*max(0,1-s*s*.35)^2*(1-age)^1.5
  bump = bump+.06*k*sum(ring)*smooth(.5,.35,rough)*smooth(.8,.95,up)

// Wind-sculpted desert dunes: sweeping sinuous crests where a convex windward
// slope meets a planar 32-degree slip face along a crisp brink, with continuous
// asymmetric wind ripples across the windward back and smooth avalanched sand on
// the lee slope (`ground sand dunes`).
mod dunes high=1450 every=11000
  g = (p.x,0,p.z)
  c = -p.x*.34+p.z*.94
  w0 = p.x*.94+p.z*.34
  // Smooth low-frequency crest curvature (2 octaves only: sweeping S-curves, zero blocky kinks).
  bend = 4400*sfbm((c*.000026+.3,0,w0*.000012),2)+820*sfbm(g*.000072+2,2)
  w = w0+bend
  u = fract(w/every+.35+.16*sfbm((w0*.000024+4,0,c*.000022),2))
  // Bagnold convex windward slope with positive derivative right up to the brink,
  // meeting the 32-degree slip face smoothly enough to avoid mesh faceting.
  s = clamp(u/.73,0,1)
  windward = (s^.92)*(1.22-.22*s)
  slip = (1-u)/.27
  prof = smin(windward,slip,.011)
  crest_v = .44+.92*smooth(-.55,.65,sfbm((c*.000040+7,0,w0*.000015),2)+.22*sfbm(g*.00012+4,2))
  erg = high*.34*sfbm(g*.000024+11,2)
  trough = .05*smooth(.12,0,u)^2+.05*smooth(.92,1,u)^2
  displace = high*crest_v*(prof+trough)+erg
  // Crisp separation between wind-rippled windward flank and smooth avalanched slip face.
  is_slip = smooth(.724,.738,u)*smooth(.994,.972,u)
  wind_exp = smooth(.02,.15,u)*(1-is_slip)
  // Continuous single-phase warped asymmetric wind ripples (never two-wave egg-carton dimples).
  sw = 38*sfbm((c*.00085+.6,0,w0*.00042),3)+9*sfbm((c*.0028,0,w0*.0015)+2,2)
  ph = (w0+sw)/15.5+.62*sfbm((c*.0016+5,0,w0*.0011),2)
  st = fract(ph)
  rip_a = smooth(0,.70,st)^1.4*smooth(1,.70,st)^.75
  rip_n = (1-abs(sin((ph+.06*sin(ph*6.28318))*3.14159)))^1.35
  rip_f = mix(rip_n,rip_a,.35)
  rip_amp = .55+.55*smooth(-.45,.55,sfbm(g*.0020+3,3))
  // Midground wind-scour streaks, subtle slip-face grain flow, and crisp sand grain.
  scour = sfbm((c*.0038,0,w0*.00060)+9,4)
  slump = smooth(.10,.65,sfbm((c*.0045,0,w0*.00085)+3,3))
  grit_b = .14*sfbm(p*1.2,4)+.065*sfbm(p*4.8,3)
  wind_b = wind_exp*(.82*rip_amp*rip_f+1.8*scour)+is_slip*(.06*slump+.04*sfbm((c*.022,0,w0*.0025),3))+grit_b
  // Rich golden-ochre desert sand with subtle ripple-crest grain sorting.
  color = color*rgb(1.12,.94,.76)*(1+.055*scour+.045*sfbm(g*.0009,4)+.058*wind_exp*(rip_f-.45)+.018*is_slip*(slump-.5))
  rough = mix(.76,.58,is_slip*.55)
  spec = .38
  bump = bump*.25*(1-is_slip)+wind_b

// Long hills, up to `high` cm: `ground grass hills`.
mod hills high=2500
  g = (p.x,0,p.z)
  displace = displace+high*(sfbm(g*.00007,6,.42)+.3*sfbm(g*.00003+3,2))

// Alpine mountains around an open valley: forested foothills below, rocky
// tundra above them, broad tilted-block crags cut by dendritic gullies,
// concave scree aprons, and crisp wind-sculpted snow in couloirs and bowls.
mod mountains high=150000 wide=380000 open=70000
  g = (p.x,0,p.z)
  q = g/wide+(2.36,0,1.86)
  rise = smooth(open*.45,open+wide*.55,len(g)*(1+.25*sfbm(g/open,3)))
  worn = high*rise*eroded(q)
  // How far a place lies below its wide and narrow surroundings (cirques & gullies).
  hollow = high*rise*(eroded(q,5)-eroded(q))*.001
  crease = high*rise*(eroded(q,8)-eroded(q))*.001
  foot = smooth(.010,.10,worn/high)
  crag = smooth(.13,.26,worn/high)
  gully_m = smooth(.02,.40,crease)
  // Macro dipping geological thrust-planes and broad monolithic arête ribs
  // (250-500 m scale — no periodic staircase shelves or 70 m popcorn knobs).
  tilt = .34*p.x-.16*p.z+2800*sfbm(g*.000050,3)
  dip = worn+tilt
  knolls = 480*sfbm(g*.00055+3,4)+210*(ridge(g*.0014+7,3)-.48)
  slab = 1850*sfbm((p.x*.000032,dip*.00011,p.z*.000032),3)
  arete = 1600*(ridge(g*.000050+.30*sfbm(g*.000022,2),3)-.46)
  displace = displace+worn+foot*knolls*(1-.50*crag)+crag*((slab+arete)*(1-.68*gully_m)-1550*gully_m)
  tall = p.y/high+.028*sfbm(g*.00010,3)
  steep = 1-up
  // The ground of the valley tells how it is up there: where that is snow, it
  // lies all the way down, and above sand nothing grows.
  white = step(.5,color.z)
  green = 1-step(.25,color.x)*step(color.z,.6*color.x)
  woods = green*smooth(.30,.19,tall+.055*sfbm(g*.00035,3)+.055*gully_m)*smooth(.38,.26,steep)
  turf = green*smooth(.46,.30,tall+.042*sfbm(g*.00045,3))*smooth(.32,.20,steep+.07*sfbm(g*.00055,3))
  // Massive broken dipping geological rock beds cut by oblique conjugate fracture planes.
  bed_y = (p.y+tilt)*.00036
  strata = sfbm((p.x*.000045,bed_y+.35*sfbm(p*.00014,3),p.z*.000045),4)
  ob1 = (p.x*.82+p.y*.57,p.y*.82-p.x*.57,p.z)
  ob2 = (p.x*.75-p.z*.66,p.y*.90+p.z*.44,p.z*.75+p.x*.66)
  crag_r = .42*ridge(ob1*.00085+.30*sfbm(p*.00035,3),4)+.34*ridge(ob2*.0026+4,4)+.24*ridge(p*.011+9,4)
  stain = smooth(.02,.56,sfbm((p.x*.0020,p.y*.00014,p.z*.0020)+5,4))
  rock = mix(rgb(.105,.104,.106),rgb(.228,.208,.182),smooth(-.38,.52,strata))*(1+.24*sfbm(p*.0032,4))*(.54+.82*crag_r)*(1-.38*stain)*(1-.48*smooth(0,.46,crease))
  // Broad downslope-streaked dark-grey granite scree/talus aprons banking cleanly below crags.
  chute = sfbm((p.x*.0020,p.y*.00024,p.z*.0020)+3,4)
  scree = mix(rgb(.175,.166,.152),rgb(.096,.092,.088),smooth(-.3,.5,chute))*(.74+.52*sfbm(g*.006,4))*(.74+.52*ridge(g*.018+2,3))
  fan = smooth(.36,.16,steep)*smooth(.05,.15,steep)*smooth(-.35,.28,hollow+2.2*crease)
  stone = mix(scree,rock,clamp(smooth(.24,.34,steep)-.70*fan,0,1))
  // Patchy rocky alpine tundra & textured lower mountain pasture.
  outcrop = smooth(.24,.54,sfbm(g*.0018+4,4)+.35*ridge(g*.0055,3))
  tundra = mix(rgb(.040,.052,.019),rgb(.138,.108,.042),smooth(-.10,.50,sfbm(g*.0009+7,4)))*(1+.55*sfbm(g*.0038,4)+.25*sfbm(g*.016,3))
  tundra = mix(tundra,scree*.95,.48*outcrop)
  stone = mix(stone,tundra,turf)
  // Richly mottled conifer forest canopy with sunlit crowns, shaded gaps, glades & chutes.
  canopy = .52*ridge(g*.009+1,4)+.48*(1-cells(g*.017+.4*sfbm(g*.006,2)))
  glade = smooth(.34,.62,sfbm(g*.00085+11,4))
  forest_c = mix(rgb(.006,.012,.005),rgb(.054,.072,.025),smooth(.12,.82,canopy))*(.68+.68*sfbm(g*.0016,4))
  forest_c = mix(forest_c,tundra*.76,glade*.52)
  forest_c = mix(forest_c,scree*.82,smooth(.15,.44,crease)*.65)
  meadow_c = mix(color,tundra,.65)*(1+.28*sfbm(g*.006,4)+.16*sfbm(g*.024,3))
  color = mix(meadow_c,mix(stone,forest_c,woods),smooth(.006,.022,p.y/high))
  // Razor-sharp physical snowfields: only resolved macro/mid-scale drift and
  // protruding rock ribs enter `cov` so snowbanks meet dark fractured rock crisply.
  lee = -n.z*.55+n.x*.55
  drift = .070*lee+.055*sfbm(g*.00038+2,3)+.028*sfbm(p*.0011,2)
  rib_break = .042*smooth(.58,.86,ridge(ob1*.00085+.30*sfbm(p*.00035,3),2))
  ledge_b = smooth(.55,.85,ridge((p.x*.000045,bed_y*1.45+2,p.z*.000045),2))*smooth(-.08,.35,strata)
  slope_lim = .30+.16*smooth(.02,.46,crease)+.060*max(0,hollow)+.10*ledge_b
  cov = tall+white+.13*smooth(.02,.48,crease)+.065*max(0,hollow)+.050*ledge_b+drift-rib_break-.478-.78*max(0,steep-slope_lim)
  snow = smooth(-.0006,.0006,cov)
  sast = sfbm((p.x*.0026,p.y*.0007,p.z*.0026)+4,4)
  avch = ridge((p.x*.0065,p.y*.0014,p.z*.0065)+9,3)-.5
  snow_c = rgb(.90,.92,.95)*(1+.065*sast+.045*avch)
  color = mix(color,snow_c,snow)
  // Crisp multi-scale surface relief from valley meadow to fractured summit.
  rock_b = 920*(crag_r-.5)+280*strata+240*sfbm(p*.0075,4)+130*(ridge(p*.022,3)-.5)
  scree_b = 340*(ridge(g*.022+2,3)-.5)+185*chute
  tundra_b = 130*sfbm(g*.0045,4)+95*outcrop*(ridge(g*.016,3)-.5)+35*sfbm(g*.028,3)
  forest_b = 360*(canopy-.45)+125*sfbm(g*.0028,4)
  snow_b = 185*sast+115*avch+45*sfbm(g*.014,3)
  bare_b = mix(mix(scree_b,rock_b,smooth(.20,.33,steep)),tundra_b,turf)
  hill_b = mix(bare_b,forest_b,woods)
  bump = mix(bump+45*sfbm(g*.007,4)+18*sfbm(g*.03,3),mix(hill_b,snow_b,snow),smooth(.006,.028,p.y/high))
  rough = mix(.95,.82,snow)
  spec = mix(.10,.15,snow)

// A hollow for a lake, with its shore at the origin and the water, 25 cm lower,
// ahead. The turf ends in a step, with mud and grit below it.
mod basin wide=60000 deep=500
  g = (p.x,0,p.z)
  shore = len(p.x,p.z+wide*.5)-wide*.5*(1+.5*sfbm(g*(2.2/wide),4)-.5*sfbm((0,0,0),4))+420*sfbm(g*.0021,4)
  bank = max(-deep,shore*.055-6+13*smooth(-40,25,shore+130*sfbm(g*.011,3)))
  washed = smooth(-600,-300,shore)*(2.2*sfbm(g*.05,4)+.7*sfbm(g*.4,3))
  displace = if(shore<0,bank,min(bank,60)+displace*smooth(0,6000,shore))+washed
  beach = smooth(-2,-9,p.y+7*sfbm(g*.013,4)+3*sfbm(g*.12,3))
  grit = .55*cellid(g*.42)+.45*cellid(g*.9+3)
  mud = smooth(-.12,.12,sfbm(g*.008+4,4))
  color = mix(color,mix(rgb(.20,.18,.15)*(.35+1.1*grit),rgb(.105,.085,.060)*(1+.4*sfbm(g*.2,4)),mud),beach)
  bump = mix(bump,mix(1.1*grit,.5*sfbm(g*.15,5),mud),beach)

// Sand that slopes into the sea ahead of the origin, 60 cm below it.
mod beach slope=.06
  g = (p.x,0,p.z)
  shore = p.z+1000+1500*(sfbm((p.x*.00012+.7,0,p.z*.00004),3)-sfbm((.7,0,0),3))
  run = p.y-14*sfbm(g*.0025,3)
  displace = max(-600,min(shore*slope,130)+displace*smooth(900,1300,shore)+6*sfbm(g*.0025,3)+2.5*sfbm(g*.016,3))
  // Dark wrack/tide line left by the waves; shore wetness comes from the sea.
  wrack = smooth(3.2,0,abs(run-2))*smooth(.05,.35,sfbm(g*.05,4))
  color = color*(1-.45*wrack)

// A coast that breaks off ahead of the origin, in rolling downs, irregular bays
// and headlands, crisp bedded chalk/limestone cliffs, a wave-cut boulder platform,
// and a dark tidal band.
mod cliffs high=6000
  g = (p.x,0,p.z)
  // Rolling coastal downs rising into headlands and dipping into dry coombes.
  down0 = high*(.22*(sfbm((.4,0,.7),4)+.42)+.10*sfbm((1.2,0,.3),3))
  downs = high*(.22*(sfbm(g*.000045+(.4,0,.7),4)+.42)+.10*sfbm(g*.00014+(1.2,0,.3),3))-down0
  // Strictly monotonic coastline (d(cut)/dz > 0.85 everywhere: zero detached spikes
  // or vertical crease slits) shaped by broad irregular headlands and coves.
  bay = 11500*(sfbm((p.x*.000048+.3,0,p.z*.000008),4)-sfbm((.3,0,0),4))
  buttress = 2300*sfbm((p.x*.00016+1.4,0,0),4)+820*sfbm((p.x*.00048+3.7,0,0),4)+240*sfbm((p.x*.0014+6.1,0,0),3)
  cut = p.z+2600+bay+buttress
  span = 880+920*smooth(-.30,.45,sfbm((p.x*.00020+2.1,0,0),3))
  u = clamp(cut/span,0,1)
  raw_h = -high*1.04+(high*1.04+downs)*smooth(0,1,u^.78)
  // Aperiodic dipping sedimentary benches and recessed softer beds along the wall.
  dip = raw_h+.062*p.x-.032*p.z+620*sfbm(g*.00008+4,3)
  bed_h = sfbm((p.x*.00012,dip*.0009,p.z*.00012),4)+.45*(ridge((p.x*.00018,dip*.0024+3,p.z*.00018),3)-.5)
  ledge = 480*bed_h*smooth(.05,.20,u)*smooth(.96,.78,u)
  // Gently sloping emergent & shallow-submerged wave-cut chalk platform at sea level
  // so waves break dynamically over rocky benches and fallen rubble.
  plat_w = 1800+1600*smooth(-.3,.5,sfbm((p.x*.00028+4.1,0,0),3))
  plat_u = clamp((cut+plat_w)/(plat_w+260),0,1)
  plat_h = -high*1.032+215*(plat_u^1.15)+55*sfbm(g*.0045,4)+25*(ridge(g*.011+2,3)-.45)
  // Concave angle-of-repose scree/talus fans banking into recessed coves.
  cove = smooth(-.15,.55,-buttress/1500+.55*sfbm((p.x*.00032+5.2,0,0),3))
  talus_w = 650+1850*cove
  talus_h = high*(.06+.20*cove)
  t_s = clamp((cut+talus_w)/(talus_w+360),0,1)
  talus = -high*1.03+talus_h*(t_s^1.25)*(1+.22*sfbm(g*.0038,4)+.12*(ridge(g*.010,3)-.45))
  wall_h = raw_h+ledge
  foreshore = max(talus,plat_h)
  cliff_h = max(wall_h,foreshore)
  displace = if(cut>span,displace+downs,max(cliff_h,-high*1.05))
  // Crisp ragged break from clifftop coastal turf to fractured rock.
  rim = smooth(span+55,span-55,cut+190*sfbm(g*.0025,4)+55*sfbm(g*.014,3))
  is_talus = smooth(130,-35,wall_h-foreshore)*smooth(.68,.10,u)
  bare = max(smooth(.27,.33,1-up+.07*sfbm(g*.0035,4)+.035*sfbm(g*.018,3)),rim)
  // Patchy windswept coastal downs: tawny dry fescue, dark heath, and exposed chalk tracks.
  heath = smooth(.08,.55,sfbm(g*.00045+2,4)+.32*sfbm(g*.0028,3))
  dry_t = smooth(.02,.48,sfbm(g*.00095+7,4)+.25*sfbm(g*.0045,3))
  chalk_scar = smooth(.44,.66,sfbm(g*.0018+11,4)+.35*sfbm(g*.009,3))*smooth(span+900,span+60,cut)
  turf_c = mix(color,rgb(.21,.175,.078),dry_t*.52)
  turf_c = mix(turf_c,rgb(.046,.066,.022),heath*.52)*(1+.28*sfbm(g*.012,4)+.14*sfbm(g*.055,3))
  turf_c = mix(turf_c,rgb(.46,.44,.38),chalk_scar*.65)
  // Dipping sedimentary strata, sparse aperiodic nodular flint horizons,
  // and sharp multi-scale angular chalk/limestone fracture facets (zero grid lines).
  deep = p.y+.062*p.x-.032*p.z+620*sfbm(g*.00008+4,3)+90*sfbm(p*.0010,3)
  bed_w = deep*.0020+.30*sfbm((p.x*.00018,deep*.0007,p.z*.00018),3)
  bed_n = sfbm((p.x*.00012,bed_w,p.z*.00012),5)
  // Sparse, irregular, discontinuous dark-grey flint nodule seams (aperiodic!).
  fband = smooth(.22,.60,sfbm((p.x*.00006,bed_w*.42+3,p.z*.00006),3))
  flint = fband*smooth(.72,.90,ridge((p.x*.00018,bed_w*1.35+4,p.z*.00018),3))*smooth(.05,.48,sfbm(p*.014+2,3)+.35*sfbm(p*.038,2))
  // Sharp angular rock fracture columns, recessed clefts, and fine chalk spalls.
  crag = .44*ridge((p.x*.0020,deep*.0065,p.z*.0020)+.34*sfbm(p*.0012,3),4)+.34*ridge((p.x*.0075,deep*.013,p.z*.0075)+4,4)+.22*ridge(p*.028+9,4)
  fiss = smooth(.82,.97,ridge((p.x*.0042+.40*sfbm(p*.0016,3),deep*.0011,p.z*.0042)+7,4))*smooth(-.10,.55,sfbm(p*.0025+3,3))
  // Mineral colour variation: warm iron-ochre beds, weathered grey-buff, fresh pale chalk scars.
  ochre = smooth(.08,.56,sfbm((p.x*.00025,deep*.0012,p.z*.00025)+9,4))
  scar = smooth(.30,.70,sfbm((p.x*.0004,p.y*.0006,p.z*.0004)+13,4))
  streak = smooth(.10,.56,sfbm((p.x*.0022,p.y*.00016,p.z*.0022)+5,4)+.25*sfbm((p.x*.008,p.y*.0006,p.z*.008),3))
  stain = streak*smooth(.18,.48,1-up)*(.35+.65*smooth(-high*.70,downs-180,p.y))*(1-.65*scar)
  base_r = mix(mix(rgb(.37,.345,.30),rgb(.42,.355,.26),ochre*.50),rgb(.54,.52,.48),scar*.62)
  rock = base_r*(1+.24*bed_n+.22*sfbm(p*.005,4)+.18*sfbm(p*.032,4))*(.70+.54*crag)*(1-.20*fiss)*(1-.46*flint)*(1-.34*stain)
  // High dry coastal golden-olive lichen patches on weathered upper ledges.
  clich = smooth(.35,.70,sfbm(p*.0025+17,4))*smooth(-high*.35,-high*.05,p.y)*smooth(.2,.6,up+.25)*(1-scar)
  rock = mix(rock,rgb(.34,.33,.19),clich*.35)
  // Coarse jagged angular chalk rubble and shingle on cove talus & foreshore platform.
  scree = rgb(.35,.325,.285)*(.70+.58*sfbm(p*.018,4))*(.72+.56*ridge(p*.030+3,4))*(.78+.44*cellid(p*.036))
  color = mix(turf_c,mix(rock,scree,is_talus*.85),bare)
  // Narrow crisp dark crumbled topsoil and overhanging root lip right along the rim (never airbrushed).
  clod = .65+.70*cellid(p*.065+.3*sfbm(p*.03,2))
  top_lip = bare*smooth(-52,-8,p.y-downs+34*sfbm(g*.012,4))*smooth(.18,.45,1-up)
  edge_lip = smooth(.12,.42,bare)*smooth(.82,.45,bare)*smooth(-120,20,p.y-downs)
  lip = clamp((top_lip+edge_lip*.65)*smooth(.35,.85,clod),0,1)
  color = mix(color,rgb(.095,.070,.038)*(1+.45*sfbm(p*.04,3)),lip)
  // Dark wet marine algae/wave-splash zone rising ~6.5 m above sea level with irregular wave splash.
  tide = smooth(-high+680,-high+80,p.y+260*sfbm(g*.0028,4)+90*sfbm(g*.012,3))
  algae = smooth(.15,.65,sfbm(p*.012+4,3))*tide
  color = mix(color*(1-.64*tide),rgb(.045,.058,.028),algae*.42)
  rough = mix(rough,mix(.93,.48,tide),bare)
  spec = mix(spec,mix(.18,.36,tide),bare)
  turf_b = 18*sfbm(g*.008,4)+9*(ridge(g*.032+2,3)-.5)+3*sfbm(g*.14,3)
  cliff_b = 195*(crag-.5)+95*bed_n-60*flint-55*fiss+46*(ridge(p*.026+4,4)-.5)+20*sfbm(p*.085,3)
  talus_b = 75*(ridge(p*.028+3,4)-.5)+35*sfbm(p*.085,3)
  bump = mix(bump+turf_b,mix(cliff_b,talus_b,is_talus*.75),bare)

// A brook that comes from the left far ahead and passes on the right, its water
// 20 cm below the origin.
mod gully wide=260 deep=16
  a = p.x*.5+p.z*.86
  off = p.x*.86-p.z*.5-250+260*sfbm((a*.0011,0,3),3)
  bank = abs(off)-wide*(.5+.35*sfbm((a*.004,9*step(0,off),0),3))
  displace = if(bank<0,-deep*smooth(0,70,-bank)*(1+.5*sfbm((p.x,0,p.z)*.02,3)),min(bank*.4,34)+displace*smooth(0,2500,bank))
  g = (p.x,0,p.z)
  beach = smooth(-2,-16,p.y+16*sfbm(g*.02,4))
  color = mix(color,rgb(.17,.15,.125)*(.75+.7*sfbm(g*.3,4)),beach)

// Running water: waves that stand still where the bed makes them, others that
// are carried along, and quiet pools between.
mod flowing speed=55
  a = p.x*.5+p.z*.86
  c = p.x*.86-p.z*.5
  rush = .2+1.2*smooth(-.25,.35,sfbm((a*.006,c*.012,0),3))
  bump = bump+rush*(1.5*sfbm((a*.055,c*.026,t*.35),3)+.9*sfbm(((a-speed*t)*.08,c*.07,t*.6),3))

// Rock across the brook, 3 m high in three steps, at which its water falls. To
// the sides it runs out into slopes.
mod ledge
  a = p.x*.5+p.z*.86
  c = p.x*.86-p.z*.5-250
  side = abs(c)
  // Where the water runs it has worn the steps straight, the lowest away.
  free = .12+.88*smooth(50,150,side)
  edge = (a+650+90*(sfbm((c*.006,0,5),3)-sfbm((0,0,5),3))*free)/(1+7*smooth(80,700,side))
  worn = 16*free*sfbm((c*.03,a*.012,2),4)
  step1 = smooth(14,-10,edge-150+worn+40*free*sfbm((c*.012,0,11),2))
  step2 = smooth(12,-12,edge-85-worn+30*free*sfbm((c*.015,0,23),2))
  step3 = smooth(14,-14,edge+worn)
  low = .1*smooth(75,125,side)
  middle = .52+.16*(sfbm((c*.004,0,31),2)-sfbm((0,0,31),2))
  rise = low*step1+(middle-low)*step2+(1-middle)*step3
  groove = 20*smooth(100,55,side+12*sfbm((a*.01,0,4),2))*smooth(.3,.5,rise)
  pool = 45*exp(-(c*c+(a+500)^2)/30000)*(1-smooth(0,.05,rise))
  displace = displace*(1-.5*rise)+330*rise*(1+.25*sfbm((c*.004,0,8),2)*smooth(100,300,side))-groove-pool
  bare = smooth(.16,.42,1-up+.25*sfbm(p*.02,3))
  damp = smooth(260,60,side+80*sfbm(p*.01,3))
  crevice = smooth(.07,0,crack((c*.011,p.y*.022,a*.011)+.35*sfbm(p*.015,3)))
  stone = rgb(.10,.092,.08)*(1+.9*sfbm(p*.02,5)+.35*sfbm(p*.2,4))*(1-.45*crevice)*(1-.55*damp)
  color = mix(color,stone,bare)
  green = bare*smooth(.35,.75,sfbm(p*.03+3,4)+.8*up+.25*damp-.2)
  color = mix(color,rgb(.05,.075,.016)*(1+.6*sfbm(p*.3,4)),green)
  rough = mix(rough,mix(.8,.25,damp),bare*(1-green))
  bump = mix(bump,7*sfbm(p*.03,6),bare)
  // Water rushes over the flat parts.
  runs = smooth(75,50,side+22*sfbm((c*.02,a*.02,1),3))*smooth(.02,.12,rise)*smooth(.35,.7,up)
  froth = smooth(-.35,.45,sfbm((c*.07,(a-190*t)*.018,t*1.5),4)+.3*sfbm((c*.3,(a-190*t)*.08,t*4),3))
  color = mix(color,rgb(.50,.52,.52)*froth+rgb(.02,.022,.018)*(1-froth),runs)
  rough = mix(rough,.2+.6*froth,runs)
  bump = mix(bump,2*sfbm((c*.07,(a-190*t)*.03,t*2),4),runs)

// Foam and waves where the water comes down, and what the brook carries off.
mod churned
  a = p.x*.5+p.z*.86
  c = p.x*.86-p.z*.5-250
  far = len((c*.8,(a+505)*1.1,0))
  q = (c*.018,(a-45*t)*.013,t*.12)
  lace = .6*ridge(q,5)+.4*ridge(q*3.7+(7,0,3),4)
  boil = exp(-far/150)
  white = max(smooth(.8,1.1,lace+.85*boil-.16),smooth(.72,.95,boil+.35*sfbm((c*.06,a*.06,t*1.5),3)))
  color = mix(color,rgb(.50,.52,.52)*(.8+.4*sfbm((c*.1,a*.1,t),3)),white)
  rough = mix(rough,.9,white)
  bump = bump+2.2*exp(-far/170)*sin(far*.16-t*7+3*sfbm((c*.02,a*.02,t*.5),2))+5*exp(-far/110)*sfbm((c*.05,a*.05,t*1.4),3)

// Water in free fall. Every bit of it keeps its place in the pattern from the
// moment it leaves the ledge, so strands grow longer the faster they fall.
// `uv.y` is the share of its time in the air, in per cent.
mat torrent color=rgb(.68,.715,.73) high=300 span=100 who=0
  age = uv.y*.01
  left = t-age*(2*high/980)^.5
  strands = sfbm((uv.x*.05,left*2.2,who),4)+.7*sfbm((uv.x*.035,0,who+20),2)
  drops = sfbm((uv.x*.45,left*11,who+7),6,.6)
  rim = min(uv.x,span-uv.x)/span
  thick = .45+1.1*strands+.9*drops-.9*smooth(.22,0,rim)-.6*smooth(.1,0,age)
  opacity = smooth(-.2,1,thick)
  color = color*(.55+.65*smooth(-.1,1.1,thick))
  rough = .5
  through = .45
  thin = 1
  bump = .8*drops

// It leaves the ledge at the height `high` over its foot and lands `out` in
// front of it.
def fallingwater w=100 high=300 out=70 who=0..99
  sheet w,100 torrent high high span w who who warp (p.x*(1.12+.0025*p.z)+9*sfbm((p.x*.03,p.z*.02,who),3),high*(1-max(0,.425+.0115*p.z)^2)+3,out*(.5+.01*p.z)-12+12*sfbm((p.x*.035,p.z*.012,who+3),3))

// What comes down over `ledge`.
def _cascade
  for i 3
    fallingwater 85-14*i 176 46+12*i at 250-6*i,104,-650
  fallingwater 56 146 50 at 202,-28,-563
  fallingwater 74 146 57 at 272,-28,-563
  fallingwater 36 146 70 at 260,-28,-560
  fallingwater 20 146 46 at 320,-28,-564
  fallingwater 15 146 44 at 166,-28,-564

// ---- Plants. One material colours all blades of a tuft: each carries a random
// number in the whole part of uv.x, and uv.y runs from foot to tip.

// Leaves pass on as much light as they reflect: `color` is both together.
mat blade color=rgb(.135,.200,.052) young=rgb(.30,.36,.060) dry=.12
  who = hash(floor(uv.x)+id*91)
  old = smooth(1-dry-.05,1-dry+.05,who+.25*sfbm(wp*.004,3))
  tone = 1+.5*(hash(floor(uv.x)*1.7+3)-.5)+.3*sfbm(wp*.01,4)
  tip = mix(color,young,smooth(.2,1,uv.y)*.5+.25*sfbm(wp*.006+5,3))
  // Veins run from foot to tip on both sides of a rib.
  veins = sfbm((fract(uv.x)*11,uv.y*1.5,floor(uv.x)),2)
  rib = smooth(.10,.03,abs(fract(uv.x)-.5))
  color = mix(tip,rgb(.62,.47,.28),old)*tone*(1+.45*veins+.3*rib)
  through = mix(.52,.35,old)-.2*rib
  bump = .004*veins
  rough = .42+.2*old
  spec = .4
  thin = 1

// Grass after rain or in the dew of the morning, full of sap: `tuft lush`,
// `ground grass lush`.
mat lush : blade color=rgb(.064,.150,.034) young=rgb(.145,.265,.055) dry=.04

// Grass that a clear night has covered with dew: `tuft dewy`, `ground grass
// dewy`. Its fur of drops makes it grey, and bright against the light.
mat dewy fur=.4 : lush
  color = mix(color,rgb(.56,.57,.50),fur)
  through = .72

// A tuft of grass, `h` cm high. `sow tuft every 6` makes a lawn. With `beads`
// drops of dew stand along its blades.
def tuft crowd=1 coarse=1 h=16 beads=off : blade
  s = if(coarse>1,3,5)
  a = 0..99999
  b = 0..99999
  blades 16 h width .52*crowd radius 4.2*crowd lean 13 curl 46 seg s seed a
  blades 6 h*.55 width .42*crowd radius 4.8*crowd lean 30 curl 80 seg s seed b
  if beads*(coarse<=1)
    dew 16 h width .52*crowd radius 4.2*crowd lean 13 curl 46 seg s seed a size .016 every .16 fine 0 drops .5 water

// The stalks of tall dry grass.
mat haystalk : blade color=rgb(.26,.27,.10) dry=.4
  through = .3
  rough = .5

// What tall dry grass bears at its top.
mat hayear : blade color=rgb(.36,.31,.17) dry=.5
  through = .5

// Spikelets on hairs that spring in whorls from the stalk.
def _panicle long=13 coarse=1 : hayear
  for i floor(9/coarse)
    for j 4
      t = (i*coarse+rnd())/9
      reach = long*(.10+.30*(1-t))*(.45..1.1)
      group at 0,long*t,0 turn j*90+i*50+(-30..30) tilt 22..58
        blades 1 reach width .035*coarse radius 0 lean 0 curl 30 seg 3 seed 0..99999
        blades 4 .62 width .19*coarse radius .16 lean 26 curl 12 seg 2 seed 0..99999 at 0,reach*.86,0
        blades 3 .55 width .17*coarse radius .12 lean 30 curl 12 seg 2 seed 0..99999 at 0,reach*.55,0

// Grass that nobody mows, in flower: a stalk with its leaves and a loose
// panicle, a dense nodding brush or a slim spike.
def tallgrass h=36..78 crowd=1 coarse=1 kinds=16 : haystalk
  kind = rnd()
  bend = (2..11)*h/60
  tube 0,-.3,0,.10*crowd bend*.10,h*.4,0,.08*crowd bend*.4,h*.75,0,.06*crowd bend,h,0,.04*crowd seg max(3,5/coarse)
  blades 4 h*(.45..0.8) width (.45..0.8)*crowd radius 1.2*crowd lean 16 curl 74 seg max(2,7/coarse) seed 0..99999 blade
  blades 2 h*.36 width .55*crowd radius .1 lean 32 curl 60 seg max(2,6/coarse) at bend*.12,h*.42,0 seed 0..99999 blade
  group at bend,h-.6,0 tilt 0,0,-(4..26)
    if kind<.5
      _panicle h*(.14..0.24) coarse coarse
    else if kind<.76
      for i floor(16/coarse)
        blades 9 .62 width .15*coarse radius .12 lean 26 curl 12 seg 2 at i*i*coarse*.012,i*coarse*.42,0 seed 0..99999 hayear
    else
      for i floor(15/coarse)
        blades 5 1.1 width .22*coarse radius .05 lean 15 curl 6 seg 2 at i*i*coarse*.010,i*coarse*.62,0 seed 0..99999 hayear

// What else fills a field: leafy stems, some with heads of tiny flowers.
def _herb h=22..46 crowd=1 coarse=1 kinds=12 : greenstem
  bend = -4..4
  tube 0,-.3,0,.16*crowd bend*.3,h*.5,bend*.2,.13*crowd bend,h,-bend*.3,.07*crowd seg max(3,6/coarse)
  lobed = rnd()<.5
  for i 9
    t = .06+.10*i
    leaf h*(.29-.021*i)*(.7..1.25) h*(.100-.007*i)*(.7..1.2) widest .42 lobes if(lobed,4,0) depth .6 teeth if(lobed,0,9) fold .3 droop 20..85 wave .15 seg max(3,18/coarse) seed 0..99999 at bend*.6*t,h*t,bend*.4*t*(1-t) turn i*137+(-25..25) tilt -(5..58) stalkleaf color rgb(.095,.150,.040)*(.6..1.3)
  kind = rnd()
  if rnd()<.45
    for i 5
      group at bend,h,-bend*.3 turn i*72+(-20..20) tilt 12..40
        blades 1 h*.15 width .07*coarse radius 0 lean 4 curl 0 seg 1 greenstem
        blades 22/coarse .55 width .30*coarse^.5 radius .5 lean 62 curl 20 seg 2 seed 0..99999 petal color if(kind<.5,rgb(.72,.54,.03),rgb(.74,.74,.68)) foot rgb(.45,.50,.12) at 0,h*.145,0

// The stalks of reeds.
mat cane : blade color=rgb(.19,.20,.085) dry=.35
  through = .15
  rough = .45

// What reeds bear at their top.
mat plume : hayear color=rgb(.15,.115,.095)

// Reeds stand in shallow water, some taller than a man, with leaves all along
// and a brown plume. Few lean far out. Among them are dry canes of last year.
def reed h=70..230 crowd=1 coarse=1 kinds=16 : cane
  old = rnd()<.3
  bend = h*(.03+.42*rnd()^3)
  tube 0,-h*.05,0,.36*crowd bend*.12,h*.4,0,.32*crowd bend*.45,h*.75,0,.24*crowd bend,h,0,.12*crowd seg max(3,7/coarse) cane dry if(old,1,.35)
  for i if(old,2,8)
    t = .12+i*.105
    blades 1 h*(.17..0.30) width (1.5..2.8)*crowd radius .1 lean 18 curl 78 seg max(3,8/coarse) seed 0..99999 at bend*t*t,h*t,0 turn -70..70 blade dry if(old,1,.1)
  if rnd()<.75
    for i floor(12/coarse)
      blades 10 h*.095*(1-i*coarse*.06) width .3*coarse radius .1 lean 20 curl 80 seg 3 at bend+i*coarse*.35,h-3+i*coarse*1.5,0 seed 0..99999 plume

// Water on leaves in the morning: many tiny drops, few large ones.
def dewdrop r=.025+.11*pow(rnd(),2.5) kinds=6 : water
  ball r seg 16

// ---- Trees. `growth` marks bark with uv.x around and uv.y along the wood, cm;
// leaves are marked like blades.

// White bark with black scars, more of them near the ground.
mat birchbark color=rgb(.52,.47,.40)
  low = smooth(160,0,uv.y+60*sfbm(uv.x*.05,2))
  slit = smooth(.18,.42,sfbm((uv.x*.10,uv.y*1.1,id),4))
  scar = smooth(.22,.34,sfbm((uv.x*.055,uv.y*.028,id+3),4)-.12+.3*low)
  dark = clamp(max(.75*slit,scar),0,1)
  color = mix(color*(1+.25*sfbm((uv.x*.1,uv.y*.2,id),4)),rgb(.030,.026,.022),dark)
  rough = .55+.4*dark
  bump = .12*scar+.03*slit

// How much lichen a trunk bears: many have none, and the others have it on the
// side the weather comes from. `n` turns with the tree, so that is any side.
mat weathered
  bears = smooth(.35,.95,hash(id*71+3))
  side = angle(n)-6.283*hash(id*29+1)
  lichen = bears*smooth(-.25,.65,cos(side)+.45*sfbm((uv.x*.03,uv.y*.012,id+9),3))

// Ridges a finger wide and a hand long between deep furrows, split across
// here and there, with crusts of lichen and moss towards the foot, and all along
// the back of what lies `overgrown`.
mat oakbark color=rgb(.165,.135,.105) overgrown=0 : weathered
  w = (uv.x+2.2*sfbm((uv.x*.09,uv.y*.03,id),3),uv.y,0)
  q = (w.x*.31,w.y*.047,id)+.26*sfbm((uv.x*.42,uv.y*.15,id+3),4)
  ridged = smooth(.02,.27,crack(q))
  split = smooth(.0,.17,crack((w.x*.40+9,w.y*.17+4*cellid(q),id)+.22*sfbm(uv*.5,3)))
  high = ridged*(.66+.34*split)
  grain = sfbm((uv.x*2.6,uv.y*.5,id),5)
  color = color*(.75+.6*cellid(q)+.5*grain)*(.7+.5*high)
  color = mix(rgb(.018,.014,.010),color,smooth(.10,.75,high+.16*grain))
  disc = cells((uv.x*.17,uv.y*.15,id+7)+.16*sfbm(uv*.6,4))
  crust = smooth(.30,.26,disc+.45*sfbm(uv*.03+7,3)+.30*(1-lichen))*smooth(.35,.6,high)*step(.02,lichen)
  color = mix(color,rgb(.23,.25,.19)*(1+.5*sfbm(uv*2.2,3)),.7*crust)
  damp = .8*smooth(120,0,uv.y-60+70*sfbm(uv*.03,3))+.45*smooth(.1,.7,sfbm(wp*.012,3)+.4*cos(side+2))+1.3*overgrown*smooth(-.3,.6,up+.5*sfbm(uv*.06,4))
  green = smooth(.5,.8,damp+.5*sfbm(uv*.25,4)-.1)
  color = mix(color,mix(rgb(.040,.054,.012),rgb(.125,.150,.034),smooth(-.2,.5,sfbm(uv*1.7,3))),green)
  rough = .95
  spec = .25
  bump = 1.5*high+.16*grain+.08*crust+green*(.5+.45*sfbm(uv*.9,4))

// Beech, hornbeam, maple: grey and smooth with fine level wrinkles, the scars of
// lost branches, pale crusts, and green where the rain runs down.
mat beechbark color=rgb(.160,.147,.120) : weathered
  q = (uv.x*.035,uv.y*.02,id)
  blotch = sfbm(q,5)
  // Rain runs down in streaks; level wrinkles gather around scars.
  streak = sfbm((uv.x*.13,uv.y*.006,id+8),4)
  wrinkle = sfbm((uv.x*.10,uv.y*.55+1.5*blotch,id+2),5)*smooth(-.35,.45,sfbm(q*1.7+4,3))
  grain = sfbm((uv.x*1.3,uv.y*.9,id+6),6)
  fissure = smooth(.05,.0,crack((uv.x*.21,uv.y*.028,id+1)+.22*sfbm(uv*.35,4)))*smooth(-.05,.25,sfbm(q*2.3+2,3))
  pore = smooth(.24,.10,cells((uv.x*.45,uv.y*1.5,id+4)))
  scar = smooth(.16,.05,cells((uv.x*.018+.2*blotch,uv.y*.013,id+5)))
  color = color*(1+.55*blotch+.22*wrinkle+.35*grain+.55*streak)*(1-.6*scar)*(1-.65*fissure)*(1-.30*pore)
  // Crusts of lichen, each with an edge of its own.
  // Some are as large as a hand, most as a coin.
  large = step(.72,cellid((uv.x*.03,uv.y*.02,id+13)))
  at = mix((uv.x*.21,uv.y*.19,id+7),(uv.x*.09,uv.y*.08,id+7),large)
  disc = cells(at+.17*sfbm(uv*.55,5))
  crust = smooth(.36,.32,disc+.55*sfbm(q*1.3+7,3)+.06*grain+.34*(1-lichen))*step(.02,lichen)
  color = mix(color,mix(rgb(.19,.205,.155),rgb(.29,.29,.235),cellid(at))*(1+.55*grain)*(.8+.6*smooth(.20,.34,disc)),.7*crust)
  damp = .9*smooth(150,0,uv.y-40+90*sfbm(uv*.02,3))+.55*smooth(-.1,.7,sfbm(wp*.008,3)+.55*cos(side+2))
  green = smooth(.42,.85,damp+.55*sfbm(uv*.12,6)-.05)
  color = mix(color,mix(rgb(.030,.042,.012),rgb(.110,.130,.036),smooth(-.2,.5,sfbm(uv*1.7,4))),green)
  rough = .9
  spec = .2
  bump = .07*wrinkle+.10*grain+.4*blotch-.6*scar-.35*fissure-.08*pore+.06*crust+green*(.35+.45*sfbm(uv*.9,5))

// Red-brown plates between dark furrows, orange further up.
mat pinebark color=rgb(.23,.125,.075)
  q = (uv.x*.16,uv.y*.075,id)
  plate = smooth(.03,.22,crack(q+.25*sfbm(q*2,3)))
  high = smooth(500,1100,uv.y)
  color = mix(color,rgb(.40,.185,.080),high)*(.8+.5*cellid(q)+.4*sfbm(uv*.3,4))
  color = mix(rgb(.030,.018,.012),color,mix(plate,.75+.25*plate,high))
  rough = .9
  bump = mix(1.2,.25,high)*plate

// The leaves of trees and bushes. `dry` is the share that has turned to `dead`:
// `tree dry .5` in autumn.
mat leafage color=rgb(.130,.196,.045) young=.4 dry=0 dead=rgb(.55,.36,.13)
  who = hash(floor(uv.x)+id*91)
  tone = 1+.5*(who-.5)+.35*sfbm(wp*.004,3)
  fresh = young*smooth(.3,1,hash(floor(uv.x)*1.7+3)+.5*sfbm(wp*.006+5,3))
  color = mix(color,rgb(.330,.390,.060),fresh)*tone
  color = mix(color,dead,smooth(1-dry-.03,1-dry+.03,who)*(dry>0))
  // Veins branch off the midrib.
  side = abs(fract(uv.x)-.5)
  vein = max(smooth(.05,.01,side),.6*smooth(.16,.03,abs(fract(uv.y*8-side*5)-.5)))
  color = color*(1+.3*vein)
  bump = .01*vein
  through = .54-.22*vein
  rough = .38
  spec = .5
  thin = 1

// Young leaves of what grows in the shade.
mat greenery : leafage young=.7

// The needles of pines and firs.
mat needle color=rgb(.052,.080,.034)
  who = hash(floor(uv.x)+id*91)
  color = mix(color,rgb(.18,.22,.07),.45*who*who)*(1+.4*sfbm(wp*.005,3))
  through = .3
  rough = .45
  spec = .5
  thin = 1

// A broad tree, or `tree birch`, `tree pine 18m`: a different one each time.
// Without a number it is as high as its kind grows, 9 to 22 m. `tree bare` has
// lost its leaves, `tree pine bare` its needles. `coarse .5` for one that stands
// close to the lens: its leaves have a round outline and a curve.
def tree h=0 birch=off pine=off fir=off palm=off bare=off coarse=1 crowd=1 kinds=12
  s = floor(0..99999)
  leafy = if(bare,0,1)
  if birch
    high = if(h>0,h,1500)*rnd(.88,1.1)
    growth high high*.0105 bare .28 spread .42*crowd widest .35 limbs 36 twigs 12 sprigs 7 each 17*leafy angle 48 lift .25 hang .85 gnarl .42 leaf 7.5*min(1,sqrt(high/1300)) slim .8 coarse coarse seed s birchbark leaves leafage
  else if pine
    high = if(h>0,h,2000)*rnd(.88,1.1)
    growth high high*.0115 bare .5 spread .38*crowd widest .55 limbs 32 twigs 12 sprigs 8 each 6*leafy angle 82 lift .5 gnarl .6 leaf 11 slim .1 coarse coarse seed s tufts pinebark leaves needle
  else if fir
    high = if(h>0,h,2200)*rnd(.85,1.1)
    // A young one is a wide cone with short needles, as at Christmas.
    young = max(0,1-high/1200)
    growth high high*.0092 bare .05 spread (.36+.36*young)*crowd widest .04 limbs 150-70*young twigs 16-2*young sprigs 15-6*young each 8*leafy angle 98 lift .32 hang .3-.12*young gnarl .15 leaf 8.5*min(1,sqrt(high/1100)) slim .17+.04*young coarse coarse seed s combs oakbark leaves needle
  else if palm
    high = if(h>0,h,900)*rnd(.85,1.1)
    a = 0..2
    tube 0,-2,0,21 high*.02,high*.05,0,15 high*.05*a,high*.4,0,12.5 high*.13*a,high*.75,0,11.5 high*.22*a,high,0,12 palmbark
    fronds 27/crowd length 400 width 170*crowd pairs 62/coarse slim .075*coarse lean 72 vary 58 curl 62 droop 46 bare .2 widest .4 seed s at high*.22*a,high,0 leafage
  else
    high = if(h>0,h,1500)*rnd(.88,1.1)
    growth high high*.022 bare rnd(.17,.38) spread .95*crowd widest .5 forks 4 limbs 36 twigs 15 sprigs 8 each 17*leafy angle 60 lift .4 hang .1 gnarl .7 leaf 13*min(1,sqrt(high/1300)) slim .6 coarse coarse seed s oakbark leaves leafage

// The trunk of a pine that grew close to others, `d` cm thick: long and bare but
// for the stubs of dead branches, its small crown far up. `sow trunk every 480`
// makes a wood of them.
def trunk d=24..34 h=2300 coarse=1 kinds=8 : pinebark
  growth h d*.5 bare .62 spread .3 widest .6 stubs 44 whole .16 stout 1.2 limbs 22 twigs 11 sprigs 8 each 6 angle 80 lift .4 gnarl .55 leaf 10 slim .1 coarse coarse seed floor(0..99999) tufts leaves needle

// A tree that grew among others: a long bare trunk with the stubs of branches
// that died in the shade, a small crown up in the light, and leaves heaped
// against its foot. `age` runs from a sapling, 0, to an old one, 1; oak, beech
// and here and there a birch, and one in ten forks.
def _woodtree age=0..1 coarse=1 kinds=12
  s = floor(0..99999)
  high = (330+1950*age^.8)*(.85..1.12)
  thick = high*(.0065+.0060*age)*(.8..1.25)
  many = .35+.65*age
  kind = rnd()
  if kind<.12&age>.2
    growth high*.95 thick*.8 bare .35..0.55 spread .36 widest .35 forks if(rnd()<.2,2,1) stubs 5 roots 4 limbs 30*many twigs 12*many sprigs 7*many each 17 angle 48 lift .25 hang .85 gnarl .42 leaf 6.5 slim .8 coarse coarse seed s birchbark leaves leafage at 0,-thick*.5,0
  else if kind<.62
    growth high thick bare .38..0.6 spread .46 widest .5 forks if(rnd()<.1,2,1) stubs 6+12*age roots if(age>.3,5,0) limbs 30*many twigs 13*many sprigs 7*many each 15 angle 58 lift .5 hang .15 gnarl .5 leaf 10.5 slim .56 coarse coarse seed s oakbark leaves leafage at 0,-thick*.6,0
  else
    growth high thick*.85 bare .30..0.55 spread .52 widest .5 forks if(rnd()<.1,2,1) stubs 3+7*age roots if(age>.3,5,0) limbs 32*many twigs 14*many sprigs 7*many each 15 angle 54 lift .5 hang .1 gnarl .4 leaf 8 slim .58 coarse coarse seed s beechbark leaves greenery at 0,-thick*.6,0
  if coarse<2&age>.3
    fallen 90 radius thick*4.2 deep thick*.35 length 7 slim .6 seed s fallenleaf

// A dead trunk whose top has broken off.
def _snag h=250..900 coarse=1 kinds=6
  growth h h*.012+5 bare 1 limbs 0 stubs 16 roots 5 gnarl .5 coarse coarse seed 0..99999 oakbark leaves leafage at 0,-4,0

// A trunk that fell years ago and has come to lie on what broke under it, its
// foot let into the ground, moss all along its back.
def _log long=420..950 coarse=1 kinds=4
  r = long*(.017..0.027)
  growth long r bare 1 limbs 0 stubs 11 gnarl .35 coarse coarse seed 0..99999 oakbark overgrown .5..1 leaves leafage at 0,-.25*r,0 tilt 86.5,0

// The trunk of a palm, in rings.
mat palmbark color=rgb(.21,.175,.135)
  ring = fract(uv.y*.16+.15*sfbm(uv*.06,2))
  color = color*(.55+.6*ring)*(1+.4*sfbm((uv.x*.5,uv.y*.05,id),4))
  rough = .9
  bump = .5*ring

// Leaves on the forest floor: wet and rotten ones, dry pale ones and here and
// there one that is still yellow.
mat fallenleaf color=rgb(.30,.205,.115)
  who = hash(floor(uv.x)+id*91)
  old = hash(floor(uv.x)*1.7+3)
  color = mix(rgb(.034,.022,.014),color,old^1.5)
  color = mix(color,rgb(.37,.28,.13),smooth(.85,.98,who))
  side = abs(fract(uv.x)-.5)
  vein = max(smooth(.05,.01,side),.6*smooth(.16,.03,abs(fract(uv.y*8-side*5)-.5)))
  color = color*(1-.35*vein+.3*sfbm(wp*1.5,3))
  bump = .02*vein
  through = .25
  rough = .55
  spec = .4
  thin = 1

// A few fallen leaves, for `sow` or `scatter`.
def litter crowd=1 coarse=1 length=7 : fallenleaf
  fallen 5 radius 7*crowd deep 1.2 length length*crowd slim .6 coarse coarse seed 0..99999
  fallen 4 radius 7*crowd deep 1 length length*.55*crowd slim .7 coarse coarse seed 0..99999
  if rnd()<.4
    fallen 1 radius 4*crowd deep 3 length length*1.6*crowd slim .75 coarse coarse seed 0..99999

// What the wind breaks off the trees.
def _twig long=16..60 kinds=8 : oakbark
  a = -1..1
  b = -1..1
  r = .22+long*.006
  tube 0,r,0,r long*.35,r+.8,long*.10*a,r*.85 long*.7,r+.2,long*.16*b,r*.6 long,r+.7,long*.1*a,r*.3 seg 6
  tube long*.4,r+.7,long*.10*a,r*.6 long*.62,r+1.6,long*(.1*a+.16),r*.45 long*.8,r+.6,long*(.1*a+.27),r*.2 seg 5

def _bough long=130..290 kinds=4 : oakbark
  a = -1..1
  b = -1..1
  r = 2.4..4.6
  tube 0,r*.7,0,r long*.3,r+2,long*.06*a,r*.92 long*.62,r+1,long*.10*b,r*.75 long,r*.6,long*.06*a,r*.45 seg 14
  tube long*.45,r+1.5,long*.08*b,r*.5 long*.6,r+14,long*.2,r*.36 long*.74,r+17,long*.33,r*.2 seg 9

def _seedling h=9..26 kinds=8 : leafage young .8
  tube 0,-1,0,.16 h*.05,h*.5,0,.13 0,h,0,.08 seg 5 greenstem
  for i 5
    leaf h*.36+2.2 h*.19+1.2 droop 34 at 0,h*(.52+.12*i),0 turn i*137+(-20..20) tilt -18 seed 0..99999

// Dull green in the shade; now and then a frond has withered.
mat frond : leafage color=rgb(.095,.135,.050) young=.35 dry=.10 dead=rgb(.23,.145,.065)
  through = .42-.2*vein
  rough = .62
  spec = .22

// A fern. Old fronds lie down and some are broken.
def fern crowd=1 h=32..72 kinds=12 : frond
  fronds floor(5..11) length h*1.35 width h*.46*crowd pairs 24/crowd slim .36*crowd lobes 9/crowd lean 40 vary 24 curl 62 droop 12 bare .16 widest .34 seed 0..99999
  fronds floor(1..4) length h*(.7..1.1) width h*.40*crowd pairs 22/crowd slim .36*crowd lobes 9/crowd lean 66 vary 18 curl 70 droop 26 bare .2 widest .34 seed 0..99999 frond dry .5

// A round bush, `h` cm high. `bush bare` has lost its leaves.
def bush h=170 bare=off crowd=1 coarse=1 kinds=12 : oakbark
  growth h h*.013 bare .02 spread 1.25*crowd widest .3 forks 9 limbs 54 twigs 9 sprigs 6 each if(bare,0,10) angle 62 lift .35 hang .2 gnarl .8 leaf 6 slim .62 coarse coarse seed 0..99999 leaves greenery

// Tall grass with flowers in patches, or red with poppies.
def meadow poppy=off : soil
  if poppy
    ground grass high 30 woods
    sow tallgrass every 18 to 60m vary .3 where .75+sfbm((p.x+500,0,p.z)*.01,2)
    sow _herb every 30 to 40m vary .4
    sow poppy every 25 vary .3 where .75+1.6*sfbm((p.x,0,p.z)*.006,2)
    sow cornflower every 95
  else
    ground grass woods hills 600
    sow tallgrass every 24 to 40m where .55+1.2*sfbm((p.x+300,0,p.z)*.006,3)
    sow _herb every 40 vary .4 where .4+2*sfbm((p.x-300,0,p.z)*.005)
    sow daisy every 19 where sfbm((p.x,0,p.z)*.004)*3-.3
    sow buttercup every 15 where sfbm((p.x+900,0,p.z)*.005)*3-.4
    sow cornflower every 28 where sfbm((p.x,0,p.z+900)*.004)*3-.2

// A wood: old and young trees, what grows under them and what fell.
def forest birch=off pine=off fir=off
  if birch
    ground leaves hills 900 bare
    sow tree birch every 400 vary .6
  else if pine
    ground moss hills 900 bare
    sow tree pine every 520 vary .4
    sow tree fir every 1300 vary .8
  else if fir
    ground moss hills 1500 bare
    sow tree fir every 420 vary .7
  else
    ground leaves hills 900 bare
    sow _woodtree age .72..1 every 640 vary .1 where .7+1.1*sfbm((p.x,0,p.z)*.0007,2)
    sow _woodtree age .3..0.65 every 560 vary .15 where .55+1.5*sfbm((p.x+900,0,p.z)*.0009,2)
    sow _woodtree age 0..0.22 every 380 vary .3 where .35+1.8*sfbm((p.x,0,p.z+700)*.0012,2)
    sow _snag every 1900 vary .1
    // Now and then one comes down.
    leaffall thick .012
  sow _twig every 38 vary .5 sway 0 to 30m
  sow _bough every 520 sway 0 to 60m
  sow _log every 1500 vary .3 sway 0 to 60m
  sow rock 30 flat .55 worn .85 sunk .35 mossy .9 every 850 vary .6 sway 0 to 60m
  sow _seedling every 75 to 25m where sfbm((p.x+200,0,p.z)*.004)*3+.2
  sow bush every 900 where sfbm((p.x,0,p.z)*.0012)*3
  sow fern every 95 where sfbm((p.x,0,p.z)*.0018)*3-.1
  sow tuft every 11 where sfbm((p.x+500,0,p.z)*.003)*3-.5

// `ground grass`: the land to the horizon and what covers it. Any material
// will do. Hedges and a farm close the view, a belt of `woods` closes it nearer
// by (`woods 60m`: so far off), and on `bare` ground nothing does. Grass is
// `high` as on a lawn left alone for a while, and `lush` where it gets enough
// water.
def ground high=16 lush=off dewy=off woods=off|240m sand=off snow=off grass=off leaves=off moss=off gravel=off shingle=off lake=off brook=off waterfall=off cliffs=off beach=off bare=off rolling=1 : soil
  if lake
    land rolling*18*sfbm((p.x,0,p.z)*.0011,4) basin
    sea fetch .6 swell .012 breeze .7 at 0,-25,0
    // Along the water stones lie in drifts, and reeds stand in dense clumps.
    sow stones r 2.4 every 13 sway 0 to 120m where smooth(-1,-12,p.y+16*sfbm((p.x,0,p.z)*.012,3))*smooth(-60,-35,p.y)
    sow rock 9 every 42 vary .75 sway 0 to 150m where smooth(0,-14,p.y+22*sfbm((p.x+900,0,p.z)*.009,3))*smooth(-60,-40,p.y)
    sow rock 27 every 210 vary .7 sway 0 to 250m where smooth(-4,-16,p.y+14*sfbm((p.x-900,0,p.z)*.004,3))*smooth(-60,-40,p.y)
    sow _bough driftwood every 260 sway 0 to 200m where .8*smooth(-24,-20,p.y)*smooth(-6,-13,p.y)
    sow reed every 9 to 200m where smooth(-62,-50,p.y)*smooth(-23,-27,p.y)*smooth(.10,.20,sfbm((p.x+2000,0,p.z)*.0022,4))
    // Willows and birches line the far shores, where it is wet. Behind them
    // stand firs of all ages, the old ones in groups.
    sow _crown high 150..450 turning .5 every 380 vary .5 sway 0 to 7000m where smooth(9000,15000,len(p.x,p.z))*smooth(-22,-8,p.y)*smooth(110,40,p.y+70*sfbm((p.x,0,p.z)*.0009,3))
    sow _crown high 500..1500 turning 1 every 760 vary .5 sway 0 to 7000m where smooth(9000,15000,len(p.x,p.z))*smooth(-12,10,p.y)*smooth(900,200,p.y)*smooth(-.02,.10,sfbm((p.x,0,p.z)*.00018+9,3))
    sow _spire high 1900..3200 every 900 vary .3 sway 0 to 7000m where smooth(-8,30,p.y+45*sfbm((p.x,0,p.z)*.0007,4))*smooth(9000,15000,len(p.x,p.z))*smooth(-.04,.14,sfbm((p.x,0,p.z)*.00022+5,3))*smooth(-.25,0,sfbm((p.x,0,p.z)*.00008+2,3))*smooth(52000,40000,p.y+9000*sfbm((p.x,0,p.z)*.0003,3))
    sow _spire high 500..2000 every 470 vary .5 sway 0 to 7000m where smooth(-8,30,p.y+45*sfbm((p.x,0,p.z)*.0007,4))*smooth(9000,15000,len(p.x,p.z))*smooth(-.20,.02,sfbm((p.x,0,p.z)*.00022+5,3))*smooth(-.25,0,sfbm((p.x,0,p.z)*.00008+2,3))*smooth(52000,40000,p.y+9000*sfbm((p.x,0,p.z)*.0003,3))
  else if beach
    land rolling*18*sfbm((p.x,0,p.z)*.0011,4) rippled beach
    sea breeze 4 at 0,-60,0
  else if cliffs
    land rolling*18*sfbm((p.x,0,p.z)*.0011,4) cliffs
    sea color rgb(.012,.048,.052) fetch 120 swell 1.1 breeze 6.2 at 0,-6000,0
    // Chaotic fallen angular chalk/limestone boulders and rubble across the wave-cut foreshore.
    sow rock 145 limestone flat .60 worn .08 sunk .42 every 290 vary .85 sway 0 to 280m where smooth(-5680,-5920,p.y)*smooth(-6025,-5945,p.y)
    sow rock 62 limestone flat .58 worn .14 sunk .38 every 135 vary .82 sway 0 to 220m where smooth(-5700,-5930,p.y)*smooth(-6025,-5955,p.y)
    sow stones r 12 limestone every 55 sway 0 to 150m where smooth(-5740,-5940,p.y)*smooth(-6020,-5965,p.y)
  else if brook
    land rolling*18*sfbm((p.x,0,p.z)*.0011,4) gully
    sea seawater color rgb(.013,.012,.006) flowing fetch .05 swell 0 breeze 1 at 0,-20,0
    sow rock 30 mossy .6 every 85 vary .75 sway 0 to 90m where smooth(-10,-20,p.y)*(.45+2*sfbm((p.x,0,p.z)*.006))
    sow stones r 3 every 17 sway 0 to 60m where smooth(-4,-18,p.y+9*sfbm((p.x,0,p.z)*.02))
  else if waterfall
    land rolling*18*sfbm((p.x,0,p.z)*.0011,4) gully ledge
    sea seawater color rgb(.013,.012,.006) flowing churned fetch .05 swell 0 breeze 1 at 0,-20,0
    _cascade at 0,0,0 turn -30
    sow rock 45 mossy .8 every 120 vary .7 sway 0 to 60m where .8*smooth(-30,40,p.y)*smooth(420,300,p.y)
    sow rock 30 mossy .7 every 85 vary .75 sway 0 to 90m where smooth(-10,-20,p.y)*(.45+2*sfbm((p.x,0,p.z)*.006))
    sow stones r 3 every 17 sway 0 to 60m where smooth(-4,-18,p.y+9*sfbm((p.x,0,p.z)*.02))
  else if sand
    land rolling*18*sfbm((p.x,0,p.z)*.0011,4) rippled
  else if snow
    land rolling*18*sfbm((p.x,0,p.z)*.0011,4) drifted
  else
    land rolling*18*sfbm((p.x,0,p.z)*.0011,4)
  if woods
    // A belt of trees, closed down to the ground, hides that there is no more
    // behind it.
    sow _crown high 1000..2000 every 1000 to woods+22000 vary .4 sway 0 where smooth(1,1.125,len(p.x,p.z)/woods+.25*sfbm((p.x,0,p.z)*1.44/woods,2))
    sow _crown every 650 to woods+28000 vary .6 sway 0 where smooth(.983,1.067,len(p.x,p.z)/woods+.25*sfbm((p.x,0,p.z)*1.44/woods,2))
  if sand+bare+lake+(woods>0&woods<=200m)<1
    // Firs on forested lower mountain slopes, capped cleanly below sheer alpine crags.
    sow _spire every 430 vary .55 sway 0 to 7000m where smooth(1400,2500,p.y)*smooth(-.25,0,sfbm((p.x,0,p.z)*.00008+2,3))*smooth(30000,19000,p.y+5500*sfbm((p.x,0,p.z)*.0003,3))
    if beach+cliffs+(woods>0)<1
      // Hedges and small woods between the valley fields, staying cleanly on
      // the valley floor below the mountain crags, with here and there a farm.
      if snow
        sow _spire every 600 vary .6 sway 0 to 3000m where smooth(22000,27000,len(p.x,p.z))*smooth(.80,.86,cellid((p.x,0,p.z)/42000+(.3,0,.2)))*smooth(12000,4000,p.y)
      else
        sow _crown every 700 vary .6 sway 0 to 3000m where smooth(22000,27000,len(p.x,p.z))*(smooth(.05,.03,crack((p.x,0,p.z)/42000+(.3,0,.2)))+smooth(.84,.88,cellid((p.x,0,p.z)/42000+(.3,0,.2)))+.004)*smooth(9000,3500,p.y)
      sow _farm every 40000 sway 0 to 3000m where .6*smooth(26000,32000,len(p.x,p.z))*smooth(6000,2500,p.y)
  if grass
    if lake
      sow tuft every 5.5 where p.y/9+.1+1.6*sfbm((p.x,0,p.z)*.014,4)
      sow tuft h 26 every 21 to 120m where smooth(-14,-6,p.y+14*sfbm((p.x,0,p.z)*.02,3))*smooth(30,8,p.y)
    else if brook+waterfall
      sow tuft every 5.5 where p.y/5+2.4+2*sfbm((p.x,0,p.z)*.012,4)
    else if cliffs
      sow tuft h 24 every 10 to 140m where smooth(-1200,-500,p.y)
    else if dewy
      sow tuft dewy h high beads every 5.5*(high/16)^.75
    else if lush
      sow tuft lush h high every 5.5*(high/16)^.75
    else
      sow tuft h high every 5.5*(high/16)^.75
  else if leaves
    if waterfall
      // None stay where the water runs over the rock.
      sow litter every 7 sway 0 where smooth(110,170,abs(p.x*.86-p.z*.5-250))+smooth(-430,-400,p.x*.5+p.z*.86)
    else
      // The wind drives them together: here they lie deep, there one sees what
      // is left of older ones.
      sow litter every 7 sway 0 where (1.05-1.3*smooth(.04,.24,sfbm((p.x,0,p.z)*.0045+(11,0,4),4)))*(.35+.8*smooth(-.22,.12,sfbm((p.x,0,p.z)*.013+(3,0,7),3)))
  else if gravel+shingle
    sow stones every 14 sway 0
    sow stones r 6 every 60 sway 0

// In the air on all sides of the lens. `thick 2` is twice as many.
mat snowcrystal color=rgb(.95,.96,.97)
  through = .5
  thin = 1
  rough = 1
  spec = 0

// One flake, as `snowfall` has them.
def snowflake wide=min(1.2,.25*pow(rnd(),-.4)) : snowcrystal
  blades 5 wide*.7 width wide*.6 radius wide*.1 lean 75 curl 0 seg 1 seed 0..99999

// Snow falling on all sides of the lens. `thick 2` is twice as much of it.
def snowfall thick=1
  fall snowflake every 15*pow(thick,-1/3) speed 95

// One drop in the air, as `rainfall` has them.
def raindrop r=min(.28,.06-.03*ln(rnd())) : water
  ball r

// Rain falling on all sides of the lens. `thick 2` is twice as much; what it
// falls on is wet with `rained` or `puddles`.
def rainfall thick=1
  fall raindrop every 20*pow(thick,-1/3) speed 720 flutter 0 spin 0 to 12m

// A window with the rain on its far side, to look out through. `runs` drops run
// down it, relative to an ordinary rain, and `wind` makes them lean. A drizzle
// has left nothing larger than `big`, the radius in cm. On glass that is `greasy`
// or waxed, up to 1, they stand up steeply; on a train or in a gale they are
// `drawn` out, up to 1. What is said of it holds for the glass: `rainpane
// smeared` glows around lamps. No two panes are alike. A camera that shows half
// of its width needs `detail 2`.
def rainpane w=60 h=40 thick=1 runs=1 wind=0 big=.26 greasy=0 drawn=0 detail=1 seed=0..9999 : window
  runnels w h thick thick big big runs runs wind wind greasy greasy drawn drawn detail detail time t seed seed turn 180 water
  sheet w,h tilt 90,0 at 0,h/2,.01

// Dry leaves sailing down on all sides of the lens.
def leaffall thick=1
  fall _airborne every 90*pow(thick,-1/3) speed 105 flutter 32 spin .5

def _airborne : fallenleaf
  fallen 1 radius 0 deep 0 length 5..9 slim .6 seed 0..99999

// Dust that a sunbeam shows.
mat mote color=rgb(.9,.87,.8)
  through = .5
  thin = 1
  spec = 0

def _dustmote long=min(.2,.05*pow(rnd(),-.5)) : mote
  blades 1 long width long*.8 radius 0 lean 0 curl 0 seg 1

// Dust in the air, which a beam of sun shows.
def motes thick=1
  fall _dustmote every 6*pow(thick,-1/3) speed 1.6 flutter 5 spin .2 to 500

// The tiled floor and walls of a pool: pale blue-grey glazed tiles, cement
// joints, mineral grain, uneven shade and a trace of settled silt.
mat lining : tile color=rgb(.23,.31,.35) square=10 grout=rgb(.36,.40,.42)
  g = (p.x,0,p.z)
  c = uv/square
  one = hash((floor(c.x),floor(c.y),id*97))
  two = hash((floor(c.x)+31,floor(c.y)+57,id*97))
  f = (fract(c.x)-.5,fract(c.y)-.5)
  edge = (.5-max(abs(f.x),abs(f.y)))*square+.025*sfbm(p*2.8,3)
  k = smooth(.12,.22,edge)
  hue = mix(rgb(.95,.99,1.02),rgb(1.04,1.01,.97),two)
  shade = 1-.22*smooth(-.2,.65,sfbm(g*.0045+3,4)+.45*sfbm(g*.024+7,3))
  silt = smooth(.15,.72,sfbm(g*.016+11,4)+.35*sfbm(g*.08+2,3))*.16
  speck = smooth(.64,.86,spots(g*.18+5,3))*.24
  tile = mix(color*hue*(.93+.14*one)*(1+.07*sfbm(p*.55,4)),rgb(.14,.17,.16),silt)*(1-speck)*shade
  joint = grout*(.90+.22*sfbm(p*2.6,4))*(1-.26*silt)*shade
  color = mix(joint,tile,k)
  rough = mix(.92,.45,k)
  coat = 0
  bump = k*(.06+.02*smooth(.12,.9,edge)+.008*sfbm(p*.7,3))

// Pool water: clear water with small patchy wind and wall ripples too fine for
// the mesh.
mat _poolwater stir=1 : water
  patch = .22+1.05*smooth(-.25,.5,sfbm((p.x*.0040+2,t*.12,p.z*.0040+8),2))
  u1 = p.x*.86+p.z*.51
  v1 = p.z*.86-p.x*.51
  u2 = p.x*.28-p.z*.96
  v2 = p.x*.96+p.z*.28
  bump = stir*patch*(.052*waves((u1*.064,8.0*t,v1*.052),1)+.022*waves((u2*.120+4,11.0*t,v2*.098),1))

// What the wind leaves on water: a leaf now and then, needles, husks, dust.
def _flotsam kinds=32 : matte
  what = rnd()
  if what<.07
    leaf 1.8..3.6 .8..1.5 widest .4 tip .6 fold .12 droop 8 wave .05 seg 8 seed 0..99999 at 0,.05,0 mix(rgb(.40,.26,.05),rgb(.16,.07,.025),rnd())
  else if what<.32
    tube 0,0,0 1..2.4,0,.2..0.8 3..6.5,0,-.6..0.6 radius .06..0.12 seg 5 mix(rgb(.50,.32,.15),rgb(.17,.08,.035),rnd()) at 0,.05,0
  else if what<.55
    tube 0,0,0 .2..0.5,0,-.05..0.05 .4..1,0,.1 radius .09..0.19 seg 6 mix(rgb(.32,.20,.10),rgb(.10,.06,.03),rnd()) at 0,-.04,0
  else
    ball .06..0.13 seg 8 rgb(.55,.53,.46) at 0,-.04,0

// A swimming pool, full up to where it stands. The sun draws nets on its floor
// through waves as swimmers leave them; `stir 2` has them twice as high. A few
// leaves, needles and husks have blown in, unless it is `swept`.
def pool long=900 wide=800 deep=150 stir=1 swept=off : lining
  box long+60,4,wide+60 at 0,-deep-4,0
  for i 2
    box 30,deep+12,wide+60 at (i-.5)*(long+30),-deep,0
    box long,deep+12,30 at 0,-deep,(i-.5)*(wide+30)
  // Directional wave trains from walls and swimmers at oblique angles, gently
  // bent by swells, with calm lanes beside livelier patches.
  height long,wide stir*(3.9*waves(((p.x*.97+p.z*.26+22*sfbm((p.x*.0045,t*.07,p.z*.0045),2))*.0072,2.6*t,(p.z*.97-p.x*.26)*.0040),1)+(.32+1.05*smooth(-.32,.48,sfbm((p.x*.0020,t*.06,p.z*.0020),2)))*2.65*waves(((p.x*.82-p.z*.57+18*sfbm((p.x*.0045,t*.07,p.z*.0045),2))*.0215+5,4.5*t,(p.x*.57+p.z*.82)*.0125),1)+(.22+1.15*smooth(-.28,.55,sfbm((p.x*.0032+9,t*.09,p.z*.0032+4),2)))*(.95*waves(((p.x*.91+p.z*.42-14*sfbm((p.x*.0045,t*.07,p.z*.0045),2))*.029+11,5.3*t,(p.z*.91-p.x*.42)*.018),1)+.38*waves(((p.x*.14+p.z*.99)*.038+3,6.1*t,(p.z*.14-p.x*.99)*.026),1))) _poolwater stir stir res 3
  for i if(swept,0,floor(long*wide/2000))
    x = (rnd()-.5)*long
    z = (rnd()-.5)*wide
    lies = .5+1.6*sfbm((x*.011,3,z*.011),2)>rnd()
    x = x+2*snoise((t*.8,i*7.3,0))
    z = z+2*snoise((t*.8,i*7.3,9))
    if lies
      b = 22*sfbm((x*.0045,t*.07,z*.0045),2)
      _flotsam at x,stir*(3.9*waves(((x*.97+z*.26+b)*.0072,2.6*t,(z*.97-x*.26)*.0040),1)+(.32+1.05*smooth(-.32,.48,sfbm((x*.0020,t*.06,z*.0020),2)))*2.65*waves(((x*.82-z*.57+b*.82)*.0215+5,4.5*t,(x*.57+z*.82)*.0125),1)+(.22+1.15*smooth(-.28,.55,sfbm((x*.0032+9,t*.09,z*.0032+4),2)))*(.95*waves(((x*.91+z*.42-b*.64)*.029+11,5.3*t,(z*.91-x*.42)*.018),1)+.38*waves(((x*.14+z*.99)*.038+3,6.1*t,(z*.14-x*.99)*.026),1))),z turn 0..360

// What glows in a firefly, brightly for a moment every three seconds: a few hundredths
// of a lumen in nature; a lens that stays open for them for seconds sees much more.
mat firefly
  color = rgb(.08,.06,.03)
  lit = pow(max(0,sin((t*.35+id)*6.283)),4)
  glow = rgb(.55,1,.10)*4000*lit
  opacity = lit > .001

// Fireflies at night in loose swarms, each glowing for a moment now and then.
def fireflies thick=1
  fall ball .25 firefly every 200*pow(thick,-1/3) speed -14 flutter 60 spin 0 where min(1,(260-p.y)*.02)*smooth(.42,.62,fbm(p*.0035)) to 40m
