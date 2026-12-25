// Food.

mat pancake_skin brown=1
  // Browned where it lay in the pan: flat top and bottom, with a darker rim
  // that wanders; the sides stay pale.
  edge = fbm(p*(.5,0,.5)+3,4)
  r = len(p.x,p.z)
  up = p.y+.1*edge+.05*fbm(p*2,3)
  top = smooth(.93,1.12,up)*brown
  rim = top*smooth(1.2,1.0,up)
  mottle = fbm(p*(1.6,.4,1.6),5)
  crumb = rgb(.82,.60,.27)*(1+.06*fbm(p*3,3))
  crust = rgb(.42,.165,.038)*(1+.22*mottle-.45*rim)
  color = mix(crumb,crust,top)
  rough = mix(.8,.5,top)
  sss = mix(.75,.35,top)
  radius = (.32,.17,.07)
  pores = smooth(.32,.12,cells(p*(3.2,4,3.2)))*step(.55,cellid(p*(3.2,4,3.2)))*smooth(.25,.45,p.y)*smooth(1.0,.85,p.y)
  displace = .16*fbm(p*(.3,.2,.3),3)+.02*fbm(p*2.2,3)-.12*pores
  bump = .004*fbm(p*14,4)

def pancake r=5.6..6.2 h=1.25..1.4 : pancake_skin
  lathe 0,0 r*.86,0 r*.97,h*.2 r,h*.45 r*.985,h*.72 r*.9,h*.95 r*.6,h r*.25,h*1.01 0,h*1.01 smooth
