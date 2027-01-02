// A field of sunflowers in the last light, all facing the same way; one of them near and sharp.
land smooth(500,2500,-p.z)*14*sfbm((p.x,0,p.z)*.0007,2)+max(0,-p.z-1500)*.009 grass
hero = sunflower h 166 r 9 stage .56 at 21,0,-290 turn -12 tilt .55*sin(t*1.45)+.25*sin(t*2.15+1.2),0,.62*sin(t*1.25+.7)+.28*sin(t*1.9)
sow sunflower stage if(rnd()<.1,.1...18,.48...94) every 58 vary .24 face -4 sway .75 where smooth(410,490,-p.z) to 180m
wind 1 left
sun 5.5 around -106
sky partly
sound wind 22% soft
sound bees 35% near soft
sound lark 25% far soft
look kodak ev -.65 contrast .98 grain .12 white 5400K
shot 6s 85mm f4.5 from 0,180,0 on 0,146,-1200 focus 21,166,-288 still
