//! The module's door to JavaScript. Texts and pictures pass through one buffer.

use crate::{measure, Take};
use std::cell::RefCell;

thread_local! {
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static TAKE: RefCell<Option<Take>> = const { RefCell::new(None) };
}

/// Make room for so many bytes, and say where they belong.
#[no_mangle]
pub extern "C" fn room(len: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|b| {
        b.clear();
        b.resize(len, 0);
        b.as_mut_ptr()
    })
}

/// Where the answer begins, and how long it is.
#[no_mangle]
pub extern "C" fn answer() -> *const u8 {
    BUFFER.with_borrow(|b| b.as_ptr())
}

#[no_mangle]
pub extern "C" fn answer_len() -> usize {
    BUFFER.with_borrow(Vec::len)
}

/// Seconds and aspect of the film in the buffer, as two numbers; 0 if the buffer now
/// tells what is wrong with it.
#[no_mangle]
pub extern "C" fn film() -> u32 {
    reply(|text| measure(text).map(|(s, a)| [s.to_le_bytes(), a.to_le_bytes()].concat()))
}

/// Set up the film in the buffer as it is `at` so many seconds; 0 if the buffer now tells
/// what is wrong with it.
#[no_mangle]
pub extern "C" fn set_up(at: f32, w: usize, h: usize) -> u32 {
    reply(|text| {
        TAKE.set(Some(Take::new(text, at, (w, h))?));
        Ok(vec![])
    })
}

/// A picture of what is set up, as `RGB`, by so many `paths` per pixel. Each `pass` has
/// noise of its own. It may be `smaller` than it was set up by a whole number.
#[no_mangle]
pub extern "C" fn take(pass: u32, paths: f32, smaller: usize) -> u32 {
    let px = TAKE.with_borrow_mut(|t| t.as_mut().map(|t| t.picture(pass, paths, smaller)));
    let good = px.is_some();
    BUFFER.set(px.unwrap_or_default());
    good.into()
}

/// Put in place of the text in the buffer what `f` makes of it.
fn reply(f: impl FnOnce(&str) -> Result<Vec<u8>, String>) -> u32 {
    let text = BUFFER.take();
    let made = f(&String::from_utf8_lossy(&text));
    let good = made.is_ok();
    BUFFER.set(made.unwrap_or_else(String::into_bytes));
    good.into()
}
