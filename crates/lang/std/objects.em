// Everyday things in their real sizes.

// --- Furniture

// A plain dining table on four legs, with crumbs and fine scratches from use.
def table w=150 d=90 h=74 : oak
  for i 4
    box 6,h-3.2,6 round .4 at (i%2-.5)*(w-14),0,(floor(i/2)-.5)*(d-14)
  top = box w,3.2,d round .25 used at 0,h-3.2,0
  traces 30 breadcrumb on top
  traces 80 dustfleck on top radius 26
  traces 14 lint on top radius 26

// A garden table: boards screwed to three beams, so that rain runs off between
// them.
def gardentable w=170 d=90 h=74 : planks
  n = floor(d/9.8)
  top = group
    for i n
      box w,2.4,9.2 round .22 planks board 40 seam 0 at 0,h-2.4+rnd(-.03,0),((i+.5)/n-.5)*d turn rnd(-.08,.08)
  for j 3
    x = (j-1)*(w/2-20)-if(j==1,7,0)
    box 7,4,d-6 at x,h-6.4,0
    for i n
      _screw at x+rnd(-1,1),h-.06,((i+.5)/n-.5)*d+rnd(-1,1)
  for i 4
    box 7,h-6.4,7 round .3 at (i%2-.5)*(w-40),0,(floor(i/2)-.5)*(d-20)
  traces 4 dryleaf on top radius 22
  traces 60 soilcrumb on top radius 26

// Head of a screw, let in a little, with dirt around it.
def _screw kinds=3 : steel color=#9a948a rough=.58 worn=1
  disc .47 matte color rgb(.03,.024,.018) at 0,.058,0
  cyl .37 .075 round .02 seg 20
  for i 2
    box .44,.01,.09 matte color #0b0a09 at 0,.07,0 turn i*90+rnd(0,40)

// A table for games: cloth in a frame of wood. The cloth has a nap: fibres
// stand up from it, which one sees around what lies in the middle.
def cardtable w=100 d=100 h=74 : felt
  top = box w-8,1,d-8 at 0,h-1,0
  for i 4
    a = i%2
    box if(a,w,d),2.6,4.6 round .7 walnut used at if(a,0,(i-1)*(w/2-2.2)),h-1.6,if(a,(i-2)*(d/2-2.2),0) turn if(a,0,90)
    box 5,h-1.6,5 round .5 walnut at (a-.5)*(w-8),0,(floor(i/2)-.5)*(d-8)
  traces 700 _nap on top radius 5
  traces 9 lint on top radius 8
  traces 30 dustfleck on top radius 14

def _nap kinds=9
  blades 34 .24 width .0045 radius .34 lean 76 curl 40 seg 3 thin 1 through .6

// --- Tableware

// A mug with a handle. `mug with coffee 85%` fills it.
def mug h=9.6 r=4.1 : stoneware
  lathe 0,.12 r*.5,.12 r*.55,0 r*.72,0 r*.8,.12 r*.94,h*.09 r,h*.28 r*.99,h*.65 r*1.03,h shell .38 smooth
  tube r*1.1,h*.8,0,1.3 r*1.22,h*.825,0,1.1 r+1.7,h*.84,0,1.03 r+2.75,h*.7,0,1.05 r+2.95,h*.53,0,1.02 r+2.35,h*.34,0,.94 r*1.2,h*.245,0,1 r*1.07,h*.21,0,1.2 radius 1 flat .5

// A cup for tea or coffee, wide at the top, with a handle.
def cup h=6.2 r=4.5 : porcelain
  lathe 0,.3 r*.4,.3 r*.44,0 r*.5,0 r*.54,.45 r*.8,h*.3 r*.95,h*.62 r,h shell .26 smooth
  tube r*.97,h*.78,0 r+1.2,h*.88,0 r+2.2,h*.64,0 r+1.5,h*.36,0 r*.81,h*.31,0 radius .44 flat .5

// A cup for an espresso.
def espresso_cup : porcelain
  cup 5.4 3.2

// What a cup stands on.
def saucer r=7.6 : porcelain
  lathe 0,.3 r*.38,.3 r*.42,0 r*.48,0 r*.5,.4 r*.75,.9 r,2 shell .34 smooth

