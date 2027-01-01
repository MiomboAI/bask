// What stands so far away that only its outline and its light and dark sides
// are seen: trees that let no light through, a farm, a ship. They are solid
// bodies with few triangles, so whole forests of them cost little.

// Boughs that catch the light, and the dark between them: how far they reach
// out is the same at every height, or `slope` tells how fast it shrinks up to
// the `tip`.
mat _boughs color=rgb(.038,.056,.024) reach=0 slope=.3 tip=2000
  out = if(reach>0,reach,slope*max(tip-p.y,1)^.85)
  clump = sfbm(p*.024+id*7,4)
  shade = .14+1.06*smooth(.28,.90,len(p.x,p.z)/(out+12)+.24*clump)
  color = color*shade*(.72+.72*clump)*(1+.38*sfbm(p*.08+id*3,3))
  rough = .90
  spec = .10
  bump = 28*clump+12*sfbm(p*.09+id*5,3)

// A conifer: irregular whorls of boughs around a natural alpine crown (never a
// rigid smooth cone).
def _spire high=950..2400 kinds=12
  k = 0..99
  slim = rnd(.26,.50)
  apart = rnd(65,125)
  solid high*.60,high,high*.60 len(p.x,p.z)-slim*max(high-p.y+55,1)^.82*(.52+.50*fract((p.y+.60*len(p.x,p.z))/apart+.92*sfbm(p*(.0045,.0025,.0045)+k,2))+.95*sfbm(p*(.014,.022,.014)+k,3))-10 _boughs color mix(rgb(.022,.040,.016),rgb(.062,.078,.026),rnd()) slope slim tip high res 25

// A tree with a round crown, close to the ground as at the edge of a field. Of
// some the leaves are `turning`.
def _crown high=600..1400 turning=0 kinds=8
  k = 0..99
  wide = high*rnd(.27,.46)
  solid wide*3,high*1.15,wide*3 len(p.x,(p.y-high*.4)*1.67*wide/high,p.z)-wide*(1-.62*cells(p/(wide*.62)+k)^2-.3*cells(p/(wide*.22)+k)^2+.12*sfbm(p/(wide*.1)+k,2)) _boughs color mix(rgb(.045,.066,.018),rgb(.21,.135,.018),turning*rnd()^3) reach wide*.95 res high/45

mat _farmwall color=rgb(.62,.58,.50) roof=rgb(.16,.075,.05)
  pane = step(abs(fract(p.x/260)-.5),.17)*step(abs(p.y-150),62)
  color = mix(mix(color*(1+.15*sfbm(p*.01,4)),rgb(.02,.022,.025),pane),roof*(1+.3*sfbm(p*(.02,.1,.1),3)),smooth(.25,.35,n.y))
  rough = .9

def _farm kinds=4
  long = 700..1300
  solid long*2+80,700,900 max(abs(p.x)-long,abs(p.z)-380,(abs(p.z)*.85+p.y-620)*.76) _farmwall roof mix(rgb(.16,.075,.05),rgb(.07,.07,.075),0..1) res 20
  box 60,170,60 _farmwall at long*rnd(-.6,.6),540,0

// A coaster on its way, for the horizon of a `sea`.
def ship long=7600 : paint color rgb(.02,.028,.045)
  w = long*.15
  h = long*.05
  solid long*1.04,h*2,w max(abs(p.z)-w*.5*min(1,(long*.51-p.x)/(long*.13)),p.y-h*(1+.7*smooth(.34*long,.40*long,p.x)+.35*step(p.x,-.40*long)),(p.x-long*.46)-.5*p.y,-p.x-long*.5) res long/160
  box long*.52,h*.45,w*.7 paint color rgb(.20,.09,.05) at long*.05,h,0
  box long*.11,h*2.1,w*.9 paint color rgb(.62,.61,.57) at -long*.36,h,0
  box long*.05,h*.55,w*1.02 paint color rgb(.62,.61,.57) at -long*.335,h*3.1,0
  box long*.035,h*1.1,w*.25 paint color rgb(.25,.04,.03) at -long*.41,h*3.1,0
  cyl long*.0022 h*2.4 paint color rgb(.5,.5,.48) at -long*.34,h*3.6,0
  cyl long*.0022 h*2.6 paint color rgb(.5,.5,.48) at long*.42,h*1.7,0
