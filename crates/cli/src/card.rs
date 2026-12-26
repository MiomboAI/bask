//! `em card`: what an author has to know, a page at a time.

const CARD: &str = include_str!("../../../docs/LANGUAGE.md");
/// Begins a topic of the card.
const TOPIC: &str = "\n## ";

/// Print the first page, or the topic asked for.
pub fn card(topic: &str) -> Result<(), String> {
    say!("{}", page(topic)?.trim_end());
    Ok(())
}

fn page(topic: &str) -> Result<&'static str, String> {
    let mut pages = CARD.split(TOPIC);
    let first = pages.next().unwrap_or_default();
    if topic.is_empty() {
        return Ok(first);
    }
    let name = |p: &'static str| p.lines().next().unwrap_or_default();
    let all: Vec<&str> = pages.clone().map(name).collect();
    pages.find(|p| name(p) == topic).ok_or_else(|| format!("no page about '{topic}', only {}", all.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first page names all others, and stays short.
    #[test]
    fn the_first_page_leads_to_the_others() {
        let first = page("").unwrap();
        for topic in CARD.split(TOPIC).skip(1).map(|p| p.lines().next().unwrap()) {
            assert!(first.contains(&format!("`{topic}`")) || first.contains(&format!("card {topic}`")), "{topic}");
            assert!(page(topic).unwrap().starts_with(topic));
        }
        assert!(first.len() < 4000, "{} letters", first.len());
        assert!(page("cooking").unwrap_err().contains("physics"));
    }
}