// A dinner plate, `r` its radius.
def plate r=13.5 : stoneware
  lathe 0,.3 r*.52,.3 r*.55,0 r*.6,0 r*.62,.3 r*.7,.42 r*.77,.85 r*.84,1.35 r,2 shell .42 smooth

// A round bowl for soup, cereal or fruit.
def bowl r=8 h=6.5 : stoneware
  lathe 0,.35 r*.38,.35 r*.42,0 r*.48,0 r*.52,.6 r*.82,h*.45 r,h shell .42 smooth

// A jug with a lip and a handle, for milk or water.
def jug h=16 r=5.2 : porcelain
  lathe 0,0 r*.7,0 r*.86,.3 r,h*.25 r*.94,h*.5 r*.66,h*.78 r*.76,h shell .36 smooth warp (p.x*(1-.42*smooth(h*.8,h,p.y)*clamp(-p.x/r)),p.y+.5*smooth(h*.8,h,p.y)*clamp(-p.x/r),p.z*(1-.3*smooth(h*.8,h,p.y)*clamp(-p.x/r)))
  tube r*.79,h*.86,0,1.05 r+1.9,h*.91,0,.85 r+3,h*.66,0,.74 r+1.6,h*.40,0,.76 r*1.07,h*.28,0,1.05 radius .8 flat .62

// --- Glass

// A straight drinking glass with a thick bottom. `tumbler with water 70%` fills
// it.
def tumbler h=10.5 r=3.7 : glass
  lathe 0,.12 r*.55,.05 r*.72,0 r*.78,.12 r*.81,.5 r,h r-.23,h r*.81-.33,1.4 r*.7-.33,1.05 0,.95 round .11

// A wine glass; `wineglass with wine 40%` fills it. Foot and stem are solid;
// the bowl on them is an egg cut off at the rim, a wall of even thickness: what
// is seen through it stays where it is, and all bending of light happens at its
// sides and in the drop at its bottom.
def wineglass h=21.5 r=4.2 : crystal
  lathe 0,.12 r*.8,.02 r*.86,.06 .34+(r*.84-.34)*exp(-20*u*u)+.8*exp((u*u-1)*h*1.29),.1+h*.444*u*u 0,h*.443
  lathe r*sin(2.215*u),h*(.65-cos(2.215*u)*(.395-.197*cos(2.215*u)/sqrt(cos(2.215*u)^2+.12))) shell .09

// A glass to taste whisky from: a tulip on a short heavy foot, narrow at the rim
// so that it holds the scent. `tasting_glass with whisky 9%` is a drop left over.
def tasting_glass h=11.5 r=3.3 : crystal
  lathe 0,.27 r*.3,.24 r*.49,.1 r*.56,0 r*.61,.04 r*.65,.2 r*.66,.5 r*.63,.95 r*.55,h*.13 r*.48,h*.17 r*.45,h*.19 r*.56,h*.23 0,h*.262 smooth
  lathe r*.47,h*.2 r*.69,h*.258 r*.835,h*.303 r*.93,h*.352 r*.98,h*.4 r,h*.465 r*.99,h*.517 r*.957,h*.574 r*.9,h*.635 r*.84,h*.696 r*.76,h*.84 r*.715,h shell .13 smooth

// --- Cutlery

// A tablespoon lying on its back.
def spoon : steel polished
  extrude 0,-9.86 1.34,-9.25 2.1,-7.3 2,-5.2 1.15,-3.7 .47,-2.8 .41,0 .6,4 .95,8 .8,9.55 0,9.96 -.8,9.55 -.95,8 -.6,4 -.41,0 -.47,-2.8 -1.15,-3.7 -2,-5.2 -2.1,-7.3 -1.34,-9.25 height .17 round .07 smooth warp (p.x,p.y+1.1*min(p.x*p.x/5+(p.z+6.6)*(p.z+6.6)/11.9,1)+.35*smooth(-4,-1,p.z)-1.2*smooth(-1,9.8,p.z)-.22*p.x*p.x*smooth(-1,3,p.z),p.z)

