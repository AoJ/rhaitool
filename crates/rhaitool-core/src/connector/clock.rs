//! `clock::` — the time, which is the backend's to tell. A script that branches on it is checked
//! with worlds that set it.

use super::{Cx, lift};
use crate::effect::{Kind, Op, Shared};
use crate::runtime::Runtime;
use rhai::{INT, Module, NativeCallContext};
use std::time::Duration;

const NAME: &str = "clock";
const DEADLINE: Duration = Duration::from_secs(1);
const SECONDS_PER_HOUR: u64 = 3600;
const HOURS_PER_DAY: u64 = 24;

pub fn register(rt: &mut Runtime, backend: Shared) {
    let mut module = Module::new();

    let b = backend.clone();
    module.set_native_fn("unix", move |ctx: NativeCallContext| {
        lift(&ctx, unix(&Cx::of(&ctx, &b, NAME)).and_then(to_int))
    });

    let b = backend;
    module.set_native_fn("hour_utc", move |ctx: NativeCallContext| {
        let seconds = unix(&Cx::of(&ctx, &b, NAME));
        lift(&ctx, seconds.map(|s| s / SECONDS_PER_HOUR % HOURS_PER_DAY).and_then(to_int))
    });

    rt.engine.register_static_module(NAME, module.into());
    rt.must_use("clock::unix");
    rt.must_use("clock::hour_utc");
}

pub fn unix(cx: &Cx) -> Result<u64, String> {
    let out = cx.call(Kind::Read, Op::Clock, DEADLINE, true)?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.trim().parse().map_err(|_| format!("clock: {text:?} is not a time"))
}

fn to_int(value: u64) -> Result<INT, String> {
    INT::try_from(value).map_err(|_| format!("clock: {value} does not fit a script integer"))
}
