// --- Books and paper

// The cut edges of many sheets, grey for the gaps between them.
mat pages color=rgb(.56,.51,.40) edge=.012
  stock = .8,.6,2
  side = 1-abs(n.y)
  l = sfbm((p.x*.15,p.y/edge,p.z*.15),3)
  // Leaves in bundles, some thumbed more than others; dust on the top edge.
  bundle = sfbm((p.x*.05,p.y*6+.25*sfbm(p*.4,2),p.z*.05+id*30),3)
  color = color*(1+side*(.17*l+.22*bundle))*(1+.05*sfbm(p*.3,3))*mix((1,1,1),(.84,.82,.80),smooth(-.5,-.9,n.z))
  rough = .85
  bump = .004*l+.012*bundle*side

mat bookcloth color=rgb(.055,.10,.13) foil=rgb(.91,.72,.35) w=13 d=20
  stock = .8,1.5,4
  x = abs(abs(p.x)-w*.5+1.3)
  z = abs(abs(p.z)-d*.5+1.3)
  frame = max(smooth(.05,.03,x)*step(abs(p.z),d*.5-1.26),smooth(.05,.03,z)*step(abs(p.x),w*.5-1.26))
  bar = smooth(.05,.03,abs(abs(p.z)-d*.28))*step(p.x,-w*.5+.2)
  gilt = max(frame*step(.7,n.y),bar)*smooth(-.45,-.2,sfbm(p*3,4))
  weave = sin(p.x*170)*sin(p.z*170)*step(.5,abs(n.y))
  rub = smooth(.3,.9,.45*sfbm(p*.7+id*30,4)+.7*smooth(.45,.02,min(w*.5-abs(p.x),d*.5-abs(p.z))))
  color = mix(color*(1+.12*weave)*(1+.5*rub),foil,gilt)
  metal = gilt
  rough = mix(.75,.25,gilt)
  sheen = .3*(1-gilt)
  bump = .002*weave-.006*gilt

def _title say="A" high=1 : gold
  text say high depth .012 flat serif

// Bound in cloth, read before: the boards stand out beyond the pages, the
// upper one no longer closes, a few leaves have slipped.
def book w=13 d=20 h=2.2..3.6 cover=bookcloth say=""
  k = floor(rnd()*5)
  box w-.8,h-.54,d-.7 pages at -.05,.27,0 round .01 warp (p.x-.35*(1-4*(p.y/(h-.54)-.5)*(p.y/(h-.54)-.5))+.2,p.y,p.z)
  for i 3
    box w-.9,.014,d-.7 pages at .02..0.1,h*(.2..0.8),-.05..0.05
  box w,.27,d cover w w d d round .07 warp (p.x,p.y+.10*smooth(.45,.15,abs(p.x+w*.5-.75)),p.z)
  group tilt 0,0,.35..1.1 at -w*.5,h-.27,0
    box w,.27,d cover w w d d round .07 at w*.5,0,0 warp (p.x,p.y-.10*smooth(.45,.15,abs(p.x+w*.5-.75)),p.z)
    group at w*.5+.5,.27,-d*.2
      if say!=""
        _title say w*.075
      else if k<1
        _title "THE LONG WAY" w*.058
      else if k<2
        _title "NORTH WIND" w*.066
      else if k<3
        _title "WINTER LIGHT" w*.060
      else if k<4
        _title "A QUIET SEA" w*.062
      else
        _title "NIGHT TRAINS" w*.060
  band -w*.5+.12,.10 -w*.5-.22,.26 -w*.5-.40,h*.5 -w*.5-.22,h-.26 -w*.5+.12,h-.10 width d thick .2 smooth cover w w d d
  for i 2
    tube -w*.5+.05,.4,0 -w*.5-.12,h*.5,0 -w*.5+.05,h-.4,0 radius .11 cotton color rgb(.42,.05,.04) at 0,0,(i-.5)*(d-.62)

