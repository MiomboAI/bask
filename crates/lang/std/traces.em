// What use leaves lying about: small, in no order, and nobody's intention. A
// definition strews it over its surface with `traces 20 breadcrumb on top`.
// Many are tiny and few are large, as with everything that breaks or splashes.
// Hundreds may lie on one table, so each is made of few triangles.

mat _breadcrumb color=rgb(.62,.42,.21)
  stock = .3,.3,1
  q = p*20+id*50
  crust = smooth(-.05,.3,sfbm(p*2.2+id*50,2)+.7*(id-.6))
  color = mix(color,rgb(.27,.115,.04),crust)*(1+.5*sfbm(q,3))
  rough = .85
  bump = .010*sfbm(q,3)

def breadcrumb r=.045+.24*pow(rnd(),2.2) : _breadcrumb
  k = rnd()*50
  ball r seg 12 warp (0,r*.72,0)+(p-(0,r,0))*(1+.9*sfbm((p-(0,r,0))/r*.75+k,2))*(1.1,.8,.8)

def saltgrain s=.03...065 : matte color rgb(.80,.79,.76) rough .3
  box s*(.7..1.2),s*(.6..1),s*(.7..1.2) round 0 turn 0..90

// A drop sits on polished stone or varnish as a flat cap with a steep rim, not
// quite round. It wets what it lies on: its foot is a little way in there.
def waterdrop r=.10+.36*pow(rnd(),1.5) : water
  k = rnd()*50
  h = r*(.62-.45*r)
  lathe 0,-.012 r*.97,-.012 r,h*.12 r*.95,h*.42 r*.8,h*.72 r*.55,h*.9 r*.28,h*.98 0,h smooth seg 28 warp (p.x*(1+.30*sfbm((p.z/r*.8,k,0),2)),p.y,p.z*(1+.30*sfbm((p.x/r*.8,k,5),2)))

// Fibres from clothes, and the flakes that dust is made of.
def lint long=.3..1.3 : matte color hsv(rnd(.05,.65),rnd(0,.35),rnd(.35,.75)) sheen .5
  a = -.4..0.4
  b = -.4..0.4
  tube -long*.5,.012,0 -long*.2,.05,long*a long*.15,.03,long*(a+b)*.7 long*.42,.015,long*b radius .003...0055 seg 3

def dustfleck s=.008...022 : matte color rgb(.50,.47,.43) sheen .4
  ball s seg 5 scale .7..1.6,.6,.7..1.6

// Out of doors.
def soilcrumb r=.04+.22*pow(rnd(),2.6) : _breadcrumb color rgb(.10,.066,.040)
  breadcrumb r _breadcrumb color rgb(.10,.066,.040)

def dryleaf long=2.6..4.8 : fallenleaf
  fallen 1 radius .1 deep .5 length long slim .55 seed 0..99999
