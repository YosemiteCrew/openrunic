use openrunic_schema::read;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Everything wrong with a value, one line each.
pub fn problems<T: DeserializeOwned + JsonSchema>(value: Value) -> Vec<String> {
    match read::<T>(value) {
        Ok(_) => Vec::new(),
        Err(issues) => issues.iter().map(ToString::to_string).collect(),
    }
}
