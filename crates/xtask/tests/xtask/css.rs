//! What a stylesheet may say, and what is wrong with it otherwise.

use crate::support::{Repository, xtask};
use openrunic_xtask::Failure;
use openrunic_xtask::css::{Finding, Language, findings, run};
use std::collections::BTreeSet;
use std::fs;
use std::sync::LazyLock;

static LANGUAGE: LazyLock<Language> = LazyLock::new(|| Language::read().unwrap());

/// On which lines something is found, and which rules it goes against.
fn found(css: &str) -> Vec<(usize, &'static str)> {
    let found = findings(&LANGUAGE, css);
    let mut found: Vec<_> = found
        .iter()
        .map(|finding| (finding.line, finding.rule))
        .collect();
    found.dedup();
    found
}

/// A declaration, and the one rule it goes against.
const WRONG_DECLARATIONS: &[(&str, &str)] = &[
    ("annotation-no-unknown", "--edge: 1px !importent"),
    ("color-named", "color: red"),
    ("color-named", "COLOR: Tan"),
    ("color-named", "--ink: black"),
    ("color-named", "border: 1px solid grey"),
    (
        "color-named",
        "background: linear-gradient(to left, white, transparent)",
    ),
    ("container-name-pattern", "container: myCard / inline-size"),
    ("container-name-pattern", "container-name: my_card"),
    ("custom-property-pattern", "--myColour: 1px"),
    ("custom-property-pattern", "--my_colour: 1px"),
    ("custom-property-pattern", "----colour: 1px"),
    ("custom-property-pattern", "color: var(--myColour)"),
    ("custom-property-pattern", "color: var(----colour)"),
    ("custom-property-pattern", "margin: calc(1px + var(--a--b))"),
    ("custom-property-pattern", "color: var(ink)"),
    ("custom-property-pattern", "color: var()"),
    ("custom-property-pattern", "padding: var(--space-2.)"),
    ("custom-property-pattern", "padding: var(--space-2 1px)"),
    ("declaration-property-value-disallowed-list", "color: #fff"),
    (
        "declaration-property-value-disallowed-list",
        "color: #2e211a",
    ),
    (
        "declaration-property-value-disallowed-list",
        "color: #2E211A80",
    ),
    ("declaration-property-value-disallowed-list", "fill: #abcd"),
    (
        "declaration-property-value-disallowed-list",
        "border: 1px solid #ccc",
    ),
    (
        "declaration-property-value-disallowed-list",
        "box-shadow: 0 0 0 1px var(--edge), 0 0 4px #000",
    ),
    (
        "declaration-property-value-disallowed-list",
        "color: var(--ink, #2e211a)",
    ),
    (
        "declaration-property-value-disallowed-list",
        "background: linear-gradient(#ffffff, var(--ink))",
    ),
    (
        "declaration-property-value-disallowed-list",
        "color: color-mix(in srgb, #fff 20%, var(--ink))",
    ),
    (
        "declaration-property-value-disallowed-list",
        "background: url(\"data:image/svg+xml,<path fill='x' stroke=#fff>\")",
    ),
    (
        "declaration-property-value-keyword-no-deprecated",
        "word-break: break-word",
    ),
    (
        "declaration-property-value-keyword-no-deprecated",
        "appearance: button",
    ),
    ("declaration-property-value-no-unknown", "color: 12px"),
    ("declaration-property-value-no-unknown", "display: gird"),
    ("declaration-property-value-no-unknown", "width: 100"),
    ("declaration-property-value-no-unknown", "width: 10xp"),
    // An attribute is a text, unless something else is asked for.
    (
        "declaration-property-value-no-unknown",
        "color: attr(data-colour)",
    ),
    (
        "declaration-property-value-no-unknown",
        "transform: turn(1deg)",
    ),
    (
        "declaration-property-value-no-unknown",
        "background-image: linear-gradient(top, transparent, currentColor)",
    ),
    (
        "font-family-name-quotes",
        "font-family: Spline Sans, sans-serif",
    ),
    (
        "font-family-name-quotes",
        "font-family: \"Arial\", sans-serif",
    ),
    (
        "font-family-name-quotes",
        "font-family: Arial, \"sans-serif\", serif",
    ),
    ("font-family-name-quotes", "font: 12px/1.5 Source3, serif"),
    (
        "font-family-no-duplicate-names",
        "font-family: Arial, Georgia, Arial, serif",
    ),
    (
        "font-family-no-duplicate-names",
        "font-family: serif, Arial, SERIF",
    ),
    (
        "font-family-no-missing-generic-family-keyword",
        "font-family: Fraunces, Georgia",
    ),
    (
        "font-family-no-missing-generic-family-keyword",
        "font: bold 12px/1.5 Fraunces",
    ),
    ("function-calc-no-unspaced-operator", "--gap: calc(1px+2px)"),
    (
        "function-calc-no-unspaced-operator",
        "--gap: calc(1px + (var(--a)-2px))",
    ),
    (
        "function-calc-no-unspaced-operator",
        "width: max(var(--a) +2px, 1px)",
    ),
    (
        "function-calc-no-unspaced-operator",
        "width: calc(var(--a) 2px)",
    ),
    // A comment is not a space.
    (
        "function-calc-no-unspaced-operator",
        "width: calc(1px/* a */+/* b */2px)",
    ),
    ("function-name-case", "transform: Rotate(1deg)"),
    ("function-name-case", "transform: translatex(1px)"),
    ("function-url-quotes", "background: url(x.png)"),
    ("function-url-quotes", "--icon: url( x.png )"),
    ("hue-degree-notation", "--ink: hsl(120 50% 50%)"),
    ("hue-degree-notation", "--ink: hsla(120, 50%, 50%, 0.5)"),
    ("hue-degree-notation", "--ink: oklch(50% 0.1 120)"),
    ("hue-degree-notation", "color: hsl(from var(--ink) 120 s l)"),
    ("length-zero-no-unit", "margin: 0px auto"),
    ("length-zero-no-unit", "border-radius: 0.0rem"),
    ("length-zero-no-unit", "font: 0em/0em serif"),
    ("lightness-notation", "--ink: oklch(0.5 0.1 120deg)"),
    ("lightness-notation", "--ink: lab(50 40 59.5)"),
    (
        "named-grid-areas-no-invalid",
        "grid-template-areas: \"a b\" \"a\"",
    ),
    (
        "named-grid-areas-no-invalid",
        "grid-template-areas: \"a b\" \"b a\"",
    ),
    (
        "named-grid-areas-no-invalid",
        "grid-template-areas: \"a . a\"",
    ),
    (
        "named-grid-areas-no-invalid",
        "grid-template-areas: \"a a\" \"a a\" \"a b\"",
    ),
    (
        "named-grid-areas-no-invalid",
        "grid-template-areas: \"a\" \"b\" \"a\"",
    ),
    ("named-grid-areas-no-invalid", "grid-template-areas: \"\""),
    (
        "named-grid-areas-no-invalid",
        "grid-template: \"a b\" 1fr \"a\" 2fr / 1fr 1fr",
    ),
    (
        "named-grid-areas-no-invalid",
        "grid-template-areas: \"a\u{a0}b\"",
    ),
    ("number-max-precision", "opacity: 0.33333"),
    ("number-max-precision", "width: 33.33333%"),
    ("property-no-unknown", "colour: inherit"),
    ("property-no-unknown", "-webkit-user-select: none"),
    ("property-no-unknown", "-ms-filter: none"),
    ("property-no-unknown", "clip: auto"),
    ("property-no-unknown", "grid-gap: 1px"),
    ("property-no-unknown", "_width: 1px"),
    ("shorthand-property-no-redundant-values", "margin: 1px 1px"),
    (
        "shorthand-property-no-redundant-values",
        "margin: 1px 2px 1px",
    ),
    (
        "shorthand-property-no-redundant-values",
        "padding: 1px 2px 3px 2px",
    ),
    (
        "shorthand-property-no-redundant-values",
        "border-radius: 1px 2px / 3px 3px",
    ),
    (
        "shorthand-property-no-redundant-values",
        "gap: calc(1px + 2px) calc(1px + 2px)",
    ),
    (
        "shorthand-property-no-redundant-values",
        "overflow: hidden hidden",
    ),
    ("value-no-vendor-prefix", "--size: -webkit-fit-content"),
    (
        "font-family-name-quotes",
        "font-family: var(--font)2x, serif",
    ),
];

