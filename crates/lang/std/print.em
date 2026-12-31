// Printed things out of a kitchen: tins, cartons, jars. Every firm is invented,
// and without a name each of them is another.

// Print. x runs to the right of the middle of the front, y up from its middle,
// both along the paper however that is bent. They come from `uv`, which stays
// with a surface wherever the thing is put. `fine` is small print that nobody
// reads: lines `line` apart, words of uneven length, letters of a few strokes.
mat _smallprint x=0 y=0 line=.21 : matte
  stock = .7,1.8,4
  row = floor(y/line)
  v = fract(y/line)
  xx = x/line*2.5+1.4*snoise((x/line*.9,row*7.3,1))
  i = floor(xx)
  u = fract(xx)
  low = step(.28,v)
  mid = low*step(v,.68)
  left = step(abs(u-.2),.14)*max(mid*step(hash((i,row,1)),.8),low*step(v,.92)*step(hash((i,row,1)),.28))
  right = step(abs(u-.72),.14)*mid*step(hash((i,row,2)),.72)
  over = step(abs(v-.65),.055)*step(abs(u-.46),.34)*step(hash((i,row,3)),.6)
  foot = step(abs(v-.31),.055)*step(abs(u-.46),.34)*step(hash((i,row,4)),.6)
  fine = step(.17,hash((i,row,5)))*clamp(left+right+over+foot)
  end = hash((row,9))
  // A bar code: thin bars, and crowds of them that still show from afar.
  bars = step(hash((floor(x/.034),77)),.18+.68*step(.5,hash((floor(x/.115),78))))

