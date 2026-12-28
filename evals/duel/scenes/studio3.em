look digital grain 0
void
floor = box 2200,60,1400 round 0 at 0,-60,0 matte color=rgb(0.14,0.15,0.18) clean
wall = box 2200,700,60 round 0 at 0,0,-730 matte color=rgb(0.14,0.15,0.18) clean
ring = tube 55*cos(u*2*pi),18,55*sin(u*2*pi) radius 18 at -94.187,27.928,-8.163 tilt 28,0 turn -15 metal color=rgb(0.72,0.76,0.82) gloss=0.2 clean
orb = ball 45 at 35,0,15 lacquer color=rgb(0.62,0.06,0.08) clean
post = cyl 28 85 round 0 at 118,0,-25 crystal clean
panel 260,160 nits 3000 kelvin 5500 hidden at 296.973,320.561,350.188 tilt 42.014,0 turn 141.99
panel 120,300 nits 1500 kelvin 7600 hidden at -286.107,112.223,-340.884 tilt 26.036,0 turn -42.059
shot 1s 50mm f8 still from 260,300,690 to 8,34,0