/// What is right about a declaration although it looks like one of those above.
const RIGHT_DECLARATIONS: &[&str] = &[
    "padding: calc(1px - (2px + 3px)) 10px",
    // A token is where a colour is written down.
    "--ink: #2e211a",
    "--shadow: 0 1px 2px rgba(46, 33, 26, 0.05)",
    // These have the digits of a colour, and are none.
    "clip-path: url('#abc')",
    "mask: url(\"#fff\")",
    "background: url('sprite.svg#fade')",
    "background: url('sprite.svg?#cafe-latte')",
    "color: transparent",
    "color: currentColor",
    // A name can be the name of a colour.
    "animation: tan 1s",
    "animation-name: tan",
    "font-family: Tan, sans-serif",
    "grid-area: tan",
    "grid-template-columns: [tan] 1fr [red] 2fr",
    "list-style-type: tan",
    "color: canvastext",
    "container: my-card / inline-size",
    "container-name: --my-card",
    "color: var(--ink)",
    "color: var(--ink, var(--text-1a))",
    "color: var(--ink,)",
    "transition: --turn 1s",
    "will-change: --turn",
    "font-family: 'Spline Sans', Georgia, serif",
    "font-family: system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif",
    "font-family: Fraunces, var(--font-text)",
    "font-family: var(--font-text)",
    "font-family: serif, 'Noto Emoji'",
    "font-family: '', serif",
    "font-family: inherit",
    "font: caption",
    "font: inherit",
    "font: italic small-caps bold condensed 16px/2 'Spline Sans', serif",
    "font: 12px/0px serif",
    "--gap: calc(1px + 2px)",
    "--gap: calc(1px - -2px)",
    "--gap: calc((1px + 2px) * 3)",
    "--gap: calc(var(--a)*-1)",
    "--gap: 0px",
    "transform: translateX(1px) translateY(1px) scaleX(2) rotateZ(1deg) skewY(1deg)",
    "--ink: hsl(120deg 50% 50%)",
    "--ink: oklch(50% 0.1 120deg)",
    // The colour is that of a token.
    "color: hsl(from var(--ink) h s l)",
    "color: color(from var(--ink) srgb r g b / 50%)",
    "color: rgb(var(--ink-numbers) / 50%)",
    "color: rgba(var(--ink-numbers), 0.5)",
    "color: color(srgb var(--ink-numbers))",
    "color: hsl(calc(var(--hue) + 10deg) 50% 50%)",
    "color: color-mix(in srgb, var(--ink) 20%, transparent)",
    "flex: 1 1 0px",
    "line-height: 0em",
    "width: calc(100% - (0px + 1em))",
    "grid-template-columns: 0fr 1fr",
    "transition: opacity 0s",
    "grid-template-areas: \"a a\" \"a a\" \". b\"",
    "grid-template: \"a b\" 1fr \"a c\" 2fr / 1fr 1fr",
    "grid-template-areas: \"a ...\" \"... b\"",
    "opacity: 0.3333",
    "-webkit-mask: url('x.svg') center / contain no-repeat",
    "-webkit-font-smoothing: antialiased",
    "-webkit-line-clamp: 3",
    "margin: 1px 2px 3px 4px",
    "margin: var(--space-1) var(--space-1)",
    "border-radius: 1px 2px / 2px 1px",
    "transition: opacity 1s, opacity 1s",
    "overflow-wrap: break-word",
    "display: -webkit-box",
    "content: '\u{a0}'",
    "composes: card from './card.module.css'",
    // What a browser fills in cannot be checked.
    "padding: env(safe-area-inset-bottom, 0)",
    "width: calc(100% - env(safe-area-inset-bottom))",
    "width: attr(data-size type(<length>), 1px)",
    "all: unset",
    "margin: revert-layer",
];

