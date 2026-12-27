//! A route: where it is, who may use it, what serves it, and what is published about it.

use std::{collections::BTreeMap, pin::Pin, sync::Arc, time::Duration};

use axum::{
    extract::{FromRequest, FromRequestParts, Request},
    http::{Extensions, Method},
    response::Response,
};

use crate::{
    Answer, Caller, Permission, Problem, input::Described, openapi::Operation, server::LONGEST,
};

/// A function that serves a route.
///
/// It is any `async fn` that takes `&mut Caller`, then up to three inputs, and answers with
/// `Result<answer, Problem>`. Only the last input can be the body, because there is only one.
#[diagnostic::on_unimplemented(
    message = "this function cannot serve a route",
    note = "it has to look like `async fn(caller: &mut Caller, inputs...) -> Result<answer, Problem>` \
            with at most three inputs, the body last",
    note = "a request type needs `Deserialize`, `JsonSchema` and `Rules`, an answer `Serialize` and \
            `JsonSchema`"
)]
pub trait Serves<'a, Who, Inputs, Answered>: Send + Sync {
    /// Reads the inputs and runs the function.
    fn serve(
        &self,
        who: &'a mut Who,
        request: Request,
    ) -> impl Future<Output = Result<Response, Problem>> + Send;

    /// What the inputs and the answers say about the route.
    fn describe(operation: &mut Operation);
}