// Print seen from reading distance: words in lines, every letter a little
// block of its own.
mat printed w=21 d=29.7 line=.52 : paper color=rgb(.79,.79,.76)
  x = uv.x-w*.5
  z = uv.y-d*.5
  row = floor(z/line)
  y = fract(z/line)
  letter = floor(x/.17)
  word = step(.18,hash((letter,row)))
  glyph = step(.34,hash((floor(x/.057),floor(y*8),row)))*step(.12,fract(x/.17))
  tall = step(.36,y)*step(y,.74)+step(.18,y)*step(y,.9)*step(.78,hash((letter,row,5)))
  body = step(abs(x),w*.5-.11*w-.2*w*step(.8,hash((row,9)))*step(0,x))*step(abs(z),d*.5-.09*d)*step(.1,hash((row,1)))
  color = mix(color,rgb(.035,.035,.04),min(tall,1)*word*glyph*body)

// A squared-up pile with a few sheets out of line.
def papers h=.8..2 w=21 d=29.7 : paper
  box w,h,d pages edge .011 round .01
  for i 5
    box w,.012,d printed w w d d turn -3..3 at -.5..0.5,h+i*.016,-.5..0.5 warp (p.x,p.y+.02*(i+1)*pow(abs(p.x)/w*2,4)+.05*smooth(9,15,p.z)*sfbm((p.x*.1,i,0),2),p.z)

// Bound in black, rounded corners, held shut by a band.
def notebook w=13 d=21 h=1.5 cover=leather : pages
  extrude -w*.5+.15,-d*.5+.15 w*.5-.15,-d*.5+.15 w*.5-.15,d*.5-.15 -w*.5+.15,d*.5-.15 height h-.2 corner .8 pages at 0,.1,0
  for i 2
    extrude -w*.5,-d*.5 w*.5,-d*.5 w*.5,d*.5 -w*.5,d*.5 height .13 corner .9 round .05 cover color rgb(.016,.015,.015) at 0,i*(h-.13),0
  box .12,h-.02,d-1.9 round .05 cover color rgb(.016,.015,.015) at -w*.5+.03,.01,0
  box .55,h+.07,d+.07 round .03 cotton color rgb(.02,.02,.02) at w*.5-1.5,-.035,0
  band 0,0 .7,.02 1.6,.05 2.3,.04 width .5 thick .03 silk color rgb(.25,.02,.02) smooth turn -80 at -1.5,h*.5,d*.5-.4

def _pen_up color=rgb(.010,.014,.032) : lacquer
  lathe 0,0 .045,.03 .06,.25 .15,.35 .33,1.5 .37,1.62 .37,1.75 round .03 steel polished
  lathe .37,1.75 .47,3.2 .51,5 .52,8.1 color color
  lathe .52,8.1 .56,8.13 .56,8.42 .52,8.45 round .03 steel polished
  lathe .52,8.45 .51,12.6 .46,13.5 .24,13.7 .24,14.4 .2,14.5 0,14.5 round .06 color color
  box .24,4.3,.07 round .03 steel polished at 0,9.3,.66 tilt 1.5,0
  box .24,.35,.55 round .03 steel polished at 0,13.2,.4

def pen color=rgb(.010,.014,.032) : lacquer
  _pen_up color color tilt 90,0

// Six-sided, sharpened: the cone cuts through paint into wood and lead.
mat sharpened : birch color=rgb(.62,.42,.24)
  color = mix(rgb(.03,.03,.032),color*(1+.1*sfbm(p*(9,1,9),3)),step(.12,len(p.x,p.z)))
  rough = mix(.35,.7,step(.12,len(p.x,p.z)))

def _pencil_up long=9..17 paint=rgb(.62,.36,.02) : lacquer
  solid .84,long,.84 max(abs(p.x),abs(p.x)*.5+abs(p.z)*.866)-.36 cut max(len(p.x,p.z)-.19*p.y-.012,p.y-long+.02) inner sharpened color paint res .025

def pencil paint=rgb(.62,.36,.02) : lacquer
  _pencil_up paint paint tilt 90,0

mat acetate color=rgb(.030,.013,.007)
  stock = 1.3,1.6,12
  color = mix(color,rgb(.20,.075,.02),smooth(.05,.4,sfbm(p*.9+id*9,4)))
  rough = .1
  coat = .6
  coatrough = .06

