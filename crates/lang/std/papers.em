// Printed things to read: books, a newspaper, cards, a calendar, a receipt.
// Every name in them is invented.

// The back of a book, that title, author and publisher's mark are laid on; it is
// rubbed along the joints and where it is pulled out by its head.
mat _spine w=3 h=22 a=navy b=red gloss=.5 plan=0 : matte
  stock = .8,1.5,4
  // Across the back from its middle, and up.
  x = if(uv.x<w+.3,uv.x-.12-w*.5,99)
  g = uv.y/h
  blocks = pick(plan,0,step(.80,g),step(g,.16)+step(.87,g),step(abs(g-.93),.006)+step(abs(g-.07),.006)+step(abs(g-.90),.003),step(abs(g-.55),.26)*step(abs(x),w*.40),step(g,.34+.12*x/w))
  weave = sin(uv.x*78)*sin(uv.y*78)*(1-step(.3,gloss))
  worn = smooth(.42,.85,.30*clamp(abs(curve)*.4)+.6*sfbm(p*(2,1.2,2)+id*30,4)+.45*smooth(.6,0,min(uv.y,h-uv.y)))
  crease = step(.3,gloss)*smooth(.03,.0,abs(x-w*(hash((id*97,1))-.5)*.6-.05*sfbm((uv.y*.4,id*9,1),2)))*step(.5,hash((id*97,2)))
  color = mix(mix(a,b,clamp(blocks))*(1+.035*weave+.10*sfbm((uv.y*.12,id*33,1),2)),rgb(.62,.58,.50),max(.55*worn,.6*crease))
  // What stood in the sun has paled.
  color = mix(color,(.5,.5,.48)*(.3*color.x+.6*color.y+.1*color.z)+color*.62,.35*hash((id*97,5)))
  rough = mix(.72,.36,gloss)
  coat = gloss*(1-worn)
  coatrough = .10+.08*sfbm(p*.5+id*7,3)
  sheen = .2*(1-step(.3,gloss))
  bump = .0025*weave-.02*crease+.02*sfbm(p*.3+id*9,2)

// Its two sides: on the back of one what it is about and a bar code, on the front
// of the other a field of colour.
mat _cover d=15 h=22 a=navy b=red letters=white gloss=.5 fore=0 : _smallprint x uv.x-d*.5 y uv.y-h*.5 line .40
  cloth = 1-step(.3,gloss)
  weave = sin(uv.x*78)*sin(uv.y*78)*cloth
  worn = smooth(.50,.9,.35*clamp(abs(curve)*.2)+.6*sfbm(p*(2,1.2,2)+id*30,4)+.25*smooth(.4,0,min(uv.y,h-uv.y)))
  words = .42*fine*(1-fore)*(1-cloth)*step(abs(x),d*.5-1.7)*step(x,d*.5-1.7-5*step(.82,end)*end)*step(h*.02,y)*step(y,h*.36)*step(.10,hash((row,3)))
  code = (1-fore)*(1-cloth)*step(abs(x-d*.5+3.6),1.9)*step(abs(y+h*.38),1.2)
  black = code*bars*step(abs(x-d*.5+3.6),1.6)*step(abs(y+h*.38-.15),.8)
  field = fore*step(abs(x),d*.36)*step(abs(y-h*.06),h*.27)
  color = mix(mix(mix(a,b,field)*(1+.035*weave),letters,words),rgb(.72,.71,.66),code)
  color = mix(mix(color,rgb(.04,.04,.045),black),rgb(.62,.58,.50),.5*worn)
  rough = mix(.72,.36,gloss)
  coat = gloss*(1-worn)
  coatrough = .10+.08*sfbm(p*.5+id*7,3)
  sheen = .2*cloth
  bump = .0025*weave+.02*sfbm(p*.3+id*9,2)

