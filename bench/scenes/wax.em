// Light inside solids, lit by a small warm lamp.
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
mat wax color=#efe4cf
  rough = .35
  sss = .9
  radius = (1.2,.7,.4)
table wood color=#8a6a4a
  cyl 3 9 wax
  ball 2.6 wax color=#c43a2a left cyl
  box 4 wax color=#e8dcc0 right cyl
  bulb .5 lumens 60 kelvin 1900 front cyl gap 2
camera 60mm f2.8 on cyl fill .8 push 5%
void