def glasses : acetate
  for i 2
    tube (i*2-1)*3.3+2.5*cos(u*6.2832)+.25*(i*2-1)*sin(u*6.2832),2.2+2*sin(u*6.2832)-.18*sin(u*12.566)*0,0 radius .2 flat .8
    extrude 2.45*cos(u*6.2832)+.25*(i*2-1)*sin(u*6.2832),1.95*sin(u*6.2832) height .13 round .04 glass tilt -90,0 at (i*2-1)*3.3,2.2,-.06
    tube (i*2-1)*5.75,3.1,-.1 (i*2-1)*6.6,3.2,-.35 (i*2-1)*6.9,3.1,-1.2 (i*2-1)*7.1,2.9,-6 (i*2-1)*7,2.4,-10 (i*2-1)*6.6,.2,-14 radius .19 flat .5
  tube -.95,2.75,0 0,3.1,.3 .95,2.75,0 radius .24 flat .7

// --- Screens

// The picture follows the surface, so a display works at any angle.
mat display lit=1 w=7 d=14.6 a=rgb(.02,.08,.35) b=rgb(.75,.16,.10)
  stock = 2.4,5,60
  q = (uv.x/w,uv.y/d,0)
  wash = smooth(-.35,.45,sfbm(q*2.2+3,2)+q.y*.7)
  fold = pow(.5+.5*sin(9*q.x+7*q.y+5*sfbm(q*1.6,2)),3)
  color = rgb(.008,.008,.009)
  rough = .05
  coat = 1
  coatrough = .015
  glow = lit*420*mix(a,b,wash)*(.35+.65*fold)

def phone lit=1 say="9:41" : aluminium color rgb(.10,.10,.11)
  extrude -3.58,-7.35 3.58,-7.35 3.58,7.35 -3.58,7.35 height .78 corner 1.15 round .16
  extrude -3.46,-7.23 3.46,-7.23 3.46,7.23 -3.46,7.23 height .06 corner 1.05 round .05 lacquer color rgb(.004,.004,.005) at 0,.75,0
  extrude -3.3,-7.07 3.3,-7.07 3.3,7.07 -3.3,7.07 height .01 corner .92 display lit lit at 0,.806,0
  if lit>0
    text say 1.15 depth .004 flat light color rgb(.9,.9,.9) glow 700 at 0,.816,-3.7
    text "Thursday 14 May" .3 depth .004 flat color rgb(.9,.9,.9) glow 600 at 0,.816,-5.4

mat anodised color=rgb(.46,.465,.475)
  stock = 2.7,5.1,300
  metal = 1
  rough = .4
  haze = .3
  bump = .0004*sfbm(p*60,2)

def laptop lit=1 open=108 : anodised clean
  extrude -15.2,-10.6 15.2,-10.6 15.2,10.6 -15.2,10.6 height .95 corner 1 round .12
  box 27.6,.02,10.9 plastic color rgb(.02,.02,.021) at 0,.945,-3.6
  for r 5
    for k 14
      box 1.62,.13,1.62 round .05 plastic color rgb(.022,.022,.024) at (k-6.5)*1.95,.955,-7.9+r*1.95
  box 9.4,.13,1.62 round .05 plastic color rgb(.022,.022,.024) at 0,.955,1.75
  box 12.4,.012,7.2 round .005 at 0,.948,6.3
  group tilt open-90,0 at 0,.9,-10.4
    extrude -15.2,0 15.2,0 15.2,.5 -15.2,.5 height 21 corner .12 round .1 at 0,0,-.5
    box 29.6,19.8,.02 lacquer color rgb(.005,.005,.006) at 0,.7,.01
    box 28.4,.01,17.8 display lit lit w 28 d 18 a rgb(.03,.09,.13) b rgb(.62,.33,.14) tilt 90,0 at 0,10.5,.035

// --- Lamps, pictures, boxes

def lamp h=40 lit=1 : enamel color rgb(.014,.045,.038)
  lathe 0,0 8.2,0 8.5,.3 8.3,1 6.5,1.5 1.4,1.75 .8,2.2 .62,2.6 round .1 smooth
  tube 0,2,0 0,h*.55,0 .4,h*.82,.6 3.2,h*.965,3 7.6,h*.93,6.4 9,h*.83,7.4 radius .5 brass
  cyl .7 1.2 brass at 0,2,0
  lathe 8.6,0 7.9,2.6 5.4,6.2 2.7,8 1.4,8.4 1.3,9.6 .9,9.9 shell -.12 smooth at 9,h*.63,7.4
  lathe 8.4,.1 7.6,2.6 5.2,6 2.5,7.8 0,8 paint color rgb(.80,.78,.70) smooth at 9,h*.63,7.4
  if lit
    bulb 2.6 lumens 470 kelvin 2700 at 9,h*.63+1.4,7.4

