// Materials. p is the point on the object in cm, id a random number per
// object; bump and displace are heights in cm. Colours of real things are
// measured, given as linear rgb().

mat matte color=#b9b2a6
  rough = .75

// ---- Wood. Grain runs along x; rings are cut from one long trunk.

mat wood color=#9a6b42 grain=1 gloss=.42 contrast=1
  q = (p+(id*71,id*37,id*53))*grain
  a = (q.y*.9+fbm(q*(.02,.1,.1),3)*1.4+3, q.z*.28+fbm(q*(.03,.12,.12)+7,3)*1.2)
  r = fract(len(a)*1.6)
  late = smooth(.35,.9,r)*(1-smooth(.92,1,r))
  fibre = fbm(q*(.5,9,9),4)
  pore = smooth(.28,.6,fbm(q*(.9,16,16)+31,3))
  tone = fbm(q*(.05,.3,.3)+3,3)
  color = color*(1-.38*contrast*late)*(1+.16*tone+.1*fibre)*(1-.45*contrast*pore)
  rough = gloss+.12*fibre+.2*pore+.06*tone
  bump = .0035*fibre-.006*pore-.003*late

mat oak : wood color=rgb(.46,.30,.155)
mat walnut : wood color=rgb(.20,.105,.058)
mat pine : wood color=rgb(.60,.36,.15) grain=.7
mat birch : wood color=rgb(.62,.45,.28) contrast=.4
mat maple : wood color=rgb(.50,.33,.19) contrast=.5
mat cherry : wood color=rgb(.36,.165,.075) contrast=.6
mat mahogany : wood color=rgb(.22,.075,.035) contrast=.7
mat teak : wood color=rgb(.34,.19,.09)
mat ebony : wood color=rgb(.035,.027,.022) contrast=.5
mat bamboo : wood color=rgb(.52,.30,.11) grain=1.6 contrast=.4

mat painted color=#8fa39a : wood color=#a08a70 gloss=.5
  color = color*(1-.12*pore)
  rough = .42+.1*fibre
  bump = .003*fibre-.004*pore+.004*fbm(p*(.3,4,4)+9,3)

mat planks : wood color=rgb(.26,.215,.17) gloss=.85 contrast=1.4

mat cork color=rgb(.42,.24,.12)
  c = cells(p*3)
  v = cellid(p*3)
  color = color*(.7+.5*v)*(1-.5*smooth(.5,.1,crack(p*3)))
  rough = .9
  bump = .02*crack(p*3)+.01*fbm(p*9,3)

// ---- Stone and earth.

mat stone color=#8f8a80
  color = color*(1+.25*fbm(p*.4+id*50,6))
  rough = .85
  bump = .05*fbm(p*.9+id*50,6)

mat marble color=rgb(.80,.77,.74) vein=#6d6a68
  q = p*.09+id*50
  w = q+fbm(q*1.5,4)*(.5,.3,.4)
  a = 1-abs(fbm(w*1.6,5))
  b = 1-abs(fbm(w*4+9,4))
  k = .75*pow(a,14)+.25*pow(b,18)
  color = mix(color*(1+.06*fbm(w*2+3,4)),vein,clamp(k))
  rough = .16+.05*fbm(p*.8,3)
  sss = .5
  radius = (.34,.22,.16)

