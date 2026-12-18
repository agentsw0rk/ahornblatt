//! The cron expression of a CronJob as Kubernetes reads it (robfig's standard parser): five
//! fields or a macro. A `TZ=` prefix is refused, as the API server does; a schedule names its
//! zone with `time_zone`.

const MACROS: [&str; 7] = [
    "@yearly",
    "@annually",
    "@monthly",
    "@weekly",
    "@daily",
    "@midnight",
    "@hourly",
];

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// One of the five fields: its range, the names of its values (the first one is `min`) and
/// whether `?` may stand for `*`.
struct Field {
    min: u32,
    max: u32,
    names: &'static [&'static str],
    question: bool,
}

const FIELDS: [Field; 5] = [
    Field {
        min: 0,
        max: 59,
        names: &[],
        question: false,
    },
    Field {
        min: 0,
        max: 23,
        names: &[],
        question: false,
    },
    Field {
        min: 1,
        max: 31,
        names: &[],
        question: true,
    },
    Field {
        min: 1,
        max: 12,
        names: &MONTHS,
        question: false,
    },
    Field {
        min: 0,
        max: 6,
        names: &DAYS,
        question: true,
    },
];

/// Whether `cron` is a cron expression Kubernetes accepts for a CronJob.
pub(crate) fn is_cron(cron: &str) -> bool {
    if cron.starts_with('@') {
        return MACROS.contains(&cron);
    }
    let parts: Vec<&str> = cron.split_whitespace().collect();
    parts.len() == FIELDS.len()
        && parts
            .iter()
            .zip(&FIELDS)
            .all(|(part, field)| part.split(',').all(|item| field.accepts(item)))
}

impl Field {
    /// One item of a list: `*`, a value or a range, each with an optional `/step`.
    fn accepts(&self, item: &str) -> bool {
        let (range, step) = match item.split_once('/') {
            Some((range, step)) => (range, Some(step)),
            None => (item, None),
        };
        if step.is_some_and(|step| number(step).is_none_or(|step| step == 0)) {
            return false;
        }
        if range == "*" || (self.question && range == "?") {
            return true;
        }
        match range.split_once('-') {
            Some((from, to)) => self
                .value(from)
                .zip(self.value(to))
                .is_some_and(|(from, to)| from <= to),
            None => self.value(range).is_some(),
        }
    }

    fn value(&self, text: &str) -> Option<u32> {
        let named = self
            .names
            .iter()
            .position(|name| name.eq_ignore_ascii_case(text))
            .and_then(|index| u32::try_from(index).ok())
            .map(|index| index + self.min);
        named
            .or_else(|| number(text))
            .filter(|value| (self.min..=self.max).contains(value))
    }
}

/// Digits only (`parse` would take a `+`).
fn number(text: &str) -> Option<u32> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
}
