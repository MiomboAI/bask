// Everyday things in their real sizes.

def table w=150 d=90 h=74 : oak
  box w,3.2,d round .25 at 0,h-3.2,0
  for i 4
    box 6,h-3.2,6 round .4 at (i%2-.5)*(w-14),0,(floor(i/2)-.5)*(d-14)

def mug h=9.6 r=4.1 : stoneware
  lathe 0,0 r*.6,0 r*.8,.15 r*.94,h*.09 r,h*.28 r*.99,h*.65 r*1.03,h shell .38 smooth
  tube r*.93,h*.8,0 r+1.7,h*.83,0 r+3,h*.62,0 r+2.7,h*.36,0 r*.93,h*.24,0 radius .52

def tumbler h=11 r=3.7 : glass
  lathe 0,0 r*.86,0 r*.88,.3 r,h shell .28 round .25

def plate r=13 : stoneware
  lathe 0,0 r*.55,0 r*.6,.5 r*.72,1 r,2.3 shell .42 round .5

def bowl r=8 h=6.5 : stoneware
  lathe 0,0 r*.45,0 r*.5,.5 r*.82,h*.45 r,h shell .42 smooth