// What a designer puts on it: a ground of `a` and `b` in one of six ways, a
// picture around (ax,ay) that is about `half` cm to each side, and off the front
// (`w` by `h`) a table around tx,ty, a text around lx,ly and a bar code around
// kx,ky. `c` is for lines and small print. The name may stand on a `badge`, 1 an
// oval, 2 a leaning block, 3 a ribbon, whose middle is `by` up; a `medal` that wide
// may have been won. `stars` are the green ones that tomatoes have,
// `pips` those of strawberries, which are narrower below. What lies in a heap may
// be `long`, so many times as long as thick, or be `rings`.
mat _design w=11 h=10 plan=0 a=white b=red c=black pic=0 skin=red deep=red leaf=#4c7a2c many=5 ax=0 ay=-2 half=2 tx=8.4 ty=.6 tw=1.75 th=2.5 lx=-8.4 ly=1.2 lh=1.9 kx=-8.4 ky=-3.2 kw=1.5 badge=0 by=2 bw=3 bh=.8 plate=red rim=white stars=1 pips=0 long=1 rings=0 medal=0 mx=2.3 my=.3 : _smallprint
  off = step(w*.5,abs(x))
  qx = (x-ax)/half
  qy = (y-ay)/half
  // 0: three round fruits, the last before the others, with leaves.
  d1 = len((qx+.52)*(1+.6*pips*max(.08-qy,0)),qy-.08)/.60
  d2 = len((qx-.50)*(1+.6*pips*max(.02-qy,0)),qy-.02)/.58
  d3 = len((qx-.02)*(1+.6*pips*max(-.30-qy,0)),qy+.30)/.66
  s1 = clamp(-.5*(qx+.52)/.60+.55*(qy-.08)/.60+.66*sqrt(max(1-d1*d1,0)))
  s2 = clamp(-.5*(qx-.50)/.58+.55*(qy-.02)/.58+.66*sqrt(max(1-d2*d2,0)))
  s3 = clamp(-.5*(qx-.02)/.66+.55*(qy+.30)/.66+.66*sqrt(max(1-d3*d3,0)))
  seed = pips*smooth(.24,.12,len(fract(qx*6.5+.5*floor(qy*7))-.5,(fract(qy*7)-.5)*.65))
  tone = mix(mix(deep,skin,smooth(-.3,.25,sfbm((qx*1.3,qy*1.3,3),4))),rgb(.72,.50,.12),.8*seed)
  a1 = atan(qy-.36,qx+.46)
  a3 = atan(qy-.10,qx-.02)
  c1 = step(len(qx+.46,(qy-.36)*1.6),.30*(.35+.65*abs(cos(2.5*a1+.4))^1.5))
  c3 = step(len(qx-.02,(qy-.10)*1.8),.34*(.32+.68*abs(cos(2.5*a3))^1.5))
  lu = (qx-.98)*.8+(qy-.35)*.6
  lv = (qy-.35)*.8-(qx-.98)*.6
  sprig = step(lu*lu*2.4+lv*lv*14,.36)
  blade = leaf*(.75+.5*smooth(-.1,.1,lv))*(1+.6*smooth(.025,.008,abs(lv)))
  shine1 = smooth(.16,.05,len(qx+.72,(qy-.34)*1.3))
  shine2 = smooth(.15,.05,len(qx-.30,(qy-.27)*1.3))
  shine3 = smooth(.18,.05,len(qx+.20,(qy+.02)*1.3))
  groove = 1-(1-stars)*.35*smooth(.06,.0,abs(qx-.02+.16*(qy+.30)+.25*(qy+.3)^2))*step(d3,.96)
  art0 = mix(mix(mix(mix(mix(blade,tone*(.22+.9*s1)+shine1*.55,step(d1,1)),tone*(.22+.9*s2)+shine2*.55,step(d2,1)),leaf*(.7+.4*s1),c1*stars),groove*tone*(.25+.95*s3)+shine3*.65,step(d3,1)),leaf*(.7+.6*s3),c3*stars)
  cover0 = max(step(d1,1),step(d2,1),step(d3,1),c1*stars,c3*stars,sprig)
  // 1 and 2: a heap of small round things, as it is and in a bowl.
  way = if(long>1,3.1416*cellid((qx*3.2,qy*3.2,8)),0)
  s = ((qx*cos(way)+qy*sin(way))*many/long,(qy*cos(way)-qx*sin(way))*many,4)
  k = cells(s)
  high = sqrt(max(1-(k/.74)^2,0))
  grain1 = mix(deep,skin,cellid(s))*(.16+1.0*high)*(1+.25*sfbm(s*2.2,2))*(1-.8*rings*smooth(.27,.17,k))+.42*(1-rings)*smooth(.22,.07,cells(s+(.18,-.2,0)))
  crown = .45-.55*qx*qx+.09*snoise((qx*many*.7,2,1))
  art1 = grain1*(.72+.38*clamp(qy+.8))
  cover1 = step(qy,crown)*step((abs(qx)/1.02)^2.6+(max(-qy,0)/.92)^2.6,1)
  rimmed = len(qx/.98,(qy+.12)/.24)
  dish = step(rimmed,1)+step(qy,-.12)*step(abs(qx),.98*sqrt(max(1-((qy+.12)/.86)^2,0)))
  inside = step(len(qx/.90,(qy+.12)/.19),1)
  mound = step(qy,.34-.62*qx*qx+.10*snoise((qx*many*.7,2,1)))*step(-.12,qy)*step(abs(qx),.86)
  china = mix(rgb(.78,.77,.73),b,step(abs(qy+.42+.10*qx*qx),.055))*(.55+.5*smooth(.9,-.6,qx))*mix(1,.8,inside)
  art2 = mix(china,grain1,max(inside,mound))
  cover2 = max(step(.5,dish),mound)
  // 3: two biscuits, one of them dipped.
  e1 = len(qx+.38,qy-.18)/(.64*(1+.022*cos(26*atan(qy-.18,qx+.38))))
  e2 = len(qx-.36,qy+.24)/(.64*(1+.022*cos(26*atan(qy+.24,qx-.36))))
  dots = smooth(.07,.045,len(fract(qx*5.2+.2)-.5,fract(qy*5.2+.3)-.5)*.5)
  baked = mix(skin,deep,.75*smooth(.72,1,min(e1,1.2)*(1-step(e2,1))+min(e2,1.2)*step(e2,1)))*(1+.16*sfbm((qx*5,qy*5,1),3))*(1-.55*dots)
  dip = step(e2,1)*step(.05,qx*.7-qy*.7-.45+.05*sin(qy*9))
  art3 = mix(baked,rgb(.055,.022,.010)*(1+2.2*smooth(.25,0,abs(e2-.80))*smooth(.2,.9,qx-qy)),dip)*(1-.6*step(1,e2)*smooth(1.12,1,e2))
  cover3 = max(step(e1,1),step(e2,1))
  // 4: two fish, nose to tail.
  fu = qx*if(qy>0,1,-1)
  fv = abs(qy)-.30
  belly = .24*max(1-((fu+.12)/.86)^2,0)^.7
  tail = step(.62,fu)*step(abs(fv),(fu-.60)*.62)*step(fu,1)
  back = fv/.24*if(qy>0,1,-1)
  art4 = mix(rgb(.70,.72,.72),rgb(.07,.13,.20),smooth(-.1,.55,back))*(.7+.4*smooth(-.9,.1,back))*(1+.35*sfbm((fu*3,fv*26,2),3))*(1-.9*smooth(.05,.03,len(fu+.80,back*.24-.05)))*(1-.5*smooth(.03,.01,abs(len(fu+1.15,fv*1.2)-.56)))
  cover4 = max(step(abs(fv),belly),tail)
  // 5: ears of corn, fanned out.
  ea = atan(qx,qy+1.35)
  er = len(qx,qy+1.35)
  ek = clamp(floor(ea/.21+.5),-3,3)
  ew = (ea-ek*.21)*er
  et = er-2.0+.09*ek*ek
  full = .062*(1-.6*smooth(-.5,0,et))*(1-.5*smooth(-.6,-.85,et))
  grown = fract(et*10.5-abs(ew)*7+.5*step(0,ew))-.5
  corn = step(-.86,et)*step(et,0)*step((grown/.47)^2+((abs(ew)-.8*full)/full)^2,1)
  hair = step(-.80,et)*step(et,.34)*step(abs(abs(ew)-.8*full-.14*(et+.8)*fract(ek*.37+.55)-.02),.0055)*step(.3,snoise((ew*40,et*2,ek)))
  stalk = step(abs(ew),.016)*step(.35,er)*step(et,-.8)
  art5 = mix(deep,skin*(1.15-.5*smooth(-.1,.5,grown)-.4*step(0,ew)*smooth(0,.1,ew)),corn)
  cover5 = max(corn,hair,stalk)
  // 6: a cup with something hot in it.
  cr = step(len(qx/.60,(qy-.12)/.15),1)
  cb = step(qy,.12)*step(abs(qx),.60*(1-max(.12-qy,0)^3*1.5))*step(-.62,qy)
  ch = step(abs(len((qx-.62)/.8,qy+.18)-.25),.065)*step(.45,qx)
  cs = step(len(qx/1.02,(qy+.62)/.20),1)
  drink = step(len(qx/.53,(qy-.11)/.112),1)
  smoke = smooth(.07,.0,abs(abs(qx+.09*sin(qy*7))-.16))*smooth(.2,.45,qy)*smooth(1.1,.6,qy)
  art6 = mix(mix(mix(rgb(.74,.73,.70)*(.62+.35*smooth(1,-.8,qx)),rgb(.80,.79,.76)*(.55+.5*smooth(.6,-.45,qx)),max(cb,ch)),rgb(.80,.79,.76)*.92,cr),deep*(1+.8*smooth(.1,.5,qx+.3)),drink)
  cover6 = max(max(cr,cb,cs,ch),.5*smoke*(1-cb))
  // 7: a slice of citrus, and the fruit behind it.
  or = len(qx+.22,qy+.12)
  oa = atan(qy+.12,qx+.22)
  pulp = smooth(.55,.52,or)*smooth(.045,.075,or*abs(sin(4.5*oa)))
  oc = clamp(-.5*(qx-.42)/.62+.55*(qy-.16)/.62+.66*sqrt(max(1-(len(qx-.42,qy-.16)/.62)^2,0)))
  slice = mix(mix(skin,rgb(.80,.74,.58),smooth(.68,.65,or)),mix(deep,skin,.5+.8*sfbm((or*3,oa*9,2),3)),pulp)
  art7 = mix(skin*(.22+.95*oc)*(1+.10*sfbm((qx*22,qy*22,1),2)),slice,step(or,.70))
  cover7 = max(step(or,.70),step(len(qx-.42,qy-.16),.62))
  // 8: hills in the morning, with trees along a hedge.
  hl = -.30+.16*sin(qx*1.9+.6)
  hm = -.05+.13*sin(qx*2.6+3.4)
  hr = len(qx-.40,qy-.36)
  tk = floor(qx*3.1+.2)
  tq = (qx-(tk+.3)/3.1)
  crowns = step(len(tq*1.15,qy-hm-.10-.05*hash((tk,3))),.085+.06*hash((tk,4)))*step(.35,hash((tk,5)))
  art8 = mix(mix(mix(mix(rgb(.52,.66,.76),rgb(.84,.78,.55),smooth(.5,-.2,qy)),rgb(.86,.74,.36),smooth(.24,.22,hr)),rgb(.30,.44,.14)*(.8+.6*smooth(-.4,.1,qy)),step(qy,hm)),rgb(.045,.13,.04)*(1+1.6*smooth(.02,.12,tq*-1+qy-hm)),crowns)
  art8 = mix(art8,mix(rgb(.16,.36,.07),rgb(.34,.50,.13),.5+.5*sin((qx*.8+qy*2.2)*13))*(.85+.4*smooth(-1,-.2,qy)),step(qy,hl))
  cover8 = step(len(qx*.92,qy*1.12),.98)
  art = pick(pic,art0,art1,art2,art3,art4,art5,art6,art7,art8)
  cover = pick(pic,cover0,cover1,cover2,cover3,cover4,cover5,cover6,cover7,cover8)*(1-off)
  // Grounds.
  lift = y/h+.5
  wave = h*(.055*sin(x/w*6.0+.7)+.02*sin(x/w*13))
  frame = max(step(h*.5-h*.115,y),step(y,-h*.5+h*.085))
  rules = max(step(abs(y-h*.5+h*.135),h*.0045),step(abs(y+h*.5-h*.105),h*.0045))
  ray = step(.5,fract(atan(y-ay,x-ax)*3.82))
  glow = smooth(1.25,.1,len(x-ax,y-ay)/(w*.62))
  arch = h*.14-.022*h*(x/w*5)^2
  ground = pick(plan,mix(mix(a,b,frame),c,rules),mix(b*(.72+.45*lift),a,smooth(.03,-.03,y+h*.06-wave)*(1-off)),mix(mix(a,mix(a,b,.26),ray*(1-off)),b,max(step(arch,y),step(y,-h*.5+h*.055))),mix(a,b,step(y,-h*.10)),mix(b*(.55+.4*lift),mix(b,a,.45),.8*glow*(1-off)),mix(a,mix(a,b,.75),step(.5,fract(x/w*7.5+.25))*step(y,h*.02)))
  inked = mix(ground,art*(1+.08*sfbm((x*9,y*9,5),2)),cover)
  g = (y-by)/bh
  edge = bh*(1-pick(badge,9,len(x/bw,g),max(abs(x-.12*(y-by))/bw,abs(g)),max(abs(x)/bw-.10*abs(g)+.10,abs(g+.5*(x/bw)^2-.2))))*(1-off)-off
  inked = mix(inked,mix(plate*(1+.18*g),rim,step(abs(edge-.11),.03)),step(0,edge))
  // Gold, with a milled edge, rings and a star.
  mu = x-mx
  mv = y-my
  mr = len(mu,mv)
  ma = atan(mv,mu)
  gold = mix(rgb(.46,.30,.07),rgb(.80,.60,.22),.5+.5*sin(2*ma+.6))*(1-.45*max(step(abs(mr-medal*.40),.015),step(abs(mr-medal*.27),.012)))*(1-.4*step(mr,medal*(.10+.07*cos(5*ma-1.5708)))-.35*step(abs(mr-medal*.335),medal*.03)*step(.45,fract(ma*3.5)))
  inked = mix(inked,gold,step(mr,medal*(.48+.02*cos(ma*28))))
  // The table: a frame, a heavy line under its title, words and numbers.
  t = x-tx
  under = y-ty
  panel = step(abs(t),tw)*step(abs(under),th)
  cell = max(step(tw-.03,abs(t)),step(th-.03,abs(under)),step(abs(under-th+.62),.04),step(abs(t),tw-.12)*step(under,th-.66)*max(step(v,.07),fine*max(step(t,tw*(-.45+.9*end)),step(tw*.55,t)*step(t,tw-.18))))
  l = x-lx
  words = fine*step(abs(l),tw)*step(l,tw*(.45+.9*end))*step(abs(y-ly),lh)*step(.14,hash((row,4)))
  code = step(abs(x-kx),kw)*step(abs(y-ky),kw*.62)
  bar = step(abs(x-kx),kw-.24)*(bars*step(abs(y-ky-.13*kw),kw*.42)+fine*step(abs(y-ky+kw*.46),line*.5))
  inked = mix(inked,pick(plan,c,a,if(y>arch,a,c),if(ly<0,a,c),a,c),words)
  inked = mix(mix(inked,rgb(.72,.71,.66),max(panel,code)),rgb(.032,.03,.032),max(panel*cell,bar))