// Hills behind hills, paler with distance: a quiet print.
mat landscape w=18 h=24 kind=0
  x = uv.x/w-.5
  y = uv.y/h-.5
  far = smooth(.02,0,y-.12-.10*sfbm((x*2,kind,1),4))
  mid = smooth(.012,0,y+.06-.12*sfbm((x*2.4,kind,5),4))
  near = smooth(.008,0,y+.24-.14*sfbm((x*3,kind,9),5))
  sky = mix(rgb(.70,.60,.47),rgb(.36,.46,.52),smooth(-.05,.5,y+.05*sfbm((x*2,y*6,kind),4)))
  disk = smooth(.012,0,len((x-.16)*w/h,y-.28)-.045)
  color = mix(mix(mix(mix(sky,rgb(.82,.72,.56),disk),rgb(.33,.38,.40),far),rgb(.13,.19,.21),mid),rgb(.035,.055,.06),near)
  rough = .8

def picture w=24 h=30 frame=ebony : paper
  for i 2
    box w,1.4,1.8 round .12 frame at 0,i*(h-1.4),0
    box 1.4,h,1.8 round .12 frame at (i-.5)*(w-1.4),0,0
  box w-2,h-2,.3 paper color rgb(.80,.79,.75) at 0,1,-.45
  box w-9,h-10,.04 landscape w w-9 h h-10 kind floor(0..40) at 0,5.6,-.13

// Corrugated board, folded shut and taped.
mat carton w=30 d=22 : card
  tape = step(abs(p.z),2.4)*step(.9,abs(n.y))+step(abs(p.z),2.4)*step(.9,abs(n.x))*step(.72,abs(p.y/20-.5)*2)
  seam = smooth(.12,.03,abs(p.z))*step(.9,abs(n.y))*(1-tape)
  flute = sin(p.x*7.8)*(1-abs(n.x))
  color = mix(color*(1-.5*seam),rgb(.40,.24,.11),.75*tape)
  coat = .5*tape
  coatrough = .15
  bump = bump+.004*flute*(1-tape)+.012*tape
  displace = .15*sfbm(p*.09,2)

def parcel w=30 h=20 d=22 : carton
  box w,h,d round .25 w w d d
  box 9.5,.02,7 round .005 printed w 13 d 11 line .7 turn -4..4 at w*.22,h+.13,-d*.18

// --- Small change and games

mat minted r=1.2 color=rgb(.90,.76,.41) : brass
  d = len(p.x,p.z)
  a = atan(p.z,p.x)
  flat = step(.7,abs(n.y))
  star = smooth(.03,-.03,d-r*(.34+.13*cos(5*a)))
  rays = smooth(-.2,.5,cos(a*30))*smooth(r*.50,r*.56,d)*smooth(r*.76,r*.70,d)
  raised = flat*max(smooth(r-.13,r-.07,d),star,.7*rays)
  worn = smooth(-.1,.5,sfbm(p*2.2+id*40,4))
  color = mix(color*mix((.42,.33,.26),(1,1,1),max(raised,.35*worn)),color,.25)
  rough = mix(.38,.2,raised)
  displace = .035*raised
  bump = .02*sin(a*110)*(1-flat)-.004*scratch(p*3+id*20,2)

def coin r=1.2 color=rgb(.90,.76,.41) : minted
  lathe 0,0 r,0 r,.17 0,.17 round .02 r r color color

def key : iron worn
  tube .95*sin(u*6.2832)*(1+.18*cos(u*18.85)),.16,-3.3+.95*cos(u*6.2832)*(1+.18*cos(u*18.85)) radius .16
  lathe 0,0 .3,.04 .34,.16 .3,.28 .24,.36 .33,.48 .22,.6 .17,4.9 .2,5 .1,5.12 0,5.14 smooth tilt 90,0 at 0,.16,-2.4
  extrude .1,1 .95,1 .95,1.35 .62,1.35 .62,1.6 .95,1.6 .95,2.25 .5,2.25 .5,2 .1,2 height .2 round .03 at 0,.06,0

