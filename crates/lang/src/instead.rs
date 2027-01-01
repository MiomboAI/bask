//! Words that people write and the language does not have, and what serves in their place: what
//! comes nearest in meaning, which is seldom what looks alike. They are taken from films that
//! failed. For any other word nothing is said here, so that nothing is made up.

/// A word or several that say the same, with `|` between them; what to tell those who write one;
/// and what has just that meaning and may stand in its place. If that is several things, one
/// cannot know which of them was meant.
pub(crate) struct Other {
    words: &'static str,
    say: &'static str,
    pub same: &'static [&'static str],
}

/// It goes by another name here, and that is all there is to say.
const fn named(words: &'static str, same: &'static [&'static str]) -> Other {
    Other { words, say: "", same }
}

const fn told(words: &'static str, say: &'static str, same: &'static [&'static str]) -> Other {
    Other { words, say, same }
}

/// What begins a line.
pub(crate) const LINES: &[Other] = &[
    named("sphere|globe|orb", &["ball"]),
    named("cube|cuboid", &["box"]),
    named("cylinder", &["cyl"]),
    named("circle", &["disc"]),
    named("plane|quad", &["sheet"]),
    named("pipe", &["tube"]),
    named("union|unite|merge", &["join"]),
    named("difference|subtract", &["cut"]),
    named("couch|settee", &["sofa"]),
    named("bookcase|bookshelf", &["shelves"]),
    named("smartphone|telephone", &["phone"]),
    named("light bulb|lightbulb", &["bulb"]),
    named("caption|subtitle|subtitles", &["title low"]),
    named("soundtrack|song|score|background music", &["music"]),
    named("mood|style|filter|lut|preset|color grade|colour grade|color grading|colour grading|grading", &["look"]),
    named("time|time of day|daytime", &["sun"]),
    named("pouring", &["pour"]),
    named("steam from|steam rising from|steam coming from", &["steam on"]),
    named("smoke from|smoke rising from|smoke coming from", &["smoke on"]),
    named("cam", &["camera"]),
    named("clip|take", &["shot"]),
    named("glass of wine", &["wineglass with wine"]),
    named("glass of", &["tumbler with"]),
    named("teacup|tea cup", &["cup"]),
    named("coffee cup", &["cup", "cup with coffee"]),
    named("coffee mug", &["mug", "mug with coffee"]),
    named("rain on window|rain on the window|rain on glass|raindrops on window", &["rainpane"]),
    named("snow on ground|snow on the ground|fresh snow", &["ground snow"]),
    named("snowing|falling snow|snow falling", &["snowfall"]),
    named("falling rain|rain falling", &["rainfall"]),
    named("blue sky|sky blue", &["sky clear"]),
    named("golden hour", &["sun golden"]),
    named("setting sun", &["sun sunset"]),
    named("rising sun", &["sun sunrise"]),
    named("blue hour", &["sun dusk"]),
    named("silence|silent|no sound", &["sound none"]),
    named("sounds|audio|sfx|sound effect|play|play sound|play audio", &["sound"]),
    named("play music", &["music"]),
    named("pine tree", &["tree pine"]),
    named("birch tree", &["tree birch"]),
    named("palm tree", &["tree palm"]),
    told("pine trees|birch trees|palm trees|fir trees|pines|birches|palms|firs", "so many of them are, say: row 5 tree pine; forest birch is a whole wood", &[]),
    named("key light|main light", &["light"]),
    told("fill light", "a second light, weaker and from the other side, as in: light right soft -2", &[]),
    named("night sky|night time|nighttime", &["sky night"]),
    named("twilight|nightfall", &["sun dusk"]),
    named("sunshine|sunlight|daylight", &["sun"]),
    named("moonlight", &["moon"]),
    named("city street|town street", &["street"]),
    named("window light|windowlight", &["light window"]),
    named("windy", &["wind"]),
    named("foggy|misty", &["haze"]),
    named("sunny", &["sun"]),
    named("rainy", &["rainfall"]),
    told("breeze|breezy", "it is the wind, as in: wind light; fresh and strong are more", &[]),
    told("gust|gale", "it is the wind, as in: wind strong", &["wind strong"]),
    told("heavy rain|pouring rain|light rain", "rainfall thick 2 is twice as much as rainfall; sound heavy rain is heard", &[]),
    told("beach|seaside|seashore", "the ground has one, as in: ground sand beach", &["ground sand beach"]),
    told("river|creek|brook", "the ground has a brook, as in: ground brook", &["ground brook"]),
    told("lake", "the ground has one, as in: ground lake", &["ground lake"]),
    told("pond|water", "there are ground lake, sea and pool, and tumbler with water", &[]),
    told("hill|hills|dune|dunes|mountain|mountains|cliff|cliffs|waterfall", "the ground has them, as in: ground hills", &[]),
    told("grass|lawn", "it grows on the ground, as in: ground grass", &["ground grass"]),
    told("desert", "it is on the ground, as in: ground sand dunes", &["ground sand dunes"]),
    told("sand|soil|moss|gravel|asphalt", "it is a material, as in: ball 3 sand; ground sand is land of it", &[]),
    told("puddle|puddles", "they lie on the ground, as in: ground asphalt puddles", &[]),
    told("snow", "it falls as snowfall and lies as ground snow", &["snowfall", "ground snow"]),
    told("rain|raining", "it falls as rainfall; sound rain is only heard, and rainpane is a wet window", &["rainfall"]),
    told("storm|thunderstorm", "it is made of rainfall, wind strong and sound thunder", &[]),
    told("lightning", "there is only sound thunder", &[]),
    told("stars|starry sky|starry night|sky stars|stars in sky|stars in the sky", "they stand in the night, as in: sky night", &["sky night"]),
    told("cloud|clouds", "the sky has them, as in: sky partly", &[]),
    told("fire|campfire|bonfire", "there are flame, candle and light fireplace; sound fire is only heard", &[]),
    told("road|city|town|village", "there is a place at night: street", &[]),
    told("house|building|skyscraper|tower", "there are places to be in, such as kitchen; em words lists them", &[]),
    told("wall|floor|ceiling", "a place has them, such as room; a wall by itself is a box, as in: box 300,250,10 plaster", &[]),
    told("window", "light window left lets light in, casement is one to look at, and rainpane a wet pane", &[]),
    told("dish|dishes", "to eat from there are plate and bowl; light dish is a lamp", &[]),
    told("waves", "the sea has them: sea; sound waves is only heard", &[]),
    told("stream", "the ground has a brook, as in: ground brook; sound stream is only heard", &["ground brook"]),
    told("rectangle|square", "a flat one is a sheet, as in: sheet 10,5", &[]),
    told("door", "there is none; a board stands for it, as in: box 90,200,4 painted", &[]),
    told("bath|bathtub|tub", "there is none by itself; the bathroom is a place, as in: bathroom", &[]),
    named("potted plant|house plant|houseplant", &["potplant"]),
    told("plant|plants", "there are potplant, flower, fern and bush, and bunch 9 tulip for a vase", &[]),
    told("firelight", "a fireplace lights the room, as in: light fireplace", &["light fireplace"]),
    told("frost", "it lies on things as a treatment: frosted", &[]),
    told("windowsill|sill", "a casement has one, as in: casement", &[]),
    told("jetty|pier|dock", "its deck would be a box, as in: box 120,10,600 planks", &[]),
    told("desk|workbench|counter", "a table serves as one, as in: table 120x60", &[]),
    told("computer|screen|monitor", "there are laptop, phone and light tv", &[]),
    told("boat|sailboat", "there is a ship for the horizon of a sea", &[]),
    told("bus|taxi|train|truck|bicycle|bike|vehicle", "there is only a car, to be seen from afar", &[]),
    told("person|people|man|woman|men|women|boy|girl|child|children|human|figure|character|someone", "there are no people; tell of them by what they leave, as in: glasses on book", &[]),
    told("animal|animals|cat|dog|horse|fish|cow|butterfly", "there are no animals but fireflies", &[]),
    told("bird|birds", "there are no animals but fireflies; sound birds is heard", &[]),
    told("glass", "to drink from there are tumbler and wineglass; it is also a material: ball 3 glass", &[]),
    told("cone", "it is a cylinder with a point, as in: cyl 3 10 top 0", &[]),
    told("say|speech|voice|narration|dialogue|narrator", "nobody speaks; what is to be read stands over the picture, as in: title low \"A\"", &[]),
    told("torus|donut|doughnut", "a tube bent round is one, as in: tube cos(u*360)*5,1,sin(u*360)*5 radius 1", &[]),
    told("left|right", "how far to the right is said in numbers, and less than 0 is to the left: at 20,0", &[]),
    told("center|centre|middle|origin", "the middle is at 0,0", &[]),
    told("rotate|rotation|translate|move", "what is done to a thing stands behind it, as in: mug at 5,0 turn 45", &[]),
    told("spotlight", "it is a small light, as in: light left hard", &[]),
    told("ambient|ambient light", "every place has light all around; void has nothing else", &[]),
    told("weather", "each is a line by itself: rainfall, snowfall, haze, wind fresh, sky overcast", &[]),
    told("duration|length|hold|wait|pause|runtime", "a film lasts as long as its shots, as in: shot 4s", &[]),
    told("pan left|pan right|pan up|pan down|pan camera|pan across|pan from|pan over|pan to|pan slowly", "the camera turns on the line of its shot, as in: shot 4s on mug pan left 20", &[]),
    told("slow pan|slow zoom|slow push|slow dolly|slow orbit", "how fast a camera is comes of how far it goes in the time of its shot, as in: shot 6s on mug pan 10", &[]),
    told("look at|looking at", "a camera looks at what stands behind on, as in: shot 4s on mug", &[]),
    told("focal|focal length|aperture", "lens and stop stand on the line of a shot, as in: shot 4s 50mm f1.8", &[]),
    told("cut to|cut away|jump cut|end|ending|loop", "the shots follow one another in cuts and the last one ends the film; shot 4s fade out 1s ends in black", &[]),
    told("turn on|turn off|switch on|switch off", "what gives light is there or not; its line goes, or says how bright: light left -2", &[]),
    told("some|few|a few|several|many|lots of|a lot of|a bunch of", "how many is said in numbers, as in: row 3 apple", &[]),
    told("scene|background|backdrop|environment|setting|location", "a place stands on a line by itself, as in: kitchen; void has nothing around", &[]),
];

