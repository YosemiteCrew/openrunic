//! Where everything is.
//!
//! An app asks at `path::task(id)`, and the route itself is described with `path::task("{id}")`. So
//! neither can move without the other.

use std::fmt::Display;

/// Every document.
pub const DOCUMENTS: &str = "/bff/v0/documents";

/// Every task.
pub const TASKS: &str = "/bff/v0/tasks";

/// Every message thread.
pub const THREADS: &str = "/bff/v0/messages/threads";

/// The worklist of the practice.
pub const WORKLIST: &str = "/bff/v0/admin/worklist";

/// One document.
#[must_use]
pub fn document(id: impl Display) -> String {
    format!("{DOCUMENTS}/{id}")
}

/// Where a document is put into a chart.
#[must_use]
pub fn file_document(id: impl Display) -> String {
    format!("{DOCUMENTS}/{id}/file")
}

/// Where a document is replaced by a newer one.
#[must_use]
pub fn supersede_document(id: impl Display) -> String {
    format!("{DOCUMENTS}/{id}/supersede")
}

/// Where a document is taken out of the record.
#[must_use]
pub fn reject_document(id: impl Display) -> String {
    format!("{DOCUMENTS}/{id}/reject")
}

/// One task.
#[must_use]
pub fn task(id: impl Display) -> String {
    format!("{TASKS}/{id}")
}

/// Where a task is done.
#[must_use]
pub fn complete_task(id: impl Display) -> String {
    format!("{TASKS}/{id}/complete")
}

/// Where a task is called off.
#[must_use]
pub fn cancel_task(id: impl Display) -> String {
    format!("{TASKS}/{id}/cancel")
}

/// One message thread.
#[must_use]
pub fn thread(id: impl Display) -> String {
    format!("{THREADS}/{id}")
}

/// Where a message thread is closed.
#[must_use]
pub fn close_thread(id: impl Display) -> String {
    format!("{THREADS}/{id}/close")
}

/// The messages of one thread.
#[must_use]
pub fn messages(thread: impl Display) -> String {
    format!("{THREADS}/{thread}/messages")
}

/// Where it is noted that a message was read.
#[must_use]
pub fn read_message(id: impl Display) -> String {
    format!("/bff/v0/messages/{id}/read")
}