impl<'a, Who, Function, Going, Answered> Serves<'a, Who, (), Answered> for Function
where
    Who: Send + 'a,
    Function: Fn(&'a mut Who) -> Going + Send + Sync,
    Going: Future<Output = Result<Answered, Problem>> + Send,
    Answered: Answer,
{
    async fn serve(&self, who: &'a mut Who, _: Request) -> Result<Response, Problem> {
        self(who).await?.into_response()
    }

    fn describe(operation: &mut Operation) {
        Answered::describe(operation);
    }
}

impl<'a, Who, Function, Going, Answered, Via, Last> Serves<'a, Who, (Via, Last), Answered>
    for Function
where
    Who: Send + 'a,
    Function: Fn(&'a mut Who, Last) -> Going + Send + Sync,
    Going: Future<Output = Result<Answered, Problem>> + Send,
    Answered: Answer,
    Last: FromRequest<(), Via, Rejection: Into<Problem>> + Described + Send,
{
    async fn serve(&self, who: &'a mut Who, request: Request) -> Result<Response, Problem> {
        let last = Last::from_request(request, &()).await.map_err(Into::into)?;
        self(who, last).await?.into_response()
    }

    fn describe(operation: &mut Operation) {
        Last::describe(operation);
        Answered::describe(operation);
    }
}

impl<'a, Who, Function, Going, Answered, First, Via, Last>
    Serves<'a, Who, (First, Via, Last), Answered> for Function
where
    Who: Send + 'a,
    Function: Fn(&'a mut Who, First, Last) -> Going + Send + Sync,
    Going: Future<Output = Result<Answered, Problem>> + Send,
    Answered: Answer,
    First: FromRequestParts<(), Rejection: Into<Problem>> + Described + Send,
    Last: FromRequest<(), Via, Rejection: Into<Problem>> + Described + Send,
{
    async fn serve(&self, who: &'a mut Who, request: Request) -> Result<Response, Problem> {
        let (first, request) = part(request).await?;
        let last = Last::from_request(request, &()).await.map_err(Into::into)?;
        self(who, first, last).await?.into_response()
    }

    fn describe(operation: &mut Operation) {
        First::describe(operation);
        Last::describe(operation);
        Answered::describe(operation);
    }
}

impl<'a, Who, Function, Going, Answered, First, Second, Via, Last>
    Serves<'a, Who, (First, Second, Via, Last), Answered> for Function
where
    Who: Send + 'a,
    Function: Fn(&'a mut Who, First, Second, Last) -> Going + Send + Sync,
    Going: Future<Output = Result<Answered, Problem>> + Send,
    Answered: Answer,
    First: FromRequestParts<(), Rejection: Into<Problem>> + Described + Send,
    Second: FromRequestParts<(), Rejection: Into<Problem>> + Described + Send,
    Last: FromRequest<(), Via, Rejection: Into<Problem>> + Described + Send,
{
    async fn serve(&self, who: &'a mut Who, request: Request) -> Result<Response, Problem> {
        let (first, request) = part(request).await?;
        let (second, request) = part(request).await?;
        let last = Last::from_request(request, &()).await.map_err(Into::into)?;
        self(who, first, second, last).await?.into_response()
    }

    fn describe(operation: &mut Operation) {
        First::describe(operation);
        Second::describe(operation);
        Last::describe(operation);
        Answered::describe(operation);
    }
}

/// Takes an input that is not the body, and leaves the request for the next.
async fn part<Input>(request: Request) -> Result<(Input, Request), Problem>
where
    Input: FromRequestParts<(), Rejection: Into<Problem>>,
{
    let (mut parts, body) = request.into_parts();
    let input = Input::from_request_parts(&mut parts, &()).await;
    Ok((input.map_err(Into::into)?, Request::from_parts(parts, body)))
}

/// Something that is being served.
pub(crate) type Running<'a> = Pin<Box<dyn Future<Output = Result<Response, Problem>> + Send + 'a>>;

/// A function without its types.
type Run<Who> = Box<dyn for<'a> Fn(&'a mut Who, Request) -> Running<'a> + Send + Sync>;

/// Who may use a route, and what serves them.
pub(crate) enum Service {
    /// Everybody, whether we know them or not.
    Anyone(Run<Visitor>),
    /// Everybody who has signed in, if they may do all of this.
    SignedIn(Vec<Permission>, Run<Caller>),
}

/// Somebody who has not said who they are, and does not have to. There is no way from here to a row.
#[derive(Clone, Debug)]
pub struct Visitor {
    /// The number of the request.
    pub request_id: String,
}

/// A function that serves a route, together with who may use it.
///
/// There are three ways to make one, [`needs`], [`signed_in`] and [`anyone`], and no other. So a route
/// that does not say who may use it is none.
pub struct Handler {
    pub(crate) service: Service,
    pub(crate) operation: Operation,
}

impl Handler {
    /// They need this permission as well.
    #[must_use]
    pub fn and(mut self, permission: Permission) -> Self {
        if let Service::SignedIn(permissions, _) = &mut self.service {
            permissions.push(permission);
        }
        self
    }
}

/// For whoever has this permission.
pub fn needs<Function, Inputs, Answered>(permission: Permission, serves: Function) -> Handler
where
    Function: for<'a> Serves<'a, Caller, Inputs, Answered> + 'static,
    Inputs: 'static,
    Answered: 'static,
{
    let (run, operation) = without_types(serves);
    Handler {
        service: Service::SignedIn(vec![permission], run),
        operation,
    }
}

/// For whoever has signed in, whatever their roles are. What they may see or do has to depend on
/// [`Caller::may`] or [`Caller::needs`] inside, or be about nobody but themselves.
pub fn signed_in<Function, Inputs, Answered>(serves: Function) -> Handler
where
    Function: for<'a> Serves<'a, Caller, Inputs, Answered> + 'static,
    Inputs: 'static,
    Answered: 'static,
{
    let (run, operation) = without_types(serves);
    Handler {
        service: Service::SignedIn(Vec::new(), run),
        operation,
    }
}

/// For everybody, for what is published anyway. The function gets a [`Visitor`] in place of a
/// [`Caller`], so it cannot reach a row.
pub fn anyone<Function, Inputs, Answered>(serves: Function) -> Handler
where
    Function: for<'a> Serves<'a, Visitor, Inputs, Answered> + 'static,
    Inputs: 'static,
    Answered: 'static,
{
    let (run, operation) = without_types(serves);
    Handler {
        service: Service::Anyone(run),
        operation,
    }
}

fn without_types<Who, Function, Inputs, Answered>(serves: Function) -> (Run<Who>, Operation)
where
    Who: Send + 'static,
    Function: for<'a> Serves<'a, Who, Inputs, Answered> + 'static,
    Inputs: 'static,
    Answered: 'static,
{
    let mut operation = Operation::default();
    <Function as Serves<'static, Who, Inputs, Answered>>::describe(&mut operation);
    let serves = Arc::new(serves);
    let run: Run<Who> = Box::new(move |who, request| {
        let serves = Arc::clone(&serves);
        Box::pin(async move { serves.serve(who, request).await })
    });
    (run, operation)
}

/// What the published document says about a route.
#[derive(Clone, Copy, Debug)]
pub struct About {
    /// What programs call it. No two routes share one.
    pub operation: &'static str,
    /// The heading it stands under.
    pub tag: &'static str,
    /// One sentence.
    pub summary: &'static str,
    /// What there is to know beyond that, or nothing.
    pub description: &'static str,
    /// What each status means that the function answers with. What there is to say about problems
    /// follows from who may use the route and what it reads, see [`Route::says`].
    pub answers: &'static [(u16, &'static str)],
}

/// A route.
pub struct Route {
    pub(crate) method: Method,
    pub(crate) path: String,
    pub(crate) handler: Handler,
    pub(crate) about: Option<Published>,
    pub(crate) shared: Extensions,
    pub(crate) longest: Duration,
}

/// The words of the published document.
#[derive(Clone, Debug)]
pub(crate) struct Published {
    pub operation: String,
    pub tag: &'static str,
    pub summary: String,
    pub description: String,
    pub id: String,
    pub answers: BTreeMap<u16, String>,
}

impl Route {
    /// A route of the API our own apps use.
    pub fn new(method: Method, path: impl Into<String>, handler: Handler, about: About) -> Self {
        let answers = about.answers.iter();
        let published = Published {
            operation: about.operation.to_owned(),
            tag: about.tag,
            summary: about.summary.to_owned(),
            description: about.description.to_owned(),
            id: "Which one (UUIDv7).".to_owned(),
            answers: answers
                .map(|&(status, text)| (status, text.to_owned()))
                .collect(),
        };
        Self {
            about: Some(published),
            ..Self::unlisted(method, path, handler)
        }
    }

    /// A route that the document of that API does not name, because it is described elsewhere: FHIR
    /// has its own, and so does CDS Hooks.
    pub fn unlisted(method: Method, path: impl Into<String>, handler: Handler) -> Self {
        Self {
            method,
            path: path.into(),
            handler,
            about: None,
            shared: Extensions::new(),
            longest: LONGEST,
        }
    }

    /// Something else for the summary.
    #[must_use]
    pub fn titled(self, summary: &str) -> Self {
        self.told(|about| about.summary = summary.to_owned())
    }

    /// What there is to know beyond the summary.
    #[must_use]
    pub fn describe(self, description: &str) -> Self {
        self.told(|about| about.description = description.to_owned())
    }

    /// What the identifier in the path is.
    #[must_use]
    pub fn id_is(self, text: &str) -> Self {
        self.told(|about| about.id = text.to_owned())
    }

    /// What a status means here.
    ///
    /// The usual problems are in the document already: 401 and 403 because somebody has to be known and
    /// allowed, 400 and 422 because something is read, and 404 with an identifier in the path. This says
    /// something else for one of them, or adds one, such as 409.
    #[must_use]
    pub fn says(self, status: u16, text: &str) -> Self {
        self.told(|about| {
            about.answers.insert(status, text.to_owned());
        })
    }

    /// Gives the functions of this route something to share, see [`Shared`](crate::Shared).
    #[must_use]
    pub fn with<T: ?Sized + Send + Sync + 'static>(mut self, shared: Arc<T>) -> Self {
        self.shared.insert(shared);
        self
    }

    /// How long it may take, where the usual half a minute is not enough: for everything a practice
    /// has, say.
    #[must_use]
    pub fn may_take(mut self, longest: Duration) -> Self {
        self.longest = longest;
        self
    }

    fn told(mut self, tell: impl FnOnce(&mut Published)) -> Self {
        if let Some(about) = &mut self.about {
            tell(about);
        }
        self
    }

    /// Which method it answers to.
    #[must_use]
    pub fn method(&self) -> &Method {
        &self.method
    }

    /// Where it is, such as `/bff/v0/patients/{id}`.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// What whoever uses it needs, or none when nobody has to sign in.
    #[must_use]
    pub fn permissions(&self) -> Option<&[Permission]> {
        match &self.handler.service {
            Service::Anyone(_) => None,
            Service::SignedIn(permissions, _) => Some(permissions),
        }
    }
}