// Ink of one colour on it, as glossy as the rest.
mat _ink color=black gloss=.75
  stock = .7,1.8,4
  color = color*(1+.05*sfbm(p*3,2))
  rough = .42
  coat = gloss
  coatrough = .11

// A line of letters, bent round something of radius `about`, or on the front of
// something `w` by `h` that swells, with its foot at x0,y0. `face` 0 is bold, 1
// bold with serifs, 2 plain, 3 with serifs; they may lean, or stand on a bow.
def _printed say="A" high=1 face=1 most=9 about=0 lean=0 bow=0 w=13 h=20 swell=0 x0=0 y0=0 : _ink
  serif = face%2
  bold = step(face,1.5)
  k = about+.004
  if about>0
    text say high within most depth .006 serif bold warp ((k+p.z)*sin((p.x+lean*p.y)/k),p.y-bow*p.x^2,(k+p.z)*cos((p.x+lean*p.y)/k)) turn -x0/k*57.3 at 0,y0,0
  else
    text say high within most depth .012 serif bold warp (p.x+lean*p.y,p.y-bow*p.x^2,p.z+swell*(1-(2*(p.x+lean*p.y+x0)/w)^2)*(1-(2*(p.y-bow*p.x^2+y0)/h-1)^2)) at x0,y0,0

