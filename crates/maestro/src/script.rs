//! Scripts share `output` and find the variables of the flow around them.

/// What every script and expression can use.
pub const SHARED: &str = "output, maestro, http, json, relativePoint, faker";

/// Makes a function of a script, on the lines it was on.
pub fn wrapped(source: &str, free: &[String]) -> String {
    format!("export default async ({{ {SHARED} }}, {{ {} }}) => {{ {source}\n}}", free.join(", "))
}
