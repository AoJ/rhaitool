//! The engine a script runs in: Rhai with everything that reaches outside removed, the options
//! that turn silent mistakes into errors switched on, and the checks Rhai does not make itself.

use crate::effect::Site;
use crate::error::{Code, Error};
use rhai::packages::{
    ArithmeticPackage, BasicArrayPackage, BasicIteratorPackage, BasicMapPackage,
    BasicStringPackage, LogicPackage, MoreStringPackage, Package,
};
use rhai::{
    AST, ASTNode, Engine, EvalAltResult, Expr, FnCallExpr, ImmutableString, Position, Stmt,
};
use std::collections::{BTreeMap, BTreeSet};

/// Refused at compile time. `try` would swallow a failed effect; `eval`, `Fn`, `call` and `curry`
/// reach functions by a name the call check cannot see; `import` loads files; the open-ended
/// loops have no bound a `for` over data has.
const DISABLED: [&str; 12] = [
    "try",
    "catch",
    "eval",
    "import",
    "export",
    "loop",
    "while",
    "do",
    "Fn",
    "call",
    "curry",
    "is_def_fn",
];

/// Functions the engine provides itself, which no package lists.
const BUILT_IN: [&str; 3] = ["print", "debug", "type_of"];

const MAX_OPERATIONS: u64 = 1_000_000;

pub struct Runtime {
    pub engine: Engine,
    must_use: BTreeSet<String>,
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime").field("must_use", &self.must_use).finish_non_exhaustive()
    }
}

/// A script that passed every compile-time check.
#[derive(Debug)]
pub struct Script {
    pub ast: AST,
    /// Every call to a connector function, by its qualified name.
    pub connector_calls: BTreeMap<String, Vec<Site>>,
    /// The position of every node, which is what coverage is counted over.
    pub nodes: BTreeSet<Site>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

impl Runtime {
    pub fn new() -> Self {
        // No LanguageCorePackage (`sleep`, `exit`) and no BasicTimePackage (`timestamp`): the
        // backend's clock is the only clock, and a script ends by reaching its end or failing.
        let mut engine = Engine::new_raw();
        ArithmeticPackage::new().register_into_engine(&mut engine);
        LogicPackage::new().register_into_engine(&mut engine);
        BasicStringPackage::new().register_into_engine(&mut engine);
        MoreStringPackage::new().register_into_engine(&mut engine);
        BasicIteratorPackage::new().register_into_engine(&mut engine);
        BasicArrayPackage::new().register_into_engine(&mut engine);
        BasicMapPackage::new().register_into_engine(&mut engine);

        engine.set_strict_variables(true);
        engine.set_fail_on_invalid_map_property(true);
        engine.set_allow_shadowing(false);
        engine.set_max_operations(MAX_OPERATIONS);
        engine.set_optimization_level(rhai::OptimizationLevel::None);
        engine.set_module_resolver(rhai::module_resolvers::DummyModuleResolver::new());
        for symbol in DISABLED {
            engine.disable_symbol(symbol);
        }

        // Rhai joins text and `()` into the text alone, so a value that is missing would vanish
        // into a path or an argument. Its built-in operators win over registered ones unless
        // fast operators are off.
        engine.set_fast_operators(false);
        engine.register_fn("+", |_: ImmutableString, _: ()| unit_in_text::<ImmutableString>());
        engine.register_fn("+", |_: (), _: ImmutableString| unit_in_text::<ImmutableString>());
        engine.register_fn("+=", |_: &mut ImmutableString, _: ()| unit_in_text::<()>());

        Self { engine, must_use: BTreeSet::new() }
    }

    /// Declare a function whose only purpose is its answer; calling it as a statement is refused.
    pub fn must_use(&mut self, qualified_name: &str) {
        self.must_use.insert(qualified_name.to_string());
    }

    pub fn compile(&self, source: &str) -> Result<Script, Error> {
        let shebang = match source.starts_with("#!") {
            true => source.find('\n').unwrap_or(source.len()),
            false => 0,
        };
        let (_, body) = source.split_at(shebang);
        let source = format!("{}{body}", " ".repeat(shebang));
        let ast =
            self.engine.compile(&source).map_err(|e| Error::new(Code::Compile, e.to_string()))?;
        self.inspect(ast)
    }

    pub fn run(&self, script: &Script) -> Result<(), Error> {
        self.engine.run_ast(&script.ast).map_err(|e| envelope(*e))
    }

