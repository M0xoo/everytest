//! Says whether a repaired test still proves what it did before, without a model: by its code, and by running it.

pub mod case;
pub mod compare;
mod copy;
pub mod prove;

#[cfg(test)]
mod tests;