/// Everything else that can be wrong, the line it is on, and the one rule it goes against.
const WRONG_SHEETS: &[(&str, usize, &str)] = &[
    (
        "at-rule-descriptor-no-unknown",
        2,
        "@font-face {\n  font-famliy: Fraunces;\n}",
    ),
    (
        "at-rule-descriptor-no-unknown",
        2,
        "@property --turn {\n  initial: 0deg;\n}",
    ),
    (
        "at-rule-descriptor-value-no-unknown",
        2,
        "@font-face {\n  font-display: fallbak;\n}",
    ),
    (
        "at-rule-descriptor-value-no-unknown",
        2,
        "@counter-style steps {\n  system: inherit;\n}",
    ),
    (
        "at-rule-no-unknown",
        1,
        "@medai print {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "at-rule-no-unknown",
        1,
        "@-webkit-keyframes turn {\n  to {\n    top: 0;\n  }\n}",
    ),
    (
        "at-rule-no-unknown",
        1,
        "@viewport {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "at-rule-prelude-no-invalid",
        1,
        "@media (min-widht: 40em) {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "at-rule-prelude-no-invalid",
        1,
        "@media (min-width: 40) {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "at-rule-prelude-no-invalid",
        1,
        "@media (min-width: var(--md)) {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "at-rule-prelude-no-invalid",
        1,
        "@media (hover: yes) {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "at-rule-prelude-no-invalid",
        1,
        "@media phone {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "syntax",
        1,
        "@media (hover) or (color) and (grid) {\n  a {\n    top: 0;\n  }\n}",
    ),
    ("syntax", 1, "@import url('a.css') prnt nothing;"),
    (
        "syntax",
        1,
        "@font-face Fraunces {\n  font-family: Fraunces;\n}",
    ),
    ("block-no-empty", 3, "a {\n  top: 0;\n  &:hover {\n  }\n}"),
    ("block-no-empty", 1, "@media print {\n}"),
    (
        "block-no-redundant-nested-style-rules",
        2,
        "@scope (.card) {\n  & {\n    top: 0;\n  }\n}",
    ),
    (
        "block-no-redundant-nested-style-rules",
        3,
        "a {\n  @media (min-width: 1px) {\n    & {\n      top: 0;\n    }\n  }\n}",
    ),
    ("comment-no-empty", 1, "/**/"),
    ("comment-no-empty", 1, "/*  */"),
    ("comment-whitespace-inside", 1, "/*A reason. */"),
    ("comment-whitespace-inside", 1, "/** A reason.*/"),
    ("comment-whitespace-inside", 1, "/*!A notice. */"),
    ("comment-whitespace-inside", 1, "/*\u{a0}A reason. */"),
    (
        "container-name-pattern",
        1,
        "@container myCard (min-width: 1px) {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "custom-media-pattern",
        1,
        "@custom-media --narrowScreen (max-width: 30em);",
    ),
    (
        "custom-property-pattern",
        1,
        "@property --myTurn {\n  syntax: '*';\n  inherits: false;\n}",
    ),
    (
        "custom-property-no-missing-var-function",
        3,
        "a {\n  --ink: 1px;\n  width: calc(--ink + 1px);\n}",
    ),
    (
        "declaration-block-no-duplicate-custom-properties",
        3,
        "a {\n  --ink: 1px;\n  --ink: 2px;\n}",
    ),
    (
        "declaration-block-no-duplicate-properties",
        3,
        "a {\n  top: 0;\n  TOP: 0;\n}",
    ),
    (
        "declaration-block-no-duplicate-properties",
        3,
        "a {\n  top: 1px;\n  top: 2px;\n}",
    ),
    (
        "declaration-block-no-duplicate-properties",
        4,
        "a {\n  top: 1px;\n  left: 1px;\n  top: 2vh;\n}",
    ),
    (
        "declaration-block-no-duplicate-properties",
        3,
        "a {\n  top: 1px !important;\n  top: 2px;\n}",
    ),
    (
        "declaration-block-no-shorthand-property-overrides",
        3,
        "a {\n  margin-top: 1px;\n  margin: 2px;\n}",
    ),
    (
        "declaration-block-no-shorthand-property-overrides",
        3,
        "a {\n  -webkit-mask-image: none;\n  -webkit-mask: none;\n}",
    ),
    (
        "declaration-property-value-no-unknown",
        7,
        "@property --turn {\n  syntax: '<angle>';\n  inherits: false;\n  initial-value: 0deg;\n}\na {\n  --turn: 1px;\n}",
    ),
    ("exception", 1, "/* css-allow */"),
    ("import-notation", 1, "@import 'tokens.css';"),
    (
        "keyframe-block-no-duplicate-selectors",
        3,
        "@keyframes turn {\n  0%,\n  0% {\n    top: 0;\n  }\n}",
    ),
    (
        "keyframe-block-no-duplicate-selectors",
        5,
        "@keyframes turn {\n  FROM {\n    top: 0;\n  }\n  from {\n    top: 1px;\n  }\n}",
    ),
    (
        "keyframe-declaration-no-important",
        3,
        "@keyframes turn {\n  to {\n    top: 0 !important;\n  }\n}",
    ),
    (
        "keyframe-selector-notation",
        5,
        "@keyframes turn {\n  50% {\n    top: 0;\n  }\n  to {\n    top: 1px;\n  }\n}",
    ),
    (
        "keyframes-name-pattern",
        1,
        "@keyframes myTurn {\n  to {\n    top: 0;\n  }\n}",
    ),
    ("layer-name-pattern", 1, "@layer base, my_theme;"),
    (
        "layer-name-pattern",
        1,
        "@import url('a.css') layer(myTheme);",
    ),
    (
        "length-zero-no-unit",
        1,
        "@media (min-width: 0px) {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "media-feature-range-notation",
        1,
        "@media (width >= 40em) {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "media-feature-range-notation",
        1,
        "@import url('a.css') (width >= 40em);",
    ),
    (
        "media-feature-range-notation",
        1,
        "@custom-media --narrow-screen (width < 40em);",
    ),
    (
        "nesting-selector-no-missing-scoping-root",
        1,
        "&:hover {\n  top: 0;\n}",
    ),
    (
        "no-duplicate-at-import-rules",
        2,
        "@import url('a.css');\n@import url(\"a.css\");",
    ),
    (
        "no-duplicate-at-import-rules",
        2,
        "@import url('a.css') print, screen;\n@import url('a.css') screen;",
    ),
    (
        "no-duplicate-selectors",
        5,
        "a,\nb {\n  top: 0;\n}\nb,\na {\n  left: 0;\n}",
    ),
    ("no-duplicate-selectors", 2, ".a,\n.a {\n  top: 0;\n}"),
    (
        "no-duplicate-selectors",
        6,
        ".a {\n  & .b {\n    top: 0;\n  }\n}\n.a .b {\n  left: 0;\n}",
    ),
    (
        "no-duplicate-selectors",
        5,
        "@scope (.a) {\n  .b {\n    top: 0;\n  }\n  & .b {\n    left: 0;\n  }\n}",
    ),
    (
        "no-descending-specificity",
        5,
        "@scope (.a) {\n  .b .c {\n    top: 0;\n  }\n  & .c {\n    left: 0;\n  }\n}",
    ),
    ("no-empty-source", 1, "\n\n"),
    (
        "no-invalid-position-at-import-rule",
        4,
        "a {\n  top: 0;\n}\n@import url('a.css');",
    ),
    (
        "no-invalid-position-declaration",
        2,
        "@media print {\n  top: 0;\n}",
    ),
    ("no-irregular-whitespace", 2, "a {\n  --size: 1px\u{a0};\n}"),
    (
        "number-max-precision",
        1,
        "@media (min-width: 40.00001em) {\n  a {\n    top: 0;\n  }\n}",
    ),
    (
        "selector-anb-no-unmatchable",
        1,
        "a:nth-child(0) {\n  top: 0;\n}",
    ),
    (
        "selector-anb-no-unmatchable",
        1,
        "a:nth-last-of-type(0n + 0) {\n  top: 0;\n}",
    ),
    (
        "selector-attribute-quotes",
        1,
        "[type=text] {\n  top: 0;\n}",
    ),
    ("selector-class-pattern", 1, ".myCard {\n  top: 0;\n}"),
    (
        "selector-class-pattern",
        1,
        ".card__title__text {\n  top: 0;\n}",
    ),
    (
        "selector-class-pattern",
        1,
        ".card--open--wide {\n  top: 0;\n}",
    ),
    ("selector-class-pattern", 1, ".card__ {\n  top: 0;\n}"),
    (
        "selector-class-pattern",
        1,
        "a:not(:hover, .my_card) {\n  top: 0;\n}",
    ),
    (
        "selector-class-pattern",
        1,
        ":global(.myCard) {\n  top: 0;\n}",
    ),
    ("selector-id-pattern", 1, "#myCard {\n  top: 0;\n}"),
    (
        "selector-no-vendor-prefix",
        1,
        "a::-moz-placeholder {\n  top: 0;\n}",
    ),
    (
        "selector-no-vendor-prefix",
        1,
        "a:-webkit-full-screen {\n  top: 0;\n}",
    ),
    (
        "selector-pseudo-class-no-unknown",
        1,
        "a:hovver {\n  top: 0;\n}",
    ),
    (
        "selector-pseudo-class-no-unknown",
        1,
        "a:horizontal {\n  top: 0;\n}",
    ),
    (
        "selector-pseudo-element-colon-notation",
        1,
        "a:before {\n  top: 0;\n}",
    ),
    (
        "selector-pseudo-element-no-unknown",
        1,
        "a::befor {\n  top: 0;\n}",
    ),
    ("selector-type-no-unknown", 1, "botton {\n  top: 0;\n}"),
    ("selector-type-no-unknown", 1, "DIV {\n  top: 0;\n}"),
    ("selector-type-no-unknown", 1, "or-Card {\n  top: 0;\n}"),
    (
        "selector-type-no-unknown",
        2,
        ".card {\n  &__title {\n    top: 0;\n  }\n}",
    ),
    (
        "selector-class-pattern",
        1,
        "::slotted(.myCard) {\n  top: 0;\n}",
    ),
    (
        "selector-class-pattern",
        1,
        ":host(.myCard) {\n  top: 0;\n}",
    ),
    (
        "selector-id-pattern",
        1,
        ":current(.card, #myCard) {\n  top: 0;\n}",
    ),
    (
        "custom-property-no-missing-var-function",
        3,
        "a {\n  --edge: 1px;\n  color: if(style(--b: --edge): var(--b); else: var(--c));\n}",
    ),
    ("syntax", 2, "a {\n  top 0;\n}"),
    ("syntax", 2, "a {\n  top*: 0;\n}"),
    (
        "syntax",
        2,
        "@keyframes turn {\n  middle {\n    top: 0;\n  }\n}",
    ),
    (
        "selector-pseudo-class-no-unknown",
        1,
        ".a:horizontal::-webkit-scrollbar-thumb {\n  top: 0;\n}",
    ),
    ("color-named", 2, "\u{feff}a {\n  color: red;\n}"),
    ("syntax", 1, "a { top: 0;"),
    ("syntax", 1, "a[href=] {\n  top: 0;\n}"),
    ("syntax", 2, "a {\n  --ink: var(--b;\n}\nb {\n  top: 0;\n}"),
    ("syntax", 4, "a {\n  top: 0;\n}\n}"),
    ("syntax", 2, "a {\n  top: 1.;\n}"),
    ("syntax", 1, "<!-- a -->"),
    ("syntax", 1, "// A reason.\na {\n  top: 0;\n}"),
    ("syntax", 2, "a {\n  content: 'a\n  b';\n}"),
    (
        "syntax-string-no-invalid",
        2,
        "@property --turn {\n  syntax: '<angel>';\n  inherits: false;\n}",
    ),
];

