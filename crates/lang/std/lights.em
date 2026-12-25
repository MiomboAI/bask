// Lights to set up.

// Daylight behind a casement window, brighter towards the top, for a place
// that has none where it is wanted: `light window left`.
def window w=110 h=160 : paint
  casement w h
  for i 4
    panel w-10,h/4 nits 2200+i*900 kelvin 5600+i*600 at 0,i*h/4,-3
