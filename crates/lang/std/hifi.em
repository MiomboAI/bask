// Records and what plays them.

// The groove is finer than any pixel: along it the disc is smooth, across it
// rough, which turns every lamp into two opposite fans of light. They stand
// still while the record turns, so all of this varies across the radius only.
// Songs are parted by smooth bands; a mirror leads to the label.
mat vinyl r=15.1 color=rgb(.0075,.0075,.0082)
  stock = 1.3,1.4,6
  d = len(p.x,p.z)
  pause = min(abs(d-7.7-rnd()),abs(d-9.9-rnd()),abs(d-11.8-.8*rnd()),abs(d-13.4))
  groove = step(.7,abs(n.y))*smooth(6,6.05,d)*smooth(r-.42,r-.47,d)*smooth(.05,.08,pause)
  loud = .7*sfbm((d*1.7,0,id*9),2)+.7*sfbm((d*9,3,id*9),3)
  q = p*2.6+id*40
  dust = smooth(.03+.10*hash(floor(d*9)),.02,cells(q))*step(.988,cellid(q))*step(.7,n.y)
  color = mix(color,rgb(.30,.28,.25),dust)
  // The land between the grooves mirrors the room, their flanks draw it out
  // towards the spindle: the louder they are cut, the more of it.
  rough = mix(.045+.02*groove,.9,dust)
  haze = groove*clamp(.42+.35*loud,.1,.8)
  spec = 1-groove*clamp(.15-.4*loud,0,.4)
  aniso = groove

mat _label color=rgb(.42,.07,.03) : paper
  d = len(p.x,p.z)
  worn = smooth(1.3,.4,d+.3*sfbm(p*3+id*9,3))
  color = mix(color*(1+.06*sfbm(p*2,3)),rgb(.55,.47,.36),.35*worn)
  rough = .45+.2*worn
  bump = bump-.02*smooth(.05,.01,abs(d-3.5))

// Letters around the edge of a label of radius r.
def _ringtext say="ALL RIGHTS RESERVED" high=.14 r=4.6 : matte
  text say high depth .004 flat warp ((r-p.z)*sin(p.x/r),p.y,-(r-p.z)*cos(p.x/r))

// A long-playing record, lying flat. `say` is the title on its label, `sleeve`
// the colour of that and `ink` of the letters.
def record say="Night Songs" sleeve=rgb(.42,.07,.03) ink=rgb(.72,.63,.44) : vinyl
  lathe .36,0 5.1,0 5.6,.03 14.5,.03 14.9,0 15.1,.03 15.1,.15 14.9,.18 14.5,.145 5.6,.145 5.1,.19 .36,.19 .36,0 seg 180
  lathe .36,.192 5,.192 5,.2 .36,.2 seg 96 _label color sleeve
  group at 0,.2,0 matte color ink
    text say .62 depth .004 flat serif at 0,0,-2.1
    text "SIDE ONE" .22 depth .004 flat at -3.1,0,.1
    text "33 1/3" .22 depth .004 flat at 3.1,0,.1
    text "1  Slow Rain   3:42" .19 depth .004 flat at 0,0,1.5
    text "2  The Long Way Home   4:18" .19 depth .004 flat at 0,0,1.85
    text "3  Lamplight   2:57" .19 depth .004 flat at 0,0,2.2
    text "4  Until Tomorrow   5:06" .19 depth .004 flat at 0,0,2.55
    _ringtext "EVENING RECORDS  -  STEREO  -  ER 1733" .2 4.35
    _ringtext "ALL RIGHTS OF THE PRODUCER RESERVED" .12 4.55 turn 180