/// Stylesheets with nothing wrong in them, although they look like one of those above.
const RIGHT_SHEETS: &[&str] = &[
    "@font-face {\n  font-family: Fraunces;\n  src: url('a.woff2') format('woff2');\n  src: url('b.woff2');\n  unicode-range: U+0-FF, U+4??;\n  font-weight: 100 900;\n}",
    "@media only screen and (min-width: 40em) and (prefers-reduced-motion: no-preference), print {\n  a {\n    top: 0;\n  }\n}",
    "@media not ((hover: none) or (max-width: calc(1px + 2em))) {\n  a {\n    top: 0;\n  }\n}",
    "@container my-card (min-width: 40em) {\n  a {\n    top: 0;\n  }\n}",
    "@container (width >= 40em) and style(--wide: true) {\n  a {\n    top: 0;\n  }\n}",
    "@supports (display: grid) and (not (color: var(--a))) and selector(:focus-visible) {\n  a {\n    top: 0;\n  }\n}",
    "@charset \"utf-8\";\n@layer base, theme.dark;\n@import url('a.css') layer(base) supports(display: grid) print;\n@import url('a.css') screen;\n@import url('b.css');",
    "@layer base {\n  a {\n    top: 0;\n  }\n}\n@layer {\n  a {\n    top: 0;\n  }\n}",
    "@property --turn {\n  syntax: '<angle> | <length>+ | none';\n  inherits: false;\n  initial-value: 0deg;\n}\na {\n  --turn: 1px 2px;\n}\nb {\n  --turn: var(--a);\n}",
    "@property --any {\n  syntax: '*';\n  inherits: true;\n}\na {\n  --any: 1px;\n}",
    "@page wide:first {\n  size: a4 landscape;\n  margin: 1cm;\n\n  @top-left {\n    content: 'a';\n  }\n}",
    "@scope (.card) to (.card__body) {\n  img {\n    top: 0;\n  }\n  & .card__title {\n    top: 0;\n  }\n}",
    "@starting-style {\n  a {\n    top: 0;\n  }\n}",
    "@keyframes turn {\n  from {\n    top: 0;\n  }\n  to {\n    top: 1px;\n  }\n}",
    "@keyframes turn {\n  FROM {\n    top: 0;\n  }\n  To {\n    top: 1px;\n  }\n}",
    "@keyframes turn-back {\n  0%,\n  50.5% {\n    top: 0;\n  }\n  100% {\n    top: 1px;\n  }\n}",
    "a {\n  /* Nothing yet. */\n}",
    "/**\n * A reason.\n */\n/*! A notice */\n/*# a map */\n/* ----- */",
    "a {\n  top: 1vh;\n  top: 1dvh;\n  width: 1px;\n}",
    "a {\n  width: 1px;\n  width: min(1px, 2px);\n}",
    "a {\n  margin: 1px;\n  margin-top: 2px;\n  -webkit-mask-image: none;\n  mask: none;\n}",
    "a {\n  --ink: 1px;\n  width: var(--ink);\n  anchor-name: --ink;\n}",
    "a {\n  top: 0;\n  @media print {\n    left: 0;\n  }\n}",
    ".card {\n  &:hover,\n  & > .card__title,\n  .other & {\n    top: 0;\n  }\n}",
    "a {\n  top: 0;\n}\n@media print {\n  a {\n    top: 1px;\n  }\n}\n@media screen {\n  a {\n    top: 1px;\n  }\n}",
    ".a + .b {\n  top: 0;\n}\n.a ~ .b {\n  top: 0;\n}\n.a > .b {\n  top: 0;\n}\n.a || .b {\n  top: 0;\n}\n.a .b {\n  top: 0;\n}",
    // These four take the name of a custom property, and not what it says.
    "a {\n  --edge: 1px;\n  top: anchor(--edge bottom);\n  width: anchor-size(--edge width);\n  position: running(--edge);\n  color: if(style(--edge: 1px): var(--b); else: var(--c));\n}",
    // The at-rule at the very beginning is one as well.
    "@media print {\n  a {\n    top: 0;\n  }\n}\na {\n  top: 1px;\n}",
    "@media print {\n  #a b {\n    top: 0;\n  }\n}\nb {\n  top: 1px;\n}",
    ".card-list-2,\n.card__title-text,\n.card--open,\n.card__title--open-2,\n.card__2 {\n  top: 0;\n}",
    "#card-list {\n  top: 0;\n}",
    "[type='text' i],\n[data-open],\n[lang|='en'] {\n  top: 0;\n}",
    "a:nth-child(2n + 1 of .card),\na:nth-child(even),\na:nth-last-child(-n + 3),\na:nth-child(1) {\n  top: 0;\n}",
    "a:is(:hover, .card):not(:lang(en)):has(> img)::before,\n::selection,\n:root {\n  top: 0;\n}",
    "a::-webkit-scrollbar-thumb:horizontal,\ninput::-webkit-search-cancel-button {\n  top: 0;\n}",
    "a::-webkit-scrollbar {\n  &:vertical {\n    top: 0;\n  }\n}",
    ":global(.card) :local(.title) {\n  top: 0;\n}",
    "or-card,\nsvg linearGradient,\nmath mi,\n*,\nh1 {\n  top: 0;\n}",
];

