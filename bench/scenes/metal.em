// Sharp and blurred reflections, moving fast enough to smear.
mod everyday
mat plaster color=#d9d3c8
  color = color*(1+.05*sfbm(p*.05,3))
  rough = .85
  bump = .02*sfbm(p*1.2,4)
mat steel gloss=.22
  color = rgb(.56,.55,.53)
  metal = 1
  rough = gloss+.05*sfbm(p*2,3)
mat gold : steel
  color = rgb(1,.77,.34)
table plaster color=#3a3c40
  ball 4 gold gloss .08 at osc(1)*3,0
  cyl 3 7 steel gloss .3 left
  box 6 steel gloss .02 right turn t*90
light left strip
light right high soft cool -1
camera 60mm f4 on ball cyl box fill .8
void
