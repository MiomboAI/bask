//! Is there room for a picture of that size? Without it the machine would be
//! filled for minutes before the program ends, and others with it.

/// Bytes that a pixel takes while a single picture is made, and while a film
/// is: there the pictures before and after help to clean each one.
pub const ALONE: u64 = 600;
pub const FILMED: u64 = 3_000;

/// Refuse pictures of `w` by `h` that need more than is free.
pub fn holds(w: usize, h: usize, bytes: u64) -> Result<(), String> {
    match free() {
        Some(free) => fits((w, h), bytes, free),
        None => Ok(()),
    }
}

fn fits((w, h): (usize, usize), bytes: u64, free: u64) -> Result<(), String> {
    let need = w as u64 * h as u64 * bytes;
    let gb = |b: u64| (b as f64 / 1e8).round() / 10.0;
    if need <= free { Ok(()) } else { Err(format!("{w}x{h} takes {} GB of memory and {} GB are free: a smaller --size takes less", gb(need), gb(free))) }
}

/// Memory that no program has taken, where the system tells.
fn free() -> Option<u64> {
    let told = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = told.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?;
    line.trim().strip_suffix(" kB")?.trim().parse::<u64>().ok().map(|kb| kb << 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_larger_than_the_memory_is_refused() {
        assert!(fits((1920, 1080), ALONE, 2 << 30).is_ok());
        let e = fits((7680, 4320), ALONE, 8 << 30).unwrap_err();
        assert_eq!(e, "7680x4320 takes 19.9 GB of memory and 8.6 GB are free: a smaller --size takes less");
        assert!(fits((3840, 2160), FILMED, 16 << 30).is_err());
        assert_eq!(free().is_some(), std::path::Path::new("/proc/meminfo").exists());
    }
}