/// The declaration stands on the second line, in a rule of its own.
fn in_a_rule(declaration: &str) -> String {
    format!(".card {{\n  {declaration};\n}}\n")
}

/// Whether a value cannot be read, or is not one that the property takes.
fn is_refused(property: &str, value: &str) -> bool {
    let found = found(&in_a_rule(&format!("{property}: {value}")));
    let refuses = ["declaration-property-value-no-unknown", "syntax"];
    found.iter().any(|(_, rule)| refuses.contains(rule))
}

#[test]
fn whatever_a_browser_would_drop_or_somebody_misread_is_found() {
    let declarations = WRONG_DECLARATIONS
        .iter()
        .map(|(rule, declaration)| (*rule, 2, in_a_rule(declaration)));
    let sheets = WRONG_SHEETS
        .iter()
        .map(|(rule, line, css)| (*rule, *line, (*css).to_owned()));
    let different: Vec<_> = declarations
        .chain(sheets)
        .map(|(rule, line, css)| (found(&css), (line, rule), css))
        .filter(|(found, expected, _)| found != &[*expected])
        .map(|(found, expected, css)| format!("{expected:?}, not {found:?}, in\n{css}"))
        .collect();
    assert!(different.is_empty(), "{}", different.join("\n"));
}

#[test]
fn what_only_looks_wrong_is_left_alone() {
    for declaration in RIGHT_DECLARATIONS {
        assert_eq!(found(&in_a_rule(declaration)), [], "{declaration}");
    }
    for css in RIGHT_SHEETS {
        assert_eq!(found(css), [], "{css}");
    }
}

/// What can be set to what is in a long list, and the notation of that list is read by a program.
/// These are one of each kind of thing in it.
/// A number in a function is as much a literal as a hex digit is.
#[test]
fn a_colour_that_is_made_of_numbers_is_a_raw_one() {
    let functions = [
        ("color", "srgb 1 0 0"),
        ("device-cmyk", "0 1 1 0"),
        ("hsl", "120deg 50% 50%"),
        ("hsla", "120deg, 50%, 50%, 0.5"),
        ("hwb", "120deg 0% 0%"),
        ("ictcp", "0.5 0 0"),
        ("jzazbz", "0.5 0 0"),
        ("jzczhz", "0.5 0 0deg"),
        ("lab", "50% 40 59.5"),
        ("lch", "50% 30 120deg"),
        ("oklab", "50% 0.1 0.1"),
        ("oklch", "50% 0.1 120deg"),
        ("rgb", "46 33 26"),
        ("rgba", "46, 33, 26, 0.5"),
    ];
    let raw = |function: &str| Finding {
        line: 2,
        rule: "declaration-property-value-disallowed-list",
        message: format!(
            "use a design token, not a raw `{function}()` colour. The token files are in \
             crates/ui/styles/tokens"
        ),
    };
    let (mut said, mut expected) = (Vec::new(), Vec::new());
    for (function, numbers) in functions {
        let colour = format!("{function}({numbers})");
        for declaration in [
            format!("color: {colour}"),
            format!("box-shadow: 0 0 0 1px {colour}"),
            format!("color: var(--ink, {colour})"),
            format!("color: color-mix(in srgb, {colour} 20%, var(--ink))"),
        ] {
            said.push(findings(&LANGUAGE, &in_a_rule(&declaration)));
            expected.push(vec![raw(function)]);
        }
        // This is where a colour is written down.
        said.push(findings(&LANGUAGE, &in_a_rule(&format!("--ink: {colour}"))));
        expected.push(vec![]);
    }
    assert_eq!(said, expected);
    // A token that says how much one sees through a colour does not say which one it is.
    for (function, numbers) in [
        ("rgb", "0 0 0 / var(--shade)"),
        ("rgba", "0, 0, 0, var(--shade)"),
        ("rgb", "none none none / var(--shade)"),
        ("color", "srgb 1 0 0 / var(--shade)"),
        ("rgb", "from currentColor r g b / var(--shade)"),
        ("rgb", ""),
    ] {
        let css = in_a_rule(&format!("--a: 1; color: {function}({numbers})"));
        let said = findings(&LANGUAGE, &css);
        assert!(
            said.contains(&raw(function)),
            "{function}({numbers}): {said:?}"
        );
    }

    // A function that the language gains has to be on the list as well, unless it takes whole colours.
    let list = include_str!("../../src/css/language.txt");
    let names = |line: &'static str| {
        let parts = line
            .split(" | ")
            .map(|part| part.trim_matches(['<', '>', '(', ')']));
        parts.collect::<BTreeSet<_>>()
    };
    let known = list
        .lines()
        .find_map(|line| line.strip_prefix("<color-function> = "));
    let mut looked_at: BTreeSet<_> = functions.iter().map(|(name, _)| *name).collect();
    looked_at.remove("device-cmyk");
    looked_at.extend(["alpha", "hdr-color"]);
    assert_eq!(names(known.unwrap()), looked_at);
}

