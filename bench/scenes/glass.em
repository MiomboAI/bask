// Sun through glass and water: refraction, absorption, caustics.
mod everyday
mat matte color=#b9b2a6
  rough = .75
mat glass
  color = #fff
  clear = 1
  rough = 0
  ior = 1.52
  tint = rgb(.93,.97,.95)
  depth = 8
  rank = 2
mat water
  color = #fff
  clear = 1
  rough = 0
  ior = 1.333
  tint = rgb(.985,.995,1)
  depth = 60
table matte color=#cfc7b8
  tumbler with water 70%
  ball 2.5 glass left tumbler gap 3
sun back left
sky clear
camera 70mm f4 on tumbler ball fill .8 high orbit 6
