//! Numbers, money, dates, the sizes of files and lists, as each language writes them.
//!
//! What that takes stands in `formats.properties` and `currencies.properties` of the language.
//! Together that is a few hundred lines for each, and not the data of every language in the world.

use jiff::civil::{Date, Time};

use crate::message::fill;
use crate::number::{Digits, Number};
use crate::{Language, plural};

/// `formats.properties` of a language. The one in `languages/en/` explains every line.
pub(crate) struct Formats {
    pub digits: &'static str,
    pub decimal: &'static str,
    pub group: &'static str,
    pub minus: &'static str,
    pub grouped_from: usize,
    pub group_size: usize,
    pub one: &'static str,
    pub short_months: [&'static str; 12],
    pub months: [&'static str; 12],
    pub weekdays: [&'static str; 7],
    pub long_date: &'static str,
    pub long_date_with_weekday: &'static str,
    pub time: &'static str,
    pub money: &'static str,
    pub money_in_words: &'static str,
    pub byte: &'static str,
    pub bytes: &'static str,
    pub kilobytes: &'static str,
    pub megabytes: &'static str,
    pub gigabytes: &'static str,
    pub and: &'static str,
    pub and_before_i: &'static str,
    pub two: &'static str,
    pub more: &'static str,
    pub last: &'static str,
}

/// How many decimals a number has at most.
const DECIMALS: usize = 3;

/// The currencies whose amounts do not have two decimals, by how many they have.
const DECIMALS_OF_CURRENCIES: [(usize, &str); 3] = [
    (
        0,
        "ADP AFN ALL BIF BYR CLP COP DJF ESP GNF HUF IDR IQD IRR ISK ITL JPY KMF KPW KRW LAK LBP \
         LUF MGA MGF MMK MRO PKR PYG RWF SLL SOS STD SYP TMM TRL UGX UYI VND VUV XAF XOF XPF YER \
         ZMK ZWD",
    ),
    (3, "BHD JOD KWD LYD OMR TND"),
    (4, "CLF UYW"),
];

impl Formats {
    fn number(&self, number: &Digits) -> String {
        let mut text = String::new();
        if number.is_negative {
            text += self.minus;
        }
        let count = number.whole.len();
        for (place, digit) in number.whole.chars().enumerate() {
            // The last group has three digits. In India the others have two.
            let left = count - place;
            let is_new_group = left >= 3 && (left - 3).is_multiple_of(self.group_size);
            if place > 0 && count >= self.grouped_from && is_new_group {
                text += self.group;
            }
            text.push(self.digit(digit));
        }
        if !number.decimals.is_empty() {
            text += self.decimal;
            text += &self.digits(&number.decimals);
        }
        text
    }

    /// Digits without groups, because a year is not "2,026".
    fn digits(&self, digits: impl ToString) -> String {
        let digits = digits.to_string();
        digits.chars().map(|digit| self.digit(digit)).collect()
    }

    fn digit(&self, digit: char) -> char {
        let value = digit.to_digit(10);
        let own = value.and_then(|value| self.digits.chars().nth(value as usize));
        own.unwrap_or(digit)
    }

    fn is_one(&self, number: &Digits) -> bool {
        plural::holds(self.one, &number.whole, &number.decimals) == Some(true)
    }

    fn date(&self, text: &str, date: Date) -> String {
        let (day, year) = (self.digits(date.day()), self.digits(date.year()));
        fill(text, |place| match place {
            "day" => &day,
            "month" => nth(&self.months, date.month() - 1),
            "year" => &year,
            _ => nth(&self.weekdays, date.weekday().to_monday_zero_offset()),
        })
    }
}

impl Language {
    /// A number that somebody reads: "1,234.5" or "1234,5". It has three decimals at most.
    ///
    /// This is for what is counted or calculated. What was measured or prescribed goes through
    /// [`exact_number`](Self::exact_number), and what is a name although it is written in digits
    /// through [`verbatim`](crate::verbatim).
    pub fn number(self, number: impl Into<Number>) -> String {
        self.formats().number(&number.into().rounded(DECIMALS))
    }

    /// A number with every decimal it has: "0.0625" or "0,0625".
    ///
    /// This is for a dose, a strength and a value from the laboratory. [`number`](Self::number)
    /// would turn a tablet of 0.0625 mg into one of 0.063 mg, and a result of 0.0004 into nought.
    /// In a clinical text, which is in English for everybody, [`verbatim`](crate::verbatim) keeps
    /// the point.
    pub fn exact_number(self, number: impl Into<Number>) -> String {
        self.formats().number(&number.into().rounded(usize::MAX))
    }

    /// Whichever of the two belongs to a number in this language: 1 US dollar, but 2 US dollars.
    ///
    /// [`counted!`](crate::counted!) does this for a text with a number in it. Every text has two
    /// forms and not the six that some languages need, so a language with more of them has to write
    /// its second one so that it is right for all other numbers.
    pub fn plural<T>(self, number: impl Into<Number>, one: T, other: T) -> T {
        if self.formats().is_one(&number.into().rounded(DECIMALS)) {
            one
        } else {
            other
        }
    }

    /// An amount of money with its symbol: "$1,234.50" or "1234,50 €".
    ///
    /// Every amount in openrunic is a number of hundredths, also in a currency that has no cents.
    /// It has no sign here: what a negative amount means is different on every page, and the page
    /// says it in words, because a minus is easily overlooked in a column.
    ///
    /// The currency is its code. One without a symbol, or one nobody knows, is shown as it is,
    /// because an amount without its currency could be anything.
    pub fn money(self, hundredths: u64, currency: &str) -> String {
        let code = currency.to_ascii_uppercase();
        let formats = self.formats();
        let mut symbol = match self.currency(&code) {
            Some([symbol, ..]) => symbol.to_owned(),
            None => code.clone(),
        };
        // "$12.00" is easy to read. "CHF12.00" is not, and "US112.00" is another amount. Among the
        // ASCII characters only the dollar is the sign of a currency.
        let is_word =
            symbol.ends_with(|last: char| last.is_alphabetic() || last.is_ascii() && last != '$');
        if is_word && formats.money.contains("{symbol}{amount}") {
            symbol.push('\u{a0}');
        }
        let amount = formats.number(&amount(hundredths, &code));
        fill(formats.money, |place| {
            if place == "symbol" { &symbol } else { &amount }
        })
    }

    /// An amount of money in words, for a screen reader: "1,234.50 US dollars". Otherwise like
    /// [`money`](Self::money).
    pub fn money_in_words(self, hundredths: u64, currency: &str) -> String {
        let code = currency.to_ascii_uppercase();
        let formats = self.formats();
        let amount = amount(hundredths, &code);
        let name = match self.currency(&code) {
            Some([_, one, _]) if formats.is_one(&amount) => one,
            Some([_, _, other]) => other,
            None => &code,
        };
        let amount = formats.number(&amount);
        fill(formats.money_in_words, |place| {
            if place == "currency" { name } else { &amount }
        })
    }

    /// The size of a file: "512 bytes" or "20.5 kB".
    ///
    /// The steps are 1000 and not 1024, because that is what kB means. Bytes are written out,
    /// because there is no short form of the word, and the others have one decimal at most: nobody
    /// who reads their own record asks for more.
    pub fn file_size(self, bytes: u64) -> String {
        let formats = self.formats();
        let (text, digits) = match bytes {
            0..1_000 => (self.plural(bytes, formats.byte, formats.bytes), 0),
            1_000..1_000_000 => (formats.kilobytes, 3),
            1_000_000..1_000_000_000 => (formats.megabytes, 6),
            _ => (formats.gigabytes, 9),
        };
        let size = formats.number(&Number::of_parts(bytes, digits).rounded(1));
        fill(text, |_| &size)
    }

    /// A date for the staff: "12 Aug 2026".
    ///
    /// The order is the same in every language, and no file can change it. Somebody who reads
    /// "08/12" cannot tell an American date from a European one, and on a chart that is dangerous.
    /// A day, the name of a month and a year can only be read in one way.
    pub fn short_date(self, date: Date) -> String {
        let year = self.formats().digits(date.year());
        format!("{} {year}", self.short_date_without_year(date))
    }

    /// "12 Aug", where there is little room and the page says which year it is.
    pub fn short_date_without_year(self, date: Date) -> String {
        let formats = self.formats();
        let month = nth(&formats.short_months, date.month() - 1);
        format!("{} {month}", formats.digits(date.day()))
    }

    /// A date for a patient, the way their language says it: "September 3, 2026", or
    /// "3 de septiembre de 2026".
    pub fn long_date(self, date: Date) -> String {
        self.formats().date(self.formats().long_date, date)
    }

    /// "Thursday, September 3, 2026".
    pub fn long_date_with_weekday(self, date: Date) -> String {
        let text = self.formats().long_date_with_weekday;
        self.formats().date(text, date)
    }

    /// "09:30". It counts to 24 in every language, because the day of a practice goes over noon.
    pub fn time(self, time: Time) -> String {
        let formats = self.formats();
        let hour = formats.digits(format!("{:02}", time.hour()));
        let minute = formats.digits(format!("{:02}", time.minute()));
        fill(
            formats.time,
            |place| {
                if place == "hour" { &hour } else { &minute }
            },
        )
    }

    /// Several things in one sentence: "a, b, and c".
    pub fn list(self, items: &[impl AsRef<str>]) -> String {
        let formats = self.formats();
        let mut items = items.iter().map(AsRef::as_ref);
        let Some(last) = items.next_back() else {
            return String::new();
        };
        let Some(first) = items.next() else {
            return last.to_owned();
        };
        let text = if items.len() == 0 {
            formats.two
        } else {
            formats.last
        };
        let before = items.fold(first.to_owned(), |before, next| {
            fill(
                formats.more,
                |place| {
                    if place == "before" { &before } else { next }
                },
            )
        });
        let and = if starts_like_an_i(last) {
            formats.and_before_i
        } else {
            formats.and
        };
        fill(text, |place| match place {
            "before" => &before,
            "and" => and,
            _ => last,
        })
    }

    fn formats(self) -> &'static Formats {
        &self.about().formats
    }

    fn currency(self, code: &str) -> Option<[&'static str; 3]> {
        let currencies = self.about().currencies;
        let place = currencies.binary_search_by_key(&code, |(code, _)| code);
        currencies.get(place.ok()?).map(|(_, names)| *names)
    }
}

fn nth(names: &[&'static str], place: i8) -> &'static str {
    let place = usize::try_from(place).ok();
    let name = place.and_then(|place| names.get(place));
    name.copied().unwrap_or_default()
}

/// An amount with as many decimals as its currency has.
fn amount(hundredths: u64, code: &str) -> Digits {
    let mut known = DECIMALS_OF_CURRENCIES.iter();
    let known = known.find(|(_, codes)| codes.split(' ').any(|known| known == code));
    let places = known.map_or(2, |(places, _)| *places);
    let mut amount = Number::of_parts(hundredths, 2).rounded(places);
    amount.decimals = format!("{:0<places$}", amount.decimals);
    amount
}

/// Whether a word starts with the sound of an i, which changes the "and" before it in Spanish. The
/// h is silent there: "iglesia" and "hijo" do, "hielo" and "hiato" do not.
fn starts_like_an_i(word: &str) -> bool {
    let mut letters = word.chars().map(|letter| letter.to_ascii_lowercase());
    match letters.next() {
        Some('i') => true,
        Some('h') => letters.next() == Some('i') && !matches!(letters.next(), Some('a' | 'e')),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::Formats;
    use crate::Language;
    use crate::number::Number;

    fn written(formats: &Formats, number: u64) -> String {
        formats.number(&Number::from(number).rounded(3))
    }

    /// Nobody has translated openrunic into Marathi yet. Whoever does it writes two files, and
    /// nothing in here.
    #[test]
    fn a_language_may_have_its_own_digits_and_its_own_groups() {
        let marathi = Formats {
            digits: "\u{966}\u{967}\u{968}\u{969}\u{96a}\u{96b}\u{96c}\u{96d}\u{96e}\u{96f}",
            group_size: 2,
            ..Language::En.about().formats
        };
        assert_eq!(written(&marathi, 1_234_567), "१२,३४,५६७");
        assert_eq!(written(&marathi, 999), "९९९");
        let date = date(2026, 9, 3);
        assert_eq!(marathi.date("{day} {year}", date), "३ २०२६");
    }

    #[test]
    fn a_language_may_write_its_numbers_in_groups_from_any_length_on() {
        let german = Formats {
            group: ".",
            ..Language::En.about().formats
        };
        assert_eq!(written(&german, 1_234), "1.234");
        let polish = Formats {
            group: "\u{a0}",
            grouped_from: 5,
            ..Language::En.about().formats
        };
        assert_eq!(written(&polish, 1_234), "1234");
        assert_eq!(written(&polish, 12_345), "12\u{a0}345");
    }
}
