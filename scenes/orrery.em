// An orrery: planets on brass arms that turn around the sun.
film 1280x720
def hoop r w=.8 h=.4 : brass brushed
  lathe r,0 r+w,0 r+w,h r,h r,0 round .06
  ring 90 radius r+w*.5 box .05,.02,w*.5 ebony at 0,h,0
// Each arm turns on a sleeve of its own around the post.
def arm r h w : brass polished
  cyl w h-.3 hole w-.35 at 0,.9,0
  tube w*.9,h,0 r*.5,h+.4,0 r,h,0 r,h+2,0 radius .18
  cyl .8 .4 at r,h+2,0
cyl 46 3 slate polished
  hoop 42
  hoop 30
  hoop 18
  group at 0,0
    cyl .5 12.2 brass at 0,.85,0
    bulb 3 lumens 900 kelvin 2100 at 0,14,0
    gear 40 6 .5 bore .18 turn t*20
    gear 20 3 .5 at 9,0 turn 9-t*40
    gear 30 4.5 .5 at -10.5,0 turn -t*26.667
    group turn t*24
      arm 15 7 .9
      ball 1.9 crystal at 15,9.4,0
    group turn 130+t*14
      arm 25 5 1.3
      ball 2.8 marble at 25,7.4,0
    group turn 250+t*9
      arm 36 3 1.7
      ball 3.4 glass color #7ab at 36,5.4,0
look moody
light back high soft -1
shot 4s 50mm from 0,24,95 on gear orbit 20
shot 4s 85mm f2 on ball close follow
shot 4s 35mm from 30,50,70 on gear pull
