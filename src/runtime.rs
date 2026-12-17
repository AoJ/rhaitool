//! The engine a script runs in: Rhai with everything that reaches outside removed, the options
//! that turn silent mistakes into errors switched on, and the checks Rhai does not make itself.

use rhai::packages::{
    ArithmeticPackage, BasicArrayPackage, BasicIteratorPackage, BasicMapPackage,
    BasicStringPackage, LogicPackage, MoreStringPackage, Package,
};
use rhai::{
    ASTNode, Engine, EvalAltResult, Expr, FnCallExpr, ImmutableString, Position, Stmt, AST,
};
use std::collections::BTreeSet;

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

    pub fn compile(&self, source: &str) -> Result<AST, String> {
        let shebang = match source.starts_with("#!") {
            true => source.find('\n').unwrap_or(source.len()),
            false => 0,
        };
        let source = format!("{}{}", " ".repeat(shebang), &source[shebang..]);
        let ast = self.engine.compile(&source).map_err(|e| e.to_string())?;
        self.check_calls(&ast)?;
        Ok(ast)
    }

    pub fn run(&self, ast: &AST) -> Result<(), String> {
        self.engine.run_ast(ast).map_err(|e| e.to_string())
    }

    /// Rhai resolves a function when the call is reached, so a call in a branch not taken is
    /// never looked up. Look every call up now.
    fn check_calls(&self, ast: &AST) -> Result<(), String> {
        let mut known: BTreeSet<(String, usize)> = BTreeSet::new();
        for signature in self.engine.gen_fn_signatures(true) {
            known.extend(name_and_arity(&signature));
        }
        for function in ast.iter_functions() {
            known.insert((function.name.to_string(), function.params.len()));
        }

        let mut problems = Vec::new();
        ast.walk(&mut |path| {
            if let Some(ASTNode::Expr(Expr::InterpolatedString(_, pos))) = path.last() {
                // An interpolated `()` becomes empty text and no registered function can refuse
                // it; `+` can, so text is joined with `+`.
                problems.push(format!("{pos}: string interpolation is not available, join with +"));
            }
            let Some(site) = CallSite::of(path) else {
                return true;
            };
            let name = site.qualified_name();
            if !site.is_named() || BUILT_IN.contains(&name.as_str()) {
                return true;
            }
            if !known.contains(&(name.clone(), site.arity())) {
                let found =
                    format!("{}: no function {name} with {} argument(s)", site.pos, site.arity());
                problems.push(found);
            } else if site.statement && self.must_use.contains(&name) {
                problems.push(format!("{}: the answer of {name} is discarded", site.pos));
            }
            true
        });

        match problems.is_empty() {
            true => Ok(()),
            false => Err(problems.join("\n")),
        }
    }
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
    fn of(path: &[ASTNode<'a>]) -> Option<Self> {
        let (node, parents) = path.split_last()?;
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

/// `zfs::get(_: ImmutableString, _: ImmutableString) -> …` to `("zfs::get", 2)`.
fn name_and_arity(signature: &str) -> Option<(String, usize)> {
    let (name, rest) = signature.split_once('(')?;
    let mut depth = 1_usize;
    let mut commas = 0_usize;
    let mut empty = true;
    for c in rest.chars() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => depth -= 1,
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
