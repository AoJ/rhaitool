//! Mutants of a script's conditions: each comparison, `&&`, `||`, `!` and boolean constant
//! changed in turn. A check whose worlds cannot tell a mutant from the script has not tested the
//! condition, however many of its nodes ran.

use crate::effect::Site;
use crate::runtime::site_of;
use rhai::{AST, ASTNode, Expr, Position};

#[derive(Clone, Debug)]
pub struct Mutant {
    pub site: Site,
    pub from: &'static str,
    pub to: &'static str,
    pub source: String,
}

/// `>=` becomes `>` (the boundary) and `<` (the opposite), and so on for each comparison.
const REPLACEMENTS: [(&str, &[&str]); 11] = [
    (">=", &[">", "<"]),
    ("<=", &["<", ">"]),
    (">", &[">=", "<="]),
    ("<", &["<=", ">="]),
    ("==", &["!="]),
    ("!=", &["=="]),
    ("&&", &["||"]),
    ("||", &["&&"]),
    ("true", &["false"]),
    ("false", &["true"]),
    ("!", &[""]),
];

pub fn mutants(ast: &AST, source: &str) -> Vec<Mutant> {
    let mut points: Vec<(Position, &'static str)> = Vec::new();
    ast.walk(&mut |path| {
        let Some(ASTNode::Expr(expr)) = path.last() else {
            return true;
        };
        let point = match expr {
            Expr::And(_, pos) => Some((*pos, "&&")),
            Expr::Or(_, pos) => Some((*pos, "||")),
            Expr::BoolConstant(value, pos) => Some((*pos, if *value { "true" } else { "false" })),
            Expr::FnCall(call, pos) if call.op_token.is_some() => REPLACEMENTS
                .iter()
                .find(|(op, _)| *op == call.name.as_str())
                .map(|(op, _)| (*pos, *op)),
            _ => None,
        };
        points.extend(point);
        true
    });

    let mut found = Vec::new();
    for (pos, from) in points {
        let (Some(site), Some(offset)) = (site_of(pos), offset(source, pos)) else {
            continue;
        };
        let at = source.get(offset..).unwrap_or_default();
        if !at.starts_with(from) {
            continue;
        }
        let replacements =
            REPLACEMENTS.iter().find(|(op, _)| *op == from).map_or(&[][..], |(_, to)| to);
        for to in replacements.iter().copied() {
            let (before, after) = source.split_at(offset);
            let rest = after.get(from.len()..).unwrap_or_default();
            found.push(Mutant { site, from, to, source: format!("{before}{to}{rest}") });
        }
    }
    found.sort_by_key(|mutant| (mutant.site, mutant.from, mutant.to));
    found
}

fn offset(source: &str, pos: Position) -> Option<usize> {
    let (line, column) = (pos.line()?, pos.position()?);
    let start: usize = source.split_inclusive('\n').take(line.checked_sub(1)?).map(str::len).sum();
    let text = source.get(start..)?;
    let within = text.char_indices().nth(column.checked_sub(1)?)?.0;
    Some(start + within)
}