// The paper round a tin. What stands out was rubbed white, the ends are frayed,
// the beads of the can show through, and so does the seam where it was glued.
mat _tinlabel r=3.75 h=10 : _design x if(uv.x>r*4.7124,r*7.854,r*1.5708)-uv.x y uv.y-h*.5 h h
  close = h*.5-abs(y)
  frayed = smooth(.0,.03,.07*smooth(.12,.45,sfbm((x*1.3,y*1.3,id*30),4))-close)
  scrape = smooth(.35,.8,scratch(p*.45+id*9,2,1))*smooth(.0,.35,sfbm(p*.35+id*20,2))
  rubbed = smooth(.55,.8,.45+.9*sfbm((x*.6,y*1.7,id*30+4),4))*smooth(.15,.45,sfbm(p*.3+id*21,2))
  seam = step(r*3.02,x)
  color = mix(inked*(1+.05*sfbm(p*.7,3)-.10*seam),rgb(.66,.63,.57),max(frayed,.30*rubbed,.55*scrape))
  rough = .42+.3*frayed
  coat = .8*(1-frayed)*(1-.4*rubbed)
  coatrough = .09+.12*rubbed+.03*sfbm(p*.8,3)
  bump = .010*sin(y*8.4+.4*id)*smooth(3.3,2.8,abs(y))+.03*sfbm((x*.25,y*.18,id*40),3)+.004*sfbm(p*2,3)+.02*seam-.004*scrape

def _can r=3.75 h=11 : tin
  i = r-.1
  // Foot, wall and head, folded over each other.
  lathe 0,.28 i-.5,.28 i-.32,.10 i-.2,.02 r+.02,0 r+.08,.05 r+.08,.30 r+.01,.36 r-.04,.46 r-.04,h-.46 r+.01,h-.36 r+.08,h-.30 r+.08,h-.04 r+.02,h i-.08,h i-.13,h-.06 i-.17,h-.42 i-.24,h-.46 i-.36,h-.42 i-.44,h-.30 i-.62,h-.28 i*.62,h-.27 i*.60,h-.23 i*.56,h-.23 i*.54,h-.27 0,h-.27 round .02
  // The ring to pull it open by.
  group turn 0..360 at 0,h-.27,0
    tube .55*sin(u*6.2832),.17,-1.25+.95*cos(u*6.2832) radius .11 flat .5
    extrude -.55,-.5 .55,-.5 .42,.35 -.42,.35 height .09 round .03 corner .2 at 0,.10,.05
    lathe 0,.26 .16,.26 .22,.2 .24,0 smooth
    ball .1 scale 1,.2,1 at 0,0,1.4