mat _print w=31.4 kind=0 a=rgb(.70,.60,.42) b=rgb(.50,.13,.05) c=rgb(.03,.06,.09) : card color=rgb(.70,.64,.52)
  x = p.x/w
  y = -p.z/w
  hills = y+.18-.07*sfbm((x*2.4,kind,3),3)
  disk = smooth(.004,0,len(x-.12,y-.10)-.17)
  picture = mix(mix(a,b,disk*(1-.75*step(.5,fract(y*26))*step(y,.12))),c,smooth(.004,0,hills))
  worn = smooth(.35,.75,.4*sfbm(p*.5+id*30,4)+smooth(1.1,0,w*.5-max(abs(p.x),abs(p.z))))
  ring = smooth(.35,.05,abs(len(p.x,p.z)-14.9))*smooth(-.2,.5,sfbm(p*.25+id*9,3))
  color = mix(picture,rgb(.66,.60,.50),max(.65*worn,.16*ring))*step(.5,n.y)+color*.8*step(n.y,.5)
  rough = .42+.3*worn
  coat = .2*(1-worn)
  coatrough = .2

// The cover of a record.
def sleeve w=31.4 kinds=6 : _print
  k = floor(rnd()*6)
  box w,.35,w round .12 w w kind k warp (p.x,p.y+.25*smooth(8,16,abs(p.x))*sfbm((p.x*.05,k,p.z*.06),2),p.z)

// --- Turntable. Its arm rides the groove where three songs are over; look at
// it `on turntable.head`.

mat _rubbermat : rubber
  d = len(p.x,p.z)
  bump = .03*cos(d*9)

mat _black : plastic
  color = rgb(.021,.021,.022)

// Plugged into the arm by its collar: a plate with two slots, and a cartridge
// screwed to it from above. It stands on its needle, its axis runs along +z.
def _headshell : aluminium brushed
  group at 0,1.9,0
    lathe 0,-1.3 .43,-1.3 .46,-1.27 .46,-1.12 .55,-1.09 .55,-.98 .5,-.95 .5,-.9 0,-.9 round .015 steel polished tilt 90,0
    extrude (sin(u*tau),cos(u*tau))*(.565+.014*cos(u*tau*44)) height .5 round .035 steel polished tilt 90,0 at 0,0,-.9
    lathe 0,-.4 .5,-.4 .5,-.35 .56,-.32 .56,-.06 .53,-.03 0,-.03 round .015 steel polished tilt 90,0
    cyl .5 .08 rubber tilt 90,0 at 0,0,-.04
    box 1.74,.26,5.05 round .035 at 0,-.10,2.55
    box 1.74,.34,.3 round .035 at 0,-.36,.19
    text "STEREO" .36 depth .003 flat bold paint color rgb(.03,.03,.03) turn -90 at .1,.16,1.9
    for i 2
      extrude .15*sin(u*tau),.15*cos(u*tau)+if(cos(u*tau)>0,.46,-.46) height .004 matte color rgb(.006,.006,.006) at (i-.5)*1.24,.16,3.75
      screw .21 .11 turn i*50+20 at (i-.5)*1.24,.16,3.85
      box .22,.06,.22 brass at (i-.5)*.62,-.30,2.6
    tube .84,.03,2.7 1.15,.05,2.74 1.6,.02,2.95 2.05,-.10,3.3 2.35,-.3,3.6 radius .15 flat .3 steel polished
    box 1.72,.22,1.75 round .04 _black at 0,-.32,3.8
    box 1.46,.86,2.1 round .1 _black at 0,-1.14,3.75
    box 1.30,.62,1.25 round .12 plastic color rgb(.42,.018,.012) tilt 7,0 at 0,-1.42,4.35
    tube 0,-1.40,4.2 0,-1.84,5.0 radius .028 aluminium
    lathe 0,0 .02,.05 .035,.12 0,.12 steel at 0,-1.90,5.0
    // Fluff that the needle has swept up.
    for i 3
      tube 0,0,0 .05,.04,.03 .12,.03,.10 .14,.09,.17 radius .0035 seg 4 cotton turn 0..360 tilt -30..30 at 0,-1.86,5.0
    for i 4
      tube (i-1.5)*.16,-.02-.16*(i%2),.1 (i-1.5)*.30,-.30-.16*(i%2),.9 (i-1.5)*.34,-.42-.2*(i%2),1.8 (i-1.5)*.26,-.52-.24*(i%2),2.75 radius .035 plastic color if(i<1,rgb(.5,.03,.02),if(i<2,rgb(.03,.22,.07),if(i<3,rgb(.7,.7,.68),rgb(.03,.09,.35))))

