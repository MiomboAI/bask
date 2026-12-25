// Materials. p is the point on the object in cm, id a random number per
// object; bump and displace are heights in cm.

mat matte color=#b9b2a6
  rough = .75

mat wood color=#9a6b42 grain=1 gloss=.42
  q = (p+(id*71,id*37,id*53))*grain
  a = (q.y*.9+fbm(q*(.02,.1,.1),3)*1.4+3, q.z*.28+fbm(q*(.03,.12,.12)+7,3)*1.2)
  r = fract(len(a)*1.6)
  late = smooth(.35,.9,r)*(1-smooth(.92,1,r))
  fibre = fbm(q*(.5,9,9),4)
  pore = smooth(.28,.6,fbm(q*(.9,16,16)+31,3))
  tone = fbm(q*(.05,.3,.3)+3,3)
  color = color*(1-.38*late)*(1+.16*tone+.1*fibre)*(1-.45*pore)
  rough = gloss+.12*fibre+.2*pore+.06*tone
  bump = .0035*fibre-.006*pore-.003*late

mat oak : wood color=#b08a5b
mat walnut : wood color=#5d3f2b
mat pine : wood color=#c9a26b grain=.7

mat stoneware color=#d8cfbf speck=1
  s = cells(p*3.1)
  dot1 = (1-smooth(.06,.14,s))*step(.55,cellid(p*3.1))*speck
  color = color*(1+.07*fbm(p*.25,3))*(1-.75*dot1)
  rough = .4
  coat = 1
  coatrough = .05+.05*fbm(p*.7+9,3)
  bump = .012*fbm(p*.6,2)+.0015*fbm(p*5,2)

mat porcelain : stoneware color=#ebe8e0 speck=0

mat glass
  color = #ffffff
  clear = 1
  rough = 0
  ior = 1.52
  tint = rgb(.93,.97,.95)
  depth = 8
  rank = 2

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

mat steel gloss=.22
  color = rgb(.56,.55,.53)
  metal = 1
  rough = gloss+.05*fbm(p*2,3)

mat gold : steel
  color = rgb(1,.77,.34)

mat plaster color=#d9d3c8
  color = color*(1+.05*fbm(p*.05,3))
  rough = .85
  bump = .02*fbm(p*1.2,4)

mat wax color=#efe4cf
  rough = .35
  sss = .9
  radius = (1.2,.7,.4)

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