/// What is said of a thing.
pub(crate) const QUALITIES: &[Other] = &[
    named("wooden", &["wood"]),
    named("golden", &["gold"]),
    named("metallic", &["metal"]),
    named("woollen|woolen", &["wool"]),
    named("silken", &["silk"]),
    named("sandy", &["sand"]),
    named("grassy", &["grass"]),
    told("of", "what it is made of stands behind it: mug steel; what it is filled with: mug with coffee", &[]),
    told("burning|alight", "a candle burns by itself; candle lit 0 is out", &[]),
    named("rusted", &["rusty"]),
    named("dusted", &["dusty"]),
    told("ceramic|pottery", "there are stoneware, porcelain and earthenware", &["stoneware", "porcelain", "earthenware"]),
    told("shiny|reflective", "glossy is a plastic that shines, and polished goes behind any material", &["glossy", "polished"]),
    told("transparent|translucent", "say what it is made of: glass is clear, sheer a thin cloth", &[]),
    told("dark|bright|pale|deep", "a shade is a colour by itself: navy, or #1d2c4a", &[]),
    told("big|large|huge|small|tiny|little", "how large it is is said in numbers: tall 20, or scale 1.5", &[]),
    told("old|ancient|antique", "age shows as worn, rusty, mossy or cracked", &[]),
    told("broken|shattered", "nothing breaks; cracked runs cracks through it", &[]),
    told("floating|hovering", "what hangs in the air says how high: at 0,20,0", &[]),
    told("spinning|rotating", "so many degrees a second: turn t*45", &[]),
    told("moving", "so many cm a second: at t*10,0", &[]),
    named("tilted|leaning|tipped", &["tilt"]),
    named("turned", &["turn"]),
    told("upside down|upside", "it leans as far as it can: tilt 180", &["tilt 180"]),
    told("full|half|filled|empty", "how full it is stands behind what is in it: mug with coffee 50%", &[]),
    told("falling|falls", "it falls on a line that begins with it: drop mug", &[]),
    told("hot|steaming", "on a line by itself: steam on mug", &[]),
    told("glowing|emissive", "what gives light is a lamp: bulb 3, or a light", &[]),
    told("rotation|rotated|angle|heading|yaw", "it turns clockwise, seen from above, and leans: turn 45, tilt 10", &[]),
    told("position|pos|location|translate|xyz|coords", "where it is, to the right and to the front: at 5,0; with the height between them: at 5,10,0", &[]),
    told("x|y|z", "where it is stands behind at: at x,z, or at x,y,z with the height between them", &[]),
    told("material|texture|finish|made", "it is enough to say which: ball 3 steel", &[]),
    told("diameter|dia|diam", "the radius is asked for, half as much: ball 3 is 6 across", &[]),
    told("count|copies|times", "how many stands in front: row 3 mug", &[]),
    told("waves|wavy", "sea and pool have waves", &[]),
];