// The arm lies with its pivot at 0 and points to +z: out, round and back, so
// that the needle ends up straight ahead of the pivot.
def _tonearm : steel polished
  tube 0,0,-3.2 0,0,8.5 .35,0,10.6 1.5,0,13 2.5,0,15 2.68,0,16.3 2.2,0,17.6 radius .42
  cyl .82 1.7 round .06 steel brushed tilt 90,0 at 0,0,-.85
  cyl .55 2.9 round .05 tilt 0,90 at -1.45,0,0
  lathe .5,-6.7 1.62,-6.7 1.7,-6.62 1.7,-4.5 1.62,-4.42 .5,-4.42 round .02 steel brushed tilt 90,0
  lathe .5,-4.4 1.55,-4.4 1.6,-4.35 1.6,-3.75 1.5,-3.7 .5,-3.7 _black tilt 90,0
  group tilt 90,0 at 0,0,-4.1
    _wraptext "0  I  1  I  2  I  3  I  0  I  1  I  2  I  3  I" .26 1.61 paint color rgb(.7,.7,.68)

// What carries it: a turned foot, a fork with the bearings, the lever that
// lifts it and the clip it rests in.
def _armbase : anodised color rgb(.40,.40,.41)
  lathe 0,0 4,0 4,.32 3.85,.42 2.6,.46 2.5,.9 2.45,.95 0,.95 round .04 brushed
  extrude (sin(u*tau),cos(u*tau))*(2.15+.025*cos(u*tau*60)) height .75 round .06 _black at 0,.95,0
  cyl 1.35 1.6 round .05 brushed at 0,1.7,0
  box 3.9,.45,1.7 round .12 steel brushed at 0,3.1,0
  for i 2
    box .42,2.2,1.7 round .14 steel brushed at (i-.5)*3.5,3.2,0
    screw .3 .12 tilt 0,if(i<1,-90,90) at (i-.5)*3.9,4.5,0
  cyl .8 .75 round .06 brushed at 3.0,.4,2.0
  cyl .62 .5 round .06 _black at 3.0,1.1,2.0
  tube 1.9,1.9,1.4 2.6,2.0,2.2 3.3,2.5,3.3 3.5,3.2,4.3 radius .11
  ball .2 _black at 3.52,3.2,4.4
  tube -1.6,3.75,2.3 -.6,3.88,2.35 .8,3.88,2.35 1.6,3.75,2.3 radius .13 rubber
  tube 1.5,1.6,1.6 1.6,3.75,2.3 radius .12

def _armrest : anodised color rgb(.40,.40,.41)
  lathe 0,0 .75,0 .75,.18 .4,.3 .3,.42 .3,3.7 0,3.7 round .03
  box 1.5,.28,.9 round .1 _black at 0,3.65,0
  box .22,1.05,.9 round .09 _black at -.64,3.7,0
  box .22,.75,.9 round .09 _black at .64,3.7,0
  tube .64,4.4,0 .5,4.95,0 -.2,5.15,0 -.75,4.95,0 radius .11 _black

