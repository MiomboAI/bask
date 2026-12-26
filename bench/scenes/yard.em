// Sun and sky on many objects at many distances.
mod everyday
mat matte color=#b9b2a6
  rough = .75
mat plaster color=#d9d3c8
  color = color*(1+.05*sfbm(p*.05,3))
  rough = .85
  bump = .02*sfbm(p*1.2,4)
sheet 3000,3000 matte color=#8d8468
scatter 400 radius 300 ball 2..6 matte color=#a5562f
box 40,60,40 plaster turn 20
sun 16:30
sky hazy
camera 35mm f5.6 on box medium truck 8%