// A tin of food with a paper label round it: `tin say "Marlow"` is of that firm,
// `kind` 0 tomatoes, 1 peas, 2 sweetcorn, 3 beans, 4 peaches and so on up to 9.
// `plan` 0 to 5 is how the label is laid out, `badge` 1 to 3 what the name stands
// on. All of the label is as large as a tin of that size, `h 5.5` or `r 7`, has room for.
def tin say="" kind=99 h=11 r=3.75 plan=99 badge=99 : tin
  o = floor(if(kind>98,rnd(10),kind%10))
  l = floor(if(plan>98,rnd(6),plan%6))
  a = pick(rnd(4),#efe6cf,#f2efe6,#f0dfae,#e6ead9)
  b = pick(o,#b3201c,#1f6b34,#1d4f8c,#7a2d1a,#c9661a,#5a1730,#12466b,#8a1c22,#2d5a4a,#a5641a)
  c = pick(rnd(3),#3a2413,#22242a,#4a1512)
  what = pick(o,"TOMATOES","GARDEN PEAS","SWEETCORN","BAKED BEANS","PEACHES","CHERRIES","MACKEREL","LENTIL SOUP","CHICKPEAS","APRICOTS")
  more = pick(o,"chopped, in rich juice","young and tender","crisp & golden","in tomato sauce","halves in light syrup","pitted, in syrup","fillets in olive oil","ready in four minutes","soaked and steamed","halves in juice")
  s = pick(if(say=="",1+rnd(16),0),say,"Marlow","Wenlow","Pellory","Dunmarrow","Fennock","Marrable","Tansy's","Corvello","Osmere","Brindle","Quillan","Harrable","Orm Mill","Ivo & Daughters","Rosewater","Bell & Thorn")
  f = floor(rnd(4))
  g = floor(if(badge>98,max(rnd(6)-2,0),badge%4))
  // Dark ground behind the name, and behind what stands under it.
  d1 = pick(l,0,1,1,0,1,0)
  e = pick(rnd(4),#a81c1c,#1c3f78,#1f5a34,#2a2320)
  // Some have won a medal, some say more on a strip across the foot of the picture.
  medal = if(rnd()<.3,1.5,0)
  strip = rnd()>.62
  z = min((h-1)/10,r/3.75)
  y = h*.5+z*pick(l,1.43,2.2,2.53,1.98,2.09,2.09)
  under = y-z*(pick(l,1.05,1.05,2.25,1.08,1.05,1.05)+.1*(g>0))
  skin = pick(o,#d3281b,#7fb03a,#f3c02a,#b3532a,#f2a03a,#b01a2c,#ccd0d0,#c8742a,#dcb878,#f0922a)
  deep = pick(o,#b01a10,#4f8a26,#dd9a10,#7a2c14,#e0561f,#5c0c18,#223344,#7a3a16,#b08a48,#d9601c)
  _can r h
  group turn -9..9
    lathe r,.5 r,h-.5 _tinlabel w r*2.933 h h-1 r r plan l a a b b c c pic pick(o,0,1,1,1,0,0,4,2,1,0) many pick(o,5,5,7,4,5,3.4,5,6,4.4,5) half z*pick(o,2.0,2.2,2.2,2.2,2.0,2.2,2.6,2.3,2.2,2.0) ay z*pick(l,-1.9,-2.2,-1.8,-1.7,-1.9,-1.9) tx r*2.24 ty z*.6 tw z*1.75 th z*2.5 lx -r*2.24 ly z*1.2 lh z*1.9 kx -r*2.24 ky z*-3.2 kw z*1.5 skin skin deep deep stars (o<1) medal z*medal mx z*if(strip,2.6,-2.6) my z*pick(l,-.95,-.8,-1.8,-.7,-.9,-.9) badge g by y-h*.5+z*.42 bw z*pick(g,3,3.6,3.4,3.7) bh z*pick(g,.8,.98,.72,.66) plate if(d1,a,e) rim if(d1,b,a)
    _printed s z*if(g,.88,1.35) f z*if(g,5.0,7.4) about r lean if(l==1|g==2,.18,0) bow if(l==2,.012,if(g==3,.036,0))/z color if(g,if(d1,e,a),if(d1,a,b)) y0 y
    _printed what z*.60 (f+3)%4 z*6.6 about r color pick(l,c,a,c,c,a,c) y0 under
    _printed more z*.27 2 z*6 about r color pick(l,c,a,c,c,a,c) y0 under-z*.50
    _printed "NET WT 400 g e" z*.24 2 z*5 about r color pick(l,a,c,a,a,a,c) y0 .5+z*.28
    _printed "Nutrition" z*.34 0 z*3 about r color rgb(.03,.03,.035) x0 r*2.24 y0 h*.5+z*2.68
    if strip
      extrude -1.5*z,-.24*z 1.5*z,-.24*z 1.62*z,0 1.5*z,.24*z -1.5*z,.24*z -1.62*z,0 height .008 round 0 _ink color e warp ((r+.006+p.y)*sin(p.x/r),.5+z*1.03-p.z,(r+.006+p.y)*cos(p.x/r))
      _printed pick(rnd(4),"SINCE 1904","EXTRA FINE","BY HAND","READY TO EAT") z*.27 0 z*3 about r+.012 color a y0 .5+z*.9
    if l<1
      _printed pick(rnd(3),"PICKED & PACKED THE SAME DAY","A FAMILY FIRM SINCE 1904","NOTHING ADDED, NOTHING LOST") z*.22 2 z*6.4 about r color a y0 h-.5-z*.7

// The walls of a carton, unrolled from the middle of the front round the corners;
// the words are on the left and on the back. Where the board was creased or
// knocked its grey shows.
mat _boxprint w=13 h=20 d=5 : _design x uv.x-d-w*.5 y uv.y-h*.5 tx (w+d)*.5 tw if(uv.x>w+2*d,w*.40,d*.5-.4) ty h*.12 th h*.20 lx if(uv.x>w+2*d,w+d,-(w+d)*.5) lh h*.32 ly h*.10 kx -(w+d)*.5 kw min(d*.5-.4,1.6) ky -h*.36
  grit = sfbm(p*1.3+id*30,4)
  worn = smooth(.50,.75,.45+.6*grit+.35*step(2,curve)-.35*step(curve,1))
  scrape = smooth(.35,.8,scratch(p*.3+id*9,2,1))*smooth(.0,.35,sfbm(p*.2+id*20,2))
  rubbed = smooth(.62,.9,.45+.9*sfbm((x*.4,y*.5,id*30+4),4))*smooth(.15,.45,sfbm(p*.2+id*21,2))
  color = mix(inked*(1+.05*sfbm(p*.4,3)),rgb(.60,.56,.48),max(.85*worn,.16*rubbed,.4*scrape))
  rough = .40+.35*worn
  coat = .7*(1-worn)*(1-.5*rubbed)
  coatrough = .11+.14*rubbed+.03*sfbm(p*.8,3)
  bump = .05*sfbm((x*.13,y*.10,id*40),3)+.004*sfbm(p*2,3)-.008*worn-.004*scrape

mat _board color=rgb(.52,.47,.39) : card

// A carton with all its print, whatever is in it. On `l` see the ground of a
// design, on `f` the face of its letters, on `g` the badge.
def _packed s="A" what="B" more="C" net="500 g e" w=13 h=20 d=5 l=0 f=0 g=0 a=white b=red c=black e=red skin=red deep=red pic=0 many=5 long=1 rings=0 : card
  d1 = pick(l,0,1,1,0,1,0)
  swell = .12..0.30
  y = pick(l,.745,.80,.78,.76,.80,.78)*h
  extrude -w*.5,-d*.5 -w*.5,d*.5 w*.5,d*.5 w*.5,-d*.5 height h corner .08 round .05 _boxprint w w h h d d line .21 plan l a a b b c c pic pic many many long long rings rings skin skin deep deep half min(w,h*.78)*pick(pic,.36,.42,.42,.36,.42,.38,.36,.38) ay -h*.20 badge g by y-h*.5+h*.031 bw w*pick(g,.4,.43,.41,.43) bh h*pick(g,.05,.072,.058,.05) plate if(d1,a,e) rim if(d1,b,a) warp (p.x*(1+.010*sin(p.y*.3)),p.y,p.z+if(p.z>0,1,-1)*swell*(1-(2*p.x/w)^2)*(1-(2*p.y/h-1)^2)*smooth(0,d*.4,abs(p.z)))
  // The lid, glued down not quite flat.
  group tilt .4..2.2,0 at 0,h-.01,-d*.5
    box w-.08,.05,d-.12 round .02 _board color mix(if(d1,b,a),a,.08) at 0,0,d*.5
  // As far before the board as that may be from its true shape.
  group at 0,0,d*.5+h*.0006
    _printed s h*if(g,.066,.095) f w*if(g,.66,.84) lean if(l==1|g==2,.18,0) bow if(l==2,.004,if(g==3,.135*h/w^2,0)) color if(g,if(d1,e,a),if(d1,a,b)) w w h h swell swell y0 y
    _printed what h*.036 (f+3)%4 w*.76 color pick(l,c,a,a,c,a,c) w w h h swell swell y0 y-h*(.068+.012*(g>0))
    _printed more h*.0175 2 w*.7 color pick(l,c,a,a,c,a,c) w w h h swell swell y0 y-h*(.106+.012*(g>0))
    _printed net h*.018 0 w*.4 color pick(l,a,c,a,a,a,c) w w h h swell swell x0 w*.34 y0 h*.03
  if d>4
    _printed "Nutrition" .34 0 d*.7 color rgb(.03,.03,.035) turn -90 at w*.5*(1+.010*sin(h*.246-.1))+.01,h*.82-.5,0

// Food from a shelf in a carton: `packet say "Fennick"`; `kind` 0 pasta, 1 oats, 2
// soup, 3 tea, 4 biscuits, 5 nuts, 6 rice, 7 fruit tea. `plan` 0 to 5 is how it is
// laid out, `badge` 1 to 3 what the name stands on.
def packet say="" kind=99 plan=99 badge=99 w=12..14 h=18..21 d=4..5.5 : card
  o = floor(if(kind>98,rnd(8),kind%8))
  l = floor(if(plan>98,rnd(6),plan%6))
  g = floor(if(badge>98,max(rnd(6)-2,0),badge%4))
  s = pick(if(say=="",1+rnd(16),0),say,"Halder","Morrone","Fennick","Casa Lume","Pippin's","Tillworth","Oddfield","Brannock","Lunetta","Saltmarsh","Orrilo","Hazelby","Kell Acre","Mill & Moor","Nonna Ilse","Larkwold")
  what = pick(o,"PASTA SHAPES","ROLLED OATS","TOMATO SOUP","GREEN TEA","GINGER BISCUITS","HAZELNUTS","LONG GRAIN RICE","ORANGE TEA")
  more = pick(o,"durum wheat, slowly dried","wholegrain, ready in 3 minutes","4 servings, just add water","50 bags, picked by hand","baked with real butter","roasted, with a pinch of salt","fluffy every time","25 bags of black tea with peel")
  net = pick(o,"500 g e","750 g e","4 x 21 g","50 x 2 g","300 g e","150 g e","1 kg e","25 x 2 g")
  a = pick(rnd(4),#f2efe6,#efe0b8,#e9e4da,#f0d489)
  b = pick(o,#c4481a,#1f5fa8,#a81c24,#2f6a3a,#5c2a50,#b8860f,#17456b,#8c3a10)
  c = pick(rnd(3),#2a1812,#1d2130,#3a1512)
  e = pick(rnd(4),#a81c1c,#1c3f78,#1f5a34,#2a2320)
  skin = pick(o,#e0b25a,#d9a94a,#c8361f,#9aa84a,#c98a3a,#c08a50,#e6e0cc,#f09a20)
  deep = pick(o,#b07a28,#8a5a1c,#8a1410,#7a5a14,#7a3f12,#7a4a24,#b8b098,#d9660c)
  _packed s s what what more more net net w w h h d d l l f floor(rnd(4)) g g a a b b c c e e skin skin deep deep pic pick(o,1,5,2,6,3,1,2,7) many pick(o,4.5,8,7,7,4.2,4,11,5) long pick(o,2.2,1,1,1,1,1,2.6,1)

// What one pours into a bowl in the morning, in a tall carton: `cereal_box say
// "Goldlings"`; `kind` 0 corn, 1 oats, 2 cocoa, 3 with fruit.
def cereal_box say="" kind=99 w=19 h=29 d=6.2 : card
  o = floor(if(kind>98,rnd(4),kind%4))
  s = pick(if(say=="",1+o*2+rnd(2),0),say,"Sunny Hoops","Goldlings","Oat Orbits","Morning Mill","Cocoa Moons","Bumble Bites","Red Berry Crunch","Orchard Flakes")
  what = pick(o,"HONEY AND CORN","WHOLE OATS","COCOA AND RICE","FRUIT AND WHEAT")
  more = pick(o,"crunchy rings with a drop of honey","toasted slowly, with nothing to hide","turns the milk to chocolate","with real pieces of dried fruit")
  net = pick(o,"375 g e","500 g e","400 g e","450 g e")
  a = pick(o,#f6d23a,#f0e6cc,#e8dcc4,#f4efe4)
  b = pick(o,#d3281b,#c9661a,#4a2416,#a81c34)
  e = pick(o,#1c4fa0,#8a2c12,#c9801a,#a81c34)
  skin = pick(o,#e8b03a,#d9a45a,#6a3416,#c8863a)
  deep = pick(o,#c07a18,#a06a28,#3a1a0a,#a8282a)
  _packed s s what what more more net net w w h h d d l pick(o,2,4,2,1) f 0 g pick(rnd(3),0,2,3) a a b b c #2a1812 e e skin skin deep deep pic 2 many pick(o,5,6.5,8,6) long pick(o,1,1.7,1.8,1) rings (o<1)

// The board of a drinks carton: coated, so it shines and no grey shows, but it
// is dented where it was held. The ears of its top are folded down its sides.
mat _milkprint w=7 h=20 d=7 : _design x uv.x-d-w*.5 y uv.y-h*.5 tx (w+d)*.5 tw if(uv.x>w+2*d,w*.40,d*.5-.7) ty -1.2 th 3.1 lx if(uv.x>w+2*d,w+d,-(w+d)*.5) lh h*.22 ly -h*.05 kx -(w+d)*.5 kw 1.7 ky -h*.36
  flank = step(w*.5,abs(x))*step(abs(x),w*.5+d)
  z = w*.5+d*.5-abs(x)
  ear = (abs(z)/(d*.5)-1)+(h-d*.236-z*.38-uv.y)/(d*.472)
  bent = flank*smooth(-.03,.0,ear)*smooth(.06,.03,ear)
  crease = smooth(.72,.9,.5+.9*sfbm((x*.5,y*.35,id*30+4),3))
  color = mix(inked*(1+.05*sfbm(p*.4,3)),rgb(.70,.69,.65),max(.35*bent,.5*step(3.2,curve)*smooth(.05,.40,sfbm(p*1.5+id*8,3))))
  rough = .42
  coat = .75
  coatrough = .10+.10*crease+.03*sfbm(p*.8,3)
  bump = .07*sfbm((x*.16,y*.12,id*40),3)-.05*flank*smooth(-.02,.02,ear)+.03*crease*sfbm(p*.9,2)+.004*sfbm(p*2,3)

// The same board without print.
mat _coated color=white : card
  stock = .7,1.8,4
  rough = .42
  coat = .75
  coatrough = .11
  bump = .05*sfbm(p*.2+id*9,2)

def _screwcap r=1.38 h=1.5 : plastic color rgb(.80,.80,.78)
  lathe 0,0 r+.35,0 r+.35,.18 r+.12,.30 r+.05,.42 0,.42 round .04
  extrude (r+.028*cos(u*377))*cos(u*6.2832),(r+.028*cos(u*377))*sin(u*6.2832) height h-.25 round .06 at 0,.42,0
  lathe 0,h+.17 r-.22,h+.17 r-.06,h+.10 r-.02,h smooth

// A litre of milk in a carton with a slanting top and a screw cap: `milk_carton
// say "Alderbeck"`; `kind` 0 whole, 1 semi-skimmed, 2 skimmed.
def milk_carton say="" kind=99 w=7 d=7.2 h=20 : card
  o = floor(if(kind>98,rnd(5),kind%5))
  l = pick(o,1,3,1,4,1)
  a = #eeeeea
  b = pick(o,#1a3f8f,#2f7f3e,#a8242c,#3d6fae,#1c6a72)
  s = pick(if(say=="",1+rnd(6),0),say,"Alderbeck","Orm Valley","Lowmoor","Hillend","Cowslip Lane","Brackwater")
  f = floor(rnd(4))
  sag = .10..0.22
  z = min(h/20,w/7)
  group turn -2..2
    extrude -w*.5,-d*.5 -w*.5,d*.5 w*.5,d*.5 w*.5,-d*.5 height h corner .12 round .04 _milkprint w w h h d d line .18 plan l a a b b c #1c2440 pic 8 half 2.8*z ay -h*.28 skin b warp (p.x*(1+sag*.12*sin(p.y*.157)),p.y-.404*d*(.5+p.z/d)*smooth(h*.80,h-.12,p.y),p.z*(1+sag*.12*sin(p.y*.157)))
    box w-.02,.04,d/cos(22deg)-.02 round .02 _coated color if(l==3,a,b*1.12) tilt 22,0 at 0,h-d*.202-.02,0
    group tilt 22,0 at 0,h-d*.202,0
      _screwcap 1.38*z 1.5*z at 0,0,d*.243
      // The seam across, folded back.
      box w-.12,.07,1.05*z round .03 _coated color a tilt -3,0 at 0,.02,-.65*z
      box w-.12,.05,.10 round .02 _coated color rgb(.60,.60,.58) at 0,.03,-.12*z
    group at 0,0,d*.5+sag*.4+.02
      _printed s .85*z f w*.84 color if(l==3,b,a) y0 h*.70
      _printed "milk" 1.9*z 0 w*.8 color if(l==3,b,a) y0 h*.565
      _printed pick(o,"whole","semi-skimmed","skimmed","whole, organic","lactose free") .50*z 2 w*.8 color if(l==3,b,a) y0 h*.525
      _printed "1 L e" .55*z 0 2 color pick(l,b,b,b,a,a) x0 w*.32 y0 .7*z

// A label stuck on glass, with a hem in the colour of its small print.
mat _jarlabel w=8 h=5 : _design x uv.x y -uv.y w w h h
  cut = len(max(abs(x)-w*.5+.35,0),max(abs(y)-h*.5+.35,0))
  hem = step(.24,cut)*step(cut,.28)+max(step(abs(abs(x)-w*.5+.10),.02)*step(abs(y),h*.5-.35),step(abs(abs(y)-h*.5+.10),.02)*step(abs(x),w*.5-.35))
  stain = smooth(.1,.45,sfbm(p*.5+id*33,3))
  color = mix(inked,c,hem*.8)*(1+.05*sfbm(p*.7,3))*mix((1,1,1),(.93,.86,.74),.6*stain)
  rough = .5
  coat = .6
  coatrough = .14+.05*sfbm(p*.8,3)
  bump = .012*sfbm((x*.6,y*.5,id*40),3)+.006*smooth(.2,.5,sfbm((x*1.4,y*1.4,id*41),3))

// What is boiled with sugar, with fruit in it.
mat _preserve color=rgb(.35,.02,.03)
  stock = 1.3,1.6,3
  lump = cellid(p*1.3+.3*sfbm(p*2,2))
  color = color*(.55+.8*lump)*(1+.4*sfbm(p*2.2,3))
  rough = .25
  sss = .8
  radius = (.35,.08,.04)
  bump = .03*crack(p*1.3+.3*sfbm(p*2,2))

// A twist-off lid with a fine rim; a colour is that of its lacquer.
def _twistlid r=3 h=1.5 : glossy
  lathe r-.35,.0 r-.02,.0 r+.06,.05 r+.06,.16 r,.22 r-.01,h-.35 r-.10,h-.08 r-.28,h r-.55,h-.03 r-.75,h-.14 r*.3,h-.12 r*.28,h-.08 0,h-.08 round .03

// A jar of jam with a label: `jam_jar say "Hedgeley"`; `kind` 0 strawberry, 1
// orange, 2 blackcurrant, 3 cherry, 4 honey, 5 gooseberry; `full .5` is half eaten.
def jam_jar say="" kind=99 r=3.4 h=11.5 full=.80..0.92 : glass
  o = floor(if(kind>98,rnd(6),kind%6))
  l = floor(pick(rnd(4),0,2,3,4))
  a = pick(rnd(3),#f1ecdc,#f4f1ea,#efe3c0)
  b = pick(o,#8c1f2b,#c0651a,#4a2350,#7d1838,#a08018,#2c5a3a)
  c = pick(rnd(3),#3a1a14,#2a2622,#2f2440)
  what = pick(o,"STRAWBERRY","ORANGE","BLACKCURRANT","CHERRY","HONEY","GOOSEBERRY")
  jam = pick(o,rgb(.42,.018,.016),rgb(.74,.27,.02),rgb(.07,.006,.022),rgb(.22,.006,.014),rgb(.72,.38,.05),rgb(.42,.40,.08))
  s = pick(if(say=="",1+rnd(8),0),say,"Mrs Tolliver","Quince & Ivy","Hedgeley","Pellory","Far Orchard","Thimble","Wrenfield","Aunt Odile")
  f = pick(rnd(3),1,3,1)
  d1 = pick(l,0,1,1,0,1)
  e = pick(rnd(3),#8c1f2b,#2c3a5a,#33502c)
  g = floor(max(rnd(4)-1,0))
  skin = pick(o,#d3281b,#f09020,#7a4488,#b01a2c,#e0a020,#a8b850)
  deep = pick(o,#a01810,#d9660c,#2c1236,#5c0c18,#b06a10,#6a8020)
  lift = .0..0.16
  corner = if(rnd()>.5,1,-1)
  y = h*pick(l,.335,.0,.365,.335,.35)
  z = min(h/11.5,r/3.4)
  // How high the jam stands, and never above the shoulder.
  top = min(full/.86,1)
  // Its wall is straight where the label is: a curve through few points bulges.
  lathe 0,.35*z r*.80,.30*z r*.86,0 r*.95,.08*z r,.7*z r,h*.12 r,h*.13 r,h*.65 r,h*.70 r*.985,h*.75 r*.90,h*.815 r*.86,h*.835 r*.86,h*.97 r*.80,h*.97 shell .24 smooth
  lathe 0,.62*z r*.78,.60*z r-.42,.85*z r-.26,1.3*z r-.26,h*.70*top r*.985-.26,h*.745*top 0,h*.745*top+.05 _preserve color jam round .1
  _twistlid r*.90 1.55 color pick(rnd(4),b,rgb(.72,.70,.64),rgb(.55,.40,.12),b) at 0,h*.865,0
  group turn -14..14 tilt 0,-1.2..1.2 at 0,h*.13+rnd(-.12,.12),0
    // Paper cut to size and laid round; one corner has come loose.
    extrude -r*1.25,-h*.25 r*1.25,-h*.25 r*1.25,h*.25 -r*1.25,h*.25 height .012 corner .35 round 0 _jarlabel h h*.5 w r*2.5 plan l a a b b c c pic pick(o,0,7,1,0,8,1) many 3.2 pips (o<1) half h*.115 ay -h*.105 skin skin deep deep line .17 tx 90 lx 90 kx 90 badge g by y-h*.25+.29*z bw r*.87 bh z*pick(g,.5,.68,.52) plate if(d1,a,e) rim if(d1,b,a) warp ((r+.03+p.y+lift*smooth(.80,1.05,corner*p.x/r*.4+p.z/h*2))*sin(p.x/r),h*.25-p.z,(r+.03+p.y+lift*smooth(.80,1.05,corner*p.x/r*.4+p.z/h*2))*cos(p.x/r))
    _printed s z*if(g,.60,.78) f if(g,r*1.2,r*2.05) about r+.052 lean .18*(g==2) color if(g,if(d1,e,a),if(d1,a,b)) y0 y
    _printed what z*.38 pick(f,2,2,0,2) r*2 about r+.052 color pick(l,c,a,c,c,a) y0 y-z*(pick(l,.74,.74,1.22,.74,.74)+.16*step(.5,g))
    _printed "340 g e" z*.20 2 2 about r+.052 color a x0 r*.95 y0 z*.16

// What fills a jar of spice: flakes or seeds, `bits` to the centimetre, or a
// powder, which has no `gaps`, pressed against the glass.
mat _spice color=rgb(.3,.2,.05) bits=5 gaps=1 : matte
  c = p*(bits*1.5,bits,bits*1.2)+.55*sfbm(p*bits*.5,2)
  k = cellid(c)
  color = color*(.55+.85*k)*(1-.65*gaps*smooth(.13,.0,crack(c)))*mix((1,1,1),(1.12,1,.72),gaps*hash(k*77))
  color = mix(color,color*(1.45,1.4,1.2)+.03,step(.84,k)*gaps)
  rough = .85
  bump = .04*gaps*smooth(0,.3,crack(c))+.02*sfbm(p*6,2)

// Paper with a head in the colour of its kind that ends in an arch, a sprig, and
// two lines at the foot; or full of small print.
mat _tag w=3.8 h=4 hue=green wordy=0 : _smallprint x uv.x-w*.5 y uv.y-h*.5
  head = step(h*.5-h*.20-.10*h*(1-(2*x/w)^2),y)
  lines = max(step(abs(y+h*.40),.018),step(abs(y+h*.435),.008))*step(abs(x),w*.42)
  // Five leaves on a stem.
  sx = abs(x+.04*sin(y*5))
  sy = y-h*.035
  pair = fract(sy*3.4-sx*1.6)-.5
  leaves = step(sx,.40-.55*max(sy-.1,0))*step((pair/.36)^2+((sx-.17)/.16)^2,1)+step(sx,.018)
  sprig = clamp(leaves)*step(-.44,sy)*step(sy,.44)
  color = mix(rgb(.78,.77,.72),hue,(1-wordy)*max(head,lines,sprig))
  color = mix(color,rgb(.05,.05,.055),wordy*fine*step(abs(x),w*.42)*step(abs(y),h*.42)*step(x,w*(.1+.5*end)))
  color = color*(1+.05*sfbm(p*.7,3))
  rough = .5
  coat = .55
  coatrough = .13
  bump = .01*sfbm(p*.8+id*9,3)

// A square jar of spice with a cap in the colour of its kind: `spice_jar say
// "SAFFRON"`; `kind` 0 paprika, 1 oregano, 2 turmeric, 3 pepper and so on up to 9.
def spice_jar say="" kind=99 w=4.3 h=10.4 full=.5..0.96 : glass
  o = floor(if(kind>98,rnd(10),kind%10))
  what = pick(if(say=="",1+o,0),say,"PAPRIKA","OREGANO","TURMERIC","PEPPERCORNS","GINGER","THYME","CUMIN SEED","CHILLI FLAKES","NUTMEG","BAY LEAF")
  how = pick(o,"from red peppers, mild","rubbed leaves","ground root","whole and black","ground, with a bite","leaves from the hills","whole seed","dried in the sun","finely ground","broken by hand")
  tone = pick(o,#a04a22,#6a9440,#c08a2a,#444446,#c08a2a,#6a9440,#c08a2a,#a04a22,#84603a,#6a9440)
  firm = pick(rnd(4),"WENLOW","ORM MILL","PELLORY","HAZELBY")
  dust = pick(o,rgb(.46,.14,.045),rgb(.44,.38,.18),rgb(.66,.36,.04),rgb(.085,.065,.050),rgb(.62,.47,.25),rgb(.33,.33,.18),rgb(.46,.32,.15),rgb(.50,.13,.05),rgb(.38,.23,.13),rgb(.36,.38,.19))
  bits = pick(o,14,5,14,3.2,14,6.5,6,4.5,14,3.4)
  gaps = pick(o,0,1,0,1,0,1,1,1,0,1)
  // The cap and the label are as large as such a jar has room for.
  z = min(h/10.4,w/4.3)
  high = (h-.45-z*2.35)*full
  box w,h-z*2.3,w round .45
  box w-.36,h-.45-z*2.3,w-.36 round .32 air at 0,.30,0
  box w-.38,high,w-.38 round .30 _spice color dust bits bits gaps gaps at 0,.31,0 warp (p.x,p.y+smooth(high*.8,high,p.y)*(.35*p.x*snoise((full*99,1,2))+.25*sfbm((p.x*.7,p.z*.7,full*50),2)),p.z)
  group at 0,h-z*2.32,0
    box w+.04,z*1.66,w+.04 round z*.22 plastic color tone
    box w+.04,z*.68,w+.04 round z*.24 plastic color tone at 0,z*1.64,0
    box z*1.5,z*.22,z*.16 round z*.06 plastic color tone at 0,z*1.62,w*.5
  group tilt 0,-1.6..1.6 at 0,h*.17+z*rnd(-.2,.2),w*.5+.006
    box w-.62,z*3.9,.012 round 0 _tag h z*3.9 w w-.62 hue tone line .16
    group at 0,0,.010
      _printed firm z*.32 1 z*2.2 color rgb(.79,.78,.73) y0 z*3.26
      _printed what z*.46 1 w-.95 color rgb(.05,.05,.055) y0 z*1.05
      _printed how z*.19 2 w-1.0 color rgb(.05,.05,.055) y0 z*.68
      _printed pick(rnd(3),"38 g e","45 g e","21 g e") z*.17 0 1 color rgb(.05,.05,.055) y0 z*.12
  group turn -90 tilt 0,-1..1 at w*.5+.006,h*.17,0
    box w-.7,z*4.6,.012 round 0 _tag h z*4.6 w w-.7 wordy 1 line .15
