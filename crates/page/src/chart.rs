//! The numbers that the page draws as a chart.
use base::text::signed;
use base::{Fault, Result, Table, fail};
use serde::Serialize;
use serde_json::{Number, Value, json};

use crate::NOTE_BYTES;
use crate::words::one_line;

const POINTS_MOST: usize = 200;
const BARS_MOST: usize = 30;
const SERIES_MOST: usize = 6;
const NAME_CHARS: usize = 40;
const UNIT_CHARS: usize = 12;
/// Each number of a chart is smaller than this one, on both sides of zero.
const LARGEST: f64 = 1e15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Line,
    Bar,
}

/// A chart that the page can draw. Only [`Chart::read`] and [`Chart::of_agent`] make one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chart {
    #[serde(rename = "type")]
    kind: Kind,
    unit: String,
    x: Vec<String>,
    series: Vec<Series>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct Series {
    name: String,
    values: Vec<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    main: Option<bool>,
}

/// The number in a value, None for one that is too large.
fn number(value: &Value) -> Option<(&Number, f64)> {
    let Value::Number(number) = value else { return None };
    Some((number, number.as_f64()?)).filter(|(_, size)| size.abs() < LARGEST)
}

impl Chart {
    /// The chart in a note, which has all of its keys.
    pub fn read(value: &Value) -> Result<Chart> {
        let Some(chart) = value.as_object().filter(|chart| has_only(chart, &["type", "unit", "x", "series"], &[])) else {
            return fail("a chart is an object with `type`, `unit`, `x` and `series`");
        };
        let (kind, name, most) = match chart["type"].as_str() {
            Some("line") => (Kind::Line, "line", POINTS_MOST),
            Some("bar") => (Kind::Bar, "bar", BARS_MOST),
            _ => return fail("the chart's `type` is `line` or `bar`"),
        };
        let Some(unit) = chart["unit"].as_str().filter(|unit| one_line(unit, 0, UNIT_CHARS)) else {
            return fail(format!("the chart's `unit` is a text of {UNIT_CHARS} characters at most"));
        };
        let short = |x: &Value| x.as_str().filter(|x| one_line(x, 0, NAME_CHARS)).map(str::to_string);
        let x: Option<Vec<String>> = chart["x"].as_array().and_then(|all| all.iter().map(short).collect());
        let Some(x) = x.filter(|x| (2..=most).contains(&x.len())) else {
            return fail(format!("the chart's `x` is a list of 2 to {most} short texts for a {name} chart: take fewer points"));
        };
        let Some(all) = chart["series"].as_array().filter(|all| (1..=SERIES_MOST).contains(&all.len())) else {
            return fail(format!("the chart's `series` is a list of 1 to {SERIES_MOST}"));
        };
        let series = all.iter().map(|one| Series::read(one, x.len(), all.len() == 1)).collect::<Result<Vec<_>>>()?;
        let twice = series.iter().enumerate().any(|(at, one)| series[..at].iter().any(|other| other.name == one.name));
        if twice || series.iter().filter(|one| one.main == Some(true)).count() > 1 {
            return fail("the chart's `series` have different names, and one is `main` at most");
        }
        Ok(Chart { kind, unit: unit.into(), x, series })
    }

    /// The chart in a file that an agent wrote. There a point may be a number, and each value keeps six digits.
    pub fn of_agent(bytes: &[u8], called: &str) -> Result<Chart> {
        if bytes.len() as u64 > NOTE_BYTES {
            return fail(format!("{called} is too large for a chart: take fewer points"));
        }
        let mut chart: Value = serde_json::from_slice(bytes).map_err(|_| Fault::new(format!("{called} is not readable JSON")))?;
        if let Some(chart) = chart.as_object_mut() {
            chart.entry("unit").or_insert_with(|| json!(""));
            for x in chart.get_mut("x").and_then(Value::as_array_mut).into_iter().flatten() {
                if let Some((_, size)) = number(x) {
                    *x = json!(for_a_person(size));
                }
            }
            let series = chart.get_mut("series").and_then(Value::as_array_mut).into_iter().flatten();
            for value in series.filter_map(|one| one.get_mut("values")?.as_array_mut()).flatten() {
                if let Some((_, size)) = number(value) {
                    *value = json!(in_six_digits(size));
                }
            }
        }
        Chart::read(&chart)
    }
}

impl Series {
    fn read(value: &Value, points: usize, alone: bool) -> Result<Series> {
        let form = || Fault::new("each of the chart's `series` has a `name`, `values`, and `main` as true or false");
        let one = value.as_object().filter(|one| has_only(one, &["name", "values"], &["main"])).ok_or_else(form)?;
        let main = one.get("main").map(|main| main.as_bool().ok_or_else(form)).transpose()?;
        let Some(name) = one["name"].as_str().filter(|name| one_line(name, usize::from(!alone), NAME_CHARS)) else {
            return fail(format!("the `name` of a series is a text of {NAME_CHARS} characters at most"));
        };
        let number = |value| number(value).map(|(number, _)| number.clone());
        let values: Option<Vec<Number>> = one["values"].as_array().and_then(|all| all.iter().map(number).collect());
        let Some(values) = values.filter(|values| values.len() == points) else {
            return fail(format!("the `values` of a series are {points} numbers, one for each `x`"));
        };
        Ok(Series { name: name.into(), values, main })
    }
}

/// Whether an object has each key that it needs, and no other one than those that it may have.
pub(crate) fn has_only(table: &Table, needs: &[&str], may: &[&str]) -> bool {
    let known = |key: &String| needs.contains(&key.as_str()) || may.contains(&key.as_str());
    needs.iter().all(|key| table.contains_key(*key)) && table.keys().all(known)
}

fn in_six_digits(value: f64) -> f64 {
    format!("{value:.5e}").parse().unwrap_or(value)
}

/// A number as `%g` of C writes it, such as `2.5`, `1200` or `1.23457e+06`.
fn for_a_person(value: f64) -> String {
    let text = format!("{value:.5e}");
    match text.split_once('e') {
        Some((digits, power)) if !power.parse().is_ok_and(|power: i32| (-4..6).contains(&power)) => {
            format!("{}e{}", digits.trim_end_matches('0').trim_end_matches('.'), signed(power))
        }
        _ => in_six_digits(value).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rest of `the_form_of_a_chart`, beside what `item::a_chart_has_numbers_that_can_be_drawn` tries.
    #[test]
    fn series_and_bars_beyond_what_the_page_draws_are_refused() {
        let chart =
            |kind: &str, x: usize, series: Value| json!({"type": kind, "x": vec!["x"; x], "series": series}).to_string().into_bytes();
        let one = |name: &str, more: Value| {
            let mut one = json!({"name": name, "values": [1, 2]});
            one.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
            one
        };
        let seven: Vec<Value> = (0..7).map(|n| one(&n.to_string(), json!({}))).collect();
        for (series, why) in [
            (json!([one("a", json!({"main": true})), one("b", json!({"main": true}))]), "one is `main`"),
            (json!([one("a", json!({"colour": "red"}))]), "true or false"),
            (json!([one("", json!({})), one("b", json!({}))]), "characters"),
            (json!(seven), "1 to 6"),
        ] {
            let said = Chart::of_agent(&chart("line", 2, series), "c.json").expect_err(why).to_string();
            assert!(said.contains(why), "{why}: {said}");
        }
        let bars = json!([{"name": "a", "values": vec![1; 31]}]);
        let said = Chart::of_agent(&chart("bar", 31, bars), "c.json").expect_err("31 bars").to_string();
        assert!(said.contains("2 to 30"), "{said}");
    }
}
