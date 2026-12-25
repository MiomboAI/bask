//! What is strewn: a statement that makes one thing, recorded together with
//! what it could see, to be carried out again for every copy.

use crate::args::{Got, Want};
use crate::ast::{Arg, Cmd, Expr, Span, Unit};
use crate::build::{fuse, Builder, Names, Skin};
use crate::error::{err, Result};
use crate::eval::Var;
use crate::group::Group;
use em_base::hash;
use std::collections::HashMap;
use std::rc::Rc;

pub struct Thing {
    item: Cmd,
    pub at: Span,
    scopes: Vec<HashMap<String, Var>>,
    skin: Skin,
}

impl Thing {
    pub fn name(&self) -> &str {
        &self.item.head
    }
}

impl Builder<'_> {
    /// Take `VERB NAME ...` apart into the thing with its settings and the
    /// settings `own` of the verb, which may stand before or after it.
    pub(super) fn thing(&mut self, c: &Cmd, own: &[(&str, Want)], at: Span, names: &Names) -> Result<(Thing, Got)> {
        let Some(first) = c.args.iter().position(|a| matches!(&a.e, Expr::Name(n) if self.is_object(n))) else {
            return err(at, format!("{0} what? for example: {0} leaf every 6", c.head));
        };
        let (mut mine, mut its) = (c.args[..first].to_vec(), vec![]);
        let mut k = first + 1;
        while k < c.args.len() {
            let hit = matches!(&c.args[k].e, Expr::Name(n) if own.iter().any(|o| o.0 == n));
            let to = if hit { &mut mine } else { &mut its };
            to.extend_from_slice(&c.args[k..(k + 1 + hit as usize).min(c.args.len())]);
            k += 1 + hit as usize;
        }
        let Expr::Name(head) = &c.args[first].e else { unreachable!("found by name") };
        let want: Vec<_> = own.iter().map(|(n, w)| (n.to_string(), *w)).collect();
        let got = self.arguments(&c.head, &want, false, &mine, names)?;
        let item = Cmd { head: head.clone(), args: its, body: c.body.clone(), bind: None };
        Ok((Thing { item, at, scopes: self.env.scopes.clone(), skin: self.skin.clone() }, got))
    }

    /// Does the thing know a setting by this name?
    pub(super) fn knows(&self, t: &Thing, setting: &str) -> bool {
        self.lib.defs.get(t.name()).is_some_and(|d| d.params.iter().any(|p| p.name == setting))
    }

    /// Copy number `kind` of a thing, with some of its settings `told`.
    pub(super) fn specimen(&mut self, t: &Thing, seed: u64, told: &[(&str, f32)], kind: u64) -> Result<Rc<Group>> {
        let mut c = t.item.clone();
        for (name, v) in told {
            c.args.extend([Expr::Name(name.to_string()), Expr::Num(*v, Unit::None)].map(|e| Arg { e, span: t.at }));
        }
        let scopes = std::mem::replace(&mut self.env.scopes, t.scopes.clone());
        let skin = std::mem::replace(&mut self.skin, t.skin.clone());
        let was = (self.env.seed, self.env.draws);
        (self.env.seed, self.env.draws) = (hash::combine64(seed, kind + 1), 0);
        self.depth += 1;
        let made = self.placed(&c, t.at, None, &Names::new());
        self.depth -= 1;
        (self.env.seed, self.env.draws) = was;
        self.skin = skin;
        self.env.scopes = scopes;
        let all = made?.all;
        if all.bounds().is_empty() {
            return err(t.at, format!("{} has nothing to it", t.name()));
        }
        Ok(Rc::new(fuse(all, kind)))
    }
}
