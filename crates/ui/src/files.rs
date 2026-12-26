//! What a server sends besides its pages: the stylesheet, the fonts and the marks.

use std::borrow::Cow;
use std::sync::LazyLock;

/// Where a server puts what [`files`] and [`stylesheet`] give it. The addresses that components write
/// start with this.
pub const FOLDER: &str = "/assets/";

/// A file that a server sends as it is.
#[derive(Clone, Debug)]
pub struct File {
    /// Its name below [`FOLDER`]. A fingerprint of the content is part of it, so what a name stands for
    /// never changes, and a browser may keep the file for as long as it likes.
    pub name: String,
    /// What the `Content-Type` header says.
    pub content_type: &'static str,
    /// What is in it.
    pub bytes: Cow<'static, [u8]>,
}

macro_rules! embedded {
    ($($content_type:literal: $($path:literal)*;)*) => {
        &[$($((
            $path,
            $content_type,
            include_bytes!(concat!("../assets/", $path)),
        )),*),*]
    };
}

/// Fonts are never fetched from somebody else's server: that would tell it who opens which chart.
/// The licences of the fonts and of the icons ask to travel with them, so they are files as well.
const EMBEDDED: &[(&str, &str, &[u8])] = embedded! {
    "font/woff2":
        "fonts/BricolageGrotesque-variable.woff2"
        "fonts/Fraunces-variable.woff2"
        "fonts/Fraunces-Italic-variable.woff2"
        "fonts/SplineSansMono-variable.woff2"
        "fonts/SplineSansMono-Italic-variable.woff2";
    "text/plain; charset=utf-8":
        "fonts/OFL-BricolageGrotesque.txt"
        "fonts/OFL-Fraunces.txt"
        "fonts/OFL-SplineSansMono.txt"
        "lucide/ISC-Lucide.txt";
    "image/svg+xml":
        "logo/glyph.svg"
        "logo/glyph-bone.svg"
        "logo/glyph-espresso.svg"
        "logo/lockup-horizontal.svg"
        "logo/lockup-horizontal-dark.svg"
        "logo/lockup-horizontal-light.svg"
        "logo/lockup-stacked-dark.svg"
        "logo/lockup-stacked-light.svg";
};

/// The rules in the order in which they count: tokens, then the plain elements, then the components,
/// so that a link that looks like a button wins over what is said about links.
const STYLES: [&str; 36] = [
    include_str!("../styles/tokens/fonts.css"),
    include_str!("../styles/tokens/colors.css"),
    include_str!("../styles/tokens/typography.css"),
    include_str!("../styles/tokens/spacing.css"),
    include_str!("../styles/tokens/radius.css"),
    include_str!("../styles/tokens/elevation.css"),
    include_str!("../styles/tokens/motion.css"),
    include_str!("../styles/tokens/base.css"),
    include_str!("../styles/components/alert.css"),
    include_str!("../styles/components/badge.css"),
    include_str!("../styles/components/button.css"),
    include_str!("../styles/components/card.css"),
    include_str!("../styles/components/checkbox.css"),
    include_str!("../styles/components/description-list.css"),
    include_str!("../styles/components/drawer.css"),
    include_str!("../styles/components/empty-state.css"),
    include_str!("../styles/components/footer.css"),
    include_str!("../styles/components/glyph.css"),
    include_str!("../styles/components/icon.css"),
    include_str!("../styles/components/icon-button.css"),
    include_str!("../styles/components/input.css"),
    include_str!("../styles/components/logo.css"),
    include_str!("../styles/components/modal.css"),
    include_str!("../styles/components/nav-bar.css"),
    include_str!("../styles/components/progress.css"),
    include_str!("../styles/components/radio.css"),
    include_str!("../styles/components/select.css"),
    include_str!("../styles/components/side-nav.css"),
    include_str!("../styles/components/switch.css"),
    include_str!("../styles/components/table.css"),
    include_str!("../styles/components/tabs.css"),
    include_str!("../styles/components/tag.css"),
    include_str!("../styles/components/textarea.css"),
    include_str!("../styles/components/toast.css"),
    include_str!("../styles/components/tooltip.css"),
    include_str!("../styles/components/vital-stat.css"),
];

/// Every file under the name it has in this repository.
static FILES: LazyLock<Vec<(&str, File)>> = LazyLock::new(|| {
    let file = |&(path, content_type, bytes): &(&'static str, &'static str, &'static [u8])| {
        let name = last_part(path);
        (name, File::new(name, content_type, Cow::Borrowed(bytes)))
    };
    EMBEDDED.iter().map(file).collect()
});

/// The fonts, the marks, and the licences that travel with them. The stylesheet is not among them,
/// because every app has its own: [`stylesheet`].
pub fn files() -> impl Iterator<Item = &'static File> {
    FILES.iter().map(|(_, file)| file)
}

/// The one stylesheet of an app: the design system, and after it the rules of the app, which
/// therefore win where both say something about the same thing.
///
/// A `url()` names a font or a mark as it is called in this repository, such as
/// `url("lockup-horizontal.svg")`, and gets the name under which it is served.
pub fn stylesheet(own_rules: &str) -> File {
    let rules = with_served_names(&without_comments(&(STYLES.concat() + own_rules)));
    let bytes = Cow::Owned(rules.into_bytes());
    File::new("openrunic.css", "text/css; charset=utf-8", bytes)
}

/// What a file is called when it is served, by the name it has in this repository.
pub(crate) fn served(name: &str) -> Option<&'static str> {
    let (_, file) = FILES.iter().find(|(own, _)| *own == name)?;
    Some(&file.name)
}

impl File {
    fn new(name: &str, content_type: &'static str, bytes: Cow<'static, [u8]>) -> Self {
        // FNV-1a. The names only have to differ from one version to the next; nothing trusts them.
        let fingerprint = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
        let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
        Self {
            name: format!("{stem}-{fingerprint:016x}.{extension}"),
            content_type,
            bytes,
        }
    }
}

fn last_part(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// The comments are half of the text. They are for whoever changes the rules and not for a browser.
fn without_comments(rules: &str) -> String {
    let mut kept = String::with_capacity(rules.len());
    let mut quote = None;
    let mut rest = rules.chars();
    while let Some(character) = rest.next() {
        match (quote, character) {
            (None, '/') if rest.as_str().starts_with('*') => {
                let comment = rest.as_str();
                let end = comment.find("*/").map_or(comment.len(), |end| end + 2);
                rest = comment.get(end..).unwrap_or_default().chars();
                continue;
            }
            (None, '"' | '\'') => quote = Some(character),
            (Some(open), _) if open == character => quote = None,
            (Some(_), '\\') => {
                kept.push(character);
                kept.extend(rest.next());
                continue;
            }
            _ => {}
        }
        kept.push(character);
    }
    kept
}

fn with_served_names(rules: &str) -> String {
    let mut parts = rules.split("url(");
    let mut named = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (path, rest) = part.split_once(')').unwrap_or((part, ""));
        let name = last_part(path.trim_matches(['"', '\'']));
        named += &match served(name) {
            Some(name) => format!("url(\"{name}\"){rest}"),
            None => format!("url({part}"),
        };
    }
    named
}
