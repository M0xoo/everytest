//! Says whether a repaired test still proves what it did before, without a model: by its code, and by running it. An agent can
//! write the repair, and has no say in that.

pub mod case;
pub mod compare;
mod copy;
pub mod fix;
pub mod propose;
pub mod prove;

#[cfg(test)]
mod tests;
