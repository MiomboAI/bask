// Film stocks and finishes for `look`: tints of shadows and lights, the
// screen colour of black and of clear film, and the handling that goes with
// them. A look is any definition made of `look` lines.

// Warm and gentle, a touch of gold in the lights: portraits, food.
def kodak
  look warmth .12 contrast 1 saturation 1
  look shadows #f6fbff lights #fffcf5 paper #fbf8f2 black #0e0c0a grain .38

// Cooler, green in the shadows, clean lights: landscape, city.
def fuji
  look warmth -.35 contrast 1.05 saturation .97
  look shadows #edfbf8 lights #fffcff paper #f6f8f7 black #0f1312 grain .3

// Tungsten film without its backing: red glow around lamps, night streets.
def cinestill
  look warmth -.7 contrast 1.02 saturation .95 halation 1.6 bloom .5
  look shadows #eaf8ff lights #fffaf2 black #11131a grain .55

// Black and white through a yellow filter, deep and grainy.
def noir
  look mono .44,.44,.12 ev -.35 contrast 1.2 grain .6 vignette .9 bloom .45
  look black #0d0d0d paper #f5f4f2 halation .2

// An old print: faded blacks, yellowed paper.
def vintage
  look warmth .5 contrast .86 saturation .8 grain .65 halation .8 bloom .6 vignette .9
  look shadows #fff6f4 lights #fff6e4 black #261f1b paper #f6ebd6

// Plain and true, a news camera.
def documentary
  look contrast 1.04 saturation .84 grain .5 halation .12 bloom .15 vignette .35
  look black #121213 paper #f8f8f6