// Opposite faces add up to seven; the spots are drilled and lacquered.
mat _spots : lacquer color=rgb(.012,.012,.013)
  rough = .34

// Celluloid that went through many hands: hairlines, corners rubbed, no two of
// quite the same white.
mat _ivory : resin
  rim = smooth(3,11,curve)
  hair = scratch(p*1.1+id*50,2,1)
  smear = sfbm(p*.9+id*50,3)
  color = color*(1+(.05,.03,-.02)*(id*2-1))*(1+.05*rim+.05*smear)*(1-.10*hair)
  rough = rough+.10*hair+.05*smear+.16*rim*smooth(-.2,.3,sfbm(p*5,2))
  bump = bump-.0007*hair-.004*rim*smooth(.15,.5,sfbm(p*4+id*9,2))

def dice w=1.6 : _ivory
  s = w*.25
  g = w*.654
  solid w+.1,w+.1,w+.1 boxed(p-(0,w*.5,0),(w*.91,w*.91,w*.91))-w*.045 cut w*.186-min(len(p.x,p.z,p.y-w*.5-g),len(min(len(p.x-s,p.z-s),len(p.x+s,p.z+s)),p.y-w*.5-g*9),len(abs(p.x)-s,min(abs(p.z),abs(abs(p.z)-s)),p.y-w*.5+g),len(min(len(p.y-w*.5-s,p.z-s),len(p.y-w*.5+s,p.z+s)),p.x-g),len(min(len(p.y-w*.5,p.z),len(abs(p.y-w*.5)-s,abs(p.z)-s)),p.x+g),len(min(len(p.x,p.y-w*.5),len(p.x-s,p.y-w*.5-s),len(p.x+s,p.y-w*.5+s)),p.z-g),len(abs(p.x)-s,abs(p.y-w*.5)-s,p.z+g)) inner _spots res .03 turn 0..360

def pawn kinds=1 h=5 : maple
  lathe 0,0 h*.29,0 h*.3,h*.04 h*.27,h*.09 h*.22,h*.14 h*.24,h*.17 h*.13,h*.26 h*.095,h*.5 h*.12,h*.58 h*.2,h*.61 h*.12,h*.65 h*.155,h*.72 h*.175,h*.83 h*.12,h*.95 0,h smooth

def rook kinds=1 h=5.4 : maple
  solid h*.62,h+.2,h*.62 len(p.x,p.z)-h*(.12+.17*smooth(.32,.06,p.y/h)+.07*smooth(.62,.74,p.y/h)+.02*smooth(.03,0,abs(p.y/h-.17))) abs(p.y-h*.5)-h*.5 cut max(h*.135-len(p.x,p.z),min(.16-abs(p.x),h*.3),min(.16-abs(p.z),h*.3))*step(h*.88,p.y)-.02 inner maple res .06

def bishop kinds=1 h=6.6 : maple
  lathe 0,0 h*.23,0 h*.24,h*.04 h*.2,h*.09 h*.17,h*.12 h*.19,h*.15 h*.1,h*.23 h*.07,h*.52 h*.09,h*.57 h*.15,h*.6 h*.09,h*.63 h*.125,h*.7 h*.13,h*.76 h*.07,h*.9 h*.03,h*.93 h*.045,h*.96 h*.03,h*.99 0,h smooth

def queen kinds=1 h=7.6 : maple
  lathe 0,0 h*.22,0 h*.23,h*.04 h*.2,h*.08 h*.16,h*.11 h*.18,h*.14 h*.09,h*.22 h*.065,h*.58 h*.08,h*.64 h*.15,h*.67 h*.08,h*.7 h*.09,h*.78 h*.15,h*.9 h*.12,h*.905 h*.09,h*.93 h*.03,h*.95 h*.04,h*.98 0,h smooth

def king kinds=1 h=8.6 : maple
  lathe 0,0 h*.2,0 h*.21,h*.04 h*.18,h*.08 h*.15,h*.1 h*.165,h*.13 h*.085,h*.21 h*.065,h*.56 h*.08,h*.62 h*.14,h*.65 h*.08,h*.68 h*.085,h*.76 h*.13,h*.865 h*.09,h*.89 0,h*.905 smooth
  box h*.034,h*.11,h*.034 round .03 at 0,h*.89,0
  box h*.09,h*.034,h*.034 round .03 at 0,h*.935,0

