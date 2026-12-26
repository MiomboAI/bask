// Glazed ceramic, wood and a drink under soft studio light.
mod everyday
mat wood color=#9a6b42
  q = p+(id*71,id*37,id*53)
  a = (q.y*.9+sfbm(q*(.02,.1,.1),3)*1.4+3, q.z*.28+sfbm(q*(.03,.12,.12)+7,3)*1.2)
  r = fract(len(a)*1.6)
  late = smooth(.35,.9,r)*(1-smooth(.92,1,r))
  fibre = sfbm(q*(.5,9,9),4)
  color = color*(1-.38*late)*(1+.1*fibre)
  rough = .42+.12*fibre
  bump = .0035*fibre-.003*late
mat stoneware color=#d8cfbf
  color = color*(1+.07*sfbm(p*.25,3))
  rough = .4
  coat = 1
  coatrough = .05+.05*sfbm(p*.7+9,3)
  bump = .012*sfbm(p*.6,2)+.0015*sfbm(p*5,2)
mat water
  color = #fff
  clear = 1
  rough = 0
  ior = 1.333
  tint = rgb(.985,.995,1)
  depth = 60
mat coffee : water
  tint = rgb(.42,.13,.03)
  depth = .5
table wood color=#5d3f2b
  mug with coffee 85%
  plate behind mug
light left high
light back right -1 warm
camera 85mm f2.8 on mug close push 10%
void
