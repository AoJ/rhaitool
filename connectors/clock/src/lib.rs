//! `clock::` — the time, which is the backend's to tell. A script that branches on it is checked
//! with worlds that set it.

#![deny(missing_docs)]

use rhai::INT;
use rhai::plugin::*;
use rhaitool_core::connector::{Connector, Cx, lift};
use rhaitool_core::effect::{Kind, Op};
use rhaitool_core::error::{Code, Error};
use rhaitool_core::runtime::Runtime;
use std::time::Duration;

const NAME: &str = "clock";
const DEADLINE: Duration = Duration::from_secs(1);
const SECONDS_PER_HOUR: u64 = 3600;
const HOURS_PER_DAY: u64 = 24;

/// The `clock::` functions.
pub const CONNECTOR: Connector = Connector { name: NAME, register, model: None, verify: None };

fn register(rt: &mut Runtime) {
    rt.engine.register_static_module(NAME, exported_module!(functions).into());
}

/// The functions a script calls.
#[export_module]
pub mod functions {
    /// The backend's time in seconds since the Unix epoch. In a check it is the world's
    /// `clock`, so a script that branches on it is checked with worlds at the times that
    /// matter.
    ///
    /// The world's clock:
    /// ```rhai
    /// // world: { "clock": 1800000000 }
    /// print(clock::unix());
    /// ```
    #[rhai_fn(return_raw)]
    pub fn unix(ctx: NativeCallContext) -> Result<INT, Box<EvalAltResult>> {
        lift(&ctx, super::unix(&Cx::of(&ctx, NAME)?).and_then(to_int))
    }

    /// The hour of the backend's time in UTC, 0 to 23.
    ///
    /// The world's clock at 08:00 UTC:
    /// ```rhai
    /// // world: { "clock": 1800000000 }
    /// print(clock::hour_utc());
    /// ```
    #[rhai_fn(return_raw)]
    pub fn hour_utc(ctx: NativeCallContext) -> Result<INT, Box<EvalAltResult>> {
        let seconds = super::unix(&Cx::of(&ctx, NAME)?);
        lift(&ctx, seconds.map(|s| s / SECONDS_PER_HOUR % HOURS_PER_DAY).and_then(to_int))
    }
}

fn unix(cx: &Cx) -> Result<u64, Error> {
    let out = cx.call(Kind::Read, "clock", Op::Clock, DEADLINE, true)?;
    let text = String::from_utf8_lossy(&out.stdout);
    let not_a_time = |_| Error::new(Code::InvalidAnswer, format!("clock: {text:?} is not a time"));
    text.trim().parse().map_err(not_a_time)
}

fn to_int(value: u64) -> Result<INT, Error> {
    let too_big = |_| {
        Error::new(Code::InvalidAnswer, format!("clock: {value} does not fit a script integer"))
    };
    INT::try_from(value).map_err(too_big)
}
