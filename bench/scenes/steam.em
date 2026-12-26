// Moving vapour lit from behind, dark surround.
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
table wood color=#3b2a20
  bowl with water 80%
  vapor 14,20,14 clamp(sfbm((p.x*.25,p.y*.16-t*1.4,p.z*.25),4)*1.6+.1)*smooth(20,4,p.y)*smooth(7,2,len(p.x,p.z)) thick .09 at 0,4,0
light back left
camera 60mm f2.8 on bowl fill .7 up 12
void
