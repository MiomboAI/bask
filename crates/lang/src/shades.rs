//! Colours that style sheets have names for and the language has not. Every one of them stands for
//! one value, so they can be said as that.

/// Their values by the names of CSS, sRGB; `navyblue` is older.
const SHADES: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff), ("aquamarine", 0x7fffd4), ("azure", 0xf0ffff),
    ("bisque", 0xffe4c4), ("blanchedalmond", 0xffebcd), ("blueviolet", 0x8a2be2), ("burlywood", 0xdeb887), ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00), ("coral", 0xff7f50), ("cornflowerblue", 0x6495ed), ("cornsilk", 0xfff8dc), ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b), ("darkgoldenrod", 0xb8860b), ("darkgray", 0xa9a9a9), ("darkgrey", 0xa9a9a9), ("darkgreen", 0x006400),
    ("darkkhaki", 0xbdb76b), ("darkmagenta", 0x8b008b), ("darkolivegreen", 0x556b2f), ("darkorange", 0xff8c00), ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000), ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f), ("darkslateblue", 0x483d8b), ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f), ("darkturquoise", 0x00ced1), ("darkviolet", 0x9400d3), ("deeppink", 0xff1493), ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969), ("dimgrey", 0x696969), ("dodgerblue", 0x1e90ff), ("firebrick", 0xb22222), ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22), ("fuchsia", 0xff00ff), ("gainsboro", 0xdcdcdc), ("ghostwhite", 0xf8f8ff), ("goldenrod", 0xdaa520),
    ("greenyellow", 0xadff2f), ("honeydew", 0xf0fff0), ("hotpink", 0xff69b4), ("indianred", 0xcd5c5c), ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa), ("lavenderblush", 0xfff0f5), ("lawngreen", 0x7cfc00), ("lemonchiffon", 0xfffacd), ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080), ("lightcyan", 0xe0ffff), ("lightgoldenrodyellow", 0xfafad2), ("lightgray", 0xd3d3d3), ("lightgrey", 0xd3d3d3),
    ("lightgreen", 0x90ee90), ("lightpink", 0xffb6c1), ("lightsalmon", 0xffa07a), ("lightseagreen", 0x20b2aa), ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899), ("lightslategrey", 0x778899), ("lightsteelblue", 0xb0c4de), ("lightyellow", 0xffffe0), ("limegreen", 0x32cd32),
    ("magenta", 0xff00ff), ("maroon", 0x800000), ("mediumaquamarine", 0x66cdaa), ("mediumblue", 0x0000cd), ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db), ("mediumseagreen", 0x3cb371), ("mediumslateblue", 0x7b68ee), ("mediumspringgreen", 0x00fa9a), ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585), ("midnightblue", 0x191970), ("mintcream", 0xf5fffa), ("mistyrose", 0xffe4e1), ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead), ("navyblue", 0x000080), ("oldlace", 0xfdf5e6), ("olivedrab", 0x6b8e23), ("orangered", 0xff4500), ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa), ("palegreen", 0x98fb98), ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093), ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9), ("peru", 0xcd853f), ("plum", 0xdda0dd), ("powderblue", 0xb0e0e6), ("rebeccapurple", 0x663399),
    ("rosybrown", 0xbc8f8f), ("royalblue", 0x4169e1), ("saddlebrown", 0x8b4513), ("sandybrown", 0xf4a460), ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee), ("sienna", 0xa0522d), ("skyblue", 0x87ceeb), ("slateblue", 0x6a5acd), ("slategray", 0x708090),
    ("slategrey", 0x708090), ("springgreen", 0x00ff7f), ("steelblue", 0x4682b4), ("thistle", 0xd8bfd8), ("turquoise", 0x40e0d0),
    ("wheat", 0xf5deb3), ("whitesmoke", 0xf5f5f5), ("yellowgreen", 0x9acd32),
];

/// Those that are something else here: a metal, a fruit, a cloth.
const OTHERS: &[(&str, u32)] = &[
    ("chocolate", 0xd2691e), ("gold", 0xffd700), ("lime", 0x00ff00), ("linen", 0xfaf0e6), ("salmon", 0xfa8072), ("silver", 0xc0c0c0), ("snow", 0xfffafa),
    ("tomato", 0xff6347),
];

/// The colour of this name where nothing but a colour can be meant.
pub(crate) fn only(name: &str) -> Option<String> {
    OTHERS.iter().find(|s| s.0 == name).map(|s| format!("#{:06x}", s.1))
}

/// The colour of this name whatever else that is.
pub(crate) fn any(name: &str) -> Option<String> {
    find(name).or_else(|| only(name))
}

/// The colour of this name as one writes it here.
pub(crate) fn find(name: &str) -> Option<String> {
    SHADES.iter().find(|s| s.0 == name).map(|s| format!("#{:06x}", s.1))
}

/// A colour of three parts as style sheets write it: of 255 each.
pub(crate) fn mixed(parts: &[f32]) -> Option<String> {
    let whole = |v: &f32| (0.0..=255.0).contains(v) && v.fract() == 0.0;
    let some = parts.iter().take(3).any(|v| *v > 1.0);
    (parts.len() >= 3 && some && parts.iter().take(3).all(whole)).then(|| format!("#{:02x}{:02x}{:02x}", parts[0] as u8, parts[1] as u8, parts[2] as u8))
}