// A table fork, lying there.
def fork : steel polished
  extrude .78,-9.85 1.08,-9.85 1.22,-5.6 1.17,-4.4 .8,-3.5 .43,-2.6 .39,0 .55,4 .93,8.3 .92,8.9 .8,9.4 .59,9.75 .31,9.95 -.31,9.95 -.59,9.75 -.8,9.4 -.92,8.9 -.93,8.3 -.55,4 -.39,0 -.43,-2.6 -.8,-3.5 -1.17,-4.4 -1.22,-5.6 -1.08,-9.85 -.78,-9.85 -.73,-5.5 -.62,-5.25 -.51,-5.5 -.46,-9.85 -.16,-9.85 -.11,-5.5 0,-5.25 .11,-5.5 .16,-9.85 .46,-9.85 .51,-5.5 .62,-5.25 .73,-5.5 height .2 round .07 corner .3 warp (p.x,p.y+.09*min(p.z+6.4,0)*min(p.z+6.4,0)+1.35*smooth(-6.4,-1.5,p.z)-1.2*smooth(-1,9.8,p.z)+p.x*p.x*(.10*smooth(-2,-4.5,p.z)-.22*smooth(-1,3,p.z)),p.z)

// A table knife with a handle of steel.
def knife : steel polished
  extrude -.75,-10.8 -.3,-11 .4,-10.2 .85,-8.4 .9,-1.4 .55,-.6 .5,.2 -.5,.2 -.75,-.8 -.8,-8 height .2 corner .4 warp (p.x,.32+(p.y-.1)*(1.08-.95*smooth(-.4,.95,p.x)*smooth(0,-1.5,p.z)),p.z)
  tube 0,.32,0 0,.36,2,.62 0,.36,7,.72 0,.34,10.4,.7 radius .52 flat .62

// --- Table linen

// A cloth napkin: a square folded twice, its layers not quite in line.
def napkin w=17..19 d=17..19 : linen
  k = rnd()*50
  m = w*.5
  band m-.3,.12 0,.1 -m+.5,.12 -m+.05,.27 -m+.5,.42 0,.36 m-.9,.4 m-.35,.56 m-.8,.7 0,.66 -m+.8,.7 -m+.4,.87 -m+.9,1 0,.98 m-.6,.94 width d thick .13 smooth warp (p.x+.35*sfbm((p.z*.12,p.y*.8,k),2),p.y*(1+.35*sfbm((p.x*.1,k,p.z*.1),2))+.12*(1+sfbm((p.x*.25,k,p.z*.25),3))*p.y,p.z+.5*sfbm((p.x*.1,p.y*1.3,k+9),2))

// --- Candles

// Ivory wax. Light goes far in it, blue less far than the rest: cream where the
// flame is near, amber further down. All colours are scattered after the same
// `way` in cm, so what glows inside is even: otherwise every beam would come out
// in a hue of its own. A dye swallows its share each time: a red candle glows
// red, and the longer the `way`, the further down (`candle red way 1.2`).
mat candlewax h=10 r=3.6 kind=0 deep=1 way=.36 color=rgb(.90,.825,.67)
  stock = .9,1,3
  left = 1-(4.097+4.209*color-(9.592+41.68*color+17.71*color^2)^.5)^2
  radius = way*left/(1.9-color+3.5*(color-.8)^2)
  d = len(p.x,p.z)
  a = atan(p.z,p.x)*r
  pool = step(d,r-.5)*step(h-1.3*deep,p.y)
  // The flame has made the rim wet, here further down than there.
  wet = smooth(h-1-.5*sfbm((a*.5,kind,1),2),h-.35,p.y)*smooth(-.23,.37,sfbm((a*.35,kind+5,p.y*.6),2))*(1-pool)
  c = floor(a/2.1)
  run = step(.72,cellid((c+.5,3,kind)))*smooth(.55,.1,abs(a-(c+.5)*2.1)+.12*sfbm(p*.6+kind,2))*smooth(0,1.5,p.y-h*(.95-.8*cellid((c+.5,7,kind))))
  // Molten it is clearer and deeper in colour.
  color = mix(color*(1+.03*sfbm(p*.3,3)),color^1.4,pool)
  rough = mix(mix(.42+.1*sfbm(p*.9,3),.13,wet),.02,pool)
  coat = max(pool,.9*wet)
  coatrough = mix(.10,.02,pool)
  sss = 1
  displace = (.07*sfbm(p*.22+kind,2)+.012*sfbm(p*1.6+kind,3)*(1-.7*wet)+.15*run)*(1-pool)