// A record player with a record turning under its needle; `turning 0` stops it.
// `deck` is the colour of its top.
def turntable say="Night Songs" sleeve=rgb(.42,.07,.03) deck=rgb(.014,.014,.015) turning=1 : walnut
  a = turning*t*200
  for i 2
    box 45,8,2 round .2 walnut board 40 at 0,1.5,(i-.5)*34
    box 2,8,32 walnut board 40 at (i-.5)*43,1.5,0
  for i 4
    lathe 0,0 2.2,0 2.3,.3 2,1.6 0,1.6 round .15 rubber at (i%2-.5)*36,0,(floor(i/2)-.5)*27
  top = box 44,.4,35 round .16 lacquer color deck rough .22 scratched .15 at 0,9.35,0
  traces 70 dustfleck on top at 14,3 radius 11
  group at -4.6,9.75,.8
    lathe 0,.15 14.4,.15 14.6,0 15.1,.1 15.25,.35 15.25,1.7 15.1,2 14.75,2.15 0,2.15 seg 180 round .06 aluminium brushed
    cyl 14.7 .3 round .08 _rubbermat at 0,2.15,0
    platter = record say sleeve sleeve tilt .14,0 turn a at 0,2.45,0
    lathe 0,0 .355,0 .355,1.0 .3,1.18 .12,1.27 0,1.28 smooth steel polished at 0,2.5,0
  group at 13.2,9.75,-11.2
    _armbase
    group tilt .08*sin(a*1deg+.6),0 turn 31 at 0,4.5,0
      _tonearm
      head = _headshell turn 21 at 1.752,-1.9,18.77
  _armrest at 15.6,9.75,-2.2
  lathe 0,0 2.2,0 2.25,.1 2.15,1.3 1.9,1.45 0,1.4 round .06 aluminium brushed at 17.4,9.75,12.6
  for i 2
    box 1.7,.35,.95 round .1 aluminium brushed at 11.2+i*2.1,9.75,14.6
  text "33     45" .32 depth .003 flat light paint color rgb(.55,.55,.53) at 12.25,9.75,15.75
  text "START  STOP" .24 depth .003 track .12 flat light paint color rgb(.55,.55,.53) at 17.4,9.75,15.55
  cyl .22 .1 matte color rgb(.3,.03,.02) glow (120,9,4)*turning at 14.6,9.75,12.6

// --- Headphones, laid down: the cups turned flat, the band on its edge.

mat _pad : leather color=rgb(.020,.018,.017)
  a = atan(p.z,p.x)
  crease = sfbm((a*7,p.y*1.5,id*30),3)
  bump = .05*crease+.004*sfbm(p*9,3)

def _earcup : plastic color rgb(.026,.022,.019) rough .38
  tube 2.8*cos(u*6.2832),1,2.8*sin(u*6.2832) radius 1.06 flat .9 _pad
  lathe 0,1.6 3.5,1.6 3.85,1.85 3.95,2.5 3.75,3.1 3.42,3.25 3.36,3.25 3.36,2.9 0,2.9 round .05
  lathe 0,2.9 3.27,2.9 3.27,3.3 3.1,3.62 2.4,3.86 1.5,3.93 0,3.92 smooth anodised color rgb(.040,.038,.036)
  lathe 1.9,3.885 1.96,3.94 2.06,3.93 2.12,3.86 round .01 brass
  tube 4.22*cos(u*3.1416),2.45,-4.22*sin(u*3.1416) radius .19 steel brushed
  for i 2
    cyl .42 .7 round .06 steel polished tilt 0,90 at (i-.5)*8.2+.35,2.45,0

// Large headphones, laid down.
def headphones : _pad
  tube 8.9*cos(u*3.1416),2.45,-7.4-7.6*sin(u*3.1416)^.9 radius 1.55 flat .34
  tube 9.25*cos(u*3.1416),2.45,-7.4-7.95*sin(u*3.1416)^.9 radius .9 flat .12 plastic color rgb(.026,.022,.019)
  for i 2
    group at (i-.5)*17.2,0,0
      _earcup turn (i-.5)*24
      box 1.15,1.2,4.6 round .06 steel brushed turn (.5-i)*8 at (i-.5)*.5,1.85,-6.3
      box 1.5,2.3,2 round .3 plastic color rgb(.026,.022,.019) at (i-.5)*.7,1.3,-8.2
  tube -9.6,.9,3.6 -11,.3,5.5 -14,.16,7.5 -15.5,.16,3 -11.5,.18,1.5 -9.8,.42,6.4 -14,.16,11.5 -23,.16,12 -31,.16,15 radius .15 rubber color rgb(.012,.012,.012)