/// The four routes that most tables have: a list, one of them, a new one, and a change.
///
/// It holds the names and the two permissions, and each function here puts a route together from them.
/// What the document says is the same for every table then, and can be said differently where that is
/// clearer.
#[derive(Clone, Copy, Debug)]
pub struct Resource {
    /// Where the list is. One of them is there under its identifier.
    pub path: &'static str,
    /// What one is called in a sentence: `appointment`.
    pub one: &'static str,
    /// What several are called: `appointments`.
    pub many: &'static str,
    /// What one is called in the names of the operations: `Appointment` for `listAppointments`.
    pub operation: &'static str,
    /// The heading the routes stand under.
    pub tag: &'static str,
    /// What it takes to see them.
    pub read: Permission,
    /// What it takes to add or change one.
    pub write: Permission,
}

impl Resource {
    /// The list.
    pub fn list<Function, Inputs, Answered>(&self, serves: Function) -> Route
    where
        Function: for<'a> Serves<'a, Caller, Inputs, Answered> + 'static,
        Inputs: 'static,
        Answered: 'static,
    {
        let (many, name) = (self.many, self.operation);
        let answer = (200, format!("One page of {many}."));
        self.route(
            Method::GET,
            needs(self.read, serves),
            format!("list{name}s"),
            answer,
        )
        .titled(&format!("List {many}."))
    }