// A book on its foot with its back to the front; `l` is how it is set. The front of
// its cover, on the right, is printed if it can be `seen`.
def _standing h=22 w=3 d=15 say="A" by="B" more="C" firm="D" f=0 l=0 a=navy b=red light=white shine=.5 hard=1 seen=0 : matte
  // Letters stand out from what is behind them.
  ona = if(a.y>.3,rgb(.05,.045,.05),light)
  onb = if(b.y>.3,rgb(.05,.045,.05),light)
  t = if(hard,.28,.05)
  o = if(hard,.32,.02)
  // Pages, boards or paper, and the back, round or flat.
  box w-2*t,h-2*o,d-.6 round .02 pages at 0,o,-.2
  for i 2
    box t,h,d-.4 round t*.3 _cover d d-.4 h h a a b b letters ona gloss shine fore i at (i*2-1)*(w-t)*.5,0,-.2
  belly = if(hard,min(w*.12,.45),.04)
  extrude -w*.5,-.9 w*.5,-.9 w*.5,-.12 w*.49,0 w*(.44-.88*u),belly*(1-(2*u-1)^2)+.02 -w*.49,0 -w*.5,-.12 height h round .03 _spine w w h h a a b b gloss shine plan l at 0,0,d*.5-.42
  if hard
    tube -w*.40,0,0 0,0,belly*.4 w*.40,0,0 radius .10 _headband at 0,h-.38,d*.5-.55
  room = h*pick(l,.72,.62,.66,.70,.48,.46)
  mid = h*pick(l,.50,.46,.52,.50,.55,.61)
  high = min(w*.46,1.15)
  title = if(l==4,onb,ona)
  head = pick(l,ona,onb,onb,ona,ona,ona)
  foot = pick(l,ona,ona,onb,ona,ona,onb)
  back = d*.5-.42+belly+.03
  // Along the back, and bent as that is.
  group tilt 0,0,-90 at -w*.44,mid,back-belly
    _printed say say high high face f most room w 999 h w*.88 swell belly color title gloss shine y0 w*.44-high*if(w>3.1,.25,.5)
    if w>3.1
      _printed more min(w*.14,.42) 2 room*.8 w 999 h w*.88 swell belly color title gloss shine y0 w*.44-high*.52-.5
  if w>1.7
    text firm .24 within w*.8 depth .012 serif _ink gloss shine color foot warp (p.x,p.y,p.z-belly*(p.x/w/.44)^2) at 0,h*.028,back
  if w>2
    text by min(w*.22,.42) within w*.84 depth .012 serif _ink gloss shine color head warp (p.x,p.y,p.z-belly*(p.x/w/.44)^2) at 0,h*.90,back
  if seen
    group turn -90 at w*.5+.01,0,-.2
      _printed say say high 1.6 face f most d*.62 color onb gloss shine y0 h*.60
      _printed say by high .8 face 3 most d*.5 color onb gloss shine y0 h*.36
  // The publisher's mark.
  r = min(w*.2,.42)
  cyl r .012 hole r*.72 round 0 _ink gloss shine color foot tilt 90,0 at 0,h*.068,back-.02
  box r*.5,r*.9,.012 round 0 _ink gloss shine color foot at 0,h*.068-r*.45,back-.02

