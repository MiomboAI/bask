// Three plates of coloured glass on paper in the sun. Where they lie over each
// other, their colours mix as those of the layers in film do.
def plate c=#fff w=12 up=0 down=0 : glass
  extrude 0,-1.5-up 3.5,-1.5-up 3.5,-1.5 w-1.5,-1.5 w-.93,-1.39 w-.44,-1.06 w-.11,-.57 w,0 w-.11,.57 w-.44,1.06 w-.93,1.39 w-1.5,1.5 3.5,1.5 3.5,1.5+down 0,1.5+down height .9 round .12 glass tint c depth .9
def mark
  plate c=rgb(.99,.77,.05) down=1.5 at -6,0,-4.5
  plate c=rgb(.92,.22,.68) up=1.5 down=1.5 w=9.75 at -6,.91,0
  plate c=rgb(.18,.72,.95) up=1.5 at -6,0,4.5
shot 4s 85mm f8 on mark up 58 fill 58% orbit 14
  void
  sun up 33 around -125
  sky clear
  table paper
  mark
