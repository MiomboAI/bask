// Six close looks from morning to night.
music piano strings calm warm tempo 72
look kodak
fade in 2s
fade out 3s

// Lamps of houses and yards, most of them faint, a few on masts.
def houselight
  bulb 45..95 lumens 4*24^(rnd()^2) kelvin 1950..3300 at 0,220+1500*rnd()^5,0

// Open water and, 5 km off, a low coast with trees and a village.
def coast
  land 2500*smooth(0,60000,-132000-p.x+30000*sfbm((p.x,0,p.z)*.00002,4))*smooth(75000,40000,abs(p.z+530000)+30000*sfbm((p.x,0,p.z)*.00003+3,3))*(1+.7*sfbm((p.x,0,p.z)*.00006,4)) rockface wet 60 at 0,-700,0
  sea
  sow _crown high 500..1300 turning 0 every 1700 vary .6 sway 0 to 9000m where smooth(60,460,p.y)*smooth(-.05,.12,sfbm((p.x,0,p.z)*.00007+5,3))*step(100000,len(p.x,p.z))
  for i 9
    houselight at -166000+11000*rnd(-1,1)*rnd()^2,-474000-20000*rnd()
  for i 5
    houselight at -178000+32000*rnd(-1,1),-480000-24000*rnd()

shot 4s 100mm f5.6 on mug close up 36 focus 70
  kitchen
  mug with coffee 72%
    pour coffee in mug after -1 for 6 rate 18
    steam on mug
shot 5s 100mm f11 on watch.face up 48 fill 62% orbit 12
  study
  watch turn 25
  notebook at 15,-9 turn 60
  pen at 6,3.5 turn 38
shot 5s 85mm f4 on t fill 52% up 8 ev .7
  garden
  t = tumbler misted 8 with soda 74%
    drop 4 ice_cube after -3
  lemon half at 8,4
  mint at -9,-3 turn 12
shot 4s 100mm f8 on d close up 16
  cardtable #2c5a3c
    d = drop 5 dice over .4 from 16
    stack 6 coin at 5,-5
  light back left soft
shot 5s 85mm f5.6 on p.head fill 24% up 24 left orbit 10
  den
  p = turntable
shot 6s 50mm f2 from 0,900,0 on -700,1260,-9000 push 3% roll .4
  coast
  wind 3.5 back
  moon 10 back
  sky torn .7
  look contrast .7 black #030508 halation .1 ev .1
  title "good night" serif 2.5..5.5s
