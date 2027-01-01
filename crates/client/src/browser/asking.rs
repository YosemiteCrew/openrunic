//! Asking the server for a page.

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortSignal, Document, DomParser, Headers, HtmlElement, HtmlFormElement, RequestCache,
    RequestInit, RequestMode, Response, SupportedType, UrlSearchParams,
};

use super::page::{all, attempt, says, window};
use crate::navigation::is_page;

/// Tells the server that nobody asked for this, so that it does not count as somebody being there.
pub const UNASKED: &str = "X-Openrunic-Unasked";

/// Says that the program can take an answer in pieces, and on an answer that it is made of them.
pub const IN_PIECES: &str = "X-Openrunic-Stream";

#[wasm_bindgen]
extern "C" {
    /// What a form sends. The bindings know it without the button that was pressed.
    #[wasm_bindgen(js_name = FormData)]
    type Entries;
    #[wasm_bindgen(constructor, js_class = "FormData", catch)]
    fn new(form: &HtmlFormElement, button: Option<&HtmlElement>) -> Result<Entries, JsValue>;
    #[wasm_bindgen(method)]
    fn has(this: &Entries, name: &str) -> bool;
    #[wasm_bindgen(method)]
    fn append(this: &Entries, name: &str, value: &str);
}

/// What a form sends when it is sent with this button, with `more` pairs behind it.
pub fn entries(
    form: &HtmlFormElement,
    button: Option<&HtmlElement>,
    more: &[(&str, String)],
) -> Option<JsValue> {
    let entries = attempt(Entries::new(form, button))?;
    if let Some(button) = button {
        let name = says(button, "name");
        // An older browser leaves the button out.
        if !name.is_empty() && !entries.has(&name) {
            entries.append(&name, &says(button, "value"));
        }
    }
    for (name, value) in more {
        entries.append(name, value);
    }
    Some(entries.into())
}

/// The same, written the way an address and most forms want it.
pub fn written(entries: &JsValue) -> Option<UrlSearchParams> {
    attempt(UrlSearchParams::new_with_str_sequence_sequence(entries))
}

/// Asks for an address. Sends `body` if there is one.
pub async fn ask(
    address: &str,
    body: Option<&JsValue>,
    header: Option<&str>,
    signal: Option<&AbortSignal>,
) -> Result<Response, JsValue> {
    let headers = Headers::new()?;
    headers.set("Accept", "text/html")?;
    if let Some(header) = header {
        headers.set(header, "1")?;
    }
    let request = RequestInit::new();
    // An answer from anywhere else is no answer, also when our own server sends us there.
    request.set_mode(RequestMode::SameOrigin);
    request.set_headers(&headers);
    // Otherwise the browser may keep a second question for the same address waiting until the first
    // one has its answer.
    request.set_cache(RequestCache::NoStore);
    request.set_signal(signal);
    if let Some(body) = body {
        request.set_method("POST");
        request.set_body(body);
    }
    let answer = JsFuture::from(window().fetch_with_str_and_init(address, &request)).await?;
    Ok(answer.unchecked_into())
}

/// Reads an answer as one of our pages. `None` is for anything else: a file, or a page that
/// somebody between here and the server has written.
pub async fn read_page(answer: &Response) -> Result<Option<Document>, JsValue> {
    let kind = answer.headers().get("Content-Type")?.unwrap_or_default();
    if !is_page(&kind) {
        return Ok(None);
    }
    let html = JsFuture::from(answer.text()?).await?;
    let page = parse(&html.as_string().unwrap_or_default())?;
    Ok((!files(&page).is_empty()).then_some(page))
}

/// Reads HTML from the server. Nothing in it runs.
pub fn parse(html: &str) -> Result<Document, JsValue> {
    DomParser::new()?.parse_from_string(html, SupportedType::TextHtml)
}

/// The scripts and stylesheets a page names. Every page of one version of the server names the
/// same ones.
pub fn files(page: &Document) -> Vec<String> {
    let named = all(page, "head script[src], head link[rel=stylesheet]").into_iter();
    named
        .map(|file| says(&file, "src") + &says(&file, "href"))
        .collect()
}
