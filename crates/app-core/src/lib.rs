//! What the staff app and the patient portal share: sessions, signing in, asking the API, forms and pages.
//!
//! Both apps are servers that write HTML. An [`App`] is the pages, the frame around them and the name of its
//! cookies, and [`run`] serves it. A page is an `async fn` whose first argument says who may have it:
//!
//! - [`Visit`]: somebody who has signed in. It is the only way to the API.
//! - [`Change`]: the same with a form that one of our pages has sent.
//! - [`Guest`] and [`Entry`]: everybody, and everybody with a form, on the few addresses that are open.
//!
//! It answers with a [`Page`] or a [`Reply`], or with a [`Failure`], which has a page of its own. So a page that
//! forgets the session, looks past where a form came from, or shows an empty list for one that did not come does
//! not compile.
//!
//! The README is the instruction for writing a page, a form, a dialog, a list, and their tests.

mod address;
mod api;
mod command;
mod cookie;
mod draw;
mod failure;
mod form;
pub mod format;
mod kept;
mod log;
mod oidc;
mod origin;
mod page;
mod run;
mod seal;
pub mod seen;
mod sent;
mod serve;
mod session;
mod settings;
mod signing;
mod stream;
#[cfg(feature = "testing")]
pub mod testing;
mod visit;

pub use address::{Reason, SIGN_IN, address};
pub use command::{Command, option};
pub use draw::{Closed, closed};
pub use failure::{Failure, FailureKind};
#[doc(hidden)]
pub use form::camel_case;
pub use form::{Field, Form, Mistakes, PostForm};
pub use page::{Answer, Link, Message, Page, Public, Reply, Tone, Undo};
pub use run::run;
pub use serve::{App, Frame};
pub use session::{IDLE, LONGEST, Person};
pub use settings::{Settings, SettingsError, Voice};
pub use signing::{
    Coming, SIGN_OUT, TokenForm, WithToken, is_same_token, sign_in_server, sign_in_server_address,
};
pub use stream::{Events, Pieces};
pub use visit::{Asked, Change, Entry, Guest, Id, Visit};