/// What is said of the camera.
pub(crate) const SHOTS: &[Other] = &[
    named("shallow depth of field|depth of field|dof", &["shallow"]),
    named("deep focus", &["deep"]),
    told("bokeh|blur|blurry|blurred|blurred background|blurry background", "the stop says how much is out of focus: f1.8, or shallow", &["shallow"]),
    named("of|showing|facing|lookat|look at|looks at|pointing at|pointed at|towards|toward|target|subject", &["on"]),
    named("establishing|establishing shot", &["wide"]),
    named("bird's eye|birds eye|bird's eye view|birds eye view", &["top"]),
    named("low angle", &["low"]),
    named("high angle", &["high"]),
    named("focal length", &["lens"]),
    named("film grain", &["grain"]),
    named("rack focus from|rack focus", &["rack"]),
    told("telephoto|tele|long lens", "a long lens has more millimetres: 135mm", &[]),
    told("tracking|tracking shot", "it moves along with truck: truck left 30cm", &[]),
    told("crossfade|dissolve|transition", "one shot follows the other in a cut; fade out 1s and fade in 1s lead through black", &[]),
    named("zooming", &["zoom"]),
    named("follows|following", &["follow"]),
    named("panning", &["pan"]),
    named("pushing", &["push"]),
    named("pulling", &["pull"]),
    named("rising", &["rise"]),
    named("orbiting|circling|circle|circle around|orbit around|orbiting around|rotate around|rotating around|revolving around", &["orbit"]),
    told("dutch|dutch angle", "so many degrees askew: roll 10", &[]),
    told("slowmo|slow motion|motion|slow mo|timelapse|time lapse", "time runs as it does, neither slower nor faster", &[]),
    told("aerial|drone", "from high above: from 0,800,900 to 0,0,0", &[]),
    told("cinematic|dramatic|epic|beautiful|realistic|photorealistic", "how it looks is said by lens, stop, light and look, as in: 40mm f2 moody", &[]),
];

