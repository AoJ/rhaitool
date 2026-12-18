//! `json::read(path)`: a file's JSON object as a map.

#![deny(missing_docs)]

use rhai::plugin::*;
use rhaitool_core::connector::{Connector, Cx, lift};
use rhaitool_core::effect::{Kind, Op};
use rhaitool_core::error::{Code, Error};
use rhaitool_core::runtime::Runtime;
use std::time::Duration;

const NAME: &str = "json";
const DEADLINE: Duration = Duration::from_secs(10);

/// The `json::` functions.
pub const CONNECTOR: Connector = Connector { name: NAME, register, model: None, verify: None };

fn register(rt: &mut Runtime) {
    rt.engine.register_static_module(NAME, exported_module!(functions).into());
}

/// The functions a script calls.
#[export_module]
pub mod functions {
    use rhai::Map;

    /// The JSON object in the file, as a map. A file that is not there is `not_found`; one
    /// that is not UTF-8 or not a JSON object is `invalid_answer`.
    ///
    /// A file with a JSON object:
    /// ```rhai
    /// // world: { "files": { "/etc/x.json": { "name": "x" } } }
    /// let config = json::read("/etc/x.json");
    /// print(config.name);
    /// ```
    ///
    /// A file that is not there:
    /// ```rhai
    /// // fails: not_found
    /// let config = json::read("/etc/x.json");
    /// ```
    ///
    /// A file that is not JSON:
    /// ```rhai
    /// // world: { "files": { "/etc/x.json": "name = x" } }
    /// // fails: invalid_answer
    /// let config = json::read("/etc/x.json");
    /// ```
    #[rhai_fn(return_raw)]
    pub fn read(ctx: NativeCallContext, path: &str) -> Result<Map, Box<EvalAltResult>> {
        let text = lift(&ctx, super::read(&Cx::of(&ctx, NAME)?, path))?;
        let not_json =
            |e| Error::new(Code::InvalidAnswer, format!("{path}: not a JSON object: {e}"));
        lift(&ctx, ctx.engine().parse_json(&text, true).map_err(not_json))
    }
}

/// The file's text, which has to be UTF-8.
pub fn read(cx: &Cx, path: &str) -> Result<String, Error> {
    let out = cx.call(Kind::Read, path, Op::ReadFile { path: path.to_string() }, DEADLINE, true)?;
    String::from_utf8(out.stdout)
        .map_err(|_| Error::new(Code::InvalidAnswer, format!("{path}: not UTF-8")))
}