// `n` books that somebody has read, standing side by side, the last one leaning.
def books n=9 kinds=6
  k = floor(rnd(24))
  // Where one ends and the next begins.
  m = rnd()*50
  for i n
    left = i*3+1.9*hash((i,m))
    w = 2.92+1.9*(hash((i+1,m))-hash((i,m)))
    q = k+i*7
    hard = step(.5,rnd())
    h = if(hard,rnd(20,25),rnd(17.8,21))
    a = pick(rnd(12),#1d2c4a,#7e1f1c,#e8e2d2,#23402f,#d9b23a,#22201e,#b4c4c4,#8a5a2c,#d8d3c6,#3f6e80,#c4541f,#5a2f4c)
    b = pick(rnd(6),#e8e2d2,#b3301f,#caa24a,#1d2c4a,#26241f,#6b8a7a)
    l = floor(rnd(6))
    light = pick(rnd(3),rgb(.78,.76,.70),rgb(.72,.52,.20),rgb(.80,.79,.74))
    say = pick(q%24,"THE SALT FENCE","A History of Drizzle","NIGHT TRAM","Small Lives of the Garden","SLOW THAW","The Clockmaker's Niece","BREAD AND SLATE","Notes from a Ditch","The Narrow Acre","ATLAS OF LOST BAYS","Letters to Tilda","HOW BRIDGES FALL","The Quiet Kiln","NINE PAPER BOATS","The Orchard Man's Son","ELEVEN WINDS","Soup for Two","ON FOOT TO ORM","The Glass Quay","MOTH YEAR","A Room in Valdry","THE LAMPLIGHTER'S ROUND","Bees for the Patient","Tides & Tables")
    by = pick(q%16,"Harrow","Ekdahl","M. Ossei","Tarrant","Vayne","A. Bellamy","Rusk","Orbeck","Penhale","Dunn","Sallow","K. Adomi","Weidlin","Marchesi","Quarrie","Nyholt")
    more = pick(rnd(8),"a novel","collected stories","with 40 drawings","Second Edition","translated by J. Field","essays and letters","a companion","Volume II")
    firm = pick(rnd(4),"HALDEN","Orme & Lye","TERN BOOKS","WINDMILL ROW")
    last = step(n-1.5,i)
    group tilt 0,if(last,-6,rnd(-.5,.5)) at left+w*.5-n*1.5-.95+.6*last,if(last,-w*.05,0),rnd(-.6,.6)
      _standing h h w w d rnd(12,16) say say by by more more firm firm f floor(rnd(4)) l l a a b b light light shine pick(rnd(3),.1,.55,.8) hard hard seen last

// A photograph of somewhere, `w` by `h`, printed: 0 a bay, 1 mountains over a
// lake, 2 fields, 3 a street of old houses by the water. `at` moves along.
mat _view x=0 y=0 w=14 h=10 kind=0 along=0 line=.2 : _smallprint x x y y line line
  px = x/h+along*3.7
  py = y/h
  // Sky, paler towards its foot, with clouds that thin out upwards.
  puff = sfbm((px*1.1,py*3.2,along+2),5)
  cloud = smooth(.02,.35,puff+.10-.25*abs(py-.22))
  sky = mix(mix(rgb(.56,.66,.72),rgb(.13,.29,.52),smooth(.0,.55,py)),rgb(.80,.79,.77)*(.84+.3*sfbm((px*2,py*5+.12,along+2),4)),cloud)
  // 0
  sea = mix(rgb(.03,.17,.24),rgb(.10,.36,.38),smooth(.02,-.28,py))*(1+.30*sfbm((px*7,py*90/(1+4*max(-py,0)),3),3))+.35*smooth(.42,.6,sfbm((px*9,py*70,5),3))
  cape = .10*smooth(-.25,-.75,x/h)+.05*sfbm((px*4,1,along),4)*smooth(-.1,-.4,x/h)
  land0 = mix(rgb(.10,.13,.05),rgb(.30,.25,.17),smooth(-.1,.3,sfbm((px*9,py*14,2),4)))*(.75+.5*smooth(0,.12,py))
  sand = mix(rgb(.62,.52,.36),rgb(.42,.34,.22),smooth(-.29,-.34,py+.05*sin(px*3.1)+.02*sfbm((px*6,3,1),2)))*(1+.15*sfbm((px*20,py*60,1),3))
  shore = -.30-.05*sin(px*3.1+.6)
  surf = smooth(.018,.004,abs(py-shore-.012*sfbm((px*12,2,2),3)))
  view0 = mix(mix(mix(sky,sea,step(py,.02)),land0,step(py,.02+cape)*step(.02,py)*step(.001,cape)),mix(sand,rgb(.78,.80,.80),surf),max(step(py,shore),surf))
  // 1
  rx = px*1.25+.12*sfbm((px*2,py*3,2),3)
  peak = .24*ridge((rx,3+along,1),5)
  // Lit from the left: how much the ground falls away to the right of here.
  fall = (ridge((rx+.05,3+along+(peak-py)*1.1,1),5)-ridge((rx-.05,3+along+(peak-py)*1.1,1),5))*3
  sunny = smooth(-.55,.55,fall+.5*sfbm((px*9,py*13,4),4))
  snow = smooth(-.10,.14,(py-.09)*2.0+.55*sfbm((px*8+py*9,py*16,4),4)+.12*sunny)
  range = mix(mix(rgb(.06,.075,.11),rgb(.26,.23,.20),sunny),mix(rgb(.33,.42,.58),rgb(.86,.85,.82),sunny),snow)
  range = mix(range,rgb(.50,.58,.68),.22+.25*smooth(.12,-.05,py))
  firs = -.075+.045*(1-2*abs(fract(px*23+.4*sin(px*17))-.5))*(.5+hash((floor(px*23+.4*sin(px*17)),3)))+.03*sfbm((px*3,along,7),3)
  wood = mix(rgb(.012,.028,.016),rgb(.05,.075,.03),fbm((px*40,py*50,2),3))
  flip = -.36-py
  mirrored = mix(rgb(.35,.45,.55),mix(rgb(.12,.15,.20),rgb(.52,.55,.60),smooth(-.05,.12,flip-.08+.1*snoise((px*6,py*9,2)))),step(flip+.010*snoise((px*3,py*70,1)),.24*ridge((rx,3+along,1),5)))*(.72+.16*snoise((px*2,py*90,3)))
  view1 = mix(mix(mix(sky,range,step(py,peak)),wood,step(py,firs)),mix(mirrored,wood*1.4,smooth(-.255,-.21,py+.012*snoise((px*9,py*60,2)))),step(py,-.18))
  // 2
  far = .10+.05*sfbm((px*1.3,along,3),3)
  near = -.02+.10*sfbm((px*.8,along,8),3)
  lay = max(.03,.20-py)
  plot = (px/lay*.36+3,1/lay*.62,2)
  crop = cellid(plot)
  furrow = sin((px/lay*cos(crop*6)+1/lay*sin(crop*6))*26)
  green = mix(mix(rgb(.085,.15,.030),rgb(.30,.30,.075),crop),rgb(.42,.34,.13),step(.74,crop))*(1+.16*furrow*smooth(.05,.3,lay))*(.8+.4*fbm(plot*3,3))
  hedge = smooth(.045,.015,crack(plot))
  trees = step(cells(plot*(2.4,2.4,1)+(0,.12/lay,0)),.30)*step(.80,cellid(plot*(2.4,2.4,1)+(0,.12/lay,0)))
  view2 = mix(mix(sky,mix(rgb(.30,.39,.44),rgb(.17,.25,.17),smooth(-.1,.2,far-py)+.5*sfbm((px*8,py*20,1),3)),step(py,far)),mix(green,rgb(.022,.045,.015)*(.7+1.2*fbm((px*60,py*60,1),2)),clamp(max(hedge,trees))),step(py,near))
  // 3
  hu = px*3.3+.18*sin(px*5)
  hn = floor(hu)
  hf = fract(hu)-.5
  tall = .06+.22*hash((hn,along,3))
  steep = step(.35,hash((hn,along,4)))
  roof = tall+.025+.11*(1-2*abs(hf))*steep
  wall = hsv(.03+.11*hash((hn,along,5)),.20+.40*hash((hn,along,6)),.26+.40*hash((hn,along,7)))*(1+.16*sfbm((px*14,py*9,4),4))
  sides = 2+floor(2*hash((hn,along,8)))
  wu = fract((hf+.5)*sides)-.5
  wv = fract(py*10.5+hash((hn,along,2)))-.5
  sill = step(py,tall-.015)*step(-.10,py)
  pane = step(abs(wu),.17)*step(abs(wv),.29)*sill
  trim = step(abs(wu),.23)*step(abs(wv+.02),.36)*sill
  shutter = step(abs(abs(wu)-.29),.07)*step(abs(wv),.30)*sill*step(.45,hash((hn,along,9)))
  glassy = mix(rgb(.03,.04,.05),rgb(.42,.50,.58),hash((floor((hf+.5)*sides),floor(py*10.5+hash((hn,along,2))),hn))^2)*(1-.8*step(abs(wu),.02))
  front = mix(mix(mix(wall,rgb(.62,.60,.55),trim),mix(rgb(.05,.12,.10),rgb(.12,.06,.04),hash((hn,2))),shutter),glassy,pane)
  shop = step(py,-.055)*step(-.15,py)*step(abs(hf),.44)
  front = mix(front,mix(hsv(hash((hn,along,1)),.6,.12),mix(rgb(.05,.05,.05),rgb(.55,.38,.16),hash((floor(hf*9),hn))^2),step(py,-.085)),shop)
  tiles = rgb(.22,.075,.038)*(.75+.5*fbm((px*50,py*70,1),2))*mix(.6,1.2,step(hf,0))
  house = mix(front*mix(.45,1,smooth(.5,.46,abs(hf)))*(1-.35*smooth(tall-.05,tall,py)),tiles,step(tall,py))
  // The quay with people's boats before it, and all that upside down in the water.
  boat = step(abs(fract(px*2.1)-.5-.3*(hash((floor(px*2.1),5))-.5)),.24-1.8*max(-.19-py,0))*step(py,-.185+.02*abs(fract(px*2.1)-.5))*step(-.235,py)*step(.35,hash((floor(px*2.1),along)))
  mast = step(abs(fract(px*2.1)-.52-.3*(hash((floor(px*2.1),5))-.5)),.006)*step(-.2,py)*step(py,.07)*step(.6,hash((floor(px*2.1),along)))
  ripple = snoise((px*5+2*snoise((px*3,py*14,1)),py*75,2))
  wavy = px+.012*ripple
  back = hsv(.03+.11*hash((floor(wavy*3.3+.18*sin(wavy*5)),along,5)),.35,.20+.22*hash((floor(wavy*3.3+.18*sin(wavy*5)),along,7)))
  water = mix(mix(back,rgb(.33,.41,.47),smooth(-.32,-.44,py+.02*ripple)),rgb(.035,.055,.06),smooth(-.1,.4,ripple))
  quay = rgb(.19,.17,.15)*(.7+.6*fbm((px*20,py*30,1),3))
  view3 = mix(mix(mix(mix(sky,house,step(py,roof)*step(-.15,py)),quay,step(py,-.15)),water,step(py,-.20)),mix(rgb(.74,.72,.66),hsv(hash((floor(px*2.1),7)),.6,.20),step(-.205,py)),max(boat,mast))
  scene = pick(kind,view0,view1,view2,view3)*(1+.10*sfbm((x*6,y*6,2),2))

// Printed on glossy board with a white border.
mat _photo w=14 h=10 kind=0 along=0 margin=.45 : _view x uv.x-w*.5 y uv.y-h*.5 w w-2*margin h h-2*margin
  border = step(w*.5-margin,abs(x))+step(h*.5-margin,abs(y))
  color = mix(scene,rgb(.74,.72,.66),clamp(border))*(1+.03*sfbm(p*.5+id*9,3))
  color = mix(color,rgb(.42,.38,.30),.35*smooth(.0,.4,sfbm(p*.35+id*20,3)-.25))
  rough = .4
  coat = .75
  coatrough = .10+.04*sfbm(p*.6,3)
  bump = .02*sfbm(p*.2+id*9,2)

// A picture postcard, standing: `postcard say "Porthallow"`; `kind` 0 a bay, 1
// mountains, 2 fields, 3 a harbour.
def postcard say="" kind=99 w=14.8 h=10.5 : paper
  k = floor(if(kind>98,rnd(4),kind%4))
  curl = -.25..0.45
  along = rnd(9)
  for i 2
    box w,h,.018 round 0 _photo w w h h kind k along along margin if(i,.45,w) warp (p.x,p.y,p.z+curl*(2*p.x/w)^2+.2*curl*(2*p.y/h-1)^2) at 0,0,.018*i
  s = pick(if(say=="",1+k,0),say,"Porthallow","Lake Ivern","The Vale of Orm","Sint Maarel")
  text s .95 within w*.6 depth .012 serif _ink color rgb(.80,.79,.74) warp (p.x-w*.12+.2*p.y,p.y,p.z+curl*(2*(p.x-w*.12+.2*p.y)/w)^2+.2*curl*(2*(p.y+.95)/h-1)^2) at 0,.95,.031

// The front page of a newspaper: columns of small print, room for a headline,
// and a photograph in grey over three of the five columns. The paper is thin
// and soft, and the other side shows through.
mat _newsprint w=29 d=20.5 kind=0 along=0 : _view x -uv.y-w*.165 y d*.63-uv.x w w*.62 h d*.42 kind kind along along line .29
  gx = x+w*.165
  gy = y-d*.13
  cw = (w-2.4)/5
  cu = fract((gx+w*.5-1.2)/cw)*cw
  cn = floor((gx+w*.5-1.2)/cw)
  body = fine*step(.17,cu)*step(cu,cw-.17-.9*step(.86,hash((row,cn,3)))*hash((row,cn,9))*cw)
  shown = step(abs(x),w*.31)*step(abs(y),d*.21)
  beside = 1-step(abs(x),w*.31+.2)*step(-d*.21-.9,y)
  under = step(gy,d*.5-8.3)*step(abs(gx),w*.5-1.2)
  rules = step(abs(gx),w*.5-1.2)*max(step(abs(gy-d*.5+3.55),.02),step(abs(gy-d*.5+4.35),.02),step(abs(gy-d*.5+8.1),.012))+step(min(cu,cw-cu),.014)*step(.5,cn)*step(cn,4.5)*under*beside
  other = .05*clamp(.5+2.2*sfbm((gx*.5+7,gy*.9,3),2))*step(abs(gx),w*.5-1.2)
  color = mix(rgb(.60,.575,.50)*(1+.06*sfbm(p*3,3)+.06*sfbm(p*.2+id*9,3))*(1-other),rgb(.075,.072,.075),clamp(max(body*under*beside*.9,rules*.8,shown*(1-clamp((.3*scene.x+.6*scene.y+.1*scene.z)*1.5)^.75)*.98)))
  rough = .92
  spec = .3
  bump = .012*sfbm(p*.6+id*7,3)+.004*sfbm(p*3,3)

// A line on a sheet that lies there, waving as the sheet does.
def _lying say="A" high=1 most=9 face=1 x0=0 z0=0 k=0 wave=0 : _ink color rgb(.075,.072,.075) gloss 0
  serif = face%2
  bold = step(face,1.5)
  text say high within most depth .012 flat serif bold warp (p.x,p.y+wave*(1+snoise(((p.x+x0)*.055,(p.z+z0)*.065,k))),p.z) at x0,0,z0

// A newspaper folded across, lying there; it has been read. `newspaper say "The
// Pellory Ledger"` is its name.
def newspaper say="" w=29 d=20.5 : paper
  k = rnd()*50
  wave = .22..0.45
  kind = 1+floor(rnd(3))
  along = rnd(9)
  s = pick(if(say=="",1+rnd(6),0),say,"The Pellory Ledger","The Orm Evening Herald","The Lowmoor Courier","The Daily Lantern","The Harbour Post","The Vale Gazette")
  // Sheet in sheet round the fold.
  for i 5
    a = .40-i*.082
    band -d*.5+rnd(-.12,.12)*min(i,1),.42+a -d*.2,.42+a d*.5-1.2,.42+a d*.5-.25,.42+a*.9 d*.5-.42+a,.42 d*.5-.25,.42-a*.9 d*.5-1.2,.42-a -d*.2,.42-a -d*.5-rnd(-.25,.25),.42-a width w-.05*i thick .016 smooth _newsprint w w d d kind kind along along turn 90 at rnd(-.13,.13)*min(i,1),0,0 warp (p.x,p.y+wave*(1+snoise((-p.z*.055,p.x*.065,k)))*smooth(.05,.75,p.y)+wave*.4*(1+snoise((-p.z*.055,p.x*.065,k+9)))*smooth(.75,.1,p.y)*smooth(d*.5-2,-d*.5,p.x),p.z)
  group at 0,.833,0
    _lying s 2.0 w-3 1 0 -d*.5+3.0 k wave
    _lying "No. 41,207        WEDNESDAY 14 MAY        PRICE 1.80" .24 w-3 3 0 -d*.5+4.07 k wave
    _lying pick(rnd(5),"Old bridge to close for a year","Rain ends the driest spring","Ferry returns after winter","Town votes to save its library","Record harvest, falling prices") 1.35 w-2.6 1 0 -d*.5+6.2 k wave
    _lying pick(rnd(3),"Traders fear for summer as repairs begin","Rivers rise again and farmers breathe out","Council promises an answer by autumn") .56 w-6 2 0 -d*.5+7.6 k wave

// Paper from a till: letters all of one width, burnt into it grey, in lines of
// goods and prices, under them a bar code.
mat _till w=8 h=18 : _smallprint x uv.x-w*.5 y uv.y line .36
  i = floor(x/.17+40)
  u = fract(x/.17+40)
  leg = step(.22,v)*step(v,.82)
  sides = leg*max(step(abs(u-.2),.13)*step(hash((i,row,1)),.72),step(abs(u-.70),.13)*step(hash((i,row,2)),.62))
  across = step(abs(u-.45),.34)*max(step(abs(v-.77),.055)*step(hash((i,row,3)),.62),step(abs(v-.26),.055)*step(hash((i,row,4)),.55),step(abs(v-.52),.055)*step(hash((i,row,6)),.45))
  letters = clamp(sides+across)
  f = y/h
  goods = step(.36,f)*step(f,.74)*step(.10,hash((row,8)))*(step(-w*.5+.5,x)*step(x,-w*.5+1.6+3.2*hash((row,9)))*step(.14,hash((i,row,5)))+step(w*.5-1.45,x)*step(x,w*.5-.5))
  about = (step(.80,f)*step(f,.875)+step(.15,f)*step(f,.235))*step(abs(x),1.2+1.4*hash((row,9)))*step(.14,hash((i,row,5)))
  dashes = (step(abs(y-h*.765),.022)+step(abs(y-h*.335),.022))*step(abs(x),w*.5-.5)*step(fract(x*3),.6)
  stripes = bars*step(abs(f-.085),.035)*step(abs(x),2.4)
  faded = .60+.40*smooth(-.4,.2,sfbm((x*.2,y*.35,id*9),3))
  color = mix(rgb(.76,.765,.75)*(1+.02*sfbm(p*4,2)),rgb(.11,.11,.14),clamp((goods+about)*letters+dashes+stripes)*faded)
  rough = .5
  coat = .25
  coatrough = .25
  bump = .01*sfbm(p*.7,2)+.05*smooth(.06,0,abs(y-h*.47-.05*x))

// A line on it, `x0,y0` from the middle of its foot.
def _tilled say="A" high=.4 x0=0 y0=0 w=8 h=18 curl=1 k=0 : _ink color rgb(.11,.11,.14) gloss .2
  text say high within w-1.2 depth .008 bold warp (p.x,p.y,p.z+curl*(2*(p.y+y0)/h-1)^4+.16*(1+snoise(((p.x+x0)*.2,(p.y+y0)*.12,k)))+.3*(2*(p.x+x0)/w)^2*(1-abs(2*(p.y+y0)/h-1))) at x0,y0,.012

// A receipt that lay in a pocket, curled up from both its ends: `receipt say
// "CORNER SHOP"`.
def receipt say="" w=7.9 h=16..24 : paper
  curl = 1.0..2.6
  k = rnd()*50
  group tilt -90,0 at 0,.02,h*.5
    box w,h,.012 round 0 _till w w h h warp (p.x,p.y,p.z+curl*(2*p.y/h-1)^4+.16*(1+snoise((p.x*.2,p.y*.12,k)))+.3*(2*p.x/w)^2*(1-abs(2*p.y/h-1)))
    _tilled pick(if(say=="",1+rnd(4),0),say,"PELLORY & SON","CORNER SHOP","FENNICK FOODS","OLD MARKET") .62 0 h*.90 w w h h curl curl k k
    _tilled "TOTAL" .42 -w*.5+1.35 h*.285 w w h h curl curl k k
    _tilled pick(rnd(5),"23.47","8.95","41.20","17.06","12.38") .42 w*.5-1.3 h*.285 w w h h curl curl k k

// The leaf of a month: fine lines between seven days across and six weeks down.
mat _month w=30 h=21 e=red : paper
  z = min(w/29.7,h/21)
  gx = (uv.x-1.2*z)/((w-2.4*z)/7)
  gy = (uv.y-1.2*z)/((h-5.6*z)/6)
  inside = step(0,gx)*step(gx,7)*step(0,gy)*step(gy,6)
  rules = inside*max(step(abs(fract(gy+.5)-.5)*(h-5.6*z)/6,.02),.5*step(abs(fract(gx+.5)-.5)*(w-2.4*z)/7,.014))
  color = mix(rgb(.78,.77,.73),e,.10*step(5,gx)*inside)*(1+.02*sfbm(p*3,2))
  color = mix(color,rgb(.30,.30,.32),.7*rules)
  rough = .55
  coat = .25
  coatrough = .25
  bump = .02*sfbm(p*.15+id*9,2)

// A calendar on a nail, a picture over the leaf of a month in which somebody has
// ringed a day, foot at 0 and back to the wall: `calendar kind 4` is May.
def calendar say="" kind=99 w=29.7 h=21 : paper
  m = floor(if(kind>98,rnd(12),kind%12))
  first = floor(rnd(7))
  z = min(w/29.7,h/21)
  curl = z*.8..2.2
  e = pick(rnd(4),#a81c1c,#1c4a78,#2a5a3a,#8a4a12)
  s = pick(if(say=="",1+m,0),say,"JANUARY","FEBRUARY","MARCH","APRIL","MAY","JUNE","JULY","AUGUST","SEPTEMBER","OCTOBER","NOVEMBER","DECEMBER")
  // The nail, and the leaves to come behind this one.
  cyl .11 1.1 steel tilt 90,0 at 0,h*2-.75,0
  cyl .26 .10 round .04 steel tilt 90,0 at 0,h*2-.75,1.05
  for i 3
    box w,h,.02 round 0 paper color rgb(.70,.69,.65) at rnd(-.06,.06),rnd(-.10,.0),.12+.06*i warp (p.x,p.y,p.z+curl*(.7+.12*i)*smooth(h*.9,0,p.y)^2)
  box w,h,.03 round 0 _photo w w h h kind floor(rnd(4)) along rnd(9) margin 1.6*z at 0,h,.34
  box w,h,.02 round 0 _month w w h h e e at 0,0,.34 warp (p.x,p.y,p.z+curl*smooth(h*.9,0,p.y)^2)
  _hung s 1.15*z 0 0 h-2.2*z h curl most w-2.4*z color e
  for i 7
    _hung pick(i,"MON","TUE","WED","THU","FRI","SAT","SUN") .34*z 2 -w*.5+1.2*z+(i+.5)*(w-2.4*z)/7 h-3.9*z h curl color rgb(.2,.2,.22)
  days = pick(m,31,28,31,30,31,30,31,31,30,31,30,31)
  for i days
    x = -w*.5+1.2*z+((i+first)%7+.22)*(w-2.4*z)/7
    y = .85*z+(5.62-floor((i+first)/7))*(h-5.6*z)/6
    _hung pick(i,"1","2","3","4","5","6","7","8","9","10","11","12","13","14","15","16","17","18","19","20","21","22","23","24","25","26","27","28","29","30","31") .62*z 2 x y h curl color if((i+first)%7>4.5,e,rgb(.12,.12,.14))
  // Round one of them, in two goes of the pen.
  i = floor(rnd(28))
  x = -w*.5+1.2*z+((i+first)%7+.22)*(w-2.4*z)/7
  y = 1.15*z+(5.62-floor((i+first)/7))*(h-5.6*z)/6
  tube x+z*(.80+.10*u)*cos(u*7.4+1),y+z*(.58+.09*u)*sin(u*7.4+1),.376 radius .035*z _ink color rgb(.62,.03,.03) gloss .1 warp (p.x,p.y,p.z+curl*smooth(h*.9,0,p.y)^2)

// A line on a leaf that hangs, and swings out towards its foot.
def _hung say="A" high=1 face=0 x0=0 y0=0 h=21 curl=1 most=99 : _ink gloss .3
  serif = face%2
  bold = step(face,1.5)
  foot = curl*smooth(h*.9,0,y0)^2
  head = curl*smooth(h*.9,0,y0+high)^2
  text say high within most depth .008 serif bold tilt (head-foot)/high*57.3,0 at x0,y0,.378+foot

// One side of a folded leaflet, a photograph over a block of colour.
mat _leaf w=9.9 h=21 kind=0 along=0 b=navy : _view x uv.x-w*.5 y uv.y-h*.70 w w h h*.60 kind kind along along
  color = mix(scene,b*(1+.15*(uv.y/h)),step(uv.y,h*.40))
  color = mix(color,rgb(.76,.75,.71),step(abs(uv.y-h*.40),.05))
  rough = .4
  coat = .8
  coatrough = .09+.04*sfbm(p*.6,3)
  bump = .02*sfbm(p*.2+id*9,2)

// Its inside: paragraphs with a heading in colour.
mat _inside w=9.9 h=21 b=navy : _smallprint x uv.x-w*.5 y uv.y-h*.5 line .33
  part = floor((y+h)/4.1)
  py = fract((y+h)/4.1)
  body = fine*step(abs(x),w*.5-.8-.8*step(.8,end))*step(.12,py)*step(py,.80)*step(abs(y),h*.5-1.2)
  // Bold letters twice as large, some of them tall.
  k = floor(x*5.6)
  heading = step(.24,fract(x*5.6))*step(.15,hash((k,part)))*step(-w*.5+.8,x)*step(x,-w*.5+4.6+2*hash((part,3)))*step(abs(y),h*.5-1.2)*step(.845,py)*step(py,.89+.022*step(.66,hash((k,part,2))))*(1-.7*step(abs(py-.868),.008)*step(.5,hash((k,part,4))))
  color = mix(rgb(.77,.76,.72),rgb(.08,.08,.10),body)
  color = mix(color,b,heading)
  rough = .4
  coat = .8
  coatrough = .10

// A leaflet folded in three, standing as it has sprung open: `leaflet say "The
// Coast Path"`.
def leaflet say="" w=9.9 h=21 : paper
  b = pick(rnd(4),#1d3f66,#7a1f24,#1f5a4a,#a5641a)
  k = floor(rnd(4))
  a = 24..36
  s = pick(if(say=="",1+k,0),say,"The Coast Path","Walks round Lake Ivern","Farms You Can Visit","Old Town by Boat")
  group turn a
    box w,h,.022 round 0 _leaf w w h h kind k along rnd(9) b b at w*.5,0,0
    group at w*.5,0,.014
      _printed s h*.055 1 w-1.6 color rgb(.80,.79,.75) y0 h*.28
      _printed "a guide in eight stages" h*.018 2 w-2 color rgb(.80,.79,.75) y0 h*.235
      _printed "FREE" h*.02 0 2 color rgb(.80,.79,.75) y0 h*.06
  group turn -a-8
    box w,h,.022 round 0 _inside w w h h b b at -w*.5,0,0
  group turn a at -w*cos((a+8)*1deg),0,w*sin((a+8)*1deg)
    box w,h,.022 round 0 _inside w w h h b b at -w*.5,0,0