// The flame of a candle, `h` high. Around the wick there is only vapour yet, a
// dark dome; soot glows yellow above it, and dimly down both its sides, and a
// blue hem burns around the foot. It stands still, until a breath of air comes
// by and makes it flicker for a moment. `lean .1` bends it over by a tenth.
def flame h=3.1 draught=1 lean=0 :
  gust = draught*smooth(.06,.24,wobble(.5))
  s = h*(1+.02*draught*wobble(1.3)+.4*gust*wobble(5))
  over = lean+.06*draught*wobble(.8)+.5*gust*wobble(3.1)
  vapor h*.55,h*1.25,h*.4 smooth(1,.62,len(p.x-over*p.y*p.y/h,p.z)/(h*.31*sqrt(max(p.y/s,.0001))*pow(max(1-p.y/s,.0001),1.15)))*(.0004+smooth(.8,1.25,len(len(p.x-over*p.y*p.y/h,p.z)/(h*.065),(p.y/s-.03)/.26))^2*(.04*smooth(0,.1,p.y/s)+pow(smooth(.10,.42,p.y/s),1.6)))*step(p.y,s) thick 1.2 dark 1 nits 34000*(1+.04*draught*wobble(3.4)+.5*gust*wobble(6)) kelvin 1880
  vapor h*.4,h*.4,h*.4 smooth(.045,.012,abs(len(p.x,p.z)-h*.30*sqrt(max(p.y/h,.0001))*pow(max(1-p.y/h,.0001),1.15)))*smooth(0,.05,p.y/h)*smooth(.30,.08,p.y/h) thick .2 dark 1 nits 39 color rgb(.16,.36,1)

// The cotton of a wick `long` cm: soaked with wax at its foot, charred further up.
// As long as it burns (`lit`), embers sit at its end.
mat _wick long=1.2 lit=1 color=rgb(.013,.010,.008)
  threads = sfbm(p*(16,5,16),3)
  rags = sfbm(p*(7,9,7),3)
  burnt = smooth(.24,.50,uv.y+.16*rags)
  end = lit*smooth(long-.35,long-.08,uv.y+.10*rags)
  crumbs = sfbm(p*12+3,2)
  color = mix(mix(rgb(.62,.47,.27),rgb(.10,.035,.012),smooth(0,.55,burnt)),mix(color,rgb(.055,.048,.043),smooth(.12,.5,threads)),smooth(.45,1,burnt))
  rough = mix(.3,1,burnt)
  spec = mix(.5,.1,burnt)
  bump = .03*threads+.05*rags*burnt
  displace = burnt*(.016*sfbm(p*13+7,2)+.010*end)
  glow = end*(rgb(1,.17,.01)*(30+420*smooth(.10,.32,crumbs))+rgb(1,.24,.03)*800*smooth(.30,.46,crumbs))

// A thick candle, or `candle red`. It burns by itself and lights what is around
// it; `lit 0` puts it out. Burnt down a little: a thin uneven rim, low where it
// ran over, around a clear pool that lies `deep` below it. Its `wick` stands so
// high above that and has `bend` cm to one side. The flame burns `high`, 3
// to 4 as a rule, and leans over a little (`lean .1`). All in cm. A candle that is
// `tall 16` has the flame of any other.
def candle h=8..12 r=3.2..3.7 lit=1 deep=1 wick=.95 bend=.26 thick=.05 lean=0 high=0 tall=0 : candlewax
  k = rnd()*50
  low = rnd()*6.28
  wax = if(tall,tall,h)
  y = wax-deep
  c = thick*20
  drop = .5*bend^2/wick
  // Molten wax climbs up the wick a little.
  lathe 0,0 r-.1,0 r,.12 r,wax-.8 r-.01,wax-.25 r-.06,wax-.04 r-.16,wax r-.27,wax-.07*deep r-.37,wax-.3*deep r-.48,wax-.7*deep r-.7,wax-.94*deep r-1,y .4*c,y .22*c,y+.012*c .14*c,y+.04*c .10*c,y+.085*c .075*c,y+.12*c 0,y+.12*c smooth h wax r r deep deep kind k warp (p.x,p.y+deep*smooth(y,wax-.2*deep,p.y)*step(.5,len(p.x,p.z))*(.36*sfbm((atan(p.z,p.x)*1.3,k,0),3)-.42*smooth(.55,1,cos(atan(p.z,p.x)-low))),p.z)
  // The wick is twisted from three strands.
  for i 3
    a = i*120deg
    tube .02+bend*u^3+.7*thick*sin(u*20+a),y-.1+(wick+.1)*u-drop*u^4,.04*u+.7*thick*cos(u*20+a) radius thick _wick lit lit long wick+.15+.42*bend^2/(wick+.55*bend)
  own = rnd(3.1,3.6)
  if lit
    flame if(high,high,own) lean lean at .08,y+.3*wick,.02

