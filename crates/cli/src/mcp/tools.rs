//! What a model can ask for. Each tool is a command of `em`, and takes its options by the
//! table of `commands`; films can be changed in the same call.

use super::child::{Em, Running};
use super::films::{Change, Films};
use super::line::Line;
use super::said::Said;
use crate::args::FILE;
use crate::commands::find;
use crate::json::Json;
use std::path::PathBuf;
use std::time::Duration;

/// As the client gets them: names, what they are for and take.
pub const TOOLS: &str = include_str!("tools.json");

/// What a call has to say, or why it could not be done.
type Told = Result<Vec<Json>, String>;

/// Arguments about the film itself.
const FILM: [&str; 6] = ["film", "text", "old", "new", "undo", "replace"];
/// Width of a picture if none is asked for: enough to judge by, at few tokens.
const WIDTH: &str = "384";
/// Options that a sketch can have. With any other, or `spp`, the picture is made as that wants.
const SKETCHED: [&str; 4] = ["at", "size", "shot", "zoom"];
/// Bytes of a picture that still fit into an answer.
const LARGEST: usize = 3_000_000;
/// A call for a film that is rendered waits so long for its end, which spares calls.
const WAIT: Duration = Duration::from_secs(15);
const GLANCE: Duration = Duration::from_millis(100);

pub struct Tools {
    em: Em,
    films: Films,
    /// The film that is being rendered: one at a time.
    job: Option<Job>,
}

struct Job {
    film: String,
    text: String,
    out: String,
    how: Vec<String>,
    run: Running,
}

impl Drop for Tools {
    fn drop(&mut self) {
        // Nobody would hear of it any more.
        if let Some(job) = &self.job {
            job.run.work.stop();
        }
    }
}

impl Tools {
    pub fn new(program: PathBuf, folder: PathBuf) -> Tools {
        Tools { em: Em { program, folder: folder.clone() }, films: Films::new(folder), job: None }
    }

    /// None if there is no such tool.
    pub fn call(&mut self, tool: &str, args: &Json, line: &Line) -> Option<Told> {
        Some(match tool {
            "look" | "check" => self.film(tool, args, line),
            "help" => self.help(args, line),
            "render" => self.render(args, line),
            "save" => self.save(args, line),
            _ => return None,
        })
    }

    fn film(&mut self, tool: &str, args: &Json, line: &Line) -> Told {
        let name = self.films.film(text(args, "film")?)?;
        let options = options(tool, args, &FILM)?;
        self.films.look(&name)?;
        let mut told = String::new();
        let view_key = options.clone();
        let before_look = if tool == "look" { self.films.looked(&name, &view_key).cloned() } else { None };
        let change = Change::of(args)?;
        let changed = change.is_some();
        if let Some(change) = change {
            told = self.change(&name, change, replaces(args), line)?;
        }
        self.films.must_be(&name)?;
        if tool == "check" {
            if !changed || !options.is_empty() {
                let answer = self.ask("check", &name, &options, line)?;
                told = Said::of(&answer).text();
                if options.is_empty() {
                    self.films.learn(&name, Said::of(&answer));
                }
            }
            return Ok(vec![spoken(told + &self.films.older(&name))]);
        }
        let (picture, answer) = self.picture(&name, options, line)?;
        let said = Said::of(&answer);
        // Which picture is which, if there are several.
        let several = matches!(answer.get("pictures"), Some(Json::List(all)) if all.len() > 1);
        told += &said.clone().only(if several { &["pictures"] } else { &[] }).text();
        if !several && answer.get("whole").is_some() {
            let pic_said = Said::of_picture(&answer);
            if changed {
                if let Some(before) = &before_look {
                    let diff = pic_said.since(before);
                    if diff != "nothing became different\n" {
                        if told == "nothing became different\n" {
                            told = diff;
                        } else {
                            told += &diff;
                        }
                    }
                } else if !pic_said.is_empty() {
                    told += &pic_said.text();
                }
            } else if !pic_said.is_empty() {
                told += &pic_said.text();
            }
            self.films.learn_look(&name, view_key, pic_said);
        }
        // After a change these have been told.
        if !changed {
            told += &said.only(&["remarks"]).text();
        }
        told += &self.films.older(&name);
        let text = (!told.is_empty()).then(|| spoken(told));
        Ok(text.into_iter().chain([picture]).collect())
    }

