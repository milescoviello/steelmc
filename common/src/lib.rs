//! Output shared by the steelmc tools. The tools started in Python, and their JSON and number formats are kept exactly,
//! so scripts that read them keep working.

mod json;
mod number;

pub use json::Json;
pub use number::float_repr;