// --- Kitchen

// A round teapot with lid, handle and spout, out of which it pours and steams.
def teapot h=11 r=7.2 : porcelain
  lathe 0,.3 r*.55,.3 r*.6,0 r*.66,0 r*.7,.4 r*.97,h*.3 r,h*.48 r*.8,h*.8 r*.52,h*.93 r*.5,h*.97 smooth
  lathe r*.55,h*.94 r*.56,h r*.42,h*1.07 r*.16,h*1.12 r*.1,h*1.15 r*.17,h*1.2 r*.12,h*1.25 0,h*1.26 smooth
  tube r*.8,h*.34,0,1.7 r*1.28,h*.46,0,1.15 r*1.5,h*.74,0,.8 r*1.76,h*.96,0,.62 radius 1
  mouth = disc .47 matte color rgb(.02,.02,.02) tilt 0,-52 at r*1.81,h*.995,0
  tube -r*.78,h*.76,0 -r*1.2,h*.92,0 -r*1.6,h*.7,0 -r*1.5,h*.38,0 -r*.93,h*.24,0 radius .8 flat .6

// A pour-over kettle: a cone drawn from sheet, its foot rolled in, a long thin
// spout that flares out of its side, and an open grip. That sits on a strap,
// bent once, whose plate is riveted to the body. Steam finds its way out where
// a def names a `mouth`: here the spout and a hole in the lid.
def kettle h=13 r=7.5 : steel brushed
  lathe 0,.1 r*.93,.1 r*.95,0 r*.985,.04 r,.16 r*.995,.3 r*.975,.36 r*.98,.5 r*.965,h*.2 r*.735,h*.86 r*.72,h*.885 r*.715,h*.905 r*.70,h*.915 r*.685,h*.905 r*.68,h*.88 r*.68,h*.8 0,h*.8 smooth round .06
  lathe 0,h*.86 r*.655,h*.86 r*.665,h*.885 r*.662,h*.91 r*.645,h*.922 r*.2,h*.955 r*.13,h*.962 smooth round .03
  lathe r*.13,h*.958 r*.12,h*.966 r*.1,h*1.02 r*.2,h*1.05 r*.205,h*1.12 r*.17,h*1.14 0,h*1.145 smooth steel polished
  // The rims are turned bright.
  lathe r*.72,h*.880 r*.723,h*.893 r*.712,h*.912 r*.70,h*.917 r*.686,h*.908 smooth steel polished
  lathe r*.966,.02 r*.99,.05 r*1.003,.16 r*.997,.3 r*.978,.355 smooth steel polished
  mouth = cyl .16 .03 matte color rgb(.01,.01,.01) at r*.38,h*.938,r*.1
  tube r*.86,h*.165,0,1.75 r*.965,h*.165,0,1.42 r*1.05,h*.165,0,1.12 r*1.2,h*.172,0,.95 r*1.42,h*.21,0,.8 r*1.56,h*.33,0,.7 r*1.64,h*.6,0,.58 r*1.77,h*.86,0,.5 r*1.95,h*.925,0,.46 r*2.1,h*.905,0,.44 radius .6
  cyl .44 .9 hole .35 round .03 tilt 0,-101 at r*2.08,h*.91,0
  mouth = disc .37 matte color rgb(.01,.01,.01) tilt 0,-101 at r*2.17,h*.892,0
  // The plate lies against the cone, bent round it.
  k = r*.23/(h*.66)
  y = h*.665
  b = r*.735+k*(h*.86-y)
  box .16,2.7,2.1 round .07 warp (-(b+.06-p.x-k*p.y)*cos(p.z/b),y+p.y,(b+.06-p.x-k*p.y)*sin(p.z/b))
  for i 2
    ball .27 steel polished scale .42,1,1 at -(b+.13-k*.6)*cos(.57/b),y+.33,(i*2-1)*.57
  band -b+k*1.2-.16,y+1.2 -b+k*2.4-.16,y+2.4 -b+k*3-.2,y+3 -b+.35,y+3.55 -b-.2,y+3.95 -b-1.1,y+4.08 -b-3.4,y+4.08 width 1.35 thick .2 smooth
  box .5,.34,1.56 round .04 matte color rgb(.008,.008,.008) at -b-2.32,y+3.91,0
  tube -b-2.2,y+4.08,0,.92 -b-2.7,y+4.12,0,1.04 -b-4.0,y+3.75,0,1.1 -b-5.3,y+2.7,0,1.17 -b-6.1,y+.6,0,1.2 -b-6.2,y-1.9,0,1.12 -b-6.05,y-3.4,0,1.0 radius 1 flat .7 plastic color rgb(.022,.022,.023) rough .5