// Neck, head, jaw and mane flow into each other; ears and eyes are cut last.
def knight kinds=1 h=5.9 : maple
  lathe 0,0 h*.26,0 h*.27,h*.04 h*.24,h*.1 h*.2,h*.14 h*.22,h*.17 h*.17,h*.2 0,h*.21 smooth
  solid 2.2,5,4.4 smin(smin(limb(p*(1.05,1,1),(0,.2,-.15),(0,2.3,-.62),1.02,.8),limb(p*(1.15,1,1),(0,2.3,-.62),(0,3.5,-.05),.8,.6),.25),smin(limb(p*(1.15,1,1),(0,3.45,.05),(0,2.55,1.3),.58,.36),limb(p*(1.3,1,1),(0,2.75,.2),(0,2.65,.4),.5,.45),.12),.12) res .045 at 0,1.05,0
  solid 1,5,4 smin(limb(p*(2.6,1,1),(0,4.05,-.2),(0,3,-1.25),.34,.42),limb(p*(2.6,1,1),(0,3,-1.25),(0,1.2,-1.3),.42,.3),.2)-.05*sin(9*p.y+5*p.z) res .035 at 0,1.05,0
  for i 2
    tube 0,3.9,.02,.2 0,4.25,-.02,.15 0,4.62,.02,.05 flat .6 at (i-.5)*.62,1.05,0
    ball .085 at (i-.5)*.86,4.35,.5

mat squares_wood n=8 cell=5 : maple
  odd = fract((floor(p.x/cell)+floor(p.z/cell))*.5)*2*step(abs(p.x),n*cell*.5)*step(abs(p.z),n*cell*.5)
  line = smooth(.06,.02,min(abs(abs(p.x)-n*cell*.5),abs(abs(p.z)-n*cell*.5)))
  color = mix(color,rgb(.10,.045,.022)*(color/rgb(.54,.37,.215)),max(odd,line,step(n*cell*.5,max(abs(p.x),abs(p.z)))))

def chessboard cell=5 : squares_wood
  box cell*9.2,2,cell*9.2 round .2 cell cell

def _chess_side men=maple
  for i 8
    pawn men at (i-3.5)*5+(-.3..0.3),0,12.5+(-.3..0.3) turn 0..360
  for i 2
    rook men at (i-.5)*35,0,17.5 turn 0..90
    knight men at (i-.5)*25,0,17.5 turn -100..-80
    bishop men at (i-.5)*15,0,17.5
  queen men at -2.5,0,17.5
  king men at 2.5,0,17.5

def chess : squares_wood
  chessboard
  _chess_side at 0,2,0
  _chess_side men ebony turn 180 at 0,2,0

// --- Things one wears

// A film camera with a separate finder.
// Sewn along both sides with thick waxed thread, the cut edges painted.
mat strap w=1.8 thread=rgb(.62,.52,.37) : leather color=rgb(.120,.052,.022) nub=.06
  a = (fract(uv.x/.37)-.5)*.37
  c = abs(uv.y)-w*.5+.24+.12*a
  sewn = smooth(.026,.018,abs(c))*smooth(.155,.14,abs(a))
  hole = smooth(.045,.02,len(c,abs(a)-.17))
  color = mix(color*(1-.35*smooth(.08,.03,abs(c))),thread*(1+.25*sin(a*90+c*60)),sewn)*(1-.8*hole)
  color = mix(color,rgb(.05,.024,.013),smooth(w*.5-.05,w*.5-.015,abs(uv.y)))
  rough = mix(rough,.7,sewn)
  bump = bump-.012*smooth(.09,.03,abs(c))+.022*sewn*sqrt(max(1-(c/.026)^2,0))-.02*hole

