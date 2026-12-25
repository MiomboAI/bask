// Nature. Everything in its real size, colours measured (linear).

// ---- Ground. Each has patterns from millimetres to tens of metres, so that
// something is left of them at any distance. Relief is read off the plan (g).

mat soil color=rgb(.125,.082,.052) damp=.4
  g = (p.x,0,p.z)
  q = g+fbm(g*.5,3)*1.2
  wet = smooth(.2,.75,.5+.6*fbm(g*.006+3,4)+.25*fbm(g*.05,4)+damp-.5)
  clod = sqrt(max(0,pow(.12+.42*cellid(q*.21),2)-pow(cells(q*.21),2)))*4.7
  crumb = sqrt(max(0,pow(.15+.4*cellid(q*.8+7),2)-pow(cells(q*.8+7),2)))*1.25
  color = color*(1-.5*wet)*(1+.35*fbm(g*.02,4)+.3*(cellid(q*.8+7)-.5))*(.75+.25*smooth(0,.6,clod+crumb))
  rough = .95-.3*wet
  displace = .9*clod+.8*crumb+3*fbm(g*.02,3)+.25*fbm(g*.9,3)
  bump = .05*fbm(p*5,4)

mat grass : soil color=rgb(.075,.062,.034) damp=.3
  green = smooth(-.25,.35,fbm(g*.07,4)+.4*fbm(g*.01+5,3))
  color = mix(color,rgb(.062,.078,.022)*(1+.4*fbm(p*.4,4)),.75*green)
  rough = .9

mat leaves : soil color=rgb(.10,.066,.042)

mat moss color=rgb(.055,.072,.018)
  g = (p.x,0,p.z)
  q = g+1.5*fbm(g*.12,3)
  cushion = sqrt(max(0,.55-pow(cells(q*.11),2)))
  tip = fbm(g*.9,4)
  color = mix(color*(1+.45*fbm(g*.03,4)),rgb(.125,.145,.036),smooth(.1,.5,tip+.5*fbm(g*.06,3)+.4*fbm(g*.008,3)))*(.6+.4*smooth(.2,.7,cushion))
  rough = .95
  sheen = .4
  displace = 5*cushion+.5*tip+4*fbm(g*.02,3)
  bump = .12*fbm(p*4,4)

mat shingle color=rgb(.24,.215,.185)
  stock = 2.6,4,20
  g = (p.x,0,p.z)
  q = g+.35*fbm(g*.7,2)
  a = sqrt(max(0,pow(.3+.3*cellid(q*.32),2)-pow(cells(q*.32),2)))*3.1
  b = sqrt(max(0,pow(.3+.35*cellid(q*.9+5),2)-pow(cells(q*.9+5),2)))*1.1
  who = mix(cellid(q*.9+5),cellid(q*.32),smooth(-.05,.05,a-b-.25))
  color = mix(color,rgb(.30,.22,.15),.6*(1-who))*(.4+1.2*who)*(1+.2*fbm(g*.01,4))
  rough = .8
  displace = max(a,b)+2*fbm(g*.015,3)
  bump = .02*fbm(p*4,4)

// Open water as `sea` makes it: uv.x is foam, uv.y how ruffled it is. Where the
// net of particles is too wide for waves of some length, they are added here,
// octave by octave (slope: mean square of each) and running with the wind.
// The colour is what the depths send back.
mat seawater color=rgb(.001,.012,.017) eye=(0,200,0) wind=(1,0,0) edge=.0025 slope=.003
  g = (p.x,0,p.z)
  far = len(wp-eye)
  gap = edge*far*sqrt(far/max(eye.y,20))
  a = p.x*wind.x+p.z*wind.z
  c = (p.z*wind.x-p.x*wind.z)*.6
  steep = sqrt(slope/.66)*uv.y
  long = smooth(40,160,gap)*fbm((a-170*t,40*t,c)*.0055,2)/.0055
  mid = smooth(10,40,gap)*fbm((a+.3*c-90*t,30*t,c-.2*a)*.022,2)/.022
  short = smooth(2.5,10,gap)*fbm((a-.3*c-50*t,20*t,c+.25*a)*.088,2)/.088
  ripple = smooth(.6,2.5,gap)*fbm((a-30*t,14*t,c)*.35,2)/.35
  bump = steep*(long+mid+short+ripple)
  lace = smooth(.55,.98,.6*ridge(g*.018+(0,t*.05,0),6)+.4*ridge(g*.07+(7,t*.08,3),4))
  white = smooth(1-uv.x,1.35-uv.x,lace)*smooth(0,.3,uv.x)
  color = mix(color,rgb(.50,.52,.53)*(.75+.35*fbm(g*.12,4)),white)
  rough = mix(.21,.9,white)
  spec = .264

// Sand blown into ripples, with calm places between them.
mod rippled every=9
  g = (p.x,0,p.z)
  s = fract((p.x*.95+p.z*.3+14*fbm(g*.008,3)+2.5*fbm(g*.05,2))/every)
  crest = min(s/.7,(1-s)/.3)*smooth(-.5,.25,fbm(g*.0035+9,3))
  color = color*(1-.13*smooth(.55,1,crest)+.15*fbm(g*.02,4))
  displace = displace+every*.075*crest

// Snow as the wind left it.
mod drifted
  g = (p.x*.4,0,p.z)
  displace = displace+16*fbm(g*.008,4)+5*ridge(g*.02+4,4)

// Landforms are treatments of the ground: `ground sand dunes`.
mod dunes high=900 every=9000
  g = (p.x,0,p.z)
  w = p.x*.96+p.z*.28+3000*fbm(g*.00008,3)
  s = fract(w/every+.35)
  long = .5+.5*fbm(g*.00006+7,3)
  displace = displace+high*(.35+.9*long)*smin(s/.74,(1-s)/.26,.06)+high*.12*fbm(g*.0006,3)

mod hills high=2500
  g = (p.x,0,p.z)
  displace = displace+high*(fbm(g*.00007,6,.42)+.3*fbm(g*.00003+3,2))

// ---- Plants. One material colours all blades of a tuft: each carries a random
// number in the whole part of uv.x, and uv.y runs from foot to tip.

mat blade color=rgb(.069,.104,.038) dry=.12
  who = hash(floor(uv.x)+id*91)
  old = smooth(1-dry-.05,1-dry+.05,who+.25*fbm(wp*.004,3))
  tone = 1+.5*(hash(floor(uv.x)*1.7+3)-.5)+.3*fbm(wp*.01,4)
  young = mix(color,rgb(.154,.19,.037),smooth(.2,1,uv.y)*.55+.25*fbm(wp*.006+5,3))
  color = mix(young,rgb(.40,.30,.17),old)*tone
  through = mix(.5,.25,old)
  rough = .42+.2*old
  spec = .4
  thin = 1

def tuft crowd=1 h=16 : blade
  blades 16 h width .52*crowd radius 4.2*crowd lean 13 curl 46 seg 5 seed 0..99999
  blades 6 h*.55 width .42*crowd radius 4.8*crowd lean 30 curl 80 seg 4 seed 0..99999

// `ground grass`: the land to the horizon and what covers it. Any material
// will do.
def ground sand=off snow=off grass=off leaves=off moss=off rolling=1 : soil
  if sand
    land rolling*18*fbm((p.x,0,p.z)*.0011,4) rippled
  else if snow
    land rolling*18*fbm((p.x,0,p.z)*.0011,4) drifted
  else
    land rolling*18*fbm((p.x,0,p.z)*.0011,4)
  if grass
    sow tuft every 5.5