// Lettering wrapped around a body of radius r.
def _wraptext words="FRAGILE" high=1 r=4 : matte
  text words high depth .012 serif color rgb(.05,.03,.02) warp ((r+p.z)*sin(p.x/r),p.y,(r+p.z)*cos(p.x/r))

// An engraving of a house on a hill, a fine line around it, and where a drop
// ran down when it was poured last.
mat label h=9 w=10 color=rgb(.70,.665,.57) : paper
  x = uv.x-1.5*w-.03
  z = -uv.y
  y = z-h*.16
  edge = min(abs(abs(x)-w*.5+.35),abs(abs(z)-h*.5+.35))
  hill = -.75+.35*sin(x*.9+1)+.12*sfbm((x*1.3,2,1),3)
  house = max(step(abs(x-.35),.62)*step(y,.35),step(abs(x-.35)+(y-.35)*.8,.75)*step(.3,y),step(abs(x+.75),.22)*step(y,.95),step(abs(x+.75)*2.2+(y-.95),.55)*step(.9,y))*step(hill,y)
  ground = step(y,hill)*step(-1.35,y)*step(abs(x),2.6-.5*abs(y+.9))
  hatch = max(ground*step(fract(y*11+.5*sfbm((x*2,y*2,3),2)),.25+.35*fbm(p*1.4,3)),house*step(fract(y*13),.62),step(abs(y-hill),.018)*step(abs(x),2.6))
  drip = smooth(.10,.05,abs(x-w*.31-.06*sfbm((z*.8,1,1),2)))*step(-h*.32,z)*smooth(-h*.32,-h*.29,z)
  ink = max(step(edge,.022),.8*hatch)
  color = mix(color*(1+.07*sfbm(p*.6+id*9,3)-.10*smooth(.5,0,min(w*.5-abs(x),h*.5-abs(z)))),rgb(.13,.075,.035),ink)*mix((1,1,1),(.62,.22,.20),.75*drip)

// What is seen of wine through dark glass.
mat _darkwine color=rgb(.010,.002,.002)
  rough = 1
  spec = 0

mat _capsule color=rgb(.115,.010,.012)
  stock = 2,3,20
  a = atan(p.z,p.x)
  fold = ridge((a*2.6,p.y*.5,id*9),3)
  rough = .42+.1*sfbm(p*3,2)
  metal = .55
  bump = .06*fold+.012*sfbm(p*7,3)

