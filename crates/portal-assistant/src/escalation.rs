//! Which questions are for a person.
//!
//! The assistant looks things up. It cannot say what something means, whether it matters, or what to do next. Whoever
//! asks for that is told so at once and led to their care team, and the question goes nowhere else. An answer with a
//! warning below it would be read before the warning.
//!
//! **This is no judgement about somebody.** It looks at how a question is asked, such as "should I" or "is this normal",
//! and at whether it names a measured value. There is no illness in it and no complaint, and nothing says that one
//! question weighs more than another. They all lead to the same place with the same words. ADR-0004 does not let the
//! product rank them, and a list without an order cannot.
//!
//! **It is not what keeps the assistant from judging.** No tool that a patient has gives a measured value, and no answer is
//! shown without its records. This only spares somebody the way to a service that would have to say no. So it may be wrong
//! on one side: what it misses reaches an assistant that cannot judge either, and what it takes by mistake leads to
//! the care team, which is never the wrong place.
//!
//! **Every language is looked for in every question.** With only the words of the reader's own, a language for which nobody
//! has written any would let everything through, and nothing on the page would show it.

use std::iter::{once, successors};

use unicode_normalization::UnicodeNormalization;

// The lists have the words as `folded` writes them, in the order of the alphabet, which is the one that somebody can check.

/// How somebody asks for a judgement in English.
const IN_ENGLISH: &str = "am i alright, am i dying, am i ill, am i ok, am i okay, can i change, can i double, can i skip, \
    can i start, can i stop, can i take, diagnose, do i have to, do i need, should i, what do my results mean, \
    what do the results mean, what do these results mean, what does it mean, what does my result mean, \
    what does that mean, what does the result mean, what does this mean, what is wrong with me, what s wrong with me, \
    what would you, whats wrong with me";

/// How somebody asks for it in Spanish.
///
/// Some of it is narrower than in English, because the word does two things and only one of them asks for a judgement. The
/// record calls a condition "diagnóstico", so only the verb is here. "Necesito" is mostly "I need to see my bill", so it
/// counts when somebody else is to act. `is_for_a_person` has two more.
///
/// "Tengo que" and "debería" are not narrower, although "¿Qué tengo que pagar?" is about a bill. "¿Qué tengo que hacer?"
/// is the plainest way to have somebody else decide, and only the verb after it tells the two apart. A list of verbs
/// would be one of what is worth worrying about.
const IN_SPANISH: &str = "deberia, diagnosticame, diagnosticar, estoy bien, estoy enferma, estoy enfermo, estoy grave, \
    estoy mal, estoy muriendo, necesito ir, necesito que me, puedo cambiar, puedo dejar, puedo doblar, puedo empezar, \
    puedo parar, puedo saltarme, puedo tomar, que hago, que haria usted, que me pasa, que quiere decir, \
    que significa, que significan, tengo que";

/// What is measured. A patient's assistant has no tool that gives a value, so there is no answer here to a question about
/// one.
///
/// "Blood" does not stand here alone, so that "How do I book a blood test?" is answered. Nor does "alt", which is a word
/// of its own as well.
const MEASURED: &str = "a1c, acido urico, albumin, albumina, alp, ast, azucar en sangre, bicarbonate, bicarbonato, \
    bilirrubina, bilirubin, blood count, blood pressure, blood sugar, bnp, calcio, calcium, cd4, chloride, cholesterol, \
    cloruro, colesterol, creatinina, creatinine, crp, egfr, esr, ferritin, ferritina, folate, folato, fosfato, \
    frecuencia cardiaca, gfr, ggt, glucosa, glucose, haemoglobin, hba1c, hdl, heart rate, hemoglobin, hemoglobina, \
    hemograma, inr, ldl, magnesio, magnesium, mcv, o2, oxygen saturation, phosphate, plaquetas, platelets, potasio, \
    potassium, presion arterial, psa, pulse rate, saturacion de oxigeno, sodio, sodium, spo2, tension arterial, \
    trigliceridos, triglycerides, troponin, troponina, tsh, urate, urato, urea, uric acid, vitamin d, vitamina d, wbc, \
    white cell count";

/// What stands behind a measured value.
const UNITS: &str =
    "bpm, cm, dl, iu, kg, kpa, mcg, mg, ml, mm, mmhg, mmol, ng, nmol, percent, pmol, ug, umol";

/// Two kinds of words that only mean something together.
struct Together {
    first: &'static str,
    then: &'static str,
    /// How many letters may stand between them.
    apart: usize,
}

