//! What sets any picture apart from photographs:
//! `ffmpeg -i X.jpg -f rawvideo -pix_fmt rgb24 - | photo 1280 720`.

use std::io::Read;

fn main() {
    let size: Vec<usize> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let [w, h] = size[..] else { return eprintln!("photo WIDTH HEIGHT < rgb24") };
    let mut px = vec![];
    std::io::stdin().read_to_end(&mut px).expect("a picture on standard input");
    assert_eq!(px.len(), w * h * 3, "{w}x{h} rgb24");
    em_post::photo::unlike(&px, w, h, false).iter().for_each(|r| println!("{r}"));
}