// A bottle of wine, opened and begun: `say` is on its label, `full` is how much
// is left in it.
def bottle h=30 r=3.75 say="Beaumont" full=.60 kinds=9 : bottle
  lathe 0,1.6 r*.45,1.2 r*.8,.06 r*.93,.1 r,.7 r,1.2 r,h*.55 r,h*.58 r*.93,h*.655 r*.52,h*.735 r*.385,h*.79 r*.365,h*.95 r*.40,h*.955 r*.40,h*.985 r*.36,h shell .32 smooth
  if full>.7
    lathe 0,2 r-.4,1.6 r-.3,2.2 r-.3,h*.58 r*.93-.3,h*.655 r*.52-.28,h*.735 r*.385-.3,h*.79 r*.365-.3,h*.985 0,h*.985 _darkwine smooth
  else
    lathe 0,2 r-.4,1.6 r-.3,2.2 r-.3,h*full 0,h*full _darkwine
  lathe r*.40,h*.795 r*.40,h*.80 r*.382,h*.86 r*.378,h*.925 r*.37,h*.925 _capsule
  group turn -26..26
    band (r+.02)*cos(2.75*u+.196),(r+.02)*sin(2.75*u+.196) width r*2.75 thick .018 label h h*.30 warp p*(1+.03*smooth(.35,0,abs(atan(p.y,p.x)-.2))*smooth(h*.09,h*.15,p.z)*(1,1,0)) tilt 90,0 at 0,h*.32,0
    _wraptext say r*.27 r+.03 at 0,h*.262,0
    _wraptext "GRAND VIN  -  1998" r*.105 r+.03 at 0,h*.237,0
    _wraptext "MIS EN BOUTEILLE AU DOMAINE" r*.058 r+.03 at 0,h*.212,0
    _wraptext "750 ML   PRODUCE OF FRANCE   13% VOL" r*.050 r+.03 at 0,h*.194,0

// Punched from bark: one tan all over, drawn out along the bark's years, with
// the dark pores that run through it. The end that stood in the wine is red.
mat _drawncork color=rgb(.50,.31,.165)
  stock = .2,.5,2
  pits = smooth(.25,.6,spots((p.x*1.3,p.y*2.8,p.z*1.3)+id*30,3))
  years = sfbm((p.x*2.4,p.y*.2,p.z*.35)+id*9,3)
  wet = smooth(-1.65,-1.95,p.y+.12*sfbm(p*4,3))
  color = mix(color*(1+.22*years+.14*sfbm(p*7,3))*(1-.7*pits),rgb(.17,.028,.045),.85*wet)
  rough = .88
  bump = .012*sfbm(p*8,3)-.05*pits

// The cork of a wine bottle, drawn; it lies where it rolled to.
def cork : _drawncork
  cyl 1.18 4.6 round .12 seg 40 warp (p.x*(1+.05*smooth(3.4,1.2,p.y)),p.y-2.3,p.z*(1+.05*smooth(3.4,1.2,p.y))) tilt 90,0

// A brown bottle, closed with a crown cap. `say` is on its label.
def beer_bottle say="Pilsner" : amber
  bottle 23 3.05 say amber
  extrude 1.42*(1+.045*cos(u*132))*cos(u*6.2832),1.42*(1+.045*cos(u*132))*sin(u*6.2832) height .55 round .12 tin color rgb(.55,.40,.10) at 0,22.55,0

// A glass milk bottle with a wide neck, empty until something is said to be in
// it: `milk_bottle with milk 80%`.
def milk_bottle h=22 r=4.3 : glass
  lathe 0,.5 r*.7,.3 r*.8,0 r*.93,.08 r,.8 r,h*.55 r*.86,h*.68 r*.5,h*.83 r*.47,h*.94 r*.54,h*.955 r*.54,h*.99 r*.5,h shell .35 smooth

// A glass jar with a lid of steel; `lid 0` leaves it open.
def jar h=13 r=4.6 lid=1 : glass
  lathe 0,.4 r*.75,.25 r*.84,0 r*.95,.1 r,.7 r,h*.74 r*.9,h*.83 r*.8,h*.86 r*.8,h shell .3 smooth
  if lid
    lathe r*.8,h*.885 r*.89,h*.885 r*.89,h*1.02 r*.84,h*1.035 r*.74,h*1.025 0,h*1.025 round .12 steel brushed

// A chopping board with the marks of knives.
def board w=38 d=25 h=2.1 : maple scratched .4
  box w,h,d round .5

// A frying pan of cast iron with a long handle.
def pan r=14 : castiron
  lathe 0,.1 r*.76,.1 r*.8,0 r*.84,.2 r*.93,2.2 r,4.4 shell .34 smooth
  tube r*.95,3.6,0,1 r+3,4.6,0,.85 r+12,6.6,0,1.25 r+17,6.7,0,1.3 radius 1 flat .42
  for i 2
    ball .4 steel at r+1.6,4.3,(i-.5)*1.1 scale 1,.6,1