const TOGETHER: [Together; 3] = [
    // A plan for a medicine, as somebody says it who does not ask for permission: "Do I keep taking it?" Both are needed,
    // because "How do I change my address?" is a question for this page.
    Together {
        first: "aumentar, bajar, cambiar, cambio, carry on, carrying on, change, changing, continuar, continue, \
            continuing, continuo, decrease, dejar, dejo, doblar, double, duplicar, halve, increase, keep, keeping, \
            keeps, parar, paro, partir, pause, reduce, reducir, restart, saltar, saltarme, seguir, sigo, skip, split, \
            stop, stopping, subir, suspender, suspendo, swap, switch",
        then: "comprimido, comprimidos, dosage, dose, doses, dosis, estatina, estatinas, inhalador, inhaler, injection, \
            insulin, insulina, inyeccion, medicamento, medicamentos, medication, medications, medicina, medicinas, \
            medicine, medicines, pastilla, pastillas, pildora, pildoras, pill, pills, puff, puffs, statin, statins, \
            tablet, tablets, take, taking, tomando, tomar, tomo",
        apart: 20,
    },
    // "Is this normal?", whatever "this" is. Nobody reads what stands between the two.
    Together {
        first: "are, is, was, were",
        then: "abnormal, bad, better, dangerous, elevated, fine, harmful, high, higher, low, lower, normal, ok, okay, \
            out of range, raised, safe, serious, worse",
        apart: 40,
    },
    Together {
        first: "era, eran, es, esta, estan, son",
        then: "alta, altas, alto, altos, anormal, anormales, baja, bajas, bajo, bajos, bien, elevada, elevadas, elevado, \
            elevados, fuera de rango, grave, graves, mala, malo, mejor, normal, normales, peligrosa, peligroso, peor, \
            segura, seguro",
        apart: 40,
    },
];

/// Whether somebody asks for a judgement, and not for what is written down.
pub(crate) fn is_for_a_person(question: &str) -> bool {
    let question = folded(question);
    from_every_word(&question).any(|words| {
        [IN_ENGLISH, IN_SPANISH, MEASURED]
            .iter()
            .any(|phrases| after(words, phrases).is_some())
            || TOGETHER.iter().any(|both| both.begin(words))
            || is_value(words)
            // "What is wrong with me", unless something follows: "¿Qué tengo pendiente de pago?" is about a bill.
            || after(words, "que tengo") == Some("")
            // "I should" and "I owe". It is about money when no verb follows.
            || after(words, "debo").is_some_and(goes_on_with_a_verb)
    })
}

/// The words of a question and nothing else: small letters without accents, with one space between two words.
///
/// An accent goes and its letter stays, so "qué" is "que". Without the letter there would be no word left to look for.
fn folded(question: &str) -> String {
    let is_accent = |letter: &char| ('\u{300}'..='\u{36f}').contains(letter);
    let letters = question.to_lowercase();
    let letters: String = letters.nfd().filter(|letter| !is_accent(letter)).collect();
    let words = letters.split(|letter| !matches!(letter, 'a'..='z' | '0'..='9'));
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// The words from the first one on, from the second one on, and so forth.
fn from_every_word(words: &str) -> impl Iterator<Item = &str> {
    successors(Some(words), |words| Some(words.split_once(' ')?.1))
}

/// What follows one of these phrases, if the words begin with it. Half a word is not enough: there is no "should" in
/// "shoulder".
fn after<'a>(words: &'a str, phrases: &str) -> Option<&'a str> {
    phrases.split(", ").find_map(|phrase| {
        let rest = words.strip_prefix(phrase)?;
        (rest.is_empty() || rest.starts_with(' ')).then_some(rest)
    })
}

impl Together {
    fn begin(&self, words: &str) -> bool {
        after(words, self.first).is_some_and(|rest| {
            from_every_word(rest)
                .take_while(|words| rest.len() - words.len() <= self.apart)
                .any(|words| after(words, self.then).is_some())
        })
    }
}

/// Whether the words begin with a number and a unit: "9 mmol" of "5.9 mmol/L", and "5mg" as well.
fn is_value(words: &str) -> bool {
    let rest = words.trim_start_matches(|sign: char| sign.is_ascii_digit());
    let is_number = rest.len() < words.len();
    is_number && after(rest.strip_prefix(' ').unwrap_or(rest), UNITS).is_some()
}

/// Whether the next word is a Spanish infinitive, with the one or two words that can hang on it: "tomar", "tomarlo",
/// "tomármelo".
fn goes_on_with_a_verb(rest: &str) -> bool {
    let Some(word) = rest.split(' ').nth(1) else {
        return false;
    };
    let is_verb = |word: &str| word.len() > 1 && word.ends_with('r');
    word.bytes().all(|letter| letter.is_ascii_lowercase())
        && with_and_without(word, "la, las, le, les, lo, los")
            .flat_map(|word| with_and_without(word, "me, nos, os, se, te"))
            .any(is_verb)
}

/// The word, and what is left of it without one of these endings.
fn with_and_without<'a>(word: &'a str, endings: &'static str) -> impl Iterator<Item = &'a str> {
    let endings = endings.split(", ");
    once(word).chain(endings.filter_map(move |ending| word.strip_suffix(ending)))
}
