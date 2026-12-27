// What use leaves lying about: small, in no order, and nobody's intention. A
// definition strews it over its surface with `traces 20 breadcrumb on top`.
// Many are tiny and few are large, as with everything that breaks or splashes.
// Hundreds may lie on one table, so each is made of few triangles.

mat _breadcrumb color=rgb(.50,.27,.095)
  stock = .3,.3,1
  q = p*20+id*50
  crust = smooth(-.05,.3,sfbm(p*2.2+id*50,2)+.9*(id-.5))
  color = mix(color,rgb(.23,.085,.022),crust)*(1+.7*sfbm(q,3))
  rough = .85
  bump = .010*sfbm(q,3)

// A crumb of bread, large or small: a flake of crust or a torn bit, flat, with
// corners, lying on its widest side.
def breadcrumb r=.035+.16*pow(rnd(),2.4) : _breadcrumb
  k = rnd()*50
  thick = .35...75
  ball r seg 12 warp (0,r*thick*.8,0)+(p-(0,r,0))*(1+1.1*sfbm((p-(0,r,0))/r*.9+k,2)-.35*abs(snoise((p-(0,r,0))/r*.6+k+7)))*(1.25,thick,.8)

// A grain of salt.
def saltgrain s=.03...065 : matte color rgb(.80,.79,.76) rough .3
  box s*(.7..1.2),s*(.6..1),s*(.7..1.2) round 0 turn 0..90

// A drop of water. On polished stone or varnish it sits as a flat cap with a
// steep rim, not quite round. It wets what it lies on: its foot is a little way
// in there.
def waterdrop r=.10+.36*pow(rnd(),1.5) : water
  k = rnd()*50
  h = r*(.62-.45*r)
  lathe 0,-.012 r*.97,-.012 r,h*.12 r*.95,h*.42 r*.8,h*.72 r*.55,h*.9 r*.28,h*.98 0,h smooth seg 28 warp (p.x*(1+.30*sfbm((p.z/r*.8,k,0),2)),p.y,p.z*(1+.30*sfbm((p.x/r*.8,k,5),2)))

// A bit of lint: fibres from clothes, and the flakes that dust is made of.
def lint long=.3..1.3 : matte color hsv(rnd(.05,.65),rnd(0,.35),rnd(.35,.75)) sheen .5
  a = -.4..0.4
  b = -.4..0.4
  tube -long*.5,.012,0 -long*.2,.05,long*a long*.15,.03,long*(a+b)*.7 long*.42,.015,long*b radius .003...0055 seg 3

// A fleck of dust.
def dustfleck s=.008...022 : matte color rgb(.50,.47,.43) sheen .4
  ball s seg 5 scale .7..1.6,.6,.7..1.6

mat _soilcrumb : _breadcrumb color rgb(.10,.066,.040)

// A crumb of earth, for out of doors.
def soilcrumb r=.04+.22*pow(rnd(),2.6) : _soilcrumb
  breadcrumb r _soilcrumb

mat _dryleaf color=rgb(.24,.125,.05)
  side = abs(fract(uv.x)-.5)
  vein = max(smooth(.045,.012,side),.55*smooth(.13,.03,abs(fract(uv.y*7-side*4)-.5)))
  blot = sfbm(p*1.6+id*40,4)
  color = mix(color,rgb(.40,.25,.10),smooth(-.1,.6,blot+.5*(id-.5)))*(1-.45*smooth(.05,.4,-blot))*(1+.35*vein)
  bump = .02*vein+.012*sfbm(p*4+id*40,3)
  through = .2
  rough = .6
  spec = .35
  thin = 1

// A dry leaf, rolled up from its edges.
def dryleaf long=2.2..4.2 : _dryleaf
  w = long*(.42...6)
  roll = .5..1.3
  leaf long w widest .42 teeth 14 fold .1 droop rnd(-30,10) wave .12 seg 20 seed 0..99999 warp (p.x*.88,.05+p.y+roll*(p.x/w)^2*w*(.5+p.z/long)+.1*sfbm(p*.9+roll*9,2)*w,p.z)
  tube 0,.05,0 rnd(-.1,.1),.09,-long*.12 rnd(-.3,.3),.16,-long*.3 radius .035 seg 6
