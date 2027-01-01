//! `em mcp`: a server by the Model Context Protocol on the standard streams, for programs
//! that let a language model work with films. It keeps the films as they were before each
//! change. All else is done by `em` run anew for each answer.

mod child;
mod films;
mod line;
mod protocol;
mod said;
mod tools;

use crate::answer::{Answer, End, Wrong};
use crate::args::Args;
use line::Line;
use protocol::Server;
use std::path::Path;
use tools::Tools;

pub fn mcp(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    let given = if args.file().is_empty() { "." } else { args.file() };
    let folder = Path::new(given).canonicalize().map_err(|e| format!("{given}: {e}"))?;
    if !folder.is_dir() {
        return Err(format!("{given} is no folder").into());
    }
    let program = std::env::current_exe().map_err(|e| format!("cannot find myself: {e}"))?;
    let line = Line::default();
    let mut server = Server::new(Tools::new(program, folder));
    std::thread::scope(|s| {
        s.spawn(|| line.read(std::io::stdin().lock()));
        while let Some(message) = line.next() {
            let reply = server.reply(message, &line);
            // What was called off gets no answer.
            if let Some(reply) = reply.filter(|_| line.wanted()) {
                answer.line(reply.to_string());
            }
        }
    });
    Ok(End::Good)
}