/// What is said of the sky, the weather, sounds and titles.
pub(crate) const REST: &[Other] = &[
    told("north|south|east|west", "nobody knows where north is; a side is seen from the camera, as in: sun low left", &[]),
    told("density|thickness", "how far one sees says how thick it is, as in: haze 80m", &[]),
    told("volume|loudness", "how loud it is stands behind it, as in: sound rain 40%", &[]),
    named("fade in|fade-in|fading in", &["fade"]),
    told("px|pixels|pt|font", "letters are so high of the picture: title \"A\" size 8%; serif is another face", &[]),
];

/// What is said of a light.
pub(crate) const LIGHTS: &[Other] = &[
    named("spot|spotlight", &["hard"]),
    named("soft box", &["softbox"]),
    told("lumens|watts|intensity|brightness|power|energy|strength", "how bright it is is said in stops, 1 being twice as much and -1 half; a bulb takes lumens", &[]),
    told("unseen|invisible|hidden", "a fixture of your own takes that: fixture lamp unseen=1", &[]),
    told("ambient", "every place has light all around; void has nothing else", &[]),
    told("sun|moon", "it begins a line of its own, as in: sun up 30", &[]),
    told("key|main", "the first light is that, without a word", &[]),
];

impl Other {
    /// Each of the words, in single words.
    fn all(&self) -> impl Iterator<Item = Vec<&'static str>> {
        self.words.split('|').map(|w| w.split(' ').collect())
    }

    /// What to say after the word that is not known.
    pub fn told(&self) -> String {
        match self.same {
            [one, ..] if self.say.is_empty() => format!(" (did you mean {one}?)"),
            _ => format!(": {}", self.say),
        }
    }
}