// A cooking pot with two handles and a lid; `lid 0` leaves it open.
def pot r=10 h=13 lid=1 : enamel color rgb(.04,.09,.085)
  lathe 0,0 r*.93,0 r,.5 r,h shell .35 round .3
  for i 2
    tube 0,h*.8,-2.6 2.2,h*.8,-2 2.6,h*.8,0 2.2,h*.8,2 0,h*.8,2.6 radius .65 at (i-.5)*2*(r-.2),0,0 turn i*180+180
  if lid
    lathe r+.15,h r+.15,h+.3 r*.9,h+1.1 r*.4,h+2 .7,h+2.2 .6,h+2.9 1.5,h+3.4 1.4,h+4 0,h+4.2 round .15 smooth

def _whisk_up : steel polished
  for i 5
    tube 2.9*sin(u*6.2832)*(1+.4*cos(u*6.2832)),5.6-5.4*cos(u*6.2832),0 radius .07 turn i*36
  tube 0,10,0 0,12,0,.62 0,21,0,.8 0,23,0,.6 radius .5

// A wire whisk, lying there.
def whisk : steel polished
  _whisk_up tilt 82,0

// A wooden tray with a rim and two brass handles.
def tray w=44 d=30 : walnut
  box w,1,d round .25
  for i 2
    box w,3.4,1 round .3 at 0,.4,(i-.5)*(d-1)
    box 1,3.4,d round .3 at (i-.5)*(w-1),.4,0
    tube 0,3.2,-4 .4,5.2,-3 .4,5.2,3 0,3.2,4 radius .45 brass at (i-.5)*(w-1),0,0

// Woven stripes: a broad one between two thin ones, near both ends.
mat towel color=#ddd6c6 stripe=rgb(.10,.17,.28) : linen
  s = abs(abs(uv.y)-12.4)
  color = mix(color,color*stripe*1.7,max(smooth(.62,.56,s),smooth(.14,.08,abs(s-1))))

// A striped kitchen towel, folded.
def tea_towel cloth=towel : cloth
  napkin 21..23 32..36 cloth

// A vase with a narrow neck. `bunch 9 tulip in vase` puts flowers into it.
def vase h=24 r=7 : stoneware
  lathe 0,.2 r*.45,.2 r*.5,0 r*.55,0 r*.62,.4 r,h*.4 r*.8,h*.66 r*.36,h*.86 r*.34,h*.92 r*.5,h shell .4 smooth

// A slim candle in a stick, burning; `lit 0` puts it out.
def candlestick h=16 lit=1 : brass
  lathe 0,.3 4,.3 4.3,0 4.6,.1 4.5,.5 2.6,1.1 1,1.9 .6,3 .75,h*.35 1.3,h*.45 .7,h*.55 .55,h*.82 .8,h*.9 1.7,h*.94 1.7,h*.97 1.15,h*.98 1.15,h 0,h smooth
  candle 17..20 1.05 lit at 0,h-.6,0

// One round of what a basket is woven from.
def wicker_hoop r=10 w=.2 y=.27 i=0 : rattan
  tube (r+w*sin(u*150.8+i*3.1416))*cos(u*6.2832),y,(r+w*sin(u*150.8+i*3.1416))*sin(u*6.2832) radius .27

// Honey-brown cane, as baskets and chairs are woven from.
mat rattan color=rgb(.40,.235,.10)
  stock = .5,2.5,8
  color = color*(1+.3*sfbm((uv.y*.5,uv.x,id*30),4))
  rough = .55
  bump = .01*sfbm((uv.y*.4,uv.x*7,2),3)

// A round basket with a handle across, empty: put things in it.
def basket r=11 h=12 : rattan
  n = floor(h/.56)
  for i n
    wicker_hoop r*(.82+.18*i/n) .2 .35+i*.55 i%2
  for i 24
    tube r*.8,.2,0 r*.92,h*.5,0 r*1.0,h*.98,0 radius .2 turn i*15
  cyl r*.82 .5
  for i 2
    tube (r*1.01+.22*sin(u*132+i*3.1416))*cos(u*6.2832),h-.05+.22*cos(u*132+i*3.1416),(r*1.01+.22*sin(u*132+i*3.1416))*sin(u*6.2832) radius .28
  tube -r*.98,h*.4,0 -r*1.05,h,0 -r*.75,h*1.75,0 0,h*2.1,0 r*.75,h*1.75,0 r*1.05,h,0 r*.98,h*.4,0 radius .55
