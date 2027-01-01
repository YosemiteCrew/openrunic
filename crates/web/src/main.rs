//! Serves the app for the staff. The settings come from the environment, and `openrunic-web health` asks a server
//! that is running whether it is well.

use std::process::ExitCode;

fn main() -> ExitCode {
    openrunic_app_core::run(openrunic_web::app(), 3000)
}
