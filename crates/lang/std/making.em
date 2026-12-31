// Details of things that are printed, moulded or milled. Their sizes follow from
// the screw, the wall or the ring that they are made for: `boss 4mm` is one for
// an M4.

// An ear for a screw `d` thick, whose head sinks into it. It reaches back to -z,
// where it is `l` from the screw to whatever it belongs to. Its hole is as wide
// as the medium ones of ISO 273, the seat takes the head of ISO 4762 (1.5 times
// as wide as the screw and 1 mm, and as high as that is thick) with half a
// millimetre to spare.
def lug d=.4 l=2*d h=1.6*d : plastic
  seat = .75*d+.1
  r = seat+.3*d
  back = (l-r)/2
  solid 2*r,h,l+r rmax(len(p.x,max(p.z-back,0))-r,p.y-h,.1*d) cut .55*d+.005-len(p.x,p.z-back) min(seat-len(p.x,p.z-back),p.y-h+d) at 0,0,-back

// A post for a brass thread that is melted into it, to take a screw `d` thick.
// The hole is `bore` wide, by the maker of the thread, or else 1.35 times the
// screw, and twice as deep; the wall is half as thick as it is wide.
def boss d=.4 h=2.5*d bore=1.35*d : plastic
  solid 2*bore+.6*d,h,2*bore+.6*d rmin(rmax(len(p.x,p.z)-bore,p.y-h,.1*d),p.y+.01*d,.3*d) cut min(bore/2+max(0,p.y-h+.15*d)-len(p.x,p.z),p.y-h+2*d+.05)

// A hook on an arm that bends when it is pushed over an edge, and snaps in
// behind it. It gives way by `give`; its arm, `t` thick, is so long that nothing
// in it is drawn out by more than `strain`, by the formula for a beam held at one
// end. Most plastics bear 2 parts in 100 again and again.
def snaphook give=.1 t=.2 w=.6 strain=.02 : plastic
  l = sqrt(1.5*t*give/strain)
  solid 2*max(t,t/2+give),l+2*give,w+t rmin(max(abs(p.z)-w/2,-p.x-t/2,min(p.x-t/2,max(l-p.y,p.x-t/2-give+(p.y-l)/2))),p.y+.02*t,.5*t)

// A rib that props a wall against the floor. It stands on +x of the wall and is .6
// times as thick as that, so that no dent shows on its other side.
def rib h=2 l=1.2 wall=.3 : plastic
  r = .25*wall
  half = (l+r)/2
  solid l+r,h+r,.6*wall+2*r rmin(max(abs(p.z)-.3*wall,(p.x+half)/l+p.y/h-1),min(p.x+half,p.y)+.03*r,r) at half,0,0

// A shaft for a knob or a wheel. Along `grip` of it a tenth of its thickness is
// cut away, as on the shafts of small motors.
def dshaft d=.5 h=2.4 grip=.6*h : steel polished
  solid d,h,d rmax(len(p.x,p.z)-d/2,p.y-h,.08*d) cut min(p.x-.4*d,p.y-h+grip)

// A flange with a groove for a ring seal `d` thick, `r` from the middle: .75
// times as deep as the ring, which presses it, and 1.35 times as wide, which
// leaves it room to give way. ISO 3601 has rings of 1.78, 2.62, 3.53, 5.33 and
// 6.99 mm. `sealgroove seal` has its ring in it.
def sealgroove r=2 d=2.62mm bore=.5*r seal=off : steel brushed
  h = 2*d
  low = h-.75*d
  a = r-.675*d
  b = r+.675*d
  lathe bore,0 r+2.5*d,0 r+2.5*d,h b,h b,low a,low a,h bore,h bore,0 round .08*d
  if seal
    lathe r+.5*d*cos(u*tau),.5*d*(1+sin(u*tau)) rubber at 0,low,0

// A hinge that lies open, its pin along x. `hinge fold 90` turns up the leaf
// towards +z, 180 lays it on the other one. The leaves are rolled around the pin
// by turns, and each has three holes for screws `screw` thick, wide enough at the
// top for flat heads, which are twice as wide as the screw (ISO 7046).
def hinge w=4 l=1.6 t=.2 pin=.3 screw=.3 fold=0 : steel brushed
  r = .52*pin+t
  each = w/5
  half = .48*each
  far = r+.04*each
  back = (l-r)/2
  for side 2
    group at 0,r,0 tilt -fold*side,0,0
      s = 2*side-1
      solid w,2*r,l+r min(max(p.y-t,far-back-s*p.z),max(min(len(p.y-r,back+s*p.z)-r,max(p.y-t,-back-s*p.z)),abs(abs(abs(p.x)-each)-each*(1-side))-half)) cut .52*pin-len(p.y-r,back+s*p.z) .55*screw+.005+max(0,p.y-t+.45*screw)-len(abs(abs(p.x)-w/6)-w/6,back+s*p.z-(l+far)/2) at 0,-r,s*back
  cyl pin/2 w+.02 round .03 steel polished at w/2+.01,r,0 tilt 0,0,90

// A hinge that is nothing but a thin web between two plates, moulded flat. The
// web is as long as the half circle that it makes when they lie upon each other:
// `livinghinge fold 90` turns up the plate at +z.
def livinghinge w=4 l=1.5 t=.25 web=.04 fold=0 : plastic
  half = pi*t/2
  a = fold*pi/180
  k = max(a,.001)/(2*half)
  up = web/2+1/k
  if fold
    solid w,t,2*(l+half) max(rmin(p.y-web,half-abs(p.z),.5*(t-web)),p.y-t) warp (p.x,up-(up-p.y)*cos(clamp(k*(p.z+half),0,a))+(p.z+half-clamp(k*(p.z+half),0,a)/k)*sin(clamp(k*(p.z+half),0,a)),(up-p.y)*sin(clamp(k*(p.z+half),0,a))+(p.z+half-clamp(k*(p.z+half),0,a)/k)*cos(clamp(k*(p.z+half),0,a))-half)
  else
    solid w,t,2*(l+half) max(rmin(p.y-web,half-abs(p.z),.5*(t-web)),p.y-t)
