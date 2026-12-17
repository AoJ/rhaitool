//! Connectors: one module per external tool, the single place that knows how the tool is called
//! and what its answers mean.

pub mod json;
pub mod zfs;

use crate::effect::Shared;
use crate::runtime::Runtime;
use rhai::{EvalAltResult, NativeCallContext};

pub fn register_all(rt: &mut Runtime, backend: &Shared) {
    json::register(rt, backend.clone());
    zfs::register(rt, backend.clone());
}

pub(crate) fn lift<T>(
    ctx: &NativeCallContext,
    r: Result<T, String>,
) -> Result<T, Box<EvalAltResult>> {
    r.map_err(|why| Box::new(EvalAltResult::ErrorRuntime(why.into(), ctx.call_position())))
}
