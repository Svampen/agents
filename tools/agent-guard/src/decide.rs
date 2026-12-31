//! Per-role rules: which shell commands are state-changing enough to
//! deny outright. `decide` is the single pure entry point; everything
//! else is private plumbing built on `shell::parse` and `paths`.

mod build;
mod deny;
mod git;
mod git_query;
mod kill;
mod readonly;
mod root_search;
mod tally;
mod targets;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use crate::paths;
use crate::shell::{self, Dialect, SimpleCommand};

use build::decide_build;
use git::decide_git;
use readonly::decide_readonly;
use tally::decide_tally;
use targets::unresolvable;

/// Decide whether `command` should be denied for `role`. `None` means
/// allow (including for unrecognised roles — the caller allows by
/// default on those too). `tool_name` is the hook's `tool_name`
/// (`"Bash"` or `"PowerShell"`); it picks the quoting rules the command
/// is read with (`shell::Dialect`) and gates the unquoted-backslash
/// check (see `unquoted_backslash_deny`), which is meaningless outside
/// Git Bash.
pub fn decide(
    role: &str,
    command: &str,
    cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    tool_name: &str,
) -> Option<String> {
    // Not for `build`: it denies only what it can identify, so an unknown
    // value would allow more there, not less.
    let guarded = || paths::distrust(command, tool_name == "PowerShell", env);
    match role {
        "readonly" => decide_readonly(command, cwd, scratchpad, &guarded(), tool_name),
        "git" => decide_git(command, cwd, scratchpad, &guarded(), tool_name),
        "build" => decide_build(command, cwd, scratchpad, env, tool_name),
        "tally" => decide_tally(command, cwd, env, tool_name),
        _ => None,
    }
}

/// A per-simple-command check: given the command, the working
/// directory at that point, and the environment at that point (process
/// env plus any shell-variable assignments seen so far), return a deny
/// reason or `None` to allow.
type Check<'a> = dyn Fn(&SimpleCommand, &str, &HashMap<String, String>) -> Option<String> + 'a;

/// How many directories a `cd` behind a keyword may leave open.
const MAX_ALT_CWDS: usize = 16;

/// Work one decision may take, roughly in bytes: text parsed, directories
/// checked and values assigned, nested text counting once more per level
/// (each level parses it again). A hook that runs too long allows, so deny.
const BUDGET: usize = 4_000_000;

/// Check `command` with its comments skipped and again with them read as
/// ordinary text (see `shell::parse_reading`), denying if either does.
/// `deny` words the refusal of a command nested too deeply to check.
fn walk(
    command: &str,
    dialect: Dialect,
    cwd: &str,
    env: &HashMap<String, String>,
    check: &Check,
    deny: fn(&str) -> String,
    // A `cd` that can't be followed leaves the directory unknown (never temp).
    strict_cd: bool,
) -> Option<String> {
    let mut env = env.clone();
    paths::index(&mut env);
    let spent = std::cell::Cell::new(0);
    [true, false].into_iter().find_map(|skip_comments| {
        let reading = Reading {
            spent: &spent,
            skip_comments,
            check,
            deny,
            strict_cd,
        };
        reading.walk(command, dialect, cwd, &[], &mut env, 0)
    })
}

/// What stays the same all through one reading of a command.
struct Reading<'a> {
    skip_comments: bool,
    check: &'a Check<'a>,
    deny: fn(&str) -> String,
    strict_cd: bool,
    spent: &'a std::cell::Cell<usize>,
}

