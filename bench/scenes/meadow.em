// Foliage to the horizon against a low sun: many thin things, little light left.
mat stem color=rgb(.069,.104,.038)
  rough = .45
  through = .5
  thin = 1
def reed crowd=1 h=16
  blades 22 h width .5*crowd radius 4.4*crowd lean 16 curl 55 seed 0..999
land 18*sfbm((p.x,0,p.z)*.0011,4) matte color=#3d3226
sow reed stem every 5.5
sun 12 back left
camera 50mm f8 from 0,60,220 to 0,25,0
