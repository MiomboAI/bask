// The logo: an E of the three colours that lie over each other in film.
//   em look scenes/logo.em --size 1680x540 --spp 48 -o logo.png
def plate c=#fff w=12 up=0 down=0 : glass
  extrude 0,-1.5-up 3.5,-1.5-up 3.5,-1.5 w-1.5,-1.5 w-.93,-1.39 w-.44,-1.06 w-.11,-.57 w,0 w-.11,.57 w-.44,1.06 w-.93,1.39 w-1.5,1.5 3.5,1.5 3.5,1.5+down 0,1.5+down height .9 round .12 glass tint c depth .9
def mark
  plate c=rgb(.99,.77,.05) down=1.5 at -6,0,-4.5
  plate c=rgb(.92,.22,.68) up=1.5 down=1.5 w=9.75 at -6,.91,0
  plate c=rgb(.18,.72,.95) up=1.5 at -6,0,4.5
shot 1s 85mm f16 from 23,227,30 to 23,227,30 on 23,74,0 ev .3
  void
  sun up 33 around -125
  sky clear
  table paper clean
  mark at 0,0
  text "emulsion" 7.4 depth .02 flat matte #1b1714 at 31,-1.1
