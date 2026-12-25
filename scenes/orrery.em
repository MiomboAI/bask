film 1280x720
def hoop r w=.8 h=.4 : brass brushed
  lathe r,0 r+w,0 r+w,h r,h r,0 round .06
  ring 90 radius r+w*.5 box .05,.02,w*.5 ebony at 0,h,0
def gear r n h=.5 : brass
  cyl r h
  ring n radius r+.1 box .3,h,.5
def arm r h : brass polished
  cyl .8 h+.6
  tube 0,h,0 r*.5,h+.4,0 r,h,0 r,h+2,0 radius .18
  cyl .8 .4 at r,h+2,0
cyl 46 3 slate polished
  hoop 42
  hoop 30
  hoop 18
  group at 0,0
    cyl .5 13 brass
    bulb 3 lumens 900 kelvin 2100 at 0,14,0
    gear 6 40 turn t*20
    gear 3 20 at 9.1,0 turn -t*40
    gear 4.5 30 at -10.6,0 turn -t*27
    group turn t*24
      arm 15 7
      ball 1.9 crystal at 15,9.4,0
    group turn 130+t*14
      arm 25 5
      ball 2.8 marble at 25,7.4,0
    group turn 250+t*9
      arm 36 3
      ball 3.4 glass color #7ab at 36,5.4,0
look moody
light back high soft -1
shot 4s 50mm from 0,24,95 on gear orbit 20
shot 4s 85mm f2 on ball close follow
shot 4s 35mm from 30,50,70 on gear pull