    /// Change a film and tell what became of it. If it was right and no longer is, it is
    /// put back.
    fn change(&mut self, name: &str, change: Change, replace: bool, line: &Line) -> Result<String, String> {
        if self.films.is_new(name) {
            // If it is wrong already, there is nothing to put back.
            let _ = self.ask("check", name, &[], line).map(|answer| self.films.learn(name, Said::of(&answer)));
        }
        let before = self.films.said(name).cloned();
        let back = matches!(change, Change::Back);
        self.films.change(name, change, replace)?;
        if self.films.is_new(name) {
            match self.ask("check", name, &[], line) {
                Ok(answer) => self.films.learn(name, Said::of(&answer)),
                Err(e) if before.is_some() && !back => {
                    self.films.back(name)?;
                    return Err(format!("{e}\nnot changed: {name} is as it was"));
                }
                Err(e) => return Err(format!("{e}\n{name} is written, mend it with old and new")),
            }
        }
        Ok(match (self.films.said(name), before) {
            (Some(said), Some(before)) => said.since(&before),
            (said, _) => said.map(Said::text).unwrap_or_default(),
        })
    }

    /// An answer about a film, if it is right and the command can be done.
    fn ask(&self, command: &str, name: &str, options: &[String], line: &Line) -> Result<Json, String> {
        let words = [command, name].map(String::from).into_iter().chain(options.iter().cloned());
        good(self.em.json(words.collect(), line)?)
    }

    fn picture(&self, name: &str, mut options: Vec<String>, line: &Line) -> Result<(Json, Json), String> {
        let is = |o: &String, names: &[&str]| names.iter().any(|n| o.strip_prefix("--").is_some_and(|o| o.split('=').next() == Some(n)));
        if options.iter().all(|o| is(o, &SKETCHED)) {
            options.push("--quick".into());
        }
        if !options.iter().any(|o| is(o, &["size"])) {
            options.push(format!("--size={WIDTH}"));
        }
        let file = format!(".em-look-{}.png", std::process::id());
        options.push(format!("-o={file}"));
        let answer = self.ask("look", name, &options, line);
        let path = self.films.path(&file);
        let bytes = std::fs::read(&path);
        // It may not have come so far.
        let _ = std::fs::remove_file(path);
        let (answer, bytes) = (answer?, bytes.map_err(|e| format!("the picture is lost: {e}"))?);
        if bytes.len() > LARGEST {
            return Err(format!("a picture of {} bytes is too large for an answer: ask for a smaller size", bytes.len()));
        }
        Ok((Json::from([("type", "image".into()), ("data", base64(&bytes).into()), ("mimeType", "image/png".into())]), answer))
    }

    fn help(&self, args: &Json, line: &Line) -> Told {
        let about = args.get("about").map_or(Ok(""), |a| a.text().ok_or("about must be a text"))?;
        let all: Vec<String> = about.split(|c: char| c == ',' || c.is_whitespace()).filter(|w| !w.is_empty()).map(String::from).collect();
        if let Some(w) = all.iter().find(|w| w.starts_with('-')) {
            return Err(format!("{w} is no word"));
        }
        let page = |command: &str| self.em.text(&[&[command.to_string()], &all[..]].concat(), line);
        // Topics come before words of the same name, and those before commands.
        if all.len() < 2 {
            if let (0, text) = page("card")? {
                return Ok(vec![spoken(text)]);
            }
        }
        if all.len() == 1 && find(&all[0]).is_ok() {
            return Ok(vec![spoken(page("help")?.1)]);
        }
        let asked = [&["words".to_string()], &all[..]].concat();
        Ok(vec![spoken(Said::of(&self.em.json(asked, line)?).only(&["words"]).text())])
    }

