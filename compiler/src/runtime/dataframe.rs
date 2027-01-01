use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq)]
pub struct DataFrame {
    columns: BTreeMap<String, Vec<Option<f64>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataFrameError {
    pub message: String,
}

impl DataFrame {
    pub fn new(columns: BTreeMap<String, Vec<Option<f64>>>) -> Result<Self, DataFrameError> {
        let mut expected = None;
        for (name, values) in &columns {
            match expected {
                None => expected = Some(values.len()),
                Some(length) if length == values.len() => {}
                Some(length) => {
                    return Err(DataFrameError {
                        message: format!(
                            "column '{}' has {} rows, but the DataFrame has {}",
                            name,
                            values.len(),
                            length
                        ),
                    });
                }
            }
        }
        Ok(Self { columns })
    }

    pub fn from_csv(text: &str) -> Result<Self, DataFrameError> {
        let mut lines = text.lines();
        let headers_line = lines.next().ok_or_else(|| DataFrameError {
            message: "CSV is empty".to_string(),
        })?;
        let headers = parse_csv_line(headers_line);
        if headers.is_empty() {
            return Err(DataFrameError {
                message: "CSV has no columns".to_string(),
            });
        }
        let mut seen = BTreeSet::new();
        for header in &headers {
            if !seen.insert(header.clone()) {
                return Err(DataFrameError {
                    message: format!("duplicate CSV header '{header}'"),
                });
            }
        }
        let mut columns: BTreeMap<String, Vec<Option<f64>>> = headers
            .iter()
            .cloned()
            .map(|header| (header, Vec::new()))
            .collect();
        for (line_index, line) in lines.enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let fields = parse_csv_line(line);
            if fields.len() != headers.len() {
                return Err(DataFrameError {
                    message: format!(
                        "CSV row {} has {} fields, expected {}",
                        line_index + 2,
                        fields.len(),
                        headers.len()
                    ),
                });
            }
            for (header, field) in headers.iter().zip(fields) {
                let value = if field.trim().is_empty()
                    || field.eq_ignore_ascii_case("na")
                    || field.eq_ignore_ascii_case("null")
                {
                    None
                } else {
                    Some(field.parse::<f64>().map_err(|error| DataFrameError {
                        message: format!(
                            "CSV value '{}' in column '{}' is not numeric: {error}",
                            field, header
                        ),
                    })?)
                };
                columns.get_mut(header).expect("header exists").push(value);
            }
        }
        Self::new(columns)
    }

    pub fn columns(&self) -> &BTreeMap<String, Vec<Option<f64>>> {
        &self.columns
    }

    pub fn row_count(&self) -> usize {
        self.columns.values().next().map(Vec::len).unwrap_or(0)
    }

    pub fn column(&self, name: &str) -> Option<&[Option<f64>]> {
        self.columns.get(name).map(Vec::as_slice)
    }

    pub fn drop_missing(&self) -> Result<DataFrame, DataFrameError> {
        let row_count = self.row_count();
        let mut keep = vec![true; row_count];
        for values in self.columns.values() {
            for (index, value) in values.iter().enumerate() {
                keep[index] &= value.is_some();
            }
        }
        let mut result = BTreeMap::new();
        for (name, values) in &self.columns {
            result.insert(
                name.clone(),
                values
                    .iter()
                    .enumerate()
                    .filter_map(|(index, value)| keep[index].then_some(*value))
                    .collect(),
            );
        }
        Self::new(result)
    }

    pub fn numeric_values(&self, name: &str) -> Option<Vec<f64>> {
        self.column(name)
            .map(|values| values.iter().filter_map(|value| *value).collect())
    }

    pub fn fill_missing(&self, name: &str, value: f64) -> Result<DataFrame, DataFrameError> {
        if !self.columns.contains_key(name) {
            return Err(DataFrameError {
                message: format!("unknown column '{name}'"),
            });
        }
        let mut columns = self.columns.clone();
        if let Some(values) = columns.get_mut(name) {
            for item in values {
                if item.is_none() {
                    *item = Some(value);
                }
            }
        }
        Self::new(columns)
    }

    pub fn normalize(&self, name: &str) -> Result<DataFrame, DataFrameError> {
        let values = self.column(name).ok_or_else(|| DataFrameError {
            message: format!("unknown column '{name}'"),
        })?;
        let present: Vec<f64> = values.iter().filter_map(|value| *value).collect();
        if present.is_empty() {
            return Err(DataFrameError {
                message: format!("column '{name}' has no numeric values"),
            });
        }
        let mean = present.iter().sum::<f64>() / present.len() as f64;
        let variance = present
            .iter()
            .map(|value| (value - mean).powi(2))
            .sum::<f64>()
            / present.len() as f64;
        let standard_deviation = variance.sqrt();
        if standard_deviation <= f64::EPSILON {
            return Err(DataFrameError {
                message: format!("column '{name}' has zero variance"),
            });
        }
        let mut columns = self.columns.clone();
        if let Some(column) = columns.get_mut(name) {
            for number in column.iter_mut().flatten() {
                *number = (*number - mean) / standard_deviation;
            }
        }
        Self::new(columns)
    }

    pub fn filter_rows<F>(&self, predicate: F) -> Result<DataFrame, DataFrameError>
    where
        F: FnMut(usize) -> bool,
    {
        let mut predicate = predicate;
        let mut keep = Vec::new();
        for row in 0..self.row_count() {
            keep.push(predicate(row));
        }
        let mut columns = BTreeMap::new();
        for (name, values) in &self.columns {
            columns.insert(
                name.clone(),
                values
                    .iter()
                    .enumerate()
                    .filter_map(|(index, value)| keep[index].then_some(*value))
                    .collect(),
            );
        }
        Self::new(columns)
    }
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '"' if quoted && characters.peek() == Some(&'"') => {
                field.push('"');
                characters.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => {
                fields.push(field.trim().to_string());
                field.clear();
            }
            _ => field.push(character),
        }
    }
    fields.push(field.trim().to_string());
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_and_cleans_csv() {
        let frame = DataFrame::from_csv("x,y\n1,10\n2,NA\n3,30\n").unwrap();
        assert_eq!(frame.row_count(), 3);
        assert_eq!(frame.numeric_values("x"), Some(vec![1.0, 2.0, 3.0]));
        let cleaned = frame.drop_missing().unwrap();
        assert_eq!(cleaned.row_count(), 2);
    }

    #[test]
    fn rejects_bad_rows_and_headers() {
        assert!(DataFrame::from_csv("x,y\n1\n").is_err());
        assert!(DataFrame::from_csv("x,x\n1,2\n").is_err());
    }

    #[test]
    fn fills_normalizes_and_filters_numeric_data() {
        let frame = DataFrame::from_csv("x,y\n1,10\n2,NA\n3,30\n").unwrap();
        let filled = frame.fill_missing("y", 20.0).unwrap();
        let filtered = filled.filter_rows(|row| row != 1).unwrap();
        assert_eq!(filtered.row_count(), 2);
        let normalized = filtered.normalize("x").unwrap();
        let values = normalized.numeric_values("x").unwrap();
        assert!((values.iter().sum::<f64>()).abs() < 1e-12);
    }
}
