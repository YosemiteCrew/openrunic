//! Serves the patient portal. The settings come from the environment, and `openrunic-portal health` asks a server that
//! is running whether it is well.

use std::process::ExitCode;

fn main() -> ExitCode {
    openrunic_app_core::run(openrunic_portal::app(), 3300)
}
