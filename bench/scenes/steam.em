// Moving vapour lit from behind, dark surround.
mod everyday
table wood color=#3b2a20
  bowl with water 80%
  vapor 14,20,14 clamp(fbm((p.x*.25,p.y*.16-t*1.4,p.z*.25),4)*1.6+.1)*smooth(20,4,p.y)*smooth(7,2,len(p.x,p.z)) thick .09 at 0,4,0
light back left
camera 60mm f2.8 on bowl fill .7 up 12
