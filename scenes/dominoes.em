// A wooden ball sets off a row of dominoes. It hits the first one above its
// middle: further down it would only shove them together.
shot 2s
table walnut
  for i 20
    box .8,4.8,2.4 oak ring=.3 at 24*sin(i*.11)-14,24*cos(i*.11)-10 turn -i*6.3 loose
  ball 3.2 oak ring=.3 at -26,14 push 55,0,0
light left high
camera 50mm f5.6 from 30,112,62 to -3,76,0