    /// One of them.
    pub fn read<Function, Inputs, Answered>(&self, serves: Function) -> Route
    where
        Function: for<'a> Serves<'a, Caller, Inputs, Answered> + 'static,
        Inputs: 'static,
        Answered: 'static,
    {
        let (one, name) = (self.one, self.operation);
        let answer = (200, format!("The {one}."));
        self.route(
            Method::GET,
            needs(self.read, serves),
            format!("read{name}"),
            answer,
        )
        .titled(&format!("Read one {one}."))
    }

    /// A new one.
    pub fn create<Function, Inputs, Answered>(&self, serves: Function) -> Route
    where
        Function: for<'a> Serves<'a, Caller, Inputs, Answered> + 'static,
        Inputs: 'static,
        Answered: 'static,
    {
        let (one, name) = (self.one, self.operation);
        let answer = (201, format!("The recorded {one}."));
        self.route(
            Method::POST,
            needs(self.write, serves),
            format!("create{name}"),
            answer,
        )
        .titled(&format!("Record a {one}."))
    }

    /// A change to one of them.
    pub fn update<Function, Inputs, Answered>(&self, serves: Function) -> Route
    where
        Function: for<'a> Serves<'a, Caller, Inputs, Answered> + 'static,
        Inputs: 'static,
        Answered: 'static,
    {
        let (one, name) = (self.one, self.operation);
        let answer = (200, format!("The amended {one}."));
        self.route(
            Method::PATCH,
            needs(self.write, serves),
            format!("update{name}"),
            answer,
        )
        .titled(&format!("Amend a {one}."))
    }

    fn route(
        &self,
        method: Method,
        handler: Handler,
        operation: String,
        (status, answer): (u16, String),
    ) -> Route {
        let path = if handler.operation.has_id {
            format!("{}/{{id}}", self.path)
        } else {
            self.path.to_owned()
        };
        let mut one = self.one.chars();
        let first = one.next().map(|first| first.to_ascii_uppercase());
        let one: String = first.into_iter().chain(one).collect();
        Route {
            about: Some(Published {
                operation,
                tag: self.tag,
                summary: String::new(),
                description: String::new(),
                id: format!("{one} id (UUIDv7)."),
                answers: BTreeMap::from([(status, answer)]),
            }),
            ..Route::unlisted(method, path, handler)
        }
    }
}