    fn save(&mut self, args: &Json, line: &Line) -> Told {
        let name = self.films.film(text(args, "film")?)?;
        let out = self.films.place(text(args, "out")?)?;
        let how = options("save", args, &["film", "out", "replace"])?;
        self.films.look(&name)?;
        self.films.must_be(&name)?;
        self.films.may_make(&out, replaces(args))?;
        // Its colours stand in a file beside it.
        if let Some(name) = out.strip_suffix(".obj") {
            self.films.may_make(&format!("{name}.mtl"), replaces(args))?;
        }
        let words = [vec!["save".into(), name.clone(), out.clone()], how.clone()].concat();
        let answer = good(self.em.json(words, line)?)?;
        if let Some(Json::List(files)) = answer.get("files") {
            for file in files.iter().filter_map(Json::text) {
                self.films.makes(file, &name, self.films.text(&name), how.clone());
            }
        }
        Ok(vec![spoken(Said::of(&answer).text() + &self.films.older(&name))])
    }

    fn render(&mut self, args: &Json, line: &Line) -> Told {
        let name = self.films.film(text(args, "film")?)?;
        let out = match args.get("out") {
            Some(_) => text(args, "out")?.to_string(),
            None => name.replace(".em", ".mp4"),
        };
        let out = self.films.place(&out)?;
        let how = options("render", args, &["film", "out", "stop", "replace"])?;
        self.films.look(&name)?;
        self.films.must_be(&name)?;
        if args.get("stop") == Some(&Json::Bool(true)) {
            let job = self.job.take().ok_or("nothing is being rendered")?;
            job.run.work.stop();
            return Ok(vec![spoken(format!("stopped; {} is not complete", job.out))]);
        }
        match &self.job {
            Some(job) if (&job.film, &job.out) != (&name, &out) => {
                return Err(format!("{} is still being made of {}, one at a time: call render for that, or with stop", job.out, job.film));
            }
            Some(_) => {}
            None if self.films.is_made(&out, &name, &how) => return Ok(vec![spoken(format!("{out} is complete and as new as the film"))]),
            None => {
                self.films.may_make(&out, replaces(args))?;
                let all = ["render".into(), name.clone(), format!("-o={out}"), "--json".into()];
                let run = self.em.start(&[&all[..], &how[..]].concat())?;
                self.job = Some(Job { text: self.films.text(&name), film: name, out, how, run });
            }
        }
        self.wait(line)
    }

    /// How far the film is that is being rendered.
    fn wait(&mut self, line: &Line) -> Told {
        let Some(mut job) = self.job.take() else { return Err("nothing is being rendered".into()) };
        let mut waited = Duration::ZERO;
        while !job.run.ends_within(GLANCE) {
            waited += GLANCE;
            if waited >= WAIT || !line.wanted() {
                let far = job.run.progress().map_or(String::new(), |p| format!(", {p}"));
                let told = format!("{} is being made: {} s so far{far}. Call again to hear more", job.out, job.run.began.elapsed().as_secs());
                self.job = Some(job);
                return Ok(vec![spoken(told)]);
            }
        }
        let (_, answer) = job.run.end("render")?;
        let said = Said::of(&good(crate::reader::parse(&answer)?)?).only(&[""]).text();
        self.films.makes(&job.out, &job.film, job.text, job.how);
        Ok(vec![spoken(format!("{} is complete: {said}{}", job.out, self.films.older(&job.film)))])
    }
}

/// Of an answer with errors only these, as the answer that it is.
fn good(answer: Json) -> Result<Json, String> {
    let said = Said::of(&answer);
    match answer.get("errors") {
        Some(_) => Err(said.only(&["errors", "remarks"]).text().trim_end().into()),
        None => Ok(answer),
    }
}

fn spoken(text: String) -> Json {
    Json::from([("type", "text".into()), ("text", text.trim_end().into())])
}

fn text<'a>(args: &'a Json, name: &str) -> Result<&'a str, String> {
    args.get(name).and_then(Json::text).ok_or_else(|| format!("{name} is missing, or no text"))
}

fn replaces(args: &Json) -> bool {
    args.get("replace") == Some(&Json::Bool(true))
}