/// Walk every simple command in `command` (and recursively, each
/// command's own `$(...)`/`-c` bodies, right after that command),
/// tracking `cd` for relative paths and calling `check` on each with
/// the environment as of that point: the caller's `env` plus any
/// `NAME=value` shell-variable assignment seen so far that is provably
/// safe to trust (see `SimpleCommand::is_safe_assignment_position`).
///
/// Once a command we can't model at all shows up — an `if`/`for`/
/// `while`/`case` keyword, or a command that came out of an explicit
/// `{ }`/`( )` group, neither of whose scope/conditional execution
/// this parser tracks (see `SimpleCommand::breaks_local_trust`) —
/// every command from there on is checked against the caller's real
/// `env` with no local assignments applied, rather than guessing
/// whether an assignment inside that untracked construct actually ran.
impl Reading<'_> {
    /// Count `work` against `BUDGET`: the refusal once it is used up.
    fn spend(&self, work: usize) -> Option<String> {
        self.spent.set(self.spent.get().saturating_add(work));
        let over = self.spent.get() > BUDGET;
        over.then(|| (self.deny)("the command is too long or too deeply nested to check"))
    }

    fn walk(
        &self,
        command: &str,
        dialect: Dialect,
        cwd: &str,
        // Where a `cd` behind a keyword may have led. It may not have run,
        // so commands are checked in each of these and in `cwd`.
        alt_cwds: &[String],
        // The caller's variables. Changed in place, and back before returning
        // an allow.
        env: &mut HashMap<String, String>,
        depth: usize,
    ) -> Option<String> {
        if let Some(reason) = self.spend((command.len() + 64) * (depth + 1)) {
            return Some(reason);
        }
        let parsed = shell::parse_reading(command, dialect, self.skip_comments);
        if parsed.too_deep || depth > shell::MAX_DEPTH {
            return Some((self.deny)(&format!(
                "the command nests substitutions or sub-commands more than {} deep, \
             too deep to check",
                shell::MAX_DEPTH
            )));
        }
        let mut cur_cwd = cwd.to_string();
        let mut alts = alt_cwds.to_vec();
        let mut undo = paths::Undo::new();
        let mut trust_local = true;
        // Where an unbroken `cd x &&` chain has led: it runs only if that
        // `cd` did. A `( )` could end the `cd`'s effect, so not beside one.
        let mut inside: Option<String> = None;
        // One level of `$( )` is looked into: more costs too much, so counts.
        let subshells = std::cell::LazyCell::new(|| {
            shell::unquoted_text(command, shell::MAX_DEPTH - 1)
                .is_none_or(|text| text.replace("$(", "").contains('('))
        });
        for sc in &parsed.simple_commands {
            if sc.breaks_local_trust() {
                trust_local = false;
                paths::revert(env, &mut undo);
            }
            if sc.sep_before != shell::Sep::And || sc.grouped {
                inside = None;
            }
            let (base, others) = match &inside {
                Some(dir) => (dir, &[][..]),
                None => (&cur_cwd, &alts[..]),
            };
            for dir in std::iter::once(base).chain(others) {
                let over = self.spend(dir.len() + 16);
                if let Some(reason) = over.or_else(|| (self.check)(sc, dir, env)) {
                    return Some(reason);
                }
            }
            // Once each, so that nesting can't multiply the work.
            for (r, &r_dialect) in sc.recurse.iter().zip(&sc.recurse_dialects) {
                if let Some(reason) = self.walk(r, r_dialect, base, others, env, depth + 1) {
                    return Some(reason);
                }
            }
            if trust_local && sc.is_safe_assignment_position() {
                for (name, value) in sc.pure_assignments() {
                    let resolved = if env.contains_key(paths::PLAIN_MKTEMP)
                        && sc.is_mktemp_assignment(&name)
                    {
                        paths::MKTEMP.to_string()
                    } else {
                        paths::expand_var(&value, env)
                    };
                    if let Some(reason) = self.spend(resolved.len()) {
                        return Some(reason);
                    }
                    let fold = dialect == Dialect::PowerShell;
                    paths::assign(env, &mut undo, name, resolved, fold);
                }
            }
            if let Some(dir) = self.cd_target(sc) {
                let to = |base: &str| match dir {
                    Some(dir) if !(self.strict_cd && unresolvable(dir, env)) => {
                        paths::resolve(dir, base, env)
                    }
                    _ => paths::UNKNOWN.to_string(),
                };
                let ran = !matches!(sc.sep_before, shell::Sep::Pipe | shell::Sep::Conditional);
                let chains = ran && sc.is_plain_cd() && sc.sep_after == shell::Sep::And;
                let followed = (chains && !*subshells).then(|| {
                    let first = to(inside.as_ref().unwrap_or(&cur_cwd));
                    let same = inside.is_some() || alts.iter().all(|a| to(a) == first);
                    same.then_some(first)
                });
                let mut next: Vec<String> = alts.iter().map(|alt| to(alt)).collect();
                // A `cd` after `&&`/`||`, or before `||`, may not be where we end up.
                use shell::Sep::{And, Conditional as Or};
                let may_not = sc.keyword || matches!(sc.sep_before, And | Or) || sc.sep_after == Or;
                if may_not {
                    next.push(to(&cur_cwd));
                    next.splice(0..0, alts.iter().cloned());
                } else {
                    cur_cwd = to(&cur_cwd);
                }
                alts.clear();
                for dir in next {
                    if dir == cur_cwd || alts.contains(&dir) {
                    } else if alts.len() < MAX_ALT_CWDS {
                        alts.push(dir);
                    } else if self.strict_cd && !alts.iter().any(|a| a == paths::UNKNOWN) {
                        alts.push(paths::UNKNOWN.to_string());
                    }
                }
                // No room for where this `cd` leads: take it as followed.
                if may_not && !self.strict_cd {
                    let newest = to(&cur_cwd);
                    if !alts.contains(&newest) {
                        cur_cwd = newest;
                    }
                }
                inside = followed.flatten();
            }
        }
        paths::revert(env, &mut undo);
        None
    }

    /// Does `sc` change directory, and to the argument given? `Some(None)`
    /// is somewhere unknown, only reported under `strict_cd`.
    fn cd_target<'s>(&self, sc: &'s SimpleCommand) -> Option<Option<&'s String>> {
        let word = sc.command_word()?;
        if !self.strict_cd {
            let dir = sc.args().first().filter(|d| !d.starts_with('-'));
            return dir.filter(|_| word == "cd").map(Some);
        }
        match word.as_str() {
            "cd" => {
                let mut args = sc.args().iter();
                let dir = args.find(|a| !["-L", "-P", "-e", "--"].contains(&a.as_str()));
                Some(dir.filter(|d| !d.starts_with('-')))
            }
            "pushd" | "popd" => Some(None),
            _ => None,
        }
    }
}
