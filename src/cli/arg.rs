//! What a flag is given, read once, here, as it is typed: a day, an amount,
//! an invoice's line, a rate, a number of days, a period, or text; or blank,
//! as a form gives a field left so (MODEL.md §5.6). What a blank means is
//! each use's to say, and the type makes it say so: no flag reaches a
//! command as words to read again.

use crate::{input, model};
use rust_decimal::Decimal;
use std::str::FromStr;

/// A flag's value: blank, or one read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Given<T> {
    Blank,
    Is(T),
}

impl<T: FromStr> FromStr for Given<T>
where
    T::Err: std::fmt::Display,
{
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        if s.trim().is_empty() {
            return Ok(Given::Blank);
        }
        s.parse::<T>().map(Given::Is).map_err(|e| e.to_string())
    }
}

impl<T> Given<T> {
    pub fn into_value(self) -> Option<T> {
        match self {
            Given::Is(v) => Some(v),
            Given::Blank => None,
        }
    }
}

/// A flag left out or given blank: none, the field's usual default; else
/// what it says.
pub trait Flag<T> {
    fn value(self) -> Option<T>;
}

impl<T> Flag<T> for Option<Given<T>> {
    fn value(self) -> Option<T> {
        match self {
            Some(Given::Is(v)) => Some(v),
            _ => None,
        }
    }
}

/// Text where a blank is empty text, as a field cleared.
pub trait Text {
    fn text(self) -> Option<String>;
}

impl Text for Option<Given<String>> {
    fn text(self) -> Option<String> {
        self.map(|g| match g {
            Given::Blank => String::new(),
            Given::Is(v) => v,
        })
    }
}

/// A day: `today`, or yyyy-mm-dd.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Day {
    Today,
    On(model::Date),
}

impl FromStr for Day {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s.trim() {
            "today" => Ok(Day::Today),
            s => model::ymd(s).map(Day::On).ok_or_else(|| input::not_a_date(s)),
        }
    }
}

impl Day {
    pub fn on(self, today: model::Date) -> model::Date {
        match self {
            Day::Today => today,
            Day::On(d) => d,
        }
    }
}

/// The day a date flag says, `today` where it is left out or blank.
pub fn on(d: Option<Given<Day>>, today: model::Date) -> model::Date {
    d.value().map_or(today, |d| d.on(today))
}

/// An amount as typed: its number, and its commodity where one is written;
/// the company's where none is (`of`).
#[derive(Clone, Debug, PartialEq)]
pub struct Amount {
    pub quantity: Decimal,
    pub commodity: Option<String>,
}

/// Stands for the commodity an amount with none is in, while it is read.
const NONE: &str = "\u{1}";

impl FromStr for Amount {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let a = input::amount_in(Some(NONE), s).map_err(|e| e.to_string())?;
        Ok(Amount { quantity: a.quantity, commodity: (a.commodity != NONE).then_some(a.commodity) })
    }
}

impl Amount {
    pub fn of(&self, b: &model::Books) -> model::Amount {
        model::Amount { quantity: self.quantity, commodity: self.commodity.clone().unwrap_or_else(|| b.config.company.currency.clone()) }
    }
}

/// A number as an amount's is typed: `12,50` is 12.50.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Number(pub Decimal);

impl FromStr for Number {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s.parse::<Amount>() {
            Ok(Amount { quantity, commodity: None }) => Ok(Number(quantity)),
            _ => Err(format!("{} is not a number, such as 8.1 or 8,1", s.trim())),
        }
    }
}

/// A rate in percent: `8.1`, `8,1`, `8.1%`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate(pub Decimal);

impl FromStr for Rate {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        s.trim().trim_end_matches('%').parse::<Number>().map(|n| Rate(n.0)).map_err(|_| format!("the rate {} is not a number, such as 21 or 5.5", s.trim()))
    }
}

/// A flag over an agreement's invoice template: given, what it says; blank,
/// none, the field's usual default; left out, the template's, read as the
/// flag would be.
pub fn over<T: FromStr>(flag: Option<Given<T>>, template: Option<&String>) -> anyhow::Result<Option<T>>
where
    T::Err: std::fmt::Display,
{
    match flag {
        Some(Given::Is(v)) => Ok(Some(v)),
        Some(Given::Blank) => Ok(None),
        None => template.filter(|t| !t.trim().is_empty()).map(|t| t.parse::<T>().map_err(|e| anyhow::anyhow!("{e}"))).transpose(),
    }
}

/// A number of days.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Days(pub i64);

impl FromStr for Days {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        s.trim().parse().map(Days).map_err(|_| format!("{} is not a number of days, such as 30", s.trim()))
    }
}

/// An invoice's line: `quantity|unit price|description`.
#[derive(Clone, Debug, PartialEq)]
pub struct Line(pub model::Line);

impl FromStr for Line {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let mut parts = s.splitn(3, '|');
        let (Some(q), Some(u), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(format!("{s:?} is not `quantity|unit price|description`"));
        };
        let number = |what: &str, v: &str| v.parse::<Number>().map(|n| n.0).map_err(|_| format!("{s:?}: the {what} {:?} is not a number, such as 2 or 12.50", v.trim()));
        Ok(Line(model::Line { description: d.to_string(), quantity: number("quantity", q)?, unit_price: number("unit price", u)? }))
    }
}

/// A period with its first and last day.
#[derive(Clone, Debug, PartialEq)]
pub struct Period(pub model::Period);

impl FromStr for Period {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        input::period(s).map(Period).map_err(|e| e.to_string())
    }
}

#[test]
fn flags_are_read_once() {
    assert_eq!("".parse::<Given<Day>>(), Ok(Given::Blank));
    assert_eq!(" today ".parse::<Given<Day>>(), Ok(Given::Is(Day::Today)));
    assert!("2026-02-30".parse::<Day>().unwrap_err().contains("February 2026 has 28 days"));
    assert_eq!("12,50".parse::<Amount>().map(|a| (a.quantity.to_string(), a.commodity)), Ok(("12.50".into(), None)));
    assert_eq!("12.50 USD".parse::<Amount>().map(|a| a.commodity), Ok(Some("USD".into())));
    assert!("1,234".parse::<Amount>().is_err());
    assert_eq!("2|12,50|W".parse::<Line>().map(|l| l.0.unit_price.to_string()), Ok("12.50".into()));
    assert!("1|1,234|W".parse::<Line>().is_err());
    assert!("8,1".parse::<Number>().is_ok() && "8 EUR".parse::<Number>().is_err());
}
