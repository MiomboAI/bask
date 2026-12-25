// Everyday things in their real sizes.

// --- Furniture

def table w=150 d=90 h=74 : oak
  box w,3.2,d round .25 at 0,h-3.2,0
  for i 4
    box 6,h-3.2,6 round .4 at (i%2-.5)*(w-14),0,(floor(i/2)-.5)*(d-14)

// --- Tableware

def mug h=9.6 r=4.1 : stoneware
  lathe 0,0 r*.6,0 r*.8,.15 r*.94,h*.09 r,h*.28 r*.99,h*.65 r*1.03,h shell .38 smooth
  tube r*.93,h*.8,0 r+1.7,h*.83,0 r+3,h*.62,0 r+2.7,h*.36,0 r*.93,h*.24,0 radius .62 flat .62

def cup h=6.2 r=4.5 : porcelain
  lathe 0,.3 r*.4,.3 r*.44,0 r*.5,0 r*.54,.45 r*.8,h*.3 r*.95,h*.62 r,h shell .26 smooth
  tube r*.86,h*.78,0 r+1.2,h*.88,0 r+2.2,h*.64,0 r+1.5,h*.36,0 r*.74,h*.3,0 radius .44 flat .5

def espresso_cup : porcelain
  cup 5.4 3.2

def saucer r=7.6 : porcelain
  lathe 0,.3 r*.38,.3 r*.42,0 r*.48,0 r*.5,.4 r*.75,.9 r,2 shell .34 smooth

def plate r=13 : stoneware
  lathe 0,.25 r*.5,.25 r*.54,0 r*.6,0 r*.63,.4 r*.73,1 r,2.2 shell .42 smooth

def bowl r=8 h=6.5 : stoneware
  lathe 0,.35 r*.38,.35 r*.42,0 r*.48,0 r*.52,.6 r*.82,h*.45 r,h shell .42 smooth

def jug h=16 r=5.2 : porcelain
  lathe 0,0 r*.7,0 r*.86,.3 r,h*.25 r*.94,h*.5 r*.66,h*.78 r*.76,h shell .36 smooth warp (p.x*(1-.42*smooth(h*.8,h,p.y)*clamp(-p.x/r)),p.y+.5*smooth(h*.8,h,p.y)*clamp(-p.x/r),p.z*(1-.3*smooth(h*.8,h,p.y)*clamp(-p.x/r)))
  tube r*.68,h*.86,0 r+2.2,h*.88,0 r+3,h*.62,0 r*.96,h*.26,0 radius .6 flat .6

// --- Glass

def tumbler h=11 r=3.7 : glass
  lathe 0,0 r*.86,0 r*.88,.3 r,h shell .28 round .25

def wineglass h=21.5 r=4.2 : glass
  lathe 0,.1 r*.7,.02 r*.86,.08 r*.84,.2 r*.4,.42 .75,1 .37,2.2 .33,h*.36 .5,h*.42 r*.42,h*.455 r*.82,h*.53 r,h*.65 r*.95,h*.82 r*.8,h r*.79-.06,h+.03 r*.79-.12,h r*.93-.06,h*.82 r-.12,h*.65 r*.81-.1,h*.535 r*.4,h*.475 0,h*.46 smooth