#[test]
fn a_value_has_to_be_what_its_property_takes() {
    let cases: &[(&str, &[&str], &[&str])] = &[
        // Each of several, in any order, one of them at least.
        (
            "flex-flow",
            &["row", "wrap", "row wrap", "wrap row"],
            &["row column", "row wrap row"],
        ),
        // Both, in any order.
        (
            "text-shadow",
            &[
                "1px 1px",
                "currentColor 1px 1px",
                "1px 1px 1px currentColor",
            ],
            &["1px", "currentColor"],
        ),
        // Once to four times.
        (
            "margin",
            &["1px", "1px 2px 3px 4px", "0 auto", "-1px"],
            &["1px 2px 3px 4px 5px", "1px, 2px"],
        ),
        // With commas in between.
        (
            "transition-delay",
            &["1s", "1s, 2s"],
            &["1s 2s", "1s,", ", 1s", "1s,, 2s"],
        ),
        // A comma goes with the part after it.
        (
            "transform",
            &["translate(1px)", "translate(1px, 2px)"],
            &["translate(1px 2px)", "translate(1px,)", "translate(, 1px)"],
        ),
        (
            "background-image",
            &[
                "linear-gradient(currentColor, transparent)",
                "linear-gradient(to left, currentColor, transparent)",
            ],
            &[
                "linear-gradient(, currentColor)",
                "linear-gradient(to left currentColor, transparent)",
            ],
        ),
        // Whatever another property takes.
        (
            "outline",
            &["1px solid", "auto currentColor"],
            &["1px 2px", "solid 1px solid"],
        ),
        // Not nothing.
        (
            "background-position-x",
            &["left", "left 1px", "1px"],
            &["1px left"],
        ),
        // How large a number can be.
        ("padding", &["0", "1px"], &["-1px"]),
        ("font-weight", &["1", "1000", "bold"], &["0", "1001"]),
        ("border-start-start-radius", &["5%"], &["-5%"]),
        // What a number counts.
        ("width", &["1px", "1%", "0", "1cqw"], &["1", "1deg", "1s"]),
        ("z-index", &["1", "-1", "+1"], &["1.5", "1e3", "1px"]),
        ("rotate", &["1deg", "1turn", "none"], &["1px", "1%"]),
        (
            "transition-duration",
            &["1s", "200ms"],
            &["1px", "-1s", "0"],
        ),
        ("line-height", &["1.5", "150%", "2em"], &["1s"]),
        (
            "grid-template-columns",
            &["1fr", "minmax(0, 1fr) 2fr", "repeat(2, [a] 1fr [b])"],
            &["-1fr", "minmax(1fr, 0)"],
        ),
        // Names that somebody made up, and those that mean something everywhere.
        (
            "animation-name",
            &["turn", "turn, none", "--turn", "'turn'"],
            &["inherit, turn", "1px"],
        ),
        (
            "view-transition-name",
            &["card"],
            &["default", "inherit card"],
        ),
        (
            "grid-row",
            &["span 2", "card 2", "1 / -1"],
            &["span -2", "span auto", "0"],
        ),
        ("anchor-name", &["--card"], &["card"]),
        // The rest of what is no name and no number.
        (
            "content",
            &["'a'", "attr(data-a)", "counter(a) '.' / 'b'"],
            &["a", "url(a) b"],
        ),
        ("quotes", &["'a' 'b'"], &["'a'"]),
        ("aspect-ratio", &["16 / 9", "auto 1 / 1"], &["16 9", "16 /"]),
    ];
    for (property, right, wrong) in cases {
        assert_eq!(
            right.iter().find(|value| is_refused(property, value)),
            None,
            "{property}"
        );
        assert_eq!(
            wrong.iter().find(|value| !is_refused(property, value)),
            None,
            "{property}"
        );
    }
}

#[test]
fn a_sum_has_to_work_out() {
    let cases: &[(&str, &[&str], &[&str])] = &[
        (
            "width",
            &[
                "calc(1px + 2em)",
                "calc(100% - 1px)",
                "calc(2 * (1px + 1%))",
                "calc((100% - 1px) / 3)",
                "calc(1px * var(--a))",
                "calc(infinity * 1px)",
                "min(1px, 2%, 3em)",
                "max(1px + 2px, 3px)",
                "clamp(1px, 2vw + 1px, 3px)",
                "clamp(none, 2vw, 3px)",
                "round(up, 5px, 2px)",
                "abs(-1px)",
                "calc(1px * sin(1deg))",
                "calc(1px * (3px / 2px))",
                "calc-size(auto, size + 1px)",
            ],
            &[
                "calc()",
                "calc(1px + 2)",
                "calc(1 + 2)",
                "calc(1px + 1s)",
                "calc(1px +)",
                "calc(1px 2px)",
                "calc((1px + 2px) 3)",
                "calc(* 2px)",
                "calc(1% + 1s)",
                "min(1px, 2)",
                "min(1px, 2s)",
                "sin(1deg)",
                "calc(1px + 1foo)",
            ],
        ),
        (
            "z-index",
            &["calc(1 + 2)", "round(5, 2)", "sign(-1px)", "calc(2 * 3)"],
            &["calc(1px)", "calc(1%)"],
        ),
        (
            "rotate",
            &["calc(1turn / 4)", "atan2(1px, 2px)", "acos(0.5)"],
            &["calc(1px)", "cos(1deg)"],
        ),
        (
            "opacity",
            &[
                "calc(1 / 3)",
                "calc(1 / pi)",
                "calc(10% + 5%)",
                "pow(2, -1)",
            ],
            &["calc(1 + 5%)", "calc(1px)"],
        ),
        (
            "transition-duration",
            &["calc(1s + 200ms)", "calc(1s * 0.5)"],
            &["calc(1s + 1px)"],
        ),
    ];
    for (property, right, wrong) in cases {
        assert_eq!(
            right.iter().find(|value| is_refused(property, value)),
            None,
            "{property}"
        );
        assert_eq!(
            wrong.iter().find(|value| !is_refused(property, value)),
            None,
            "{property}"
        );
    }
}