    /// Rhai resolves a function when the call is reached, so a call in a branch not taken is
    /// never looked up. Look every call up now.
    fn inspect(&self, ast: AST) -> Result<Script, Error> {
        let mut known: BTreeSet<(String, usize)> = BTreeSet::new();
        for signature in self.engine.gen_fn_signatures(true) {
            known.extend(name_and_arity(&signature));
        }
        for function in ast.iter_functions() {
            known.insert((function.name.to_string(), function.params.len()));
        }

        let mut problems = Vec::new();
        let mut connector_calls: BTreeMap<String, Vec<Site>> = BTreeMap::new();
        let mut nodes = BTreeSet::new();
        ast.walk(&mut |path| {
            let Some((node, parents)) = path.split_last() else {
                return true;
            };
            // A constant has no behaviour of its own and the debugger does not always stop at
            // one; whatever holds it is counted.
            if !matches!(node, ASTNode::Expr(expr) if expr.is_constant()) {
                nodes.extend(site_of(node.position()));
            }
            if let ASTNode::Expr(Expr::InterpolatedString(_, pos)) = node {
                // An interpolated `()` becomes empty text and no registered function can refuse
                // it; `+` can, so text is joined with `+`.
                problems.push(format!("{pos}: string interpolation is not available, join with +"));
            }
            let Some(site) = CallSite::of(node, parents) else {
                return true;
            };
            let name = site.qualified_name();
            if !site.is_named() || BUILT_IN.contains(&name.as_str()) {
                return true;
            }
            if !known.contains(&(name.clone(), site.arity())) {
                let arity = site.arity();
                problems.push(format!("{}: no function {name} with {arity} argument(s)", site.pos));
            } else if site.statement && self.must_use.contains(&name) {
                problems.push(format!("{}: the answer of {name} is discarded", site.pos));
            } else if name.contains("::") {
                connector_calls.entry(name).or_default().extend(site_of(site.pos));
            }
            true
        });

        match problems.is_empty() {
            true => Ok(Script { ast, connector_calls, nodes }),
            false => Err(Error::new(Code::Compile, problems.join("\n"))),
        }
    }
}

/// A connector's failure comes out as it went in. Anything else the engine stopped on is the
/// script's own failure, wherever in a chain of script functions it happened.
fn envelope(error: EvalAltResult) -> Error {
    let site = site_of(error.position()).unwrap_or_default();
    let mut innermost = error;
    while let EvalAltResult::ErrorInFunctionCall(_, _, inner, _) = innermost {
        innermost = *inner;
    }
    if let EvalAltResult::ErrorRuntime(value, _) = &innermost
        && let Some(from_connector) = value.clone().try_cast::<Error>()
    {
        return from_connector;
    }
    innermost.clear_position();
    Error::new(Code::Script, innermost.to_string()).at(site)
}

pub fn site_of(pos: Position) -> Option<Site> {
    Some(Site { line: pos.line()?, column: pos.position()? })
}

fn unit_in_text<T>() -> Result<T, Box<EvalAltResult>> {
    Err("() joined into text: a value is missing".into())
}

struct CallSite<'a> {
    call: &'a FnCallExpr,
    pos: Position,
    method: bool,
    statement: bool,
}

impl<'a> CallSite<'a> {
    fn of(node: &ASTNode<'a>, parents: &[ASTNode<'a>]) -> Option<Self> {
        let is_statement = matches!(parents.last(), Some(ASTNode::Stmt(Stmt::Expr(_))));
        let (call, pos, method, statement) = match node {
            ASTNode::Stmt(Stmt::FnCall(call, pos)) => (call, pos, false, true),
            ASTNode::Expr(Expr::FnCall(call, pos)) => (call, pos, false, is_statement),
            ASTNode::Expr(Expr::MethodCall(call, pos)) => (call, pos, true, false),
            _ => return None,
        };
        Some(Self { call, pos: *pos, method, statement })
    }

    fn is_named(&self) -> bool {
        let first = self.call.name.chars().next();
        self.call.op_token.is_none() && first.is_some_and(|c| c.is_alphabetic() || c == '_')
    }

    fn qualified_name(&self) -> String {
        let mut name = String::new();
        for segment in self.call.namespace.path.iter() {
            name.push_str(segment.name.as_str());
            name.push_str("::");
        }
        name.push_str(self.call.name.as_str());
        name
    }

    fn arity(&self) -> usize {
        self.call.args.len() + usize::from(self.method)
    }
}

/// `zfs::get(_, _) -> …` to `("zfs::get", 2)`.
pub(crate) fn name_and_arity(signature: &str) -> Option<(String, usize)> {
    let (name, rest) = signature.split_once('(')?;
    let mut depth = 1_usize;
    let mut commas = 0_usize;
    let mut empty = true;
    for c in rest.chars() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 1 => commas += 1,
            c if !c.is_whitespace() => empty = false,
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    let arity = if empty { 0 } else { commas + 1 };
    Some((name.trim().to_string(), arity))
}

#[cfg(test)]
mod tests {
    use super::name_and_arity;

    #[test]
    fn signatures_give_name_and_arity() {
        let of = |s| name_and_arity(s);
        assert_eq!(of("zfs::get(_, _)"), Some(("zfs::get".into(), 2)));
        assert_eq!(of("clock::unix()"), Some(("clock::unix".into(), 0)));
        assert_eq!(of("len(map: &mut Map) -> i64"), Some(("len".into(), 1)));
        assert_eq!(of("f(a: Map<K, V>, b: (i64, i64)) -> X"), Some(("f".into(), 2)));
        assert_eq!(of("not a signature"), None);
    }
}