/// The row that begins with `words`, and how many of them it is about. The longest one knows best.
pub(crate) fn find(all: &'static [Other], words: &[&str]) -> Option<(&'static Other, usize)> {
    let begins = |w: &[&str]| words.len() >= w.len() && w.iter().zip(words).all(|(a, b)| a.eq_ignore_ascii_case(b));
    let rows = all.iter().flat_map(|o| o.all().map(move |w| (o, w)));
    rows.filter(|(_, w)| begins(w)).max_by_key(|(_, w)| w.len()).map(|(o, w)| (o, w.len()))
}

/// What serves in place of a word that the language does not have, whatever it was to be said of.
pub fn instead(word: &str) -> Option<String> {
    [LINES, QUALITIES, SHOTS, LIGHTS, REST].iter().find_map(|all| say(all, word))
}

/// What to say of a single word.
pub(crate) fn say(all: &'static [Other], word: &str) -> Option<String> {
    find(all, &[word]).map(|(o, _)| o.told())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::is_taken;
    use crate::film::Film;
    use crate::{index, lexicon::Kind};

    /// What is wrong with a line in a film of its own.
    fn faults(line: &str) -> Vec<String> {
        let film = Film::compile(&format!("table\nmug\nplate\n{line}\nshot 1s"));
        film.map_or_else(|e| e, |f| f.proofread()).iter().map(|e| e.msg.clone()).collect()
    }

    #[test]
    fn what_is_said_to_serve_can_be_written() {
        // Some want a size or a word behind them, or things below them.
        let open = |line: &str| ["ball", "box", "cyl", "disc", "sheet", "tube", "title low", "tumbler with", "shot", "camera", "sound", "look", "pour", "steam on", "smoke on", "join", "cut"].contains(&line);
        for o in LINES {
            for line in o.same.iter().filter(|l| !open(l)) {
                assert_eq!(faults(line), [""; 0], "{}: {line}", o.words);
            }
        }
        for o in [LINES, QUALITIES, SHOTS, LIGHTS, REST].into_iter().flatten().filter(|o| !o.say.contains("camera")) {
            for line in o.say.split("as in: ").skip(1).filter_map(|s| s.split(';').next()) {
                let line = if line.contains("moody") { format!("camera {line}") } else { line.into() };
                assert_eq!(faults(&line), [""; 0], "{}: {line}", o.words);
            }
        }
        for o in QUALITIES {
            for word in o.same.iter().filter(|w| !["tilt", "turn"].contains(w)) {
                assert_eq!(faults(&format!("ball 3 {word}")), [""; 0], "{}: {word}", o.words);
            }
        }
    }

    /// A lamp may have the name of something else that people look for.
    #[test]
    fn no_word_of_the_language_begins_a_row() {
        for w in LINES.iter().flat_map(|o| o.words.split('|')).filter(|w| !["window", "dish"].contains(w)) {
            let ours = [Kind::Thing, Kind::Place, Kind::Light].iter().any(|k| index::find(*k, w).is_some());
            assert!(!ours && !is_taken(w), "{w}");
        }
    }

    #[test]
    fn the_longest_phrase_is_what_is_meant() {
        assert_eq!(find(LINES, &["night", "sky", "clear"]).map(|(o, n)| (o.same, n)), Some((&["sky night"][..], 2)));
        assert_eq!(find(SHOTS, &["Look", "at", "mug"]).map(|(_, n)| n), Some(2));
        assert!(find(LINES, &["mug"]).is_none());
        assert_eq!(say(LINES, "sphere").unwrap(), " (did you mean ball?)");
    }
}
