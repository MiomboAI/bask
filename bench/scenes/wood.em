// Sunbeams in the mist under trees: light in the air, much shade, small leaves.
mat matte color=#b9b2a6
  rough = .75
mat leaf color=rgb(.06,.1,.03)
  rough = .5
  through = .4
  thin = 1
mat bark color=rgb(.12,.1,.08)
  rough = .9
def tree h=1000 r=20 kinds=3
  cyl r h*.9 top r*.4 bark
  for i 16
    blades 260 34 width 5 radius 130 lean 50 curl 50 seed i leaf at cos(i*2.4)*(210-i*9),h*(.42+i*.036),sin(i*2.4)*(210-i*9)
def fern kinds=5
  blades 40 40 width 3 radius 16 lean 40 curl 60 seed 0..999
sheet 40000,40000 matte color=#4a3a2a
scatter 260 radius 3600 tree at 0,-2700
scatter 500 radius 1500 fern leaf at 0,-1600
sun 38 back
haze 45m
camera 28mm f5.6 from 0,140,0 to 0,230,-1000
