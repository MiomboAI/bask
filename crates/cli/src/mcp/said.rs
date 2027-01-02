//! An answer of `em` in few words for a model, and what became different from one to the next.

use crate::json::Json;

/// Lines, each with the list it is from. What stands by itself is in a list without a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Said(Vec<(String, String)>);

impl Said {
    /// Texts speak for themselves. Numbers need their names.
    pub fn of(answer: &Json) -> Said {
        let Json::Object(all) = answer else { return Said(vec![]) };
        let mut lines = vec![];
        let alone: Vec<String> = all.iter().filter(|(_, v)| !lists(v)).map(|(name, v)| named(name, v)).collect();
        lines.push((String::new(), alone.join(", ")));
        for (name, list) in all.iter().filter(|(_, v)| lists(v)) {
            let Json::List(all) = list else { continue };
            lines.extend(all.iter().map(|v| (name.to_string(), flat(v))));
        }
        Said(lines)
    }

    /// Only what describes a single picture: what stands out as a whole,
    /// each seen thing, what stands behind something clear, and what is named but unseen.
    pub fn of_picture(answer: &Json) -> Said {
        let mut lines = vec![];
        if let Some(whole) = answer.get("whole") {
            if let Some(note) = whole.get("note").and_then(Json::text).filter(|n| !n.is_empty()) {
                lines.push(("whole".into(), note.into()));
            }
        }
        for list in ["seen", "through", "unseen"] {
            if let Some(Json::List(all)) = answer.get(list) {
                lines.extend(all.iter().map(|v| (list.into(), flat(v))));
            }
        }
        if let Some(Json::Number(n)) = answer.get("more") {
            if *n > 0.0 {
                lines.push(("seen".into(), format!("and {:.0} more", n)));
            }
        }
        Said(lines)
    }

    /// Whether there is anything to say.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Only what is in these lists.
    pub fn only(mut self, lists: &[&str]) -> Said {
        self.0.retain(|(list, _)| lists.contains(&list.as_str()));
        self
    }

    /// The name of a list stands once, above what is in it.
    pub fn text(&self) -> String {
        let mut text = String::new();
        let mut list = "";
        for (of, line) in &self.0 {
            if of != list {
                list = of;
                text += &format!("{list}:\n");
            }
            text += &format!("{line}\n");
        }
        text
    }

    /// What is different from before, and what is gone.
    pub fn since(&self, before: &Said) -> String {
        let new = Said(self.0.iter().filter(|l| !before.0.contains(l)).cloned().collect());
        // What is there as ever but otherwise has been told with the new.
        let gone: Vec<&str> = before.0.iter().filter(|(list, line)| !list.is_empty() && !self.0.iter().any(|(l, n)| l == list && head(n) == head(line))).map(|(_, line)| head(line)).collect();
        match (new.0.is_empty(), gone.is_empty()) {
            (true, true) => "nothing became different\n".into(),
            (_, true) => new.text(),
            _ => format!("{}gone: {}\n", new.text(), gone.join("; ")),
        }
    }
}

/// What a line is about: `shot 1, mug` for shot-tagged lines, `mug` otherwise.
fn head(line: &str) -> &str {
    let parts = if line.starts_with("shot ") { 1 } else { 0 };
    line.match_indices(", ").nth(parts).map_or(line, |(at, _)| &line[..at])
}

/// Numbers beside each other are one value, a size or a place.
fn lists(v: &Json) -> bool {
    matches!(v, Json::List(all) if !all.iter().all(|v| matches!(v, Json::Number(_))))
}

fn named(name: &str, v: &Json) -> String {
    match v {
        // The line as it should be looks like any other line.
        Json::Text(text) if name == "mended" => format!("{name}: {}", text.trim()),
        Json::Text(text) => text.clone(),
        _ => format!("{name} {}", flat(v)),
    }
}

fn flat(v: &Json) -> String {
    match v {
        Json::Text(text) => text.clone(),
        Json::Object(all) => all.iter().map(|(name, v)| named(name, v)).collect::<Vec<_>>().join(", "),
        Json::List(all) => {
            let parts: Vec<String> = all.iter().map(|v| if let Json::Object(_) = v { format!("({})", flat(v)) } else { flat(v) }).collect();
            let apart = all.iter().any(|v| v.text().is_some_and(|t| t.contains(' ')));
            parts.join(if apart { ", " } else { " " })
        }
        v => v.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::parse;

    #[test]
    fn only_what_became_different_is_told() {
        let said = |text: &str| Said::of(&parse(text).unwrap());
        let before = said(r#"{"end":"good","seconds":2,"things":[{"shot":1,"name":"mug","stuff":"red clay","size":[1,2,3]},{"shot":1,"name":"ball","size":[4,4,4]}]}"#);
        assert_eq!(before.text(), "good, seconds 2\nthings:\nshot 1, mug, red clay, size 1 2 3\nshot 1, ball, size 4 4 4\n");
        let after = said(r#"{"end":"found","seconds":2,"things":[{"shot":1,"name":"mug","stuff":"blue clay","size":[1,2,3]}],"problems":[{"shot":1,"text":"it floats"}]}"#);
        assert_eq!(after.since(&before), "found, seconds 2\nthings:\nshot 1, mug, blue clay, size 1 2 3\nproblems:\nshot 1, it floats\ngone: shot 1, ball\n");
        assert_eq!(before.since(&before), "nothing became different\n");
        assert_eq!(said(r#"{"end":"good","words":[{"word":"mug","takes":[{"name":"h","default":"9"}],"made":["red clay","wood"]}]}"#).text(), "good\nwords:\nmug, takes (h, 9), made red clay, wood\n");
        let wrong = said(r#"{"end":"film","errors":[{"line":2,"column":1,"message":"unknown object 'cube'","mended":"  box 3"}]}"#);
        assert_eq!(wrong.only(&["errors"]).text(), "errors:\nline 2, column 1, unknown object 'cube', mended: box 3\n");
        assert_eq!(after.only(&["problems"]).text(), "problems:\nshot 1, it floats\n");
    }

    #[test]
    fn picture_diff_reports_only_what_changed() {
        let pic = |text: &str| Said::of_picture(&parse(text).unwrap());
        let before = pic(r#"{"end":"good","whole":{"middle":95,"black":12,"burnt":0,"focus":"sharp"},"seen":[{"name":"table","place":"bottom","high":60,"colour":"brown"},{"name":"mug","place":"centre","high":40,"colour":"red"}]}"#);
        let after = pic(r#"{"end":"good","whole":{"middle":95,"black":12,"burnt":0,"focus":"sharp"},"seen":[{"name":"table","place":"bottom","high":60,"colour":"brown"},{"name":"mug","place":"left","high":40,"colour":"blue"}]}"#);
        let diff = after.since(&before);
        assert_eq!(diff, "seen:\nmug, left, high 40, blue\n", "{diff}");
        assert!(!diff.contains("table") && !diff.contains("gone:"), "{diff}");
        let dark = pic(r#"{"end":"good","whole":{"middle":4,"black":99,"burnt":0,"focus":"sharp","note":"nearly all black (99% black)"},"seen":[],"unseen":[{"name":"mug","why":"behind box"}]}"#);
        let dark_diff = dark.since(&before);
        assert!(dark_diff.contains("whole:\nnearly all black") && dark_diff.contains("unseen:\nmug, behind box") && dark_diff.contains("gone: table; mug"), "{dark_diff}");
    }
}