/// The rest of the arguments as options of the command, which judges their values itself.
/// Where files are is not for it to be told.
fn options(tool: &str, args: &Json, own: &[&str]) -> Result<Vec<String>, String> {
    let command = find(tool)?;
    let Json::Object(all) = args else { return Ok(vec![]) };
    let mut options = vec![];
    for (name, value) in all.iter().filter(|(name, _)| !own.contains(&name.as_ref())) {
        let option = command.option(name).filter(|o| o.name != "json" && o.value.as_ref().is_none_or(|form| form.sign != FILE.sign));
        let flag = option.ok_or_else(|| format!("{tool} takes no {name}; help about {tool} tells what it takes"))?.flag();
        match (value, option.is_some_and(|o| o.value.is_some())) {
            (Json::Bool(false) | Json::Null, _) => {}
            (Json::Bool(true), false) => options.push(flag),
            (Json::Text(_) | Json::Number(_), true) => options.push(format!("{flag}={}", value.text().map_or_else(|| value.to_string(), String::from))),
            (Json::List(all), true) => options.push(format!("{flag}={}", all.iter().map(Json::to_string).collect::<Vec<_>>().join(","))),
            (_, true) => return Err(format!("{name} must be a text or a number")),
            (_, false) => return Err(format!("{name} must be true or false")),
        }
    }
    Ok(options)
}

/// Six bits a letter, and the end filled up.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let bits = (0..3).fold(0u32, |b, i| b << 8 | *three.get(i).unwrap_or(&0) as u32);
        for i in 0..4 {
            text.push(if i > three.len() { '=' } else { LETTERS[(bits >> (18 - 6 * i) & 63) as usize] as char });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::parse;

    #[test]
    fn bytes_become_letters() {
        for (bytes, text) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
        assert_eq!(base64(&[255, 239, 190]), "/+++");
    }

    /// What the client is told of a tool is true: the command has each of these options.
    #[test]
    fn tools_take_what_they_say() {
        let Json::List(all) = parse(TOOLS).unwrap() else { panic!("no list") };
        for tool in &all {
            let name = tool.get("name").and_then(Json::text).unwrap();
            let Some(Json::Object(takes)) = tool.get("inputSchema").and_then(|s| s.get("properties")) else { panic!("{name}") };
            for (arg, kind) in takes.iter().filter(|(a, _)| name != "help" && !FILM.contains(&a.as_ref()) && !["out", "stop"].contains(&a.as_ref())) {
                let is_switch = find(name).unwrap().option(arg).unwrap_or_else(|| panic!("{name} {arg}")).value.is_none();
                assert_eq!(is_switch, kind.get("type").and_then(Json::text) == Some("boolean"), "{name} {arg}");
            }
        }
    }

    /// Whoever has read nothing else begins with the film that is shown there.
    #[test]
    fn the_film_in_the_description_is_right() {
        let Json::List(all) = parse(TOOLS).unwrap() else { panic!("no list") };
        let text = all[0].get("inputSchema").and_then(|s| s.get("properties")?.get("text")?.get("description")?.text()).unwrap();
        let film = em_lang::Film::compile(text.split('`').nth(1).unwrap()).unwrap();
        assert!(film.stage(0, Default::default()).unwrap().survey().is_ok());
    }

    #[test]
    fn arguments_become_options() {
        let told = |text: &str| options("look", &parse(text).unwrap(), &FILM);
        assert_eq!(told(r#"{"film":"a.em","at":[1.5,4],"size":640,"from":"top","wire":true,"raw":false}"#), Ok(["--at=1.5,4", "--size=640", "--from=top", "--wire"].map(String::from).into()));
        for (wrong, says) in [(r#"{"o":"/etc/x"}"#, "no o"), (r#"{"json":true}"#, "no json"), (r#"{"wide":1}"#, "no wide"), (r#"{"wire":"yes"}"#, "true or false"), (r#"{"size":{}}"#, "a text or a number")] {
            let e = told(wrong).unwrap_err();
            assert!(e.contains(says), "{e}");
        }
    }
}