// Its strap closed, standing on it; the hands go, eight steps a second.
def watch hour=10 minute=8 dial=rgb(.012,.028,.085) brand="Meridian" say="Automatic" date="26" : steel polished
  sec = 36+floor(t*8)/8
  silver = rgb(.72,.72,.70)
  group tilt 68,0 at 0,4.42,0
    lathe 0,0 1.6,0 1.7,.04 1.96,.14 2,.3 2,.58 1.95,.66 1.82,.82 1.74,.84 1.72,.6 0,.6 round .025
    for i 2
      group turn i*180
        for j 2
          extrude -.54,1.3 -.52,1.75 -.42,2.15 -.24,2.48 -.10,2.62 .02,2.60 .02,2.3 -.06,1.9 -.08,1.3 height .32 round .035 tilt 0,-90 at .92-j*2.16,0,0
        tube -.89,.17,2.28 .89,.17,2.28 radius .175 leather nub .06 color rgb(.05,.022,.012)
    extrude (sin(u*tau),cos(u*tau))*(.30+.014*cos(u*tau*26)) height .32 round .03 tilt 0,-90 at 2,.36,0
    lathe 1.72,.61 1.72,.74 1.60,.625 1.60,.61 1.72,.61 steel brushed
    cyl 1.62 .02 anodised color dial brushed at 0,.6,0
    ring 12 radius 1.30 box .07,.04,.34 round .012 at 0,.62,0
    ring 60 radius 1.545 box .014,.004,.07 paint color silver at 0,.62,0
    box .36,.045,.25 round .01 at 1.28,.62,0
    box .30,.05,.19 round 0 paint color rgb(.75,.75,.72) at 1.28,.62,0
    text date .15 depth .003 flat bold paint color rgb(.02,.02,.02) at 1.28,.67,.02
    text brand .19 depth .004 flat bold paint color silver at 0,.62,-.62
    text say .115 depth .004 flat bold paint color silver at 0,.62,.74
    hand .92 .15 at 0,.66,0 turn (hour+minute/60)*30
    hand 1.40 .11 at 0,.70,0 turn minute*6+sec*.1
    box .016,.012,1.95 round .004 at 0,.75,-.52 turn sec*6
    cyl .075 .14 round .03 at 0,.62,0
    lathe 1.72,.80 1.66,.88 1.35,1.02 .75,1.13 0,1.17 smooth window spec .25
    band -2.26,.17 -2.62,.06 -3.1,-.62 -3.35,-2.2 -2.7,-4.1 -.8,-5.3 1.2,-5.2 2.9,-3.9 3.35,-2 3.1,-.62 2.62,.06 2.26,.17 width 1.76 thick .32 smooth strap w 1.76 turn 90

def rangefinder : anodised color rgb(.42,.42,.43)
  extrude -5.6,-1.6 5.6,-1.6 6.6,-1.1 7,0 6.6,1.1 5.6,1.6 -5.6,1.6 -6.6,1.1 -7,0 -6.6,-1.1 height 7.6 corner .5 round .15
  extrude -5.65,-1.66 5.65,-1.66 6.67,-1.14 7.06,0 6.67,1.14 5.65,1.66 -5.65,1.66 -6.67,1.14 -7.06,0 -6.67,-1.14 height 4 corner .5 round .05 leather color rgb(.017,.016,.016) at 0,1.2,0
  box 2.2,.95,.1 round .06 crystal at 4.7,6.1,1.62
  box 1.1,.6,.1 round .06 lacquer color rgb(.01,.012,.02) at -1.2,6.3,1.6
  cyl 1.15 .75 round .1 at -5,7.6,0
  cyl .85 .5 round .1 at -2.6,7.6,.2
  cyl .42 .75 round .1 steel at -3.7,7.6,.3
  box 2,.35,1.9 round .05 steel at 1,7.6,0
  text "35" .5 depth .03 color rgb(.02,.02,.02) at -3.4,6.1,1.62
  group tilt 90,0 at 1,3.6,1.55
    lathe 0,0 3,0 3,.5 2.7,.6 2.7,1.1 0,1.1 round .06
    extrude (2.75+.05*cos(u*300))*cos(u*6.2832),(2.75+.05*cos(u*300))*sin(u*6.2832) height .8 round .04 lacquer color rgb(.02,.02,.02) at 0,1.2,0
    lathe 0,2 2.55,2 2.5,2.7 2.35,2.8 2.35,3.5 2.2,3.6 2.05,3.55 1.65,2.9 0,2.9 round .05 lacquer color rgb(.012,.012,.013)
    lathe 0,3 1.62,3 1.62,3.05 1.2,3.25 .6,3.36 0,3.4 smooth crystal tint rgb(.8,.85,1)

