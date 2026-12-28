// Pancakes with butter and berries.
table walnut
  dish = plate at 0,0
    a = pancake
    b = pancake on a at .5,.2
    c = pancake on b at -.4,.3
    d = pancake on c at .3,-.2
    butter on d turn 20
    scatter 5 blueberry radius 3.6 on d
    ring 9 radius 8.6 blueberry
    strawberry at 10.6,-1.4
  napkin at 19,3 turn 8
    fork at 0,0 turn -4
  saucer at -19,-7
    cup with coffee 85% turn 150
  lemon half at -13,8
  coffee_bean at -9.5,11
light left high soft
light back right -1 warm
shot 4s 70mm f5.6 on dish up 24 fill 62% push 8%
