//! Command line: `evals COMMAND --key value FILE...`, read by a table that is
//! also the help. What is not understood is an error, never passed over.

use std::collections::HashMap;

pub struct Command {
    pub name: &'static str,
    pub options: &'static [Opt],
    /// What the files are; of the last there may be many if it ends in dots.
    pub files: &'static [&'static str],
    pub does: &'static str,
    pub run: fn(&Args) -> Result<(), String>,
}

pub struct Opt {
    pub name: &'static str,
    /// Stands for its value where it is explained.
    pub value: &'static str,
    pub needed: bool,
}

#[derive(Debug)]
pub struct Args {
    opts: HashMap<&'static str, String>,
    pub files: Vec<String>,
}

/// Run the command that a line asks for, or tell what there is.
pub fn run(commands: &[Command], mut line: impl Iterator<Item = String>) -> Result<(), String> {
    let all = || commands.iter().map(help).collect::<Vec<_>>().join("\n");
    let name = match line.next() {
        Some(name) if !["help", "--help", "-h"].contains(&name.as_str()) => name,
        _ => {
            say!("{}", all());
            return Ok(());
        }
    };
    let known = commands.iter().find(|c| c.name == name);
    let command = known.ok_or_else(|| format!("there is no command {name}:\n{}", all()))?;
    (command.run)(&Args::read(command, line)?)
}

/// `evals score KEY VERDICT...`
fn usage(c: &Command) -> String {
    let opt = |o: &Opt| {
        let o_ = format!("--{} {}", o.name, o.value);
        if o.needed { o_ } else { format!("[{o_}]") }
    };
    let words = ["evals", c.name].into_iter().map(String::from);
    words.chain(c.options.iter().map(opt)).chain(c.files.iter().map(|f| f.to_string())).collect::<Vec<_>>().join(" ")
}

fn help(c: &Command) -> String {
    format!("{}\n    {}", usage(c), c.does)
}

impl Args {
    pub fn read(c: &Command, mut line: impl Iterator<Item = String>) -> Result<Args, String> {
        let mut args = Args { opts: HashMap::new(), files: vec![] };
        while let Some(a) = line.next() {
            let Some(k) = a.strip_prefix("--") else {
                args.files.push(a);
                continue;
            };
            let opt = c.options.iter().find(|o| o.name == k).ok_or_else(|| format!("there is no option {a}: {}", usage(c)))?;
            let v = line.next().ok_or_else(|| format!("{a} takes a value: {}", usage(c)))?;
            args.opts.insert(opt.name, v);
        }
        if let Some(o) = c.options.iter().find(|o| o.needed && !args.opts.contains_key(o.name)) {
            return Err(format!("--{} is missing: {}", o.name, usage(c)));
        }
        let many = c.files.last().is_some_and(|f| f.ends_with("..."));
        let (n, least) = (args.files.len(), c.files.len());
        if n < least || n > least && !many {
            return Err(format!("{n} files are too {}: {}", if n < least { "few" } else { "many" }, usage(c)));
        }
        Ok(args)
    }

    /// The value of an option that is needed.
    pub fn get(&self, name: &str) -> &str {
        self.opts.get(name).expect("the table says that it is needed")
    }

    /// A whole number, or `usual` if it is not given.
    pub fn maybe(&self, name: &str) -> Option<&str> {
        self.opts.get(name).map(|v| v.as_str())
    }

    pub fn number(&self, name: &str, usual: usize) -> Result<usize, String> {
        self.opts.get(name).map_or(Ok(usual), |v| v.parse().map_err(|_| format!("--{name} takes a whole number, not {v}")))
    }
}

/// What stands in a file.
pub fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAINT: Command = Command {
        name: "paint",
        options: &[Opt { name: "colour", value: "NAME", needed: true }, Opt { name: "coats", value: "N", needed: false }],
        files: &["WALL", "DOOR..."],
        does: "paint a wall and doors",
        run: |_| Ok(()),
    };

    fn parse(line: &str) -> Result<Args, String> {
        Args::read(&PAINT, line.split_whitespace().map(String::from))
    }

    #[test]
    fn options_and_files_may_come_in_any_order() {
        let a = parse("a --colour red b --coats 3 c").unwrap();
        assert_eq!((a.get("colour"), a.number("coats", 2), a.files.join(" ").as_str()), ("red", Ok(3), "a b c"));
        assert_eq!(parse("a b --colour red").unwrap().number("coats", 2), Ok(2));
    }

    #[test]
    fn what_is_not_understood_is_an_error() {
        let all = "evals paint --colour NAME [--coats N] WALL DOOR...";
        for (line, about) in [
            ("a b", "--colour is missing"),
            ("a --colour red", "1 files are too few"),
            ("a b --colour", "--colour takes a value"),
            ("a b --shade red", "no option --shade"),
        ] {
            let e = parse(line).expect_err(line);
            assert!(e.contains(about) && e.ends_with(all), "{line}: {e}");
        }
        let many = parse("a b --colour red --coats some").unwrap().number("coats", 1);
        assert_eq!(many, Err("--coats takes a whole number, not some".into()));
        let line = |s: &str| run(&[PAINT], s.split_whitespace().map(String::from));
        assert_eq!(line("a.png").unwrap_err(), format!("there is no command a.png:\n{all}\n    paint a wall and doors"));
        assert_eq!((line(""), line("--help")), (Ok(()), Ok(())));
        assert_eq!(line("paint --colour red a b"), Ok(()));
    }
}