mat granite color=#8b8681
  v = cellid(p*5+id*50)
  w = cellid(p*9+id*31)
  color = mix(mix(color*(.55+.9*v),#2a2826,step(.8,w)),#c9b3a4,step(w,.22))
  rough = .3+.2*v

mat slate color=#3d4247
  s = fbm(p*(.25,3,.25)+id*50,6)
  color = color*(1+.25*s)
  rough = .6+.12*s
  bump = .05*s+.01*fbm(p*4,3)

mat sandstone color=rgb(.52,.36,.21)
  s = fbm(p*(.05,.7,.05)+id*50,5)
  color = color*(1+.3*s)*(1+.15*fbm(p*14,3))
  rough = .92
  bump = .03*s+.012*fbm(p*12,3)

mat concrete color=rgb(.40,.385,.36)
  m = fbm(p*.12+id*50,6)
  h = smooth(.16,.05,cells(p*1.1))
  color = color*(1+.18*m)*(1-.4*h)
  rough = .82
  bump = .012*fbm(p*2.2,5)-.06*h

mat plaster color=#d9d3c8
  color = color*(1+.05*fbm(p*.05,3))
  rough = .85
  bump = .02*fbm(p*1.2,4)

mat brick color=rgb(.262,.095,.061) mortar=#a39a8c
  s = if(abs(n.x)>.7,p.z,p.x)
  r = floor(p.y/7.5)
  x = s/22.5+.5*(r%2)
  e = min((.5-abs(fract(x)-.5))*22.5,(.5-abs(fract(p.y/7.5)-.5))*7.5)
  k = smooth(.35,.6,e+.12*fbm(p*1.5,4))
  v = cellid((floor(x)*3+.5,r*3+.5,id*50))
  color = mix(mortar,color*(.65+.7*v)*(1+.3*fbm(p*.8,5)),k)
  rough = .9
  bump = .5*k+.05*fbm(p*2,5)

mat terracotta color=rgb(.50,.20,.105)
  m = fbm(p*.3+id*50,5)
  color = color*(1+.14*m)*(1+.1*fbm(p*8,3))
  rough = .85
  bump = .008*fbm(p*5,4)+.02*fbm(p*(.1,1.5,.1),3)

mat clay : terracotta color=rgb(.256,.118,.091)

mat terrazzo color=#cdc6ba
  c = crack(p*.9)
  v = cellid(p*.9)
  k = smooth(.1,.13,c)*step(.3,v)
  chip = mix(mix(#8a4b38,#e9e2d4,step(.5,v)),#4b5350,step(.8,v))
  color = mix(color*(1+.05*fbm(p,4)),chip*(1+.1*fbm(p*3,3)),k)
  rough = .22+.05*fbm(p,3)

mat asphalt color=rgb(.085,.078,.07)
  v = cellid(p*1.6)
  c = crack(p*1.6)
  color = color*(.6+1*v)
  rough = .85
  bump = .12*smooth(0,.35,c)+.03*fbm(p*4,4)

mat gravel color=#8d857a
  v = cellid(p*.7)
  color = color*(.5+.9*v)*(1+.2*fbm(p*3,4))*smooth(0,.25,crack(p*.7))
  rough = .9
  bump = .5*smooth(0,.6,crack(p*.7))+.04*fbm(p*2,4)

mat sand color=rgb(.44,.35,.22)
  color = color*(.8+.4*cellid(p*22))*(1+.1*fbm(p*.3,4))
  rough = .95
  bump = .012*fbm(p*14,3)+.15*fbm(p*(.05,.05,.3),3)

mat snow color=rgb(.87,.88,.9)
  rough = .8
  sss = .8
  radius = (1,1.2,1.5)
  bump = .1*fbm(p*.4,5)+.01*fbm(p*12,3)

mat chalk : plaster color=#e6e3dc

// ---- Glazed and fired.

mat stoneware color=#d8cfbf speck=1
  s = cells(p*3.1)
  dot1 = (1-smooth(.06,.14,s))*step(.55,cellid(p*3.1))*speck
  color = color*(1+.07*fbm(p*.25,3))*(1-.75*dot1)
  rough = .4
  coat = 1
  coatrough = .05+.05*fbm(p*.7+9,3)
  bump = .012*fbm(p*.6,2)+.0015*fbm(p*5,2)

mat porcelain : stoneware color=rgb(.745,.745,.723) speck=0
mat enamel : stoneware color=#e4e6e4 speck=0

mat celadon color=rgb(.36,.46,.38)
  m = fbm(p*.4+id*50,4)
  color = color*(1+.12*m)
  rough = .3
  coat = 1
  coatrough = .04+.04*fbm(p*.7+9,3)
  bump = .02*fbm(p*.5,2)

mat raku color=#b9b3a8
  c = crack(p*.7+.12*fbm(p*2,3))
  l = smooth(.05,.01,c)
  color = mix(color*(1+.1*fbm(p*.4,4)),#15120f,l*.85)
  rough = .4
  coat = 1
  coatrough = .06+.05*fbm(p*.7+9,3)
  bump = .01*fbm(p*.6,2)-.004*l

mat tile color=#dfe3e0 size=10 grout=#9c968b
  s = if(abs(n.y)>.7,(p.x,p.z),if(abs(n.x)>.7,(p.z,p.y),(p.x,p.y)))
  g = (.5-abs(fract(s.x/size)-.5),.5-abs(fract(s.y/size)-.5))
  k = smooth(.1,.16,min(g.x,g.y)*size)
  color = mix(grout,color*(1+.04*fbm(p*.2,3)),k)
  rough = mix(.9,.3,k)
  coat = k
  coatrough = .05
  bump = .1*k+.01*fbm(p*.4,2)

// ---- Metal. Reflectance at normal incidence, from measured n and k.

mat metal color=rgb(.67,.64,.60) gloss=.22
  metal = 1
  rough = gloss+.05*fbm(p*2+id*50,3)

mat steel : metal
mat iron : metal color=rgb(.53,.51,.49) gloss=.4
mat aluminium : metal color=rgb(.91,.92,.92) gloss=.3
mat aluminum : aluminium
mat chrome : metal color=rgb(.55,.556,.554) gloss=.03
mat silver : metal color=rgb(.97,.96,.94) gloss=.14
mat gold : metal color=rgb(1,.77,.34) gloss=.16
mat brass : metal color=rgb(.91,.778,.423) gloss=.24
mat bronze : metal color=rgb(.72,.50,.28) gloss=.32
mat copper : metal color=rgb(.93,.62,.52) gloss=.22
mat nickel : metal color=rgb(.70,.64,.56) gloss=.16
mat tin : metal color=rgb(.72,.70,.66) gloss=.36
mat zinc : metal color=rgb(.80,.84,.86) gloss=.45
mat titanium : metal color=rgb(.62,.58,.54) gloss=.35
mat lead : metal color=rgb(.55,.55,.58) gloss=.55

mat castiron color=rgb(.027,.026,.026)
  color = color*(1+.2*fbm(p*2,4))
  rough = .55+.08*fbm(p*3,3)
  bump = .012*fbm(p*6,4)

mat rust color=rgb(.181,.057,.017)
  m = fbm(p*.8+id*50,6)
  color = mix(color*(1+.4*m),rgb(.33,.12,.035),smooth(0,.6,m))
  rough = .92
  bump = .03*m+.01*fbm(p*7,4)

// ---- Clear things. tint is the colour of white light after depth cm.

mat glass
  color = #ffffff
  clear = 1
  rough = 0
  ior = 1.52
  tint = rgb(.93,.97,.95)
  depth = 8
  rank = 2

mat bottle : glass
  tint = rgb(.12,.42,.10)
  depth = .5

mat amber : glass
  tint = rgb(.75,.28,.02)
  depth = .5

mat crystal : glass
  ior = 1.6
  tint = rgb(.98,.98,.98)

mat window : glass
  thin = 1

mat ice : glass
  ior = 1.31
  tint = rgb(.93,.98,1)
  depth = 40
  bump = .02*fbm(p*.7,3)

mat water
  color = #ffffff
  clear = 1
  rough = 0
  ior = 1.333
  tint = rgb(.985,.995,1)
  depth = 60

mat coffee : water
  tint = rgb(.42,.13,.03)
  depth = .5

mat tea : water
  tint = rgb(.78,.57,.29)
  depth = .5

mat wine : water
  ior = 1.34
  tint = rgb(.55,.03,.05)
  depth = .5

mat whitewine : water
  tint = rgb(.97,.93,.68)
  depth = 3

mat beer : water
  tint = rgb(.92,.66,.16)
  depth = 3

mat whisky : water
  ior = 1.36
  tint = rgb(.90,.52,.08)
  depth = 2

mat cola : water
  tint = rgb(.35,.09,.02)
  depth = .5

mat honey : water
  ior = 1.49
  tint = rgb(.90,.52,.06)
  depth = .5

mat syrup : water
  ior = 1.455
  tint = rgb(.78,.29,.03)
  depth = .5

mat oil : water
  ior = 1.47
  tint = rgb(.93,.88,.36)
  depth = 3

mat ink : water
  tint = rgb(.02,.03,.12)
  depth = .02

mat milk color=rgb(.86,.85,.78)
  rough = .08
  ior = 1.348
  sss = 1
  radius = (.6,.35,.15)

mat juice color=rgb(.85,.38,.03)
  rough = .08
  ior = 1.345
  sss = 1
  radius = (.5,.22,.05)

// ---- Cloth: crossing threads in uv, count per cm.

mat cloth color=#b5a992 count=9 thick=1
  q = uv*count
  over = (floor(q.x)+floor(q.y))%2
  g = (abs(fract(q.x)-.5),abs(fract(q.y)-.5))
  h = if(over,(1-3*g.x*g.x)*(1-1.6*g.y*g.y),(1-3*g.y*g.y)*(1-1.6*g.x*g.x))
  slub = fbm((q.x*.05,q.y*1.0,0),3)*(1-over)+fbm((q.x*1.0,q.y*.05,7),3)*over
  color = color*(.55+.5*h)*(1+.2*slub)
  rough = .85
  spec = .4
  sheen = .4
  bump = .25*thick*h/count

mat linen : cloth color=#cbbd9f
mat cotton : cloth color=#dcd8cf count=22
mat canvas : cloth color=#c2b493 count=7
mat denim : cloth color=rgb(.06,.085,.135) count=16
mat wool : cloth color=#8d8376 count=4 thick=1.6
  sheen = 1
mat silk : cloth color=#c9bfae count=50
  rough = .35
  spec = 1
  aniso = .6
mat velvet color=#5a1a24
  color = color*(1+.12*fbm(p*.6,4))
  rough = .9
  spec = .2
  sheen = 1.6
mat felt color=#5e6b52
  color = color*(1+.14*fbm(p*3,5))
  rough = .95
  spec = .2
  sheen = .9
  bump = .02*fbm(p*8,4)
mat carpet color=#8b7a66
  v = cellid(p*2.2)
  color = color*(.6+.6*v)*smooth(0,.3,crack(p*2.2))
  rough = .95
  spec = .1
  sheen = .8
  bump = .2*smooth(0,.6,crack(p*2.2))

mat leather color=rgb(.16,.08,.045)
  c = crack(p*4+.2*fbm(p*3,2))
  color = color*(1+.2*fbm(p*.5+id*50,4))*(.75+.25*smooth(0,.3,c))
  rough = .42+.1*fbm(p*1.3,3)
  bump = .02*smooth(0,.4,c)+.02*fbm(p*.8,3)

mat suede color=rgb(.156,.096,.052)
  color = color*(1+.25*fbm(p*.7+id*50,6))
  rough = .95
  spec = .15
  sheen = .8

// ---- Paper, paint, plastic and the like.

mat paper color=rgb(.80,.82,.84)
  color = color*(1+.02*fbm(p*3,5))
  rough = .8
  through = .1
  bump = .0015*fbm(p*12,4)

mat card color=rgb(.38,.25,.145)
  color = color*(1+.08*fbm(p*(.6,.6,3),5))
  rough = .85
  bump = .002*fbm(p*8,4)

mat plastic color=#c9c4ba
  rough = .45+.04*fbm(p*1.5,3)
  bump = .0012*fbm(p*14,2)

mat glossy : plastic
  rough = .12+.03*fbm(p*.8,3)
  bump = .004*fbm(p*.6,2)

mat rubber color=rgb(.025,.025,.025)
  color = color*(1+.15*fbm(p,4))
  rough = .7
  bump = .002*fbm(p*9,3)

mat wax color=#efe4cf
  rough = .35
  sss = .9
  radius = (1.2,.7,.4)

mat soap color=#d9d8c4
  rough = .3+.08*fbm(p*.9,4)
  sss = .8
  radius = (.5,.4,.3)
  bump = .02*fbm(p*.6,3)

mat paint color=#a9b7ba
  rough = .4+.05*fbm(p*.8,3)
  bump = .004*fbm(p*3,4)

mat lacquer color=#7a1712
  rough = .4
  coat = 1
  coatrough = .03
  bump = .003*fbm(p*.7,2)

mat wallpaper color=#c8c5b4 print=#a4a893
  a = abs(fract(p.x/6)-.5)
  color = mix(color,print,smooth(.13,.12,a))*(1+.03*fbm(p*2,4))
  rough = .8
  bump = .003*fbm(p*7,3)

// ---- Treatments, for any material.

// Traces of use on everything that is not declared clean.
mod everyday k=1
  smudge = fbm(p*.45+id*40,4)
  rough = clamp(rough*(1+.22*k*smudge)+.015*k,.01,1)

mod clean

mod wet k=.8
  m = smooth(.35,.65,.5+.5*fbm(p*.25+5,4)+(k-.5))
  color = color*(1-.4*m)
  coat = max(coat,m)
  coatrough = mix(coatrough,.02,m)
  bump = bump*(1-.8*m)

mod dusty k=.5
  m = clamp(n.y)*smooth(.2,.8,.5+.5*fbm(p*.6+3,5)+(k-.5))*k
  color = mix(color,rgb(.42,.38,.33),m)
  rough = mix(rough,.95,m)
  coat = coat*(1-m)
  metal = metal*(1-m)

mod worn k=.5
  m = smooth(.1,.5,fbm(p*.7+id*20,6)+k-.5)
  color = color*(1+.25*m)
  rough = clamp(rough+.2*m*(1-rough))
  coat = coat*(1-.7*m)
  bump = bump+.004*fbm(p*5,4)*m

mod scratched k=.5
  s = smooth(.985,1,1-abs(fbm(p*(1.1,.4,.7)+9,2)))+smooth(.99,1,1-abs(fbm(p*(.3,1.2,.9)+31,2)))
  rough = clamp(rough+.25*s*k)
  bump = bump-.004*s*k

mod stained k=.5 stain=#5a3f26
  m = smooth(.1,.45,fbm(p*.22+id*30,6)+k-.6)*(.6+.4*fbm(p*.8,4))
  color = mix(color,color*stain*2.2,m*.8)
  rough = clamp(rough+.1*m)

mod frosted k=.5
  rough = max(rough,.25+.3*k+.05*fbm(p*3,3))
  coatrough = max(coatrough,.3+.3*k)
  bump = bump+.003*fbm(p*16,3)

mod polished
  rough = rough*.35
  coatrough = coatrough*.5
  bump = bump*.35

mod brushed k=.7
  s = fbm(p*(.15,30,30),4)
  aniso = k
  rough = clamp(rough+.08*s+.05)
  bump = bump+.0006*s

mod cracked k=.5
  c = crack(p*.35+.25*fbm(p*.9,4))
  l = smooth(.03+.05*k,.01,c)
  color = color*(1-.7*l)
  rough = mix(rough,.9,l)
  coat = coat*(1-l)
  bump = bump-.12*l*k

mod oily k=.5
  m = smooth(.3,.7,.5+.5*fbm(p*.4+id*20,5)+(k-.5))
  color = color*(1-.25*m)
  coat = max(coat,m*.8)
  coatrough = mix(coatrough,.12+.08*fbm(p*2,3),m)

mod fingerprints k=.5
  m = smooth(.25,.6,fbm(p*.4+id*60,3)+k-.4)
  s = .5+.5*sin(len(p.x,p.y+p.z)*130+6*fbm(p*1.5,3))
  rough = clamp(rough+.12*m*s*k+.05*m*k)
  coatrough = clamp(coatrough+.12*m*s*k+.05*m*k)

mod mossy k=.5
  m = smooth(.35,.65,.5+.5*fbm(p*.3+id*20,6)+(k-.5)+.35*n.y)
  color = mix(color,rgb(.075,.12,.02)*(1+.6*fbm(p*3,4)),m)
  rough = mix(rough,.95,m)
  coat = coat*(1-m)
  metal = metal*(1-m)
  sheen = mix(sheen,.7,m)
  bump = mix(bump,.12*fbm(p*4,4),m)

mod snowy k=.5
  m = smooth(.45,.6,n.y+.25*fbm(p*.5+id*20,5)+.6*(k-.5))
  color = mix(color,rgb(.87,.88,.9),m)
  rough = mix(rough,.8,m)
  coat = coat*(1-m)
  metal = metal*(1-m)
  bump = mix(bump,.05*fbm(p*2,5),m)

mod rusty k=.5
  m = smooth(-.1,.2,fbm(p*.5+id*20,7)+(k-.5))
  r = fbm(p*2,6)
  color = mix(color,mix(rgb(.13,.04,.015),rgb(.32,.12,.035),smooth(-.4,.5,r)),m)
  metal = metal*(1-m)
  rough = mix(rough,.92,m)
  coat = coat*(1-m)
  bump = bump+.02*m*r

mod patina k=.6
  m = smooth(-.1,.25,fbm(p*.35+id*20,7)+(k-.5))
  color = mix(color*(1-.3*k),rgb(.18,.38,.30)*(1+.3*fbm(p*2,5)),m)
  metal = metal*(1-m)
  rough = mix(rough,.9,m)
  bump = bump+.012*m*fbm(p*3,5)