/// The second rule was written to win over the first one, and does not.
#[test]
fn a_rule_that_weighs_less_comes_first() {
    let loses = |first: &str, second: &str| {
        let css = format!("{first} {{\n  top: 0;\n}}\n{second} {{\n  left: 0;\n}}\n");
        match found(&css).as_slice() {
            [] => false,
            [(4, "no-descending-specificity")] => true,
            other => panic!("{first}, {second}: {other:?}"),
        }
    };
    for (heavy, light) in [
        (".a .b", ".b"),
        ("#a .b", ".a .b"),
        (".a.b .c", ".a .c"),
        ("ul li", "li"),
        ("li > .a", ".a"),
        (".a:hover", ".a"),
        (".a .b:hover", ".b:focus"),
        (".a[data-x] .b", ".a .b"),
        ("#a .c::before", ".b .c::before"),
        // The argument that weighs most counts, and nothing in `:where()` does.
        (":is(.a, #a) .b", ".a .b"),
        (":not(#a) .b", ".a .b"),
        (".a .b", ":where(#a) .b"),
        ("li:nth-child(2 of #a) .b", "li:nth-child(2) .b"),
        // Two classes in another order are the same two classes.
        (".x .b.a", ".a.b"),
    ] {
        assert!(loses(heavy, light), "{heavy} before {light}");
        assert!(!loses(light, heavy), "{light} before {heavy}");
    }
    // These are about different elements, or stand in a list.
    for (first, second) in [
        ("#a .b", ".c"),
        ("#a .b, .c", ".b"),
        ("#a .b", ".b, .c"),
        ("#a .b::before", ".b"),
    ] {
        assert!(!loses(first, second), "{first} before {second}");
    }
}

/// A rule in a rule is about what the two of them say together.
#[test]
fn a_rule_weighs_as_much_as_it_does_with_the_rules_around_it() {
    let nested = "#a {\n  & .b {\n    top: 0;\n  }\n}\n.c .b {\n  left: 0;\n}\n";
    assert_eq!(found(nested), [(6, "no-descending-specificity")]);
    let without_a_sign = "#a {\n  .b {\n    top: 0;\n  }\n}\n.c .b {\n  left: 0;\n}\n";
    assert_eq!(found(without_a_sign), [(6, "no-descending-specificity")]);
    // One of several selectors around it is enough.
    let in_a_list = ".x,\n#a {\n  > .b {\n    top: 0;\n  }\n}\n.c .b {\n  left: 0;\n}\n";
    assert_eq!(found(in_a_list), [(7, "no-descending-specificity")]);
    // In another at-rule it is another matter.
    let elsewhere = "#a .b {\n  top: 0;\n}\n@media print {\n  .b {\n    left: 0;\n  }\n}\n";
    assert_eq!(found(elsewhere), []);
    // A rule without a declaration of its own cannot lose.
    let empty = "#a .b {\n  top: 0;\n}\n.b {\n  &:hover .c {\n    left: 0;\n  }\n}\n";
    assert_eq!(found(empty), []);
}

#[test]
fn an_exception_is_for_one_line_and_gives_its_reason() {
    let css = |comment: &str| format!("a {{\n  {comment}\n  color: red;\n  fill: red;\n}}\n");
    let with_reason =
        css("/* css-allow-next-line color-named -- The printer only knows this one. */");
    assert_eq!(found(&with_reason), [(4, "color-named")]);
    let over_two_lines =
        css("/* css-allow-next-line color-named -- The printer\n     only knows this one. */");
    assert_eq!(found(&over_two_lines), [(5, "color-named")]);
    let for_two_rules = "a {\n  /* css-allow-next-line color-named, number-max-precision -- A reason. */\n  \
                         border: 0.33333px solid red;\n}\n";
    assert_eq!(found(for_two_rules), []);

    for comment in [
        "/* css-allow-next-line color-named */",
        "/* css-allow-next-line color-named -- */",
        "/* css-allow-next-line color-named -- . */",
        "/* css-allow-next-line color-named -- 1 -- 2 */",
        "/* css-allow-next-line -- A reason. */",
        "/* css-allow color-named -- A reason. */",
        "/* css-allow */",
        "/* css-allow-line color-named -- A reason. */",
        // What another check of stylesheets would take for one.
        "/* stylelint-disable-next-line color-named -- A reason. */",
        "/* stylelint-disable */",
    ] {
        let expected = [(2, "exception"), (3, "color-named"), (4, "color-named")];
        assert_eq!(found(&css(comment)), expected, "{comment}");
    }
    // Whoever writes what the finding shows has written one that counts.
    let refused = findings(&LANGUAGE, &css("/* css-allow */"));
    let (_, shown) = refused[0].message.split_once('`').unwrap();
    let shown = shown.trim_end_matches('`');
    let comment = shown
        .replace("<rule>", "color-named")
        .replace("<reason>", "A reason.");
    let as_shown = css(&format!("/* {comment} */"));
    assert_eq!(found(&as_shown), [(4, "color-named")]);

    let only_an_exception = "a {\n  /* css-allow-next-line color-named -- A reason. */\n}\n";
    assert_eq!(
        found(only_an_exception),
        [(1, "block-no-empty"), (2, "exception")]
    );
}

/// It would stay there and lift the rule for whatever is written below it next, or it lifts nothing and
/// whoever wrote it believes that it does.
#[test]
fn an_exception_that_nothing_needs_is_a_finding() {
    let css = |exception: &str| format!("a {{\n  /* {exception} */\n  color: red;\n}}\n");
    let idle = |rule: &str, line: usize| Finding {
        line,
        rule: "exception",
        message: format!(
            "nothing on the next line goes against `{rule}`: correct the name, or take this out"
        ),
    };
    let red = Finding {
        line: 3,
        rule: "color-named",
        message: "use a design token, not the named colour `red`".to_owned(),
    };
    let said = |css: &str| findings(&LANGUAGE, css);
    let needed = "css-allow-next-line color-named -- A reason.";
    assert_eq!(said(&css(needed)), []);

    // The rule holds on that line, there is no such rule, and there is none at all.
    for rule in ["number-max-precision", "color-name", "Color-named", ""] {
        let exception = format!("css-allow-next-line {rule} -- A reason.");
        let expected = [idle(rule, 2), red.clone()];
        assert_eq!(said(&css(&exception)), expected, "{rule}");
    }
    // One of two rules is needed, and the other is not.
    let half = "css-allow-next-line color-named, color-name -- A reason.";
    assert_eq!(said(&css(half)), [idle("color-name", 2)]);
    // The line that needs it comes one later.
    let too_early = format!("a {{\n  /* {needed} */\n\n  color: red;\n}}\n");
    let late = Finding {
        line: 4,
        ..red.clone()
    };
    assert_eq!(said(&too_early), [idle("color-named", 2), late]);
    // Nothing lifts what is wrong with an exception, or the first of two would speak for the second.
    let lifted = "css-allow-next-line exception -- A reason.";
    for second in ["css-allow-next-line color-name -- A reason.", "css-allow"] {
        let both = format!("a {{\n  /* {lifted} */\n  /* {second} */\n  top: 0;\n}}\n");
        let lines: Vec<_> = said(&both).iter().map(|it| (it.line, it.rule)).collect();
        assert_eq!(lines, [(2, "exception"), (3, "exception")], "{second}");
    }
}