// Quarter-sawn, both halves from one board: fine straight lines that mirror.
mat spruce color=rgb(.62,.355,.13)
  stock = .42,5,60
  x = abs(uv.x)
  late = smooth(.45,.95,fract(x*(6.5-.12*x)+.5*sfbm((x*.5,uv.y*.03,id*9),2)))
  color = color*(1-.30*late)*(1+.10*sfbm((uv.x*9,uv.y*.7,3),3))*(1+.14*sfbm(p*.06,3))
  rough = .4
  coat = 1
  coatrough = .03+.06*smooth(0,.6,sfbm(p*.15+3,4))

mat bone color=rgb(.70,.63,.48)
  stock = 1.9,3.5,40
  color = color*(1+.1*sfbm(p*.8,3))
  rough = .3
  sss = .4
  radius = (.08,.06,.04)

mat rosette : lacquer
  d = len(p.x,p.y-33.2)
  weave = step(.5,fract(atan(p.y-33.2,p.x)*14+floor(d*9)*.5))
  color = mix(rgb(.030,.014,.008),rgb(.62,.47,.26),if(abs(d-5.95)<.3,weave,step(.5,fract(d*7))))

def _guitar_plate h=.35 open=5 : spruce
  extrude 0,33.2 9,32.6 16,28 19.3,20 17.6,12 13.2,5 12,1 13.2,-5 13.8,-10 11.4,-14.6 5,-16.2 0,-16.3 -5,-16.2 -11.4,-14.6 -13.8,-10 -13.2,-5 -12,1 -13.2,5 -17.6,12 -19.3,20 -16,28 -9,32.6 height h hole open round .08 smooth

// Standing on its tail, strings to the front; 65 cm from nut to saddle.
def guitar top=spruce sides=mahogany : steel
  group tilt 90,0 at 0,33.2,-5
    _guitar_plate .3 0 sides
    _guitar_plate 9.5 5.4 sides at 0,.2,0
    _guitar_plate .3 5.6 bone at 0,9.5,0 scale 1.007,1,1.007
    _guitar_plate .35 5 top at 0,9.6,0
    lathe 5.2,0 6.7,0 6.7,.02 5.2,.02 5.2,0 rosette at 0,9.94,0
    box 17,1,2.7 round .35 ebony at 0,9.9,15.4
    box 7.6,1.35,.28 round .08 bone at 0,9.9,16.4
    box 5.4,8,4 round 1.2 sides at 0,1.6,-17.6
    extrude -2.8,-14 2.8,-14 2.55,-48.5 -2.55,-48.5 height 2.4 round .8 sides at 0,7.8,0
    extrude -3.05,-5.6 3.05,-5.6 2.6,-48.5 -2.6,-48.5 height .62 round .05 ebony at 0,9.95,0
    for i 18
      box 5.2+.9*(1-.94387^(i+1)),.12,.2 round .05 at 0,10.53,-48.5+65*(1-.94387^(i+1))
    for i 6
      side = if(i<3,-1,1)
      row = if(i<3,i,5-i)
      tube (i-2.5)*1.02,11.22,16.4 (i-2.5)*.84,10.76,-48.5 radius .055-.006*i bronze
      tube (i-2.5)*.84,10.76,-48.5 side*2,10-1.1*row,-53.4-4.46*row radius .055-.006*i bronze
      group tilt -14,0 at 0,9.6,-48.5
        cyl .4 1.7 round .08 at side*2,-1,-5-4.6*row
        tube side*3.4,-.7,-5-4.6*row side*5,-.7,-5-4.6*row radius .2
        ball .8 bone scale .5,.8,.95 at side*5.4,-1.35,-5-4.6*row
    group tilt -14,0 at 0,9.6,-48.5
      extrude -2.6,.3 2.6,.3 3.6,-3 3.8,-17 1.4,-18 -1.4,-18 -3.8,-17 -3.6,-3 height 1.7 round .12 sides at 0,-1.5,0
      box 5.2,1.1,.45 round .08 bone at 0,0,.1
