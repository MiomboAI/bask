// Sunflowers in the wind, behind a pane with rain on it. Written by GPT-6.3-Astra. Full size needs --spp 8.
ground grass bare
rainpane 19 12 thick 1.28 runs 3.35 wind -6 big .44 greasy .86 detail 3 seed 88 at 0,136,0
tree 540 at -149,0,-850
bush h 147 at 113,0,-265
gust = .83*sin(t*2.65)+.2*sin(t*5.2+1)+.34*sin(t*3.8+2)
group at -11,0,-109 tilt gust*.86
  sunflower h 144 r 11
group at 24,0,-175 tilt .75*gust+.32*sin(t*3.3+.4)
  sunflower h 138 r 9 turn 22
sun 42 around -57
sky clear
look digital grain .16 ev -.56 contrast 1.4 white 5700K
sound rain muffled 10
sound rain -13 right
shot 5.5s 95mm f12 from 0,142.34,24 on 0,142.74,0 focus 24.12 still