/// A name that is written wrong would refuse a value that is right, and nobody would know why.
#[test]
fn every_name_in_the_list_stands_for_something() {
    let list = include_str!("../../src/css/language.txt");
    let lines = list
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    let known: BTreeSet<_> = lines
        .clone()
        .map(|line| line.split(" =").next().unwrap())
        .collect();
    // What `language.rs` reads by itself.
    const KINDS: &[&str] = &[
        "<angle>",
        "<any-value>",
        "<at-keyword-token>",
        "<attr-unit>",
        "<custom-ident>",
        "<custom-property-name>",
        "<dashed-ident>",
        "<decibel>",
        "<declaration-value>",
        "<dimension>",
        "<flex>",
        "<frequency>",
        "<function-token>",
        "<hex-color>",
        "<id-selector>",
        "<ident>",
        "<ident-token>",
        "<integer>",
        "<length>",
        "<line-name>",
        "<number>",
        "<percentage>",
        "<resolution>",
        "<semitones>",
        "<string>",
        "<string-token>",
        "<style-feature-name>",
        "<time>",
        "<urange>",
        "<url-token>",
        "<zero>",
    ];
    let mut used = BTreeSet::new();
    for line in lines {
        let (_, definition) = line.split_once(" =").unwrap();
        let definition = definition.replace("'<'", "");
        for part in definition.split('<').skip(1) {
            let name = part.split(['>', ' ']).next().unwrap();
            used.insert(if name.starts_with('\'') {
                name.to_owned()
            } else {
                format!("<{name}>")
            });
        }
    }
    let unknown: Vec<_> = used
        .iter()
        .filter(|name| !known.contains(name.as_str()) && !KINDS.contains(&name.as_str()))
        .collect();
    assert_eq!(unknown, Vec::<&String>::new());
    assert_eq!(KINDS.iter().find(|kind| known.contains(*kind)), None);
}

#[test]
fn every_stylesheet_that_could_be_committed_is_checked() {
    let repository = Repository::new()
        .with("a.css", "a {\n  color: red;\n  top: 0px;\n}\n")
        .with("b/c.css", "b {\n  top: 0;\n}\n")
        .with("d.md", "color: red;\n")
        .committed();
    let folder = repository.path();
    fs::write(folder.join("b/new.css"), "b {\n}\n").unwrap();

    let Err(Failure::Found(message)) = run(folder, &[]) else {
        panic!("nothing was found");
    };
    assert_eq!(
        message,
        "css: these stylesheets need a correction:\n  \
         a.css:2: use a design token, not the named colour `red` [color-named]\n  \
         a.css:3: `0px` needs no unit [length-zero-no-unit]\n  \
         b/new.css:1: there is nothing in this block [block-no-empty]"
    );
    // The hook names whatever is being committed.
    let named = |paths: &[&str]| {
        let paths: Vec<_> = paths.iter().map(|path| (*path).to_owned()).collect();
        run(folder, &paths)
    };
    assert_eq!(named(&["b/c.css", "d.md"]), Ok(()));
    assert_eq!(named(&["d.md"]), Ok(()));
    assert!(matches!(named(&["b/new.css"]), Err(Failure::Found(_))));
}

#[test]
fn the_program_names_the_file_and_the_rule_and_ends_with_a_failure() {
    let css = ".a {\n  color: rgb(0 0 0);\n}\n\n\
               /* css-allow-next-line color-name -- A reason. */\n.b {\n  top: 0;\n}\n";
    let made = Repository::new().with("a.css", css);
    let ran = xtask(made.path(), &["css"], &[]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""));
    assert_eq!(
        ran.err,
        "css: these stylesheets need a correction:\n  \
         a.css:2: use a design token, not a raw `rgb()` colour. The token files are in \
         crates/ui/styles/tokens [declaration-property-value-disallowed-list]\n  \
         a.css:5: nothing on the next line goes against `color-name`: correct the name, or take \
         this out [exception]\n"
    );
}

/// At the end of the file, where it is missing, nobody could tell which one it was.
#[test]
fn a_bracket_that_nothing_closes_is_named_where_it_opens() {
    let css = "a {\n  top: 0;\n}\n\nb {\n  left: 0;\n\nc {\n  top: 0;\n}\n";
    let said: Vec<_> = findings(&LANGUAGE, css)
        .into_iter()
        .map(|finding| (finding.line, finding.message))
        .collect();
    let why = "this cannot be read: nothing closes the bracket after `{`";
    assert_eq!(said.first(), Some(&(5, why.to_owned())), "{said:?}");
}

/// It would take the others with it, and nobody would learn which file it was.
#[test]
fn a_library_that_breaks_off_does_not_end_the_program() {
    let repository = Repository::new()
        .with("a.css", "@import url'a.css');\n")
        .with("b.css", ".-1a({\n  top: 0;\n}\n")
        .with("c.css", "a {\n  color: red;\n}\n")
        .committed();
    let Err(Failure::Found(message)) = run(repository.path(), &[]) else {
        panic!("nothing was found");
    };
    for name in ["a.css:1", "b.css:1", "c.css:2"] {
        assert!(message.contains(&format!("\n  {name}: ")), "{message}");
    }
}

#[test]
fn a_check_that_looked_at_nothing_does_not_pass() {
    let repository = Repository::new().with("a.md", "a\n").committed();
    let why = "there is no stylesheet in this repository".to_owned();
    assert_eq!(run(repository.path(), &[]), Err(Failure::CouldNotRun(why)));

    fs::write(repository.path().join("a.css"), [0xff, 0xfe, 0x61]).unwrap();
    let Err(Failure::CouldNotRun(message)) = run(repository.path(), &[]) else {
        panic!("this is not text");
    };
    assert!(message.starts_with("a.css: "), "{message}");
}
